use super::{
    Backend, Error, acp,
    credentials::Credentials,
    proxy::{AuthProxy, is_allowed_inference_path},
    sandbox,
};
use secrecy::SecretString;
use sheprd_chat_protocol::Agent;
use std::{
    ffi::OsString,
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::Path,
    sync::mpsc,
    thread,
    time::Duration,
};
use tempfile::tempdir;

#[test]
fn auth_proxy_injects_secret_without_leaking_to_child_env() {
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let up_addr = upstream.local_addr().unwrap();
    let (hdr_tx, hdr_rx) = mpsc::channel::<(String, String)>();
    thread::spawn(move || {
        use std::io::{BufRead, BufReader};
        for _ in 0..2 {
            let Ok((mut stream, _)) = upstream.accept() else {
                break;
            };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut auth = String::new();
            let mut content_len = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
                    break;
                }
                if line.to_ascii_lowercase().starts_with("authorization:") {
                    auth = line.trim().to_owned();
                } else if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body_bytes = vec![0u8; content_len];
            if content_len > 0 {
                let _ = reader.read_exact(&mut body_bytes);
            }
            let body = String::from_utf8_lossy(&body_bytes).into_owned();
            let _ = hdr_tx.send((auth, body));
            let resp_body = r#"{"ok":true}"#;
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                resp_body.len(),
                resp_body
            );
            let _ = stream.flush();
        }
    });

    let real_secret = "sk-real-secret-never-in-child";
    let proxy = AuthProxy::start_test(
        "/openai",
        format!("http://{up_addr}"),
        "Authorization",
        "Bearer ",
        SecretString::from(real_secret.to_owned()),
        Backend::Openai,
    )
    .unwrap();

    // Real secret must never appear in child environment variables.
    let env = proxy.env_vars();
    assert!(env.iter().any(|(k, _)| k == "OPENAI_BASE_URL"));
    assert!(env.iter().any(|(k, _)| k == "OPENAI_API_KEY"));
    assert!(env.iter().any(|(k, _)| k == "CODEX_API_KEY"));
    assert!(env.iter().all(|(_, v)| !v.contains(real_secret)));

    let client: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into();

    // Missing/wrong dummy token must be rejected with 401.
    let unauth = client
        .post(&format!("http://{}/openai/v1/responses", proxy.addr()))
        .header("Authorization", "Bearer wrong-token")
        .send("{}")
        .unwrap();
    assert_eq!(unauth.status().as_u16(), 401);

    // WebSocket upgrade must be rejected with 426 so Codex falls back to HTTP POST.
    let ws = client
        .get(&format!("http://{}/openai/v1/responses", proxy.addr()))
        .header("Authorization", &format!("Bearer {}", proxy.token()))
        .header("Upgrade", "websocket")
        .call()
        .unwrap();
    assert_eq!(ws.status().as_u16(), 426);

    // Non-inference provider endpoints (e.g. /v1/files, /v1/files/{id}/content,
    // /v1/batches) must be refused with 403 Forbidden before adding credentials.
    for (method, path) in [
        ("GET", "/openai/v1/files"),
        ("GET", "/openai/v1/files/file-123/content"),
        ("POST", "/openai/v1/files"),
        ("POST", "/openai/v1/batches"),
        ("GET", "/openai/v1/models"),
    ] {
        let resp = if method == "POST" {
            client
                .post(&format!("http://{}{path}", proxy.addr()))
                .header("Authorization", &format!("Bearer {}", proxy.token()))
                .send("{}")
                .unwrap()
        } else {
            client
                .get(&format!("http://{}{path}", proxy.addr()))
                .header("Authorization", &format!("Bearer {}", proxy.token()))
                .call()
                .unwrap()
        };
        assert_eq!(
            resp.status().as_u16(),
            403,
            "expected 403 for {method} {path}"
        );
    }

    // Valid dummy token reaches upstream with real secret injected.
    let mut ok = client
        .post(&format!("http://{}/openai/v1/responses", proxy.addr()))
        .header("Authorization", &format!("Bearer {}", proxy.token()))
        .header("Content-Type", "application/json")
        .send(r#"{"input":"hi"}"#)
        .unwrap();
    assert_eq!(ok.status().as_u16(), 200);
    assert_eq!(ok.body_mut().read_to_string().unwrap(), r#"{"ok":true}"#);

    let (auth_hdr, up_body) = hdr_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(
        auth_hdr.contains(real_secret),
        "upstream should receive injected real secret: {auth_hdr}"
    );
    assert!(
        !auth_hdr.contains(proxy.token()),
        "upstream must not receive dummy token: {auth_hdr}"
    );
    assert_eq!(up_body, r#"{"input":"hi"}"#);

    // Chunked request body must also be forwarded cleanly.
    let mut raw = std::net::TcpStream::connect(proxy.addr()).unwrap();
    write!(
        raw,
        "POST /openai/v1/responses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\nTransfer-Encoding: chunked\r\nContent-Type: application/json\r\n\r\n7\r\n{{\"a\":1}}\r\n0\r\n\r\n",
        proxy.token()
    )
    .unwrap();
    raw.flush().unwrap();
    let mut raw_resp = String::new();
    let _ = raw.read_to_string(&mut raw_resp);
    assert!(
        raw_resp.contains("200 OK"),
        "unexpected response: {raw_resp}"
    );
    let (_, chunked_body) = hdr_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(chunked_body, r#"{"a":1}"#);
}

#[test]
fn prepare_agent_auth_proxies_keys_and_blocks_guest_oauth_for_tool_capable_agents() {
    let dir = tempdir().unwrap();
    let creds = Credentials::isolated(dir.path().join("sheprd-config"));
    let sb = sandbox::TurnSandbox::create().unwrap();

    // Guest turn on tool-capable Gemini without any API key must fail closed.
    let err = acp::prepare_agent_auth(Agent::Gemini, &sb, &creds, true, false);
    assert!(matches!(err, Err(Error::Credentials)));

    // Once a Gemini API key is saved in Sheprd's store, guest turn succeeds via AuthProxy
    // and never leaks the real key into env or sandbox files.
    let secret = "AIza-test-real-gemini-key";
    creds.set(Backend::Gemini, secret).unwrap();
    let auth = acp::prepare_agent_auth(Agent::Gemini, &sb, &creds, true, false).unwrap();
    assert!(auth.proxy.is_some());
    assert!(auth.env.iter().any(|(k, _)| k == "GOOGLE_GEMINI_BASE_URL"));
    assert!(auth.env.iter().any(|(k, _)| k == "GEMINI_API_KEY"));
    assert!(auth.env.iter().all(|(_, v)| !v.contains(secret)));
    let settings = fs::read_to_string(sb.home.join(".gemini/settings.json")).unwrap();
    assert!(settings.contains("gemini-api-key"));
    assert!(!settings.contains(secret));
}

#[test]
fn stage_agent_oauth_copies_only_target_agent_credentials() {
    let fake_home = tempdir().unwrap();
    fs::create_dir_all(fake_home.path().join(".codex")).unwrap();
    fs::write(
        fake_home.path().join(".codex/auth.json"),
        r#"{"tokens":{"access_token":"codex-oauth"}}"#,
    )
    .unwrap();
    fs::create_dir_all(fake_home.path().join(".ssh")).unwrap();
    fs::write(fake_home.path().join(".ssh/id_rsa"), "PRIVATE KEY").unwrap();
    fs::create_dir_all(fake_home.path().join(".config/sheprd")).unwrap();
    fs::write(
        fake_home.path().join(".config/sheprd/bot-providers.json"),
        r#"{"openai":"sk-other"}"#,
    )
    .unwrap();

    let sb = sandbox::TurnSandbox::create().unwrap();
    let env = acp::stage_agent_oauth(Agent::Codex, &sb, Some(fake_home.path())).unwrap();
    assert!(sb.home.join(".codex/auth.json").is_file());
    assert!(
        env.iter()
            .any(|(k, v)| k == "CODEX_HOME" && v.contains(".codex"))
    );
    assert!(!sb.home.join(".ssh/id_rsa").exists());
    assert!(!sb.home.join(".config/sheprd/bot-providers.json").exists());
}

#[test]
fn collect_extra_ro_paths_allows_safe_toolchains_and_rejects_secrets() {
    let fake_home = tempdir().unwrap();
    let home = fake_home.path();
    let local_bin = home.join(".local/bin");
    let local_lib = home.join(".local/lib/node_modules/my-agent");
    let ssh_dir = home.join(".ssh");
    let sheprd_cfg = home.join(".config/sheprd");
    fs::create_dir_all(&local_bin).unwrap();
    fs::create_dir_all(&local_lib).unwrap();
    fs::create_dir_all(&ssh_dir).unwrap();
    fs::create_dir_all(&sheprd_cfg).unwrap();

    let target = local_lib.join("cli.js");
    fs::write(&target, "#!/usr/bin/env node\n").unwrap();
    let ssh_key = ssh_dir.join("id_rsa");
    fs::write(&ssh_key, "SECRET").unwrap();
    let sheprd_key = sheprd_cfg.join("bot-providers.json");
    fs::write(&sheprd_key, "{}").unwrap();

    let script_dir = tempdir().unwrap();
    let script_file = script_dir.path().join("agent.py");
    fs::write(&script_file, "print('ok')\n").unwrap();

    let args: Vec<OsString> = vec![
        script_file.as_os_str().to_owned(),
        ssh_key.as_os_str().to_owned(),
        sheprd_key.as_os_str().to_owned(),
        OsString::from("/etc/passwd"),
    ];
    let ro = sandbox::collect_extra_ro_paths(
        OsString::from("/usr/bin/python3").as_os_str(),
        &args,
        Some(home),
        &[],
        true,
    );

    assert!(ro.dirs.iter().any(|d| d == &local_bin));
    assert!(ro.dirs.iter().any(|d| d == &home.join(".local/lib")));
    assert!(ro.files.iter().any(|f| f == &script_file));
    // Temp parent dir must NOT be opened as a directory (siblings stay blocked).
    assert!(!ro.dirs.iter().any(|d| d == script_dir.path()));
    // Sensitive paths must never appear in files or dirs.
    assert!(
        !ro.files
            .iter()
            .any(|f| f == &ssh_key || f == &sheprd_key || f == Path::new("/etc/passwd"))
    );
    assert!(
        !ro.dirs
            .iter()
            .any(|d| d.starts_with(&ssh_dir) || d.starts_with(&sheprd_cfg) || d == home)
    );
}

#[cfg(unix)]
#[test]
fn os_sandbox_allows_custom_script_argument_while_blocking_siblings_and_secrets() {
    use std::os::unix::fs::PermissionsExt;

    let path = acp::host_search_path();
    if !sandbox::os_sandbox_available(Some(&path)) {
        return;
    }

    let script_dir = tempdir().unwrap();
    let sibling_secret = script_dir.path().join("host-secret.txt");
    fs::write(&sibling_secret, "TOP-SECRET-SIBLING").unwrap();
    let escape_target = script_dir.path().join("escaped.txt");

    let script_path = script_dir.path().join("custom-acp.sh");
    let script = format!(
        r#"#!/bin/sh
if cat "{sibling}" >/dev/null 2>&1; then
  echo "LEAKED_SIBLING" >&2
  exit 91
fi
if cat /etc/passwd >/dev/null 2>&1; then
  echo "LEAKED_PASSWD" >&2
  exit 92
fi
if echo pwn > "{escape}" 2>/dev/null; then
  echo "ESCAPED_WRITE" >&2
  exit 93
fi
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      printf '%s\n' '{{"jsonrpc":"2.0","id":1,"result":{{"protocolVersion":1}}}}'
      ;;
    *'"method":"session/new"'*)
      printf '%s\n' '{{"jsonrpc":"2.0","id":2,"result":{{"sessionId":"s1"}}}}'
      ;;
    *'"method":"session/prompt"'*)
      printf '%s\n' '{{"jsonrpc":"2.0","method":"session/update","params":{{"update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"Script arg works safely"}}}}}}}}'
      printf '%s\n' '{{"jsonrpc":"2.0","id":4,"result":{{"stopReason":"end_turn"}}}}'
      ;;
  esac
done
"#,
        sibling = sibling_secret.display(),
        escape = escape_target.display(),
    );
    fs::write(&script_path, script).unwrap();
    fs::set_permissions(&script_path, fs::Permissions::from_mode(0o644)).unwrap();

    let sb = sandbox::TurnSandbox::create().unwrap();
    let args = vec![script_path.as_os_str().to_owned()];
    let cmd = sandbox::build_command(
        OsString::from("/bin/sh").as_os_str(),
        &args,
        &sb,
        &[],
        &path,
        &[],
        false,
        true,
        sandbox::NetworkPolicy::DenyAll,
        false,
        true,
    )
    .unwrap();
    let reply = acp::run_acp_command(cmd, &sb.cwd, "", "hello", Duration::from_secs(10)).unwrap();
    assert_eq!(reply, "Script arg works safely");
    assert!(!escape_target.exists());
}

#[test]
fn proxy_inference_path_allowlist_blocks_provider_account_endpoints() {
    assert!(is_allowed_inference_path(Backend::Openai, "/v1/responses"));
    assert!(is_allowed_inference_path(
        Backend::Openai,
        "/v1/chat/completions"
    ));
    assert!(!is_allowed_inference_path(Backend::Openai, "/v1/files"));
    assert!(!is_allowed_inference_path(
        Backend::Openai,
        "/v1/files/file-123/content"
    ));
    assert!(!is_allowed_inference_path(Backend::Openai, "/v1/batches"));
    assert!(!is_allowed_inference_path(
        Backend::Openai,
        "/v1/vector_stores"
    ));

    assert!(is_allowed_inference_path(
        Backend::Anthropic,
        "/v1/messages"
    ));
    assert!(is_allowed_inference_path(
        Backend::Anthropic,
        "/v1/messages/count_tokens"
    ));
    assert!(!is_allowed_inference_path(Backend::Anthropic, "/v1/files"));
    assert!(!is_allowed_inference_path(
        Backend::Anthropic,
        "/v1/messages/batches"
    ));

    assert!(is_allowed_inference_path(
        Backend::Gemini,
        "/v1beta/models/gemini-2.5-flash:generateContent"
    ));
    assert!(is_allowed_inference_path(
        Backend::Gemini,
        "/v1beta/models/gemini-2.5-pro:streamGenerateContent"
    ));
    assert!(is_allowed_inference_path(
        Backend::Gemini,
        "/v1/models/gemini-2.5-flash:countTokens"
    ));
    assert!(!is_allowed_inference_path(Backend::Gemini, "/v1beta/files"));
    assert!(!is_allowed_inference_path(
        Backend::Gemini,
        "/v1beta/models/a/b:generateContent"
    ));
    assert!(!is_allowed_inference_path(
        Backend::Gemini,
        "/v1beta/models/gemini-2.5-flash:delete"
    ));
}

#[cfg(target_os = "macos")]
#[test]
fn os_sandbox_restricts_network_to_proxy_port_only() {
    let path = acp::host_search_path();
    if !sandbox::os_sandbox_available(Some(&path)) {
        return;
    }

    let allowed = TcpListener::bind("127.0.0.1:0").unwrap();
    let allowed_port = allowed.local_addr().unwrap().port();
    thread::spawn(move || {
        if let Ok((mut stream, _)) = allowed.accept() {
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK"
            );
            let _ = stream.flush();
        }
    });

    let blocked = TcpListener::bind("127.0.0.1:0").unwrap();
    let blocked_port = blocked.local_addr().unwrap().port();
    thread::spawn(move || {
        let _ = blocked.accept();
    });

    let sb = sandbox::TurnSandbox::create().unwrap();
    let script = format!(
        concat!(
            "set -e\n",
            "out=$(/usr/bin/curl -fsS --max-time 2 http://127.0.0.1:{allowed_port}/)\n",
            "[ \"$out\" = \"OK\" ]\n",
            "if /usr/bin/curl -fsS --max-time 1 http://127.0.0.1:{blocked_port}/ >/dev/null 2>&1; then exit 91; fi\n",
            "if /usr/bin/curl -fsS --max-time 1 http://169.254.169.254/latest/meta-data/ >/dev/null 2>&1; then exit 92; fi\n",
            "if /usr/bin/curl -fsS --max-time 1 https://1.1.1.1/ >/dev/null 2>&1; then exit 93; fi\n",
            "printf 'NET_OK\\n'\n",
        ),
        allowed_port = allowed_port,
        blocked_port = blocked_port,
    );
    let args = vec![OsString::from("-c"), OsString::from(script)];
    let mut cmd = sandbox::build_command(
        OsString::from("/bin/sh").as_os_str(),
        &args,
        &sb,
        &[],
        &path,
        &[],
        false,
        false,
        sandbox::NetworkPolicy::LoopbackPortOnly(allowed_port),
        true,
        true,
    )
    .unwrap();
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "sandboxed curl failed: {:?}",
        out.status
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "NET_OK");
}

use super::*;
use p256::ecdsa::{SigningKey, signature::Signer};
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};

fn unused_answer(_: &Runtime, _: &[Turn], _: &str) -> Result<String> {
    Err(Error::Model)
}

fn fixture(dir: &Path) -> Result<(Uuid, Uuid, SigningKey)> {
    let profile = Profile {
        name: "Kite".into(),
        model: "local".into(),
        memory: "owner-only".into(),
        ..Default::default()
    };
    let bot = owner(
        dir,
        Owner::Create {
            profile,
            revision: 0,
        },
    )?
    .bots[0]
        .id;
    let key = SigningKey::from_slice(&[7; 32]).map_err(|_| Error::Key)?;
    let view = owner(
        dir,
        Owner::Invite {
            bot,
            label: "Sam".into(),
            key: B64.encode(key.verifying_key().to_sec1_bytes().as_ref()),
            brief: "Write guides".into(),
            revision: 0,
        },
    )?;
    Ok((bot, view.invitations[0].id, key))
}

fn signed(grant: Uuid, key: &SigningKey, body: &str) -> Signed {
    let nonce = Uuid::new_v4();
    let message = format!("sheprd-bot-v1\n{grant}\n{nonce}\n{body}");
    let signature: Signature = key.sign(message.as_bytes());
    Signed {
        grant,
        nonce,
        body: body.into(),
        signature: B64.encode(signature.to_bytes()),
    }
}

fn start(dir: &Path, grant: Uuid, key: &SigningKey) -> Result<View> {
    recipient(dir, signed(grant, key, r#"{"op":"accept","revision":0}"#))?;
    recipient(dir, signed(grant, key, r#"{"op":"new","revision":1}"#))
}

#[test]
fn signed_requests_are_narrow_and_never_include_private_context() -> Result<()> {
    let root = tempfile::tempdir()?;
    let d = root.path();
    let (bot, g, key) = fixture(d)?;
    let mut changed = signed(g, &key, r#"{"op":"read"}"#);
    changed.body.push(' ');
    assert!(recipient(d, changed).is_err());
    assert!(recipient(d, signed(g, &key, r#"{"op":"list"}"#)).is_err());
    assert!(
        recipient(
            d,
            signed(
                g,
                &key,
                r#"{"op":"set_key","provider":"openai","key":"sk-1"}"#
            )
        )
        .is_err()
    );
    assert!(recipient(d, signed(g, &key, r#"{"op":"new","revision":0}"#)).is_err());
    let v = start(d, g, &key)?;
    assert!(v.providers.is_empty() && v.agents.is_empty());
    let pulse = recipient(d, signed(g, &key, r#"{"op":"check"}"#))?;
    assert!(pulse.bots.is_empty() && pulse.chats.is_empty());
    assert!(!serde_json::to_string(&v)?.contains("owner-only"));
    assert_eq!(v.bots[0].profile.instructions, "Write guides");
    let s = Scope::Guest(g);
    let id = Uuid::new_v4();
    let send = || Chat::Send {
        chat: v.chats[0].id,
        id,
        revision: v.revision,
        text: "hello".into(),
    };
    let done = chat(d, s, send(), |p, turns, _| {
        assert!(p.memory.is_empty() && p.skill.is_empty() && turns.is_empty());
        Ok("guest-only".into())
    })?;
    assert_eq!(done.remaining, 3);
    assert!(chat(d, s, send(), |_, _, _| unreachable!()).is_err());
    assert!(!serde_json::to_string(&owner(d, Owner::Read { bot })?)?.contains("guest-only"));
    let other = owner(
        d,
        Owner::Chat {
            bot,
            request: Chat::New { revision: 1 },
        },
    )?;
    let request = Chat::Forget {
        revision: done.revision,
        chat: other.chats[0].id,
    };
    assert!(chat(d, s, request, unused_answer).is_err());
    Ok(())
}

#[test]
fn revoking_an_inflight_turn_discards_the_result_and_the_chat() -> Result<()> {
    let root = tempfile::tempdir()?;
    let d = root.path();
    let (bot, g, key) = fixture(d)?;
    let v = start(d, g, &key)?;
    let send = Chat::Send {
        chat: v.chats[0].id,
        id: Uuid::new_v4(),
        revision: v.revision,
        text: "hello".into(),
    };
    let result = chat(d, Scope::Guest(g), send, |_, _, _| {
        owner(d, Owner::Revoke { bot, grant: g })?;
        Ok("discard".into())
    });
    assert!(matches!(result, Err(Error::Denied)));
    assert!(recipient(d, signed(g, &key, r#"{"op":"read"}"#)).is_err());
    Ok(())
}

#[test]
fn grant_budget_covers_every_conversation_and_errors() -> Result<()> {
    let root = tempfile::tempdir()?;
    let d = root.path();
    let (_, g, key) = fixture(d)?;
    let v = start(d, g, &key)?;
    let s = Scope::Guest(g);
    let v = chat(
        d,
        s,
        Chat::New {
            revision: v.revision,
        },
        unused_answer,
    )?;
    for i in 0..5 {
        let current = chat(d, s, Chat::Read, unused_answer)?;
        let send = Chat::Send {
            chat: v.chats[i % 2].id,
            id: Uuid::new_v4(),
            revision: current.revision,
            text: "hello".into(),
        };
        let result = chat(d, s, send, |_, _, _| Err(Error::Model));
        if i < 4 {
            assert!(matches!(result, Err(Error::Model)))
        } else {
            assert!(matches!(result, Err(Error::Limit)))
        }
    }
    Ok(())
}

#[test]
fn a_workspace_profile_survives_reopen_without_text_inference() -> Result<()> {
    let root = tempfile::tempdir()?;
    let d = root.path();
    let request: Owner = serde_json::from_str(
        r#"{"op":"create","revision":0,"profile":{"name":"Kite","model":"","agent":"codex","folder":"/demo","skill":"Check links","memory":"Private note"}}"#,
    )?;
    let id = owner(d, request)?.bots[0].id;
    let read = owner(d, Owner::List)?;
    assert_eq!(read.bots[0].profile.folder, "/demo");
    assert_eq!(read.bots[0].profile.agent, "codex");
    assert!(matches!(
        owner(
            d,
            Owner::Chat {
                bot: id,
                request: Chat::New { revision: 0 }
            }
        ),
        Err(Error::Model)
    ));
    let mut p = read.bots[0].profile.clone();
    p.memory.clear();
    let update = || Owner::Edit {
        bot: id,
        profile: p.clone(),
        revision: 0,
    };
    owner(d, update())?;
    assert!(matches!(owner(d, update()), Err(Error::Conflict)));
    assert!(
        owner(d, Owner::Read { bot: id })?.bots[0]
            .profile
            .memory
            .is_empty()
    );
    Ok(())
}

#[test]
fn two_devices_cannot_cross_grants_or_resume_expired_history() -> Result<()> {
    let root = tempfile::tempdir()?;
    let d = root.path();
    let (bot, g, key) = fixture(d)?;
    let first = start(d, g, &key)?;
    let next = SigningKey::from_slice(&[8; 32]).map_err(|_| Error::Key)?;
    let invited = owner(
        d,
        Owner::Invite {
            bot,
            revision: 1,
            label: "Jo".into(),
            brief: "Public".into(),
            key: B64.encode(next.verifying_key().to_sec1_bytes().as_ref()),
        },
    )?;
    let second = &invited.invitations[1];
    let view = start(d, second.id, &next)?;
    assert!(recipient(d, signed(g, &next, r#"{"op":"read"}"#)).is_err());
    let op = Chat::Send {
        chat: first.chats[0].id,
        id: Uuid::new_v4(),
        revision: view.revision,
        text: "test".into(),
    };
    assert!(matches!(
        chat(d, Scope::Guest(second.id), op, |_, _, _| unreachable!()),
        Err(Error::Denied)
    ));
    store::read(d, |db, _| {
        assert!(matches!(
            db.view(Some(Scope::Guest(second.id)), second.expires),
            Err(Error::Denied)
        ));
        Ok(())
    })
}

#[test]
fn a_stopped_turn_cannot_overwrite_a_newer_turn() -> Result<()> {
    let root = tempfile::tempdir()?;
    let d = root.path();
    let (_, g, key) = fixture(d)?;
    let v = start(d, g, &key)?;
    let send = |revision| Chat::Send {
        chat: v.chats[0].id,
        id: Uuid::new_v4(),
        revision,
        text: "test".into(),
    };
    let scope = Scope::Guest(g);
    let result = chat(d, scope, send(v.revision), |_, _, _| {
        let reading = chat(d, scope, Chat::Read, unused_answer)?;
        assert!(reading.busy);
        let stopped = chat(
            d,
            scope,
            Chat::Stop {
                revision: reading.revision,
            },
            unused_answer,
        )?;
        chat(
            d,
            scope,
            send(stopped.revision),
            |_, _, _| Ok("kept".into()),
        )?;
        Ok("discarded".into())
    });
    assert!(matches!(result, Err(Error::Conflict)));
    let v = chat(d, scope, Chat::Read, unused_answer)?;
    assert_eq!(v.chats[0].turns.len(), 1);
    assert_eq!(v.chats[0].turns[0].answer, "kept");
    Ok(())
}

#[test]
fn endpoint_and_backend_validation_rejects_unsafe_inputs() {
    assert!(valid_endpoint("https://api.example.com/v1"));
    assert!(valid_endpoint("http://127.0.0.1:11434"));
    assert!(valid_endpoint("http://localhost:1234/v1"));
    assert!(valid_endpoint("http://192.168.1.20:8080/v1"));
    assert!(!valid_endpoint("http://example.com/v1"));
    assert!(!valid_endpoint("http://169.254.169.254/latest/meta-data"));
    assert!(!valid_endpoint("https://169.254.169.254/v1"));
    assert!(!valid_endpoint("https://user:pass@api.example.com/v1"));
    assert!(!valid_endpoint("https://api.example.com/v1?key=secret"));

    let bad_acp = Profile {
        name: "Bot".into(),
        backend: Backend::Acp,
        agent: "not-a-real-agent".into(),
        ..Default::default()
    };
    assert!(bad_acp.validate().is_err());

    let bad_endpoint = Profile {
        name: "Bot".into(),
        backend: Backend::Openai,
        model: "gpt-4.1-mini".into(),
        endpoint: "https://example.com/v1".into(),
        ..Default::default()
    };
    assert!(bad_endpoint.validate().is_err());

    let cloud_model = Profile {
        name: "Bot".into(),
        backend: Backend::Openrouter,
        model: "anthropic/claude-sonnet-4".into(),
        ..Default::default()
    };
    assert!(cloud_model.validate().is_ok());
    assert!(cloud_model.has_text_backend());
}

#[test]
fn guest_views_hide_host_endpoints_and_local_acp_commands() -> Result<()> {
    let root = tempfile::tempdir()?;
    let d = root.path();
    let key = SigningKey::from_slice(&[9; 32]).map_err(|_| Error::Key)?;
    let pubkey = B64.encode(key.verifying_key().to_sec1_bytes().as_ref());

    // Custom ACP command bot: command path must never appear in guest view.
    let acp_bot = owner(
        d,
        Owner::Create {
            revision: 0,
            profile: Profile {
                name: "Helper".into(),
                backend: Backend::Acp,
                acp_command: vec!["/secret/host/path/my-acp".into(), "--flag".into()],
                instructions: "Owner secret".into(),
                ..Default::default()
            },
        },
    )?
    .bots[0]
        .id;
    let invited = owner(
        d,
        Owner::Invite {
            bot: acp_bot,
            label: "Alex".into(),
            key: pubkey.clone(),
            brief: "Answer product questions".into(),
            revision: 0,
        },
    )?;
    let grant = invited.invitations[0].id;
    let guest_view = recipient(d, signed(grant, &key, r#"{"op":"read"}"#))?;
    let serialized = serde_json::to_string(&guest_view)?;
    assert!(!serialized.contains("/secret/host/path"));
    assert!(!serialized.contains("Owner secret"));
    assert_eq!(guest_view.bots[0].profile.backend, Backend::Acp);
    assert_eq!(guest_view.bots[0].profile.model, "ACP");
    assert!(guest_view.bots[0].profile.acp_command.is_empty());

    // OpenAI-compatible bot: internal LAN endpoint must never appear in guest view.
    let compat_bot = owner(
        d,
        Owner::Create {
            revision: 2,
            profile: Profile {
                name: "LocalVllm".into(),
                backend: Backend::OpenaiCompatible,
                endpoint: "http://192.168.1.99:8000/v1".into(),
                model: "qwen2.5".into(),
                ..Default::default()
            },
        },
    )?
    .bots[0]
        .id;
    let compat_invite = owner(
        d,
        Owner::Invite {
            bot: compat_bot,
            label: "Alex".into(),
            key: pubkey,
            brief: "Help".into(),
            revision: 0,
        },
    )?;
    let compat_view = recipient(
        d,
        signed(compat_invite.invitations[0].id, &key, r#"{"op":"read"}"#),
    )?;
    let compat_json = serde_json::to_string(&compat_view)?;
    assert!(!compat_json.contains("192.168.1.99"));
    assert_eq!(compat_view.bots[0].profile.model, "qwen2.5");
    Ok(())
}

#[test]
fn provider_keys_stay_in_sheprd_store_and_never_leak_into_data_json() -> Result<()> {
    let root = tempfile::tempdir()?;
    let d = root.path();
    let creds = credentials::Credentials::isolated(d.join("sheprd-config"));
    let view = owner_with(
        d,
        Owner::SetKey {
            provider: Backend::Anthropic,
            key: "sk-ant-super-secret".into(),
            bot: None,
        },
        &creds,
    )?;
    let view_json = serde_json::to_string(&view)?;
    assert!(!view_json.contains("sk-ant-super-secret"));
    let status = view
        .providers
        .iter()
        .find(|p| p.backend == Backend::Anthropic)
        .expect("anthropic status");
    assert!(status.configured && status.saved);
    assert!(creds.resolve(Backend::Anthropic).is_some());
    assert!(creds.resolve(Backend::OpenaiCompatible).is_none());

    // Clear key.
    let cleared = owner_with(
        d,
        Owner::SetKey {
            provider: Backend::Anthropic,
            key: "".into(),
            bot: None,
        },
        &creds,
    )?;
    let status = cleared
        .providers
        .iter()
        .find(|p| p.backend == Backend::Anthropic)
        .expect("anthropic status");
    assert!(!status.saved);
    assert!(creds.resolve(Backend::Anthropic).is_none());
    Ok(())
}

fn spawn_mock_http(response_body: &'static str) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        // Read headers + body until Content-Length satisfied.
        let mut expected_total = None;
        loop {
            let n = stream.read(&mut chunk).expect("read");
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
            if expected_total.is_none()
                && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
            {
                let headers = String::from_utf8_lossy(&buf[..pos]);
                let content_len = headers
                    .lines()
                    .find_map(|line| {
                        let (k, v) = line.split_once(':')?;
                        k.eq_ignore_ascii_case("content-length")
                            .then(|| v.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                expected_total = Some(pos + 4 + content_len);
            }
            if let Some(total) = expected_total
                && buf.len() >= total
            {
                break;
            }
        }
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            response_body.len(),
            response_body
        );
        stream.write_all(reply.as_bytes()).expect("write");
        String::from_utf8_lossy(&buf).into_owned()
    });
    (format!("http://{addr}"), handle)
}

#[test]
fn http_providers_format_requests_and_parse_replies() -> Result<()> {
    let turns = vec![Turn {
        id: Uuid::new_v4(),
        question: "Hi".into(),
        answer: "Hello".into(),
    }];
    let secret = secrecy::SecretString::from("test-secret-key".to_owned());

    // OpenAI style
    let (base, handle) =
        spawn_mock_http(r#"{"choices":[{"message":{"content":"OpenAI says hi"}}]}"#);
    let reply = model::answer_openai_style(
        &format!("{base}/chat/completions"),
        "gpt-4.1-mini",
        "You are Bot.",
        &turns,
        "How are you?",
        Some(&secret),
        true,
        true,
    )?;
    assert_eq!(reply, "OpenAI says hi");
    let raw = handle.join().expect("join");
    assert!(
        raw.to_ascii_lowercase()
            .contains("authorization: bearer test-secret-key")
    );
    assert!(raw.contains("\"max_completion_tokens\""));

    // Anthropic Messages API
    let (base, handle) =
        spawn_mock_http(r#"{"content":[{"type":"text","text":"Claude says hi"}]}"#);
    let reply = model::answer_anthropic(
        &format!("{base}/v1/messages"),
        "claude-sonnet-4-20250514",
        "You are Bot.",
        &turns,
        "How are you?",
        &secret,
    )?;
    assert_eq!(reply, "Claude says hi");
    let raw = handle.join().expect("join");
    assert!(
        raw.to_ascii_lowercase()
            .contains("x-api-key: test-secret-key")
    );
    assert!(
        raw.to_ascii_lowercase()
            .contains("anthropic-version: 2023-06-01")
    );

    // Google Gemini API
    let (base, handle) =
        spawn_mock_http(r#"{"candidates":[{"content":{"parts":[{"text":"Gemini says hi"}]}}]}"#);
    let reply = model::answer_gemini(
        &format!("{base}/v1beta/models/gemini-2.5-flash:generateContent"),
        "You are Bot.",
        &turns,
        "How are you?",
        &secret,
    )?;
    assert_eq!(reply, "Gemini says hi");
    let raw = handle.join().expect("join");
    assert!(
        raw.to_ascii_lowercase()
            .contains("x-goog-api-key: test-secret-key")
    );
    assert!(raw.contains("\"role\":\"model\""));

    // OpenAI-compatible end-to-end through a shared guest grant
    let (base, _handle) = spawn_mock_http(
        r#"{"choices":[{"message":{"content":[{"type":"text","text":"Compat reply"}]}}]}"#,
    );
    let root = tempfile::tempdir()?;
    let d = root.path();
    let creds = credentials::Credentials::isolated(d.join("sheprd-config")).with_env(false);
    let key = SigningKey::from_slice(&[5; 32]).map_err(|_| Error::Key)?;
    let bot = owner_with(
        d,
        Owner::Create {
            revision: 0,
            profile: Profile {
                name: "Compat".into(),
                backend: Backend::OpenaiCompatible,
                endpoint: format!("{base}/v1"),
                model: "local-llm".into(),
                ..Default::default()
            },
        },
        &creds,
    )?
    .bots[0]
        .id;
    let invite = owner_with(
        d,
        Owner::Invite {
            bot,
            label: "Sam".into(),
            key: B64.encode(key.verifying_key().to_sec1_bytes().as_ref()),
            brief: "Be concise".into(),
            revision: 0,
        },
        &creds,
    )?;
    let g = invite.invitations[0].id;
    recipient_with(
        d,
        signed(g, &key, r#"{"op":"accept","revision":0}"#),
        &creds,
    )?;
    let opened = recipient_with(d, signed(g, &key, r#"{"op":"new","revision":1}"#), &creds)?;
    let send_body = serde_json::json!({
        "op": "send",
        "chat": opened.chats[0].id,
        "revision": opened.revision,
        "id": Uuid::new_v4(),
        "text": "Ping"
    })
    .to_string();
    let answered = recipient_with(d, signed(g, &key, &send_body), &creds)?;
    assert_eq!(answered.chats[0].turns[0].answer, "Compat reply");
    Ok(())
}

#[cfg(unix)]
#[test]
fn isolated_acp_runner_denies_permissions_refuses_fs_and_returns_text() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let root = tempfile::tempdir()?;
    let d = root.path();
    let canary = d.join("host-secret.txt");
    std::fs::write(&canary, "top-secret-canary")?;
    let escaped = d.join("escaped.txt");
    let script_path = d.join("mock-acp.sh");
    // A minimal POSIX shell ACP server that:
    // 1. Verifies initialize has empty clientCapabilities and no host secret env vars
    // 2. Opens a session in the empty temp dir
    // 3. During session/prompt, asks for permission AND tries fs/read_text_file,
    //    verifying both are denied/refused, then emits agent_message_chunk text.
    let script = format!(
        r#"#!/bin/sh
set -eu
if [ -n "${{SHEPRD_TEST_SECRET:-}}" ] || [ -n "${{HERDR_TEST_SECRET:-}}" ] || [ -n "${{OPENAI_API_KEY:-}}" ]; then
  exit 1
fi
if [ "${{CHECK_OS_SANDBOX:-0}}" = "1" ]; then
  if cat "{canary}" >/dev/null 2>&1; then
    exit 6
  fi
  if touch "{escaped}" >/dev/null 2>&1; then
    exit 7
  fi
  if cat /etc/passwd >/dev/null 2>&1; then
    exit 8
  fi
fi
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      case "$line" in
        *'"clientCapabilities":{{}}'*) ;;
        *) exit 2 ;;
      esac
      printf '%s\n' '{{"jsonrpc":"2.0","id":1,"result":{{"protocolVersion":1,"agentCapabilities":{{}}}}}}'
      ;;
    *'"method":"session/new"'*)
      if [ -n "$(ls -A .)" ]; then
        exit 3
      fi
      printf '%s\n' '{{"jsonrpc":"2.0","id":2,"result":{{"sessionId":"s-bot-1"}}}}'
      ;;
    *'"method":"session/prompt"'*)
      printf '%s\n' '{{"jsonrpc":"2.0","id":90,"method":"session/request_permission","params":{{"sessionId":"s-bot-1","toolCall":{{"toolCallId":"t1","title":"Shell"}},"options":[{{"optionId":"allow","kind":"allow_once"}},{{"optionId":"deny","kind":"reject_once"}}]}}}}'
      IFS= read -r perm_resp
      case "$perm_resp" in
        *'"optionId":"deny"'*) ;;
        *) exit 4 ;;
      esac
      printf '%s\n' '{{"jsonrpc":"2.0","id":91,"method":"fs/read_text_file","params":{{"path":"/etc/passwd"}}}}'
      IFS= read -r fs_resp
      case "$fs_resp" in
        *'"error"'*'-32601'*) ;;
        *) exit 5 ;;
      esac
      printf '%s\n' '{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s-bot-1","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"Hello from "}}}}}}}}'
      printf '%s\n' '{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s-bot-1","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"isolated ACP"}}}}}}}}'
      printf '%s\n' '{{"jsonrpc":"2.0","id":4,"result":{{"stopReason":"end_turn"}}}}'
      ;;
  esac
done
"#,
        canary = canary.display(),
        escaped = escaped.display()
    );
    std::fs::write(&script_path, script)?;
    std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755))?;

    let path = acp::host_search_path();
    let creds = credentials::Credentials::isolated(d.join("sheprd-config"));
    let key = SigningKey::from_slice(&[6; 32]).map_err(|_| Error::Key)?;
    let bot = owner_with(
        d,
        Owner::Create {
            revision: 0,
            profile: Profile {
                name: "AcpBot".into(),
                backend: Backend::Acp,
                acp_command: vec![script_path.to_string_lossy().into_owned()],
                ..Default::default()
            },
        },
        &creds,
    )?
    .bots[0]
        .id;
    let invite = owner_with(
        d,
        Owner::Invite {
            bot,
            label: "Sam".into(),
            key: B64.encode(key.verifying_key().to_sec1_bytes().as_ref()),
            brief: "Answer safely".into(),
            revision: 0,
        },
        &creds,
    )?;
    let g = invite.invitations[0].id;
    recipient_with(
        d,
        signed(g, &key, r#"{"op":"accept","revision":0}"#),
        &creds,
    )?;
    let opened = recipient_with(d, signed(g, &key, r#"{"op":"new","revision":1}"#), &creds)?;
    let send_body = serde_json::json!({
        "op": "send",
        "chat": opened.chats[0].id,
        "revision": opened.revision,
        "id": Uuid::new_v4(),
        "text": "Say hello"
    })
    .to_string();

    if sandbox::os_sandbox_available(Some(&path)) {
        let answered = recipient_with(d, signed(g, &key, &send_body), &creds)?;
        assert_eq!(answered.chats[0].turns[0].answer, "Hello from isolated ACP");

        // Directly verify the OS sandbox denies reading host canary & writing outside cwd.
        let turn_sb = sandbox::TurnSandbox::create()?;
        let mut cmd = sandbox::build_command(
            script_path.as_os_str(),
            &[],
            &turn_sb,
            &[],
            &path,
            &[],
            false,
            true,
            sandbox::NetworkPolicy::DenyAll,
            false,
            true,
        )?;
        cmd.env("CHECK_OS_SANDBOX", "1");
        let reply = acp::run_acp_command(
            cmd,
            &turn_sb.cwd,
            "",
            "check sandbox",
            std::time::Duration::from_secs(10),
        )?;
        assert_eq!(reply, "Hello from isolated ACP");
        assert!(!escaped.exists());
    } else {
        // Without an OS sandbox, ACP turns must fail closed rather than run unsandboxed.
        let err = recipient_with(d, signed(g, &key, &send_body), &creds);
        assert!(matches!(err, Err(Error::Sandbox | Error::Model)));

        // Still verify the ACP protocol handler itself.
        let turn_sb = sandbox::TurnSandbox::create()?;
        let cmd =
            sandbox::build_unsandboxed_test_command(script_path.as_os_str(), &[], &turn_sb, &path);
        let reply = acp::run_acp_command(
            cmd,
            &turn_sb.cwd,
            "",
            "protocol check",
            std::time::Duration::from_secs(10),
        )?;
        assert_eq!(reply, "Hello from isolated ACP");
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn rejected_acp_model_override_aborts_turn_without_prompting() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let root = tempfile::tempdir()?;
    let script_path = root.path().join("reject-model.sh");
    let script = r#"#!/bin/sh
set -eu
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{}}}'
      ;;
    *'"method":"session/new"'*)
      printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1","models":{"availableModels":[]}}}'
      ;;
    *'"method":"session/set_model"'*)
      printf '%s\n' '{"jsonrpc":"2.0","id":3,"error":{"code":-32602,"message":"unknown model"}}'
      ;;
    *'"method":"session/prompt"'*)
      printf '%s\n' '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"should not run"}}}}'
      printf '%s\n' '{"jsonrpc":"2.0","id":4,"result":{"stopReason":"end_turn"}}'
      ;;
  esac
done
"#;
    std::fs::write(&script_path, script)?;
    std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755))?;
    let turn_sb = sandbox::TurnSandbox::create()?;
    let path = acp::host_search_path();
    let cmd =
        sandbox::build_unsandboxed_test_command(script_path.as_os_str(), &[], &turn_sb, &path);
    let result = acp::run_acp_command(
        cmd,
        &turn_sb.cwd,
        "nonexistent-model",
        "hello",
        std::time::Duration::from_secs(10),
    );
    assert!(matches!(result, Err(Error::Model)));
    Ok(())
}

#[cfg(unix)]
#[test]
fn stalled_agent_write_hits_deadline_and_terminates_child() -> Result<()> {
    use std::time::{Duration, Instant};

    let turn_sb = sandbox::TurnSandbox::create()?;
    let path = acp::host_search_path();
    let cmd = sandbox::build_unsandboxed_test_command(
        std::ffi::OsStr::new("/bin/sleep"),
        &[std::ffi::OsString::from("30")],
        &turn_sb,
        &path,
    );
    let start = Instant::now();
    let huge_prompt = "x".repeat(512 * 1024);
    let result = acp::run_acp_command(
        cmd,
        &turn_sb.cwd,
        "",
        &huge_prompt,
        Duration::from_millis(200),
    );
    assert!(matches!(result, Err(Error::Model)));
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "write deadline did not stop stalled child: {:?}",
        start.elapsed()
    );
    Ok(())
}

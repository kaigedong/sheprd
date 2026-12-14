//! Isolated text-only execution for built-in Sheprd ACP agents and custom ACP
//! stdio commands. Every turn runs inside an OS-level filesystem sandbox
//! (`sandbox-exec` on macOS, `bwrap` on Linux, failing closed when unavailable
//! unless built-in tools are disabled as with Claude `--tools ""`), in a fresh
//! empty temporary directory with a cleared allowlisted environment, no MCP
//! servers, zero advertised ACP client capabilities, all permission requests
//! denied, deadline-bounded stdin writes, and cross-platform process-tree
//! teardown.
//!
//! Provider API keys stay in the host process behind [`super::proxy::AuthProxy`]:
//! the sandboxed child only receives a one-turn dummy token and loopback base
//! URL. When no API key is configured, single-agent OAuth credential files are
//! staged into the turn's ephemeral `HOME` only for tool-disabled CLIs or
//! owner-only turns — never for tool-capable guest turns.

use super::{
    AgentInfo, Backend, Error, Result, Runtime, Turn,
    credentials::Credentials,
    proxy::AuthProxy,
    sandbox::{self, ChildGuard, DeadlineWriter, NetworkPolicy, TurnSandbox},
};
use serde_json::{Value, json};
use sheprd_chat_protocol::Agent;
use sheprd_client::agent_manage::{find_program, search_path};
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(55);
const MAX_LINE_BYTES: usize = 256 * 1024;
const MAX_REPLY_BYTES: usize = 16 * 1024;
const FETCHER: &str = "npx";

/// Returns every built-in Sheprd agent and whether a local binary (never `npx`)
/// is installed on this computer.
pub(super) fn installed_agents() -> Vec<AgentInfo> {
    let path = host_search_path();
    Agent::ALL
        .iter()
        .copied()
        .map(|agent| AgentInfo {
            id: agent.name().to_owned(),
            name: agent.display_name().to_owned(),
            installed: is_installed(agent, Some(&path)),
        })
        .collect()
}

pub(super) fn host_search_path() -> OsString {
    let home = sheprd_client::local_path::home_dir();
    search_path(std::env::var_os("PATH").as_deref(), home.as_deref())
}

fn is_installed(agent: Agent, path: Option<&OsStr>) -> bool {
    if matches!(agent, Agent::Claude) && find_program("claude", path).is_some() {
        return true;
    }
    if matches!(agent, Agent::Codex) && find_program("codex", path).is_some() {
        return true;
    }
    agent
        .candidates()
        .iter()
        .filter(|(program, _)| *program != FETCHER)
        .any(|(program, _)| find_program(program, path).is_some())
}

pub(super) fn answer(
    runtime: &Runtime,
    system: &str,
    turns: &[Turn],
    question: &str,
    creds: &Credentials,
) -> Result<String> {
    let turn_sandbox = TurnSandbox::create()?;
    let path = host_search_path();
    if !runtime.acp_command.is_empty() {
        let program = resolve_program(&runtime.acp_command[0], Some(&path))?;
        let args: Vec<OsString> = runtime.acp_command[1..]
            .iter()
            .map(OsString::from)
            .collect();
        let prompt = format_conversation(system, turns, question);
        let cmd = sandbox::build_command(
            &program,
            &args,
            &turn_sandbox,
            &[],
            &path,
            &[],
            false,
            true,
            NetworkPolicy::Unrestricted,
            false,
            true,
        )?;
        return run_acp_command(cmd, &turn_sandbox.cwd, &runtime.model, &prompt, TIMEOUT);
    }

    let agent: Agent = runtime.agent.parse().map_err(|_| Error::Model)?;
    match agent {
        Agent::Claude => {
            if let Some(claude) = find_program("claude", Some(&path)) {
                let prompt = format_turns_only(turns, question);
                let auth = prepare_agent_auth(
                    Agent::Claude,
                    &turn_sandbox,
                    creds,
                    runtime.is_guest,
                    true,
                )?;
                let network = auth.network_policy();
                return run_claude_cli(
                    &claude,
                    &turn_sandbox,
                    &path,
                    &auth.env,
                    network,
                    system,
                    &runtime.model,
                    &prompt,
                    TIMEOUT,
                );
            }
        }
        Agent::Codex => {
            if let Some(codex) = find_program("codex", Some(&path)) {
                let prompt = format_conversation(system, turns, question);
                let auth =
                    prepare_agent_auth(Agent::Codex, &turn_sandbox, creds, runtime.is_guest, true)?;
                let network = auth.network_policy();
                return run_codex_cli(
                    &codex,
                    &turn_sandbox,
                    &path,
                    &auth.env,
                    network,
                    &runtime.model,
                    &prompt,
                    TIMEOUT,
                );
            }
        }
        _ => {}
    }

    let (program, args) = agent
        .candidates()
        .iter()
        .filter(|(program, _)| *program != FETCHER)
        .find_map(|(program, args)| {
            find_program(program, Some(&path)).map(|found| {
                (
                    found.into_os_string(),
                    args.iter().map(OsString::from).collect::<Vec<_>>(),
                )
            })
        })
        .ok_or(Error::Model)?;
    let auth = prepare_agent_auth(agent, &turn_sandbox, creds, runtime.is_guest, false)?;
    let network = auth.network_policy();
    let prompt = format_conversation(system, turns, question);
    let cmd = sandbox::build_command(
        &program,
        &args,
        &turn_sandbox,
        &[],
        &path,
        &auth.env,
        false,
        false,
        network,
        runtime.is_guest,
        true,
    )?;
    run_acp_command(cmd, &turn_sandbox.cwd, &runtime.model, &prompt, TIMEOUT)
}

fn proxy_providers(agent: Agent) -> &'static [Backend] {
    match agent {
        Agent::Claude => &[Backend::Anthropic],
        Agent::Codex => &[Backend::Openai],
        Agent::Gemini | Agent::Antigravity => &[Backend::Gemini],
        Agent::Opencode | Agent::Pi => &[Backend::Openai, Backend::Anthropic, Backend::Gemini],
        Agent::Copilot | Agent::Kimi | Agent::Muse => &[],
    }
}

pub(super) struct PreparedAuth {
    pub(super) proxy: Option<AuthProxy>,
    pub(super) env: Vec<(String, String)>,
}

impl PreparedAuth {
    pub(super) fn network_policy(&self) -> NetworkPolicy {
        match &self.proxy {
            Some(proxy) => NetworkPolicy::LoopbackPortOnly(proxy.addr().port()),
            None => NetworkPolicy::Unrestricted,
        }
    }
}

/// Prepares authentication for a sandboxed built-in agent turn without ever
/// exposing real API keys or unrelated host files to the child process.
///
/// 1. If any matching provider API key is available (saved in Bots or in host
///    env), starts a host-side [`AuthProxy`] and returns only the one-turn
///    dummy token + loopback base URL env vars.
/// 2. Otherwise, if `tools_disabled` (Claude `--tools ""` / Codex CLI with
///    tools disabled) or this is an owner-only turn (`!is_guest`), stages only
///    that single agent's own OAuth credential file into the turn's ephemeral
///    `HOME` (deleted automatically when the turn ends).
/// 3. For guest turns on tool-capable ACP agents with no API key to proxy,
///    fails closed with [`Error::Credentials`] rather than copying raw host
///    OAuth tokens into a tool-capable process.
pub(super) fn prepare_agent_auth(
    agent: Agent,
    sandbox: &TurnSandbox,
    creds: &Credentials,
    is_guest: bool,
    tools_disabled: bool,
) -> Result<PreparedAuth> {
    let providers = proxy_providers(agent);
    if let Some(proxy) = AuthProxy::start(providers, creds)? {
        let mut env = proxy.env_vars();
        if matches!(agent, Agent::Gemini | Agent::Antigravity) {
            write_gemini_auth_settings(sandbox, "gemini-api-key")?;
            env.push(("GEMINI_CLI_TRUST_WORKSPACE".to_owned(), "true".to_owned()));
        }
        return Ok(PreparedAuth {
            proxy: Some(proxy),
            env,
        });
    }
    if is_guest && !tools_disabled {
        return Err(Error::Credentials);
    }
    let home = sheprd_client::local_path::home_dir();
    let env = stage_agent_oauth(agent, sandbox, home.as_deref())?;
    Ok(PreparedAuth { proxy: None, env })
}

fn host_env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn write_gemini_auth_settings(sandbox: &TurnSandbox, selected_type: &str) -> Result<()> {
    let dir = sandbox.home.join(".gemini");
    fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    }
    let body = serde_json::to_vec(&json!({
        "security": { "auth": { "selectedType": selected_type } }
    }))?;
    fs::write(dir.join("settings.json"), body)?;
    Ok(())
}

/// Stages only `agent`'s own OAuth login file(s) from the host into `sandbox.home`.
/// Returns any sandbox-local pointer env vars needed (e.g. `CODEX_HOME`).
pub(super) fn stage_agent_oauth(
    agent: Agent,
    sandbox: &TurnSandbox,
    real_home: Option<&Path>,
) -> Result<Vec<(String, String)>> {
    let Some(home) = real_home else {
        return Ok(Vec::new());
    };
    let mut env = Vec::new();
    match agent {
        Agent::Claude => {
            for rel in [".claude/.credentials.json", ".claude/credentials.json"] {
                let _ = sandbox.stage_auth_file(&home.join(rel), Path::new(rel))?;
            }
        }
        Agent::Codex => {
            let codex_home = host_env_path("CODEX_HOME").unwrap_or_else(|| home.join(".codex"));
            if sandbox
                .stage_auth_file(&codex_home.join("auth.json"), Path::new(".codex/auth.json"))?
            {
                env.push((
                    "CODEX_HOME".to_owned(),
                    sandbox.home.join(".codex").to_string_lossy().into_owned(),
                ));
            }
        }
        Agent::Gemini => {
            if sandbox.stage_auth_file(
                &home.join(".gemini/oauth_creds.json"),
                Path::new(".gemini/oauth_creds.json"),
            )? {
                write_gemini_auth_settings(sandbox, "oauth-personal")?;
                env.push(("GEMINI_CLI_TRUST_WORKSPACE".to_owned(), "true".to_owned()));
            }
        }
        Agent::Antigravity => {
            for rel in [
                ".gemini/antigravity/credentials.json",
                ".gemini/oauth_creds.json",
            ] {
                let _ = sandbox.stage_auth_file(&home.join(rel), Path::new(rel))?;
            }
        }
        Agent::Opencode => {
            let xdg_data =
                host_env_path("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
            if sandbox.stage_auth_file(
                &xdg_data.join("opencode/auth.json"),
                Path::new(".local/share/opencode/auth.json"),
            )? {
                env.push((
                    "XDG_DATA_HOME".to_owned(),
                    sandbox
                        .home
                        .join(".local/share")
                        .to_string_lossy()
                        .into_owned(),
                ));
            }
        }
        Agent::Pi => {
            let _ = sandbox.stage_auth_file(
                &home.join(".pi/agent/auth.json"),
                Path::new(".pi/agent/auth.json"),
            )?;
        }
        Agent::Copilot => {
            let xdg_cfg = host_env_path("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
            let mut staged_xdg = false;
            for (src, dst) in [
                (xdg_cfg.join("gh/hosts.yml"), ".config/gh/hosts.yml"),
                (
                    xdg_cfg.join("github-copilot/hosts.json"),
                    ".config/github-copilot/hosts.json",
                ),
                (
                    xdg_cfg.join("github-copilot/apps.json"),
                    ".config/github-copilot/apps.json",
                ),
            ] {
                if sandbox.stage_auth_file(&src, Path::new(dst))? {
                    staged_xdg = true;
                }
            }
            let _ = sandbox.stage_auth_file(
                &home.join(".copilot/config.json"),
                Path::new(".copilot/config.json"),
            )?;
            if staged_xdg {
                env.push((
                    "XDG_CONFIG_HOME".to_owned(),
                    sandbox.home.join(".config").to_string_lossy().into_owned(),
                ));
            }
        }
        Agent::Kimi => {
            let kimi_home =
                host_env_path("KIMI_CODE_HOME").unwrap_or_else(|| home.join(".kimi-code"));
            if sandbox.stage_auth_file(
                &kimi_home.join("credentials/kimi-code.json"),
                Path::new(".kimi-code/credentials/kimi-code.json"),
            )? {
                env.push((
                    "KIMI_CODE_HOME".to_owned(),
                    sandbox
                        .home
                        .join(".kimi-code")
                        .to_string_lossy()
                        .into_owned(),
                ));
            }
            for rel in [".kimi/credentials.json", ".kimi/config.toml"] {
                let _ = sandbox.stage_auth_file(&home.join(rel), Path::new(rel))?;
            }
        }
        Agent::Muse => {
            let xdg_cfg = host_env_path("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
            if sandbox.stage_auth_file(
                &xdg_cfg.join("muse/auth.json"),
                Path::new(".config/muse/auth.json"),
            )? {
                env.push((
                    "XDG_CONFIG_HOME".to_owned(),
                    sandbox.home.join(".config").to_string_lossy().into_owned(),
                ));
            }
            let _ = sandbox.stage_auth_file(
                &home.join(".muse/credentials.json"),
                Path::new(".muse/credentials.json"),
            )?;
        }
    }
    Ok(env)
}

fn resolve_program(program: &str, path: Option<&OsStr>) -> Result<OsString> {
    let candidate = Path::new(program);
    if candidate.components().count() > 1 || candidate.is_absolute() {
        return if candidate.is_file() {
            Ok(candidate.as_os_str().to_owned())
        } else {
            Err(Error::Model)
        };
    }
    find_program(program, path)
        .map(PathBuf::into_os_string)
        .ok_or(Error::Model)
}

fn format_turns_only(turns: &[Turn], question: &str) -> String {
    let recent: Vec<&Turn> = turns.iter().skip(turns.len().saturating_sub(6)).collect();
    if recent.is_empty() {
        return question.to_owned();
    }
    let mut out = String::from("Previous conversation:\n");
    for turn in recent {
        out.push_str("User: ");
        out.push_str(&turn.question);
        out.push_str("\nAssistant: ");
        out.push_str(&turn.answer);
        out.push('\n');
    }
    out.push_str("\nUser: ");
    out.push_str(question);
    out.push_str("\n\nReply with plain text only. Do not use tools or access files.");
    out
}

fn format_conversation(system: &str, turns: &[Turn], question: &str) -> String {
    let mut out = String::new();
    out.push_str(
        "System instructions (text-only bot chat; no tools, files, or commands are available):\n",
    );
    out.push_str(system.trim());
    out.push_str("\n\n");
    out.push_str(&format_turns_only(turns, question));
    out
}

#[allow(clippy::too_many_arguments)]
fn run_claude_cli(
    program: &Path,
    turn_sandbox: &TurnSandbox,
    path: &OsStr,
    safe_env: &[(String, String)],
    network: NetworkPolicy,
    system: &str,
    model: &str,
    prompt: &str,
    timeout: Duration,
) -> Result<String> {
    let mut args: Vec<OsString> = [
        "-p",
        "--restricted",
        "--output-format",
        "text",
        "--tools",
        "",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--permission-mode",
        "dontAsk",
        "--no-session-persistence",
        "--system-prompt",
        system,
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    if !model.is_empty() {
        args.push("--model".into());
        args.push(model.into());
    }
    let cmd = sandbox::build_command(
        program.as_os_str(),
        &args,
        turn_sandbox,
        &[],
        path,
        safe_env,
        true,
        false,
        network,
        false,
        true,
    )?;
    let deadline = Instant::now() + timeout;
    let mut child = ChildGuard::spawn(cmd)?;
    let stdout = child.take_stdout().ok_or(Error::Model)?;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut buf = Vec::new();
        let res = stdout.take(MAX_REPLY_BYTES as u64).read_to_end(&mut buf);
        let _ = tx.send(res.map(|_| buf));
    });
    if let Some(stdin) = child.take_stdin() {
        sandbox::write_all_and_close(stdin, prompt.as_bytes().to_vec(), deadline, &mut child)?;
    }
    let status = sandbox::wait_until(&mut child, deadline)?;
    if !status.success() {
        return Err(Error::Model);
    }
    let remaining = deadline.saturating_duration_since(Instant::now());
    let bytes = rx
        .recv_timeout(remaining.max(Duration::from_millis(250)))
        .map_err(|_| Error::Model)?
        .map_err(|_| Error::Model)?;
    String::from_utf8(bytes)
        .map(|s| s.trim().to_owned())
        .map_err(|_| Error::Model)
}

#[allow(clippy::too_many_arguments)]
fn run_codex_cli(
    program: &Path,
    turn_sandbox: &TurnSandbox,
    path: &OsStr,
    safe_env: &[(String, String)],
    network: NetworkPolicy,
    model: &str,
    prompt: &str,
    timeout: Duration,
) -> Result<String> {
    let reply_path = turn_sandbox.tmp.join("reply.txt");
    let mut args: Vec<OsString> = vec![
        "exec".into(),
        "--disable".into(),
        "shell_tool".into(),
        "--disable".into(),
        "unified_exec".into(),
        "--disable".into(),
        "apps".into(),
        "--disable".into(),
        "browser_use".into(),
        "--disable".into(),
        "computer_use".into(),
        "-c".into(),
        "approval_policy=\"never\"".into(),
        "--sandbox".into(),
        "read-only".into(),
        "--skip-git-repo-check".into(),
        "--ephemeral".into(),
        "--ignore-user-config".into(),
        "--ignore-rules".into(),
        "--color".into(),
        "never".into(),
        "-C".into(),
        turn_sandbox.cwd.as_os_str().to_owned(),
        "-o".into(),
        reply_path.as_os_str().to_owned(),
    ];
    if !model.is_empty() {
        args.push("-m".into());
        args.push(model.into());
    }
    if let Some((_, base_url)) = safe_env.iter().find(|(k, _)| k == "OPENAI_BASE_URL") {
        // Point Codex directly at our host-side AuthProxy over plain HTTP
        // Responses API so the real OPENAI_API_KEY never enters the sandbox.
        args.push("-c".into());
        args.push("model_provider=\"sheprd\"".into());
        args.push("-c".into());
        args.push("model_providers.sheprd.name=\"OpenAI\"".into());
        args.push("-c".into());
        args.push(format!("model_providers.sheprd.base_url=\"{base_url}\"").into());
        args.push("-c".into());
        args.push("model_providers.sheprd.env_key=\"OPENAI_API_KEY\"".into());
        args.push("-c".into());
        args.push("model_providers.sheprd.wire_api=\"responses\"".into());
    }
    args.push("-".into());
    let cmd = sandbox::build_command(
        program.as_os_str(),
        &args,
        turn_sandbox,
        &[],
        path,
        safe_env,
        false,
        false,
        network,
        false,
        false,
    )?;
    let deadline = Instant::now() + timeout;
    let mut child = ChildGuard::spawn(cmd)?;
    if let Some(stdin) = child.take_stdin() {
        sandbox::write_all_and_close(stdin, prompt.as_bytes().to_vec(), deadline, &mut child)?;
    }
    let status = sandbox::wait_until(&mut child, deadline)?;
    if !status.success() {
        return Err(Error::Model);
    }
    let file = fs::File::open(&reply_path).map_err(|_| Error::Model)?;
    let mut bytes = Vec::new();
    file.take(MAX_REPLY_BYTES as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Model)?;
    String::from_utf8(bytes)
        .map(|s| s.trim().to_owned())
        .map_err(|_| Error::Model)
}

/// Runs one isolated ACP v1 JSON-RPC 2.0 turn against `cmd` in `cwd`.
pub(super) fn run_acp_command(
    cmd: Command,
    cwd: &Path,
    model: &str,
    prompt: &str,
    timeout: Duration,
) -> Result<String> {
    let deadline = Instant::now() + timeout;
    let mut child = ChildGuard::spawn(cmd)?;
    let stdin = child.take_stdin().ok_or(Error::Model)?;
    let stdout = child.take_stdout().ok_or(Error::Model)?;
    let mut writer = DeadlineWriter::new(stdin);

    let (tx, rx) = mpsc::sync_channel::<Option<Value>>(64);
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            let Ok(read) = read_bounded_line(&mut reader, &mut buf, MAX_LINE_BYTES) else {
                break;
            };
            if read == 0 {
                break;
            }
            // Skip stray non-JSON log lines (same behavior as sheprd-acp).
            let Ok(value) = serde_json::from_slice::<Value>(&buf) else {
                continue;
            };
            if tx.send(Some(value)).is_err() {
                return;
            }
        }
        let _ = tx.send(None);
    });

    // 1. Handshake with zero client capabilities (no fs, no terminal, no elicitation).
    send_json(
        &writer,
        &mut child,
        deadline,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": 1,
                "clientCapabilities": {},
                "clientInfo": { "name": "sheprd-bots", "version": "1" }
            }
        }),
    )?;
    let _init = wait_for_response(&rx, &writer, &mut child, 1, deadline, None)?;

    // 2. Open an isolated session in the empty temp dir with no MCP servers.
    let cwd_str = cwd.to_str().ok_or(Error::Model)?;
    send_json(
        &writer,
        &mut child,
        deadline,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "session/new",
            "params": {
                "cwd": cwd_str,
                "mcpServers": []
            }
        }),
    )?;
    let opened = wait_for_response(&rx, &writer, &mut child, 2, deadline, None)?;
    let session_id = opened
        .get("sessionId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or(Error::Model)?
        .to_owned();

    // 3. Apply model override strictly: never silently fall back to another model.
    if !model.is_empty() {
        let model_config_id = opened
            .get("configOptions")
            .and_then(Value::as_array)
            .and_then(|opts| {
                opts.iter().find_map(|o| {
                    let is_model = o.get("category").and_then(Value::as_str) == Some("model")
                        || o.get("id").and_then(Value::as_str) == Some("model");
                    is_model
                        .then(|| o.get("id").and_then(Value::as_str).map(str::to_owned))
                        .flatten()
                })
            });
        if let Some(config_id) = model_config_id {
            send_json(
                &writer,
                &mut child,
                deadline,
                &json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "session/set_config_option",
                    "params": {
                        "sessionId": session_id,
                        "configId": config_id,
                        "value": model
                    }
                }),
            )?;
            wait_for_response(&rx, &writer, &mut child, 3, deadline, None)?;
        } else if opened.get("models").is_some() {
            send_json(
                &writer,
                &mut child,
                deadline,
                &json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "session/set_model",
                    "params": {
                        "sessionId": session_id,
                        "modelId": model
                    }
                }),
            )?;
            wait_for_response(&rx, &writer, &mut child, 3, deadline, None)?;
        } else {
            return Err(Error::Model);
        }
    }

    // 4. Send the single text prompt and collect agent_message_chunk text updates.
    send_json(
        &writer,
        &mut child,
        deadline,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "session/prompt",
            "params": {
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": prompt }]
            }
        }),
    )?;
    let mut reply = String::new();
    let _done = wait_for_response(&rx, &writer, &mut child, 4, deadline, Some(&mut reply))?;

    writer.close();
    child.kill_now();
    Ok(reply.trim().to_owned())
}

fn send_json(
    writer: &DeadlineWriter,
    child: &mut ChildGuard,
    deadline: Instant,
    value: &Value,
) -> Result<()> {
    let bytes = serde_json::to_vec(value).map_err(|_| Error::Model)?;
    writer.write_line(bytes, deadline, child)
}

fn read_bounded_line(
    reader: &mut impl BufRead,
    out: &mut Vec<u8>,
    max: usize,
) -> std::io::Result<usize> {
    let mut total = 0usize;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(total);
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            let chunk = &available[..=pos];
            if out.len() + chunk.len() <= max {
                out.extend_from_slice(chunk);
            } else {
                out.clear();
            }
            let len = chunk.len();
            reader.consume(len);
            return Ok(total + len);
        }
        let len = available.len();
        if out.len() + len <= max {
            out.extend_from_slice(available);
        } else {
            out.clear();
        }
        reader.consume(len);
        total += len;
    }
}

fn wait_for_response(
    rx: &mpsc::Receiver<Option<Value>>,
    writer: &DeadlineWriter,
    child: &mut ChildGuard,
    target_id: i64,
    deadline: Instant,
    mut reply: Option<&mut String>,
) -> Result<Value> {
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            child.kill_now();
            return Err(Error::Model);
        }
        let msg = match rx.recv_timeout(remaining) {
            Ok(Some(value)) => value,
            Ok(None) | Err(RecvTimeoutError::Disconnected) | Err(RecvTimeoutError::Timeout) => {
                child.kill_now();
                return Err(Error::Model);
            }
        };
        let Some(obj) = msg.as_object() else {
            continue;
        };
        // Incoming agent->client request (has both `id` and `method`): always deny/refuse.
        if let (Some(req_id), Some(method)) =
            (obj.get("id"), obj.get("method").and_then(Value::as_str))
        {
            if method == "session/request_permission" {
                let outcome = reject_permission_outcome(obj.get("params"));
                send_json(
                    writer,
                    child,
                    deadline,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": { "outcome": outcome }
                    }),
                )?;
            } else {
                send_json(
                    writer,
                    child,
                    deadline,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "error": { "code": -32601, "message": "Not permitted in bot chat" }
                    }),
                )?;
            }
            continue;
        }
        // Incoming notification (has `method`, no `id`): collect assistant text chunks.
        if let Some(method) = obj.get("method").and_then(Value::as_str) {
            if method == "session/update"
                && let Some(buf) = reply.as_deref_mut()
                && let Some(text) = extract_agent_text(obj.get("params"))
                && buf.len() + text.len() <= MAX_REPLY_BYTES
            {
                buf.push_str(text);
            }
            continue;
        }
        // Response to one of our requests.
        if obj.get("id").and_then(Value::as_i64) == Some(target_id) {
            if let Some(result) = obj.get("result") {
                return Ok(result.clone());
            }
            return Err(Error::Model);
        }
    }
}

fn reject_permission_outcome(params: Option<&Value>) -> Value {
    let reject_id = params
        .and_then(|p| p.get("options"))
        .and_then(Value::as_array)
        .and_then(|options| {
            options.iter().find_map(|opt| {
                let kind = opt.get("kind").and_then(Value::as_str)?;
                if matches!(kind, "reject_once" | "reject_always") {
                    opt.get("optionId").and_then(Value::as_str)
                } else {
                    None
                }
            })
        });
    match reject_id {
        Some(option_id) => json!({ "outcome": "selected", "optionId": option_id }),
        None => json!({ "outcome": "cancelled" }),
    }
}

fn extract_agent_text(params: Option<&Value>) -> Option<&str> {
    let update = params?.get("update")?;
    let kind = update.get("sessionUpdate").and_then(Value::as_str)?;
    if !matches!(kind, "agent_message_chunk" | "agent_message") {
        return None;
    }
    let content = update.get("content")?;
    if let Some(text) = content.as_str() {
        return Some(text);
    }
    if content.get("type").and_then(Value::as_str) == Some("text") {
        return content.get("text").and_then(Value::as_str);
    }
    None
}

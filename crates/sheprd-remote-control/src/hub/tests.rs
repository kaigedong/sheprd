use super::*;
use sheprd_client::protocol::ClientShellSnapshot;

mod agent_times;
mod api_socket;
mod chat_link;
mod convert_offer;
mod first_prompt;
mod guests;
mod herdr_2_choice;
mod herdr_installed;
mod new_chat;
mod program_dirs;
mod projection;
mod sessions;
mod summary;
mod titles;
mod wsl_sessions;

/// A snapshot with one workspace holding a chat tab and a terminal tab.
pub(super) fn snapshot(agents: Value) -> ClientShellSnapshot {
    serde_json::from_value(json!({
        "boot_id": "boot-1",
        "revision": 1,
        "update_install_command": "",
        "latest_release_notes_available": false,
        "integration_updates_available": false,
        "worktree_directory": "",
        "tab_bar_right": [],
        "tab_bar_right_separator": "",
        "agent_order": [],
        "workspaces": [{
            "workspace_id": "w1", "active_tab_id": "t1", "new_workspace_cwd": "/code/app",
            "number": 1, "label": "app", "custom_label": false, "branch": "main",
            "tokens": [], "focused": true, "agent_status": "idle"
        }],
        "tabs": [
            {"tab_id": "t1", "workspace_id": "w1", "number": 1, "label": "Claude",
             "custom_label": false, "zoomed": false, "focused": true, "agent_status": "working"},
            {"tab_id": "t2", "workspace_id": "w1", "number": 2, "label": "zsh",
             "custom_label": false, "zoomed": false, "focused": false, "agent_status": "idle"}
        ],
        "panes": [
            {"pane_id": "p1", "workspace_id": "w1", "tab_id": "t1", "cwd": "/code/app",
             "focused": true, "right_click_passthrough": false},
            {"pane_id": "p2", "workspace_id": "w1", "tab_id": "t2", "cwd": "/code/app",
             "foreground_cwd": "/code/app/src", "focused": false, "right_click_passthrough": false}
        ],
        "agents": agents,
        "commands": []
    }))
    .unwrap()
}

pub(super) fn agent(pane: &str, tab: &str, tokens: Value) -> Value {
    json!({
        "pane_id": pane, "workspace_id": "w1", "tab_id": tab, "agent": "claude",
        "title": "Remote plan", "agent_status": "working", "state_change_seq": 1,
        "state_labels": [], "tokens": tokens, "focused": false
    })
}

#[test]
fn a_tab_created_answer_names_its_tab_and_pane() {
    let created = json!({"type":"tab_created","tab":{"tab_id":"t3"},"root_pane":{"pane_id":"p5"}});
    assert_eq!(created_tab(&created), Some(("t3".into(), "p5".into())));
    assert_eq!(created_tab(&json!({"type":"workspace_created"})), None);
    assert_eq!(
        created_tab(&json!({"type":"tab_created","tab":{"tab_id":""},"root_pane":{"pane_id":"p"}})),
        None
    );
}

#[test]
fn herdr_errors_keep_a_bounded_message() {
    let long = "x".repeat(500);
    let error = api::result(json!({"error": {"message": long}})).unwrap_err();
    assert!(matches!(error, Error::Daemon(message) if message.len() == 200));
    assert_eq!(
        api::result(json!({"result": {"type": "ok"}})).unwrap(),
        json!({"type": "ok"})
    );
}

#[cfg(unix)]
#[test]
fn chat_lines_run_the_program_without_trusting_its_path_as_shell() {
    use sheprd_client::agent_choice::AgentChoice;
    let launcher = |program: &str, choice| Launcher {
        program: PathBuf::from(program),
        choice,
        find: None,
        continuation: None,
    };
    let fixed = launcher("/bin/herdr-acp", AgentChoice::Fixed);
    assert_eq!(
        command_line(&fixed, Agent::Claude),
        " sh -c 'exec \"$HERDR_ACP\" claude'"
    );
    let open = launcher("/opt/it's/herdr-acp", AgentChoice::Open);
    assert_eq!(
        command_line(&open, Agent::Claude),
        " sh -c 'exec \"$HERDR_ACP\" --choose claude'"
    );
    assert_eq!(
        direct_command_line(&open, Agent::Codex),
        " '/opt/it'\\''s/herdr-acp' --choose codex"
    );
}

#[cfg(unix)]
#[test]
fn a_finders_file_may_have_any_path_in_a_chat_line() {
    use sheprd_client::agent_choice::AgentChoice;
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("say args");
    std::fs::write(&program, "#!/bin/sh\nprintf '%s\\n' \"$@\"\n").unwrap();
    std::fs::set_permissions(
        &program,
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .unwrap();
    let file = "/tmp/Jane Doe's $HOME `id`/find.json";
    let launcher = Launcher {
        program: program.clone(),
        choice: AgentChoice::Open,
        find: Some(file.into()),
        continuation: None,
    };
    for line in [
        command_line(&launcher, Agent::Claude),
        direct_command_line(&launcher, Agent::Claude),
    ] {
        let output = sheprd_client::new_command("sh")
            .args(["-c", &line])
            .env(PROGRAM_ENV, &program)
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("--choose\n--find-file\n{file}\nclaude\n"),
            "{line}"
        );
    }
    assert_eq!(
        powershell_quote(r"C:\Jane's Temp\f"),
        r"'C:\Jane''s Temp\f'"
    );
}

#[test]
fn tab_params_carry_the_program_in_the_environment() {
    let params = tab_params("w1", "/code", Agent::Claude, Path::new("/bin/herdr-acp"));
    assert_eq!(params["env"][PROGRAM_ENV], "/bin/herdr-acp");
    assert_eq!(params["focus"], false);
    assert_eq!(params["cwd"], "/code");
}

#[tokio::test]
async fn chat_with_endpoint_resolves_desktop_core_pane_alias() {
    let boot = "boot-42";
    let key = crate::control::favorites::core_pane(boot, "t4t");
    let endpoint = EndpointId::random();
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout {
        boot: format!("core:{boot}"),
        connected: true,
        working: 0,
        workspaces: vec![Workspace {
            id: "w1".into(),
            label: "Home".into(),
            cwd: "/tmp".into(),
            branch: None,
            worktree: None,
            session: None,
            terminals: Vec::new(),
            chats: vec![ChatRow {
                pane: key.clone(),
                tab: "tab-1".into(),
                title: "Codex".into(),
                named: false,
                agent: Some("Codex".into()),
                status: sheprd_client::protocol::AgentStatus::Idle,
                endpoint: endpoint.clone(),
            }],
        }],
    };
    let hub = Hub::offline_in(layout, Some(dir.path().to_path_buf()), None);
    hub.reconcile(&hub.layout());
    assert_eq!(
        hub.chat_with_endpoint(&key).map(|(id, _)| id),
        Some(endpoint.clone())
    );
    assert_eq!(
        hub.chat_with_endpoint("core:t4t").map(|(id, _)| id),
        Some(endpoint)
    );
    assert!(hub.chat_with_endpoint("core:").is_none());
    assert!(hub.chat_with_endpoint("core:missing").is_none());
}

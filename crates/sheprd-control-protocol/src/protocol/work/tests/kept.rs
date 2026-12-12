use super::*;

#[test]
fn kept_dialog_requests_cannot_smuggle_force_or_a_different_host() {
    for op in [
        WorkOp::KeptList {},
        WorkOp::ProjectGroups {},
        WorkOp::KeptOpen {},
        WorkOp::KeptDelete {},
        WorkOp::KeptCreate {
            agent: None,
            prompt: None,
            backend: Some(sheprd_backend::WorktreeBackend::TMUX),
            branch: Some("feature/remote".into()),
            base: Some("main".into()),
            cwd: None,
            yes: false,
        },
        WorkOp::KeptCreate {
            agent: Some("codex".into()),
            prompt: Some("test the parser".into()),
            backend: None,
            branch: None,
            base: Some("origin/main".into()),
            cwd: Some("/src/other".into()),
            yes: true,
        },
    ] {
        let encoded = serde_json::to_string(&op).unwrap();
        assert_eq!(serde_json::from_str::<WorkOp>(&encoded).unwrap(), op);
    }
    for value in [
        r#"{"op":"kept_delete","force":true}"#,
        r#"{"op":"kept_open","host":"local"}"#,
    ] {
        assert!(serde_json::from_str::<WorkOp>(value).is_err());
    }
}

#[test]
fn a_create_request_without_yes_opens_the_dialog_as_older_clients_send_it() {
    let older = r#"{"op":"kept_create","branch":"feature/a","base":"main"}"#;
    assert_eq!(
        serde_json::from_str::<WorkOp>(older).unwrap(),
        WorkOp::KeptCreate {
            agent: None,
            prompt: None,
            branch: Some("feature/a".into()),
            backend: None,
            base: Some("main".into()),
            cwd: None,
            yes: false,
        }
    );
    let dialog = WorkOp::KeptCreate {
        agent: None,
        prompt: None,
        branch: None,
        backend: None,
        base: None,
        cwd: None,
        yes: false,
    };
    assert_eq!(
        serde_json::to_string(&dialog).unwrap(),
        r#"{"op":"kept_create","branch":null}"#
    );
}

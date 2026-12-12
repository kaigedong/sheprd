use std::process::Command;

/// Runs the shim's `output` on `response` and returns its exit status and
/// what it printed.
fn output(response: &str) -> (i32, String) {
    let program = format!(
        "{}\nimport json\nsys.exit(output(json.loads({response:?}), False))\n",
        include_str!("../../remote_work/shim.py")
            .replace("if __name__ == \"__main__\":", "if False:")
    );
    let result = Command::new("python3")
        .args(["-I", "-c", &program])
        .output()
        .unwrap();
    (
        result.status.code().unwrap(),
        String::from_utf8(result.stdout).unwrap(),
    )
}

/// The full CLI exits 4 when there is nothing to show; so does the shim.
#[test]
fn an_empty_remote_note_listing_exits_4_like_the_full_cli() {
    let (status, text) =
        output(r#"{"status":"work","reply":{"kind":"notes","notes":[],"omitted":0}}"#);
    assert_eq!(status, 4);
    assert_eq!(text.trim(), "No worktree notes");
    let (status, _) =
        output(r#"{"status":"work","reply":{"kind":"notes","notes":[],"omitted":3}}"#);
    assert_eq!(status, 0);
    let (status, _) = output(r#"{"status":"work","reply":{"kind":"note","note":null}}"#);
    assert_eq!(status, 4);
}

#[test]
fn remote_tab_replies_format_tabs_and_close_finished_summaries() {
    let (status, text) = output(
        r#"{"status":"tab","reply":{"kind":"tabs","tabs":[{"id":4,"kind":"core_terminal","title":"Agent","location":"t2","workspace":"kept-1","host":"ssh:box","opened_by":null,"panes":[{"id":"t2","agent":"claude","agent_status":"done","lifecycle":"running"}],"close_finished":{"eligible":true}}]}}"#,
    );
    assert_eq!(status, 0);
    assert!(text.contains("4\tcore_terminal\tAgent\tt2"));
    assert!(text.contains("t2=done/running [claude]"));
    assert!(text.contains("close-finished: eligible"));

    let (status, text) = output(
        r#"{"status":"tab","reply":{"kind":"closed_finished","workspace":"kept-1","host":"ssh:box","closed":[{"id":4,"title":"Agent","panes":["t2"]}],"skipped":[{"id":3,"title":"Caller","reason":"caller_tab","detail":"caller's own tab is protected"}]}}"#,
    );
    assert_eq!(status, 0);
    assert!(text.contains("Closed 1 finished tab(s), skipped 1 tab(s)"));
    assert!(text.contains("closed\t4\tAgent\t[t2]"));
    assert!(text.contains("skipped\t3\tCaller\tcaller_tab"));
}

/// Runs the shim's `parse` on `args`, returning the request it would send or
/// the usage error it refuses with.
fn request(args: &[&str]) -> Result<String, String> {
    let args = serde_json::to_string(args).unwrap();
    let program = format!(
        "{}\nimport json\ntry:\n    print(parse(json.loads({args:?}))[0])\nexcept ValueError as error:\n    print('error: ' + str(error))\n",
        include_str!("../../remote_work/shim.py")
            .replace("if __name__ == \"__main__\":", "if False:")
    );
    let result = Command::new("python3")
        .args(["-I", "-c", &program])
        .output()
        .unwrap();
    let text = String::from_utf8(result.stdout).unwrap().trim().to_owned();
    match text.strip_prefix("error: ") {
        Some(error) => Err(error.to_owned()),
        None => Ok(text),
    }
}

/// What an SSH host's agent sends is what the app's own CLI sends.
#[test]
fn remote_progress_requests_decode_as_the_apps_own() {
    use crate::control::protocol::work::{Progress, ProgressState, WorkOp, remote};
    let set = |state, label: Option<&str>| WorkOp::SetProgress {
        progress: Some(Progress {
            state,
            label: label.map(str::to_owned),
        }),
    };
    for (args, expected) in [
        (&["progress"][..], WorkOp::ProgressStatus),
        (&["progress", "status"], WorkOp::ProgressStatus),
        (
            &["progress", "clear"],
            WorkOp::SetProgress { progress: None },
        ),
        (
            &["progress", "15%", "--label", "Running tests"],
            set(
                ProgressState::Running { percent: 15 },
                Some("Running tests"),
            ),
        ),
        (
            &["progress", "--label=Indexing", "busy"],
            set(ProgressState::Busy, Some("Indexing")),
        ),
        (&["progress", "done"], set(ProgressState::Done, None)),
        (
            &["progress", "failed", "42"],
            set(ProgressState::Failed { percent: Some(42) }, None),
        ),
        (
            &["progress", "failed"],
            set(ProgressState::Failed { percent: None }, None),
        ),
    ] {
        let text = request(args).unwrap();
        let decoded = remote::Request::decode(&text).unwrap();
        assert_eq!(decoded.operation, expected, "{args:?}");
    }
    for args in [
        &["progress", "101"][..],
        &["progress", "-5"],
        &["progress", "15.5"],
        &["progress", "paused"],
        &["progress", "15", "20"],
        &["progress", "clear", "--label", "x"],
        &["progress", "--label", "x"],
        &["progress", "15", "--label"],
    ] {
        assert!(request(args).is_err(), "{args:?}");
    }
}

#[test]
fn remote_progress_replies_read_as_the_full_clis() {
    let (status, text) = output(
        r#"{"status":"work","reply":{"kind":"progress","progress":{"host":"box","workspace":"herdr","progress":{"state":{"kind":"running","percent":15},"label":"Running tests"}}}}"#,
    );
    assert_eq!(status, 0);
    assert_eq!(text.trim(), "herdr: 15%, Running tests");
    let (status, text) = output(
        r#"{"status":"work","reply":{"kind":"progress","progress":{"host":"box","workspace":"herdr","progress":{"state":{"kind":"failed","percent":42}}}}}"#,
    );
    assert_eq!(status, 0);
    assert_eq!(text.trim(), "herdr: failed at 42%");
    let (status, text) = output(
        r#"{"status":"work","reply":{"kind":"progress","progress":{"host":"box","workspace":"herdr","progress":null}}}"#,
    );
    assert_eq!(status, 0);
    assert_eq!(text.trim(), "herdr shows no progress");
}

/// A worktree created from an SSH host's terminal asks what the app's own
/// CLI asks, `--yes` and `--backend` included.
#[test]
fn remote_worktree_creations_decode_as_the_apps_own() {
    use crate::control::protocol::work::{WorkOp, remote};
    use sheprd_backend::WorktreeBackend;
    let create = |branch: Option<&str>, backend, base: Option<&str>, yes| WorkOp::KeptCreate {
        agent: None,
        prompt: None,
        branch: branch.map(str::to_owned),
        backend,
        base: base.map(str::to_owned),
        cwd: None,
        yes,
    };
    for (args, expected) in [
        (&["worktree", "create"][..], create(None, None, None, false)),
        (
            &[
                "worktree",
                "create",
                "--agent=codex",
                "--prompt",
                "check tests",
                "--yes",
            ],
            WorkOp::KeptCreate {
                agent: Some("codex".into()),
                prompt: Some("check tests".into()),
                branch: None,
                backend: None,
                base: None,
                cwd: None,
                yes: true,
            },
        ),
        (
            &["worktree", "create", "feature", "--yes"],
            create(Some("feature"), None, None, true),
        ),
        (
            &["worktree", "create", "--backend", "tmux", "--yes", "fix"],
            create(Some("fix"), Some(WorktreeBackend::TMUX), None, true),
        ),
        (
            &["worktree", "create", "--backend=herdr-core", "--base=HEAD"],
            create(None, Some(WorktreeBackend::CORE), Some("HEAD"), false),
        ),
        (
            &["worktree", "create", "--backend", "t3code", "x"],
            create(Some("x"), Some(WorktreeBackend::T3), None, false),
        ),
    ] {
        let text = request(args).unwrap();
        let decoded = remote::Request::decode(&text).unwrap();
        assert_eq!(decoded.operation, expected, "{args:?}");
        let expected_wait = if !args.contains(&"--yes") {
            0
        } else if args.contains(&"--agent=codex") {
            600
        } else {
            120
        };
        assert_eq!(decoded.operation.wait_seconds(), expected_wait, "{args:?}");
        let program = format!(
            "{}\nprint(wait_seconds(json.loads({text:?})['operation']))",
            include_str!("../../remote_work/shim.py")
                .replace("if __name__ == \"__main__\":", "if False:")
        );
        let shim = Command::new("python3")
            .args(["-I", "-c", &program])
            .output()
            .unwrap();
        assert!(shim.status.success());
        assert_eq!(
            String::from_utf8(shim.stdout).unwrap().trim(),
            expected_wait.max(30).to_string()
        );
    }
    let text = request(&[
        "worktree",
        "create",
        "--yes",
        "--cwd=/src/other",
        "--base",
        "origin/main",
    ])
    .unwrap();
    assert_eq!(
        remote::Request::decode(&text).unwrap().operation,
        WorkOp::KeptCreate {
            agent: None,
            prompt: None,
            branch: None,
            backend: None,
            base: Some("origin/main".into()),
            cwd: Some("/src/other".into()),
            yes: true,
        }
    );
    for args in [
        &["worktree", "create", "--cwd"][..],
        &["worktree", "create", "--backend", "screen"],
        &["worktree", "create", "--backend"],
        &["worktree", "create", "--force"],
        &["worktree", "create", "a", "b"],
    ] {
        assert!(request(args).is_err(), "{args:?}");
    }
}

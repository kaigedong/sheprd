use super::*;

#[test]
fn worktree_dialog_commands_keep_global_targeting_and_reject_extra_arguments() {
    for (verb, expected) in [
        ("list", control::WorktreeCommand::List),
        ("groups", control::WorktreeCommand::Groups),
        ("open", control::WorktreeCommand::Open),
        ("delete", control::WorktreeCommand::Delete),
    ] {
        let options = LaunchOptions::parse(["worktree", verb, "--json", "--window", "7"]).unwrap();
        let LaunchMode::Control(invocation) = options.mode else {
            panic!("control command")
        };
        assert_eq!(
            invocation.command,
            control::ControlCommand::Worktree(expected)
        );
        assert!(invocation.json);
        assert_eq!(invocation.window, Some(7));
        assert!(LaunchOptions::parse(["worktree", verb, "extra"]).is_err());
    }
    let options = LaunchOptions::parse(["worktree", "create", "feature/remote"]).unwrap();
    let LaunchMode::Control(invocation) = options.mode else {
        panic!("control command")
    };
    assert_eq!(
        invocation.command,
        control::ControlCommand::Worktree(control::WorktreeCommand::Create {
            agent: None,
            prompt: None,
            backend: None,
            base: None,
            branch: Some("feature/remote".into()),
            cwd: None,
            yes: false,
        })
    );
}

#[test]
fn create_accepts_the_four_worktree_backends() {
    use sheprd_backend::WorktreeBackend as Backend;
    for (name, backend) in [
        ("herdr", Backend::HERDR),
        ("herdr-core", Backend::CORE),
        ("tmux", Backend::TMUX),
        ("t3code", Backend::T3),
    ] {
        let options =
            LaunchOptions::parse(["worktree", "create", "--backend", name, "feature/test"])
                .unwrap();
        let LaunchMode::Control(invocation) = options.mode else {
            panic!("control command")
        };
        assert_eq!(
            invocation.command,
            control::ControlCommand::Worktree(control::WorktreeCommand::Create {
                agent: None,
                prompt: None,
                branch: Some("feature/test".into()),
                backend: Some(backend),
                base: None,
                cwd: None,
                yes: false,
            })
        );
    }
    assert!(LaunchOptions::parse(["worktree", "create", "--backend", "unknown"]).is_err());
}

#[test]
fn create_takes_the_base_to_preselect() {
    let options =
        LaunchOptions::parse(["worktree", "create", "--base", "main", "feature/test"]).unwrap();
    let LaunchMode::Control(invocation) = options.mode else {
        panic!("control command")
    };
    assert_eq!(
        invocation.command,
        control::ControlCommand::Worktree(control::WorktreeCommand::Create {
            agent: None,
            prompt: None,
            backend: None,
            base: Some("main".into()),
            branch: Some("feature/test".into()),
            cwd: None,
            yes: false,
        })
    );
    assert!(LaunchOptions::parse(["worktree", "create", "--base"]).is_err());
}

fn create(args: &[&str]) -> control::ControlCommand {
    let options = LaunchOptions::parse(args.iter().copied()).unwrap();
    let LaunchMode::Control(invocation) = options.mode else {
        panic!("control command")
    };
    invocation.command
}

#[test]
fn create_with_yes_skips_the_dialog_with_or_without_a_branch() {
    assert_eq!(
        create(&[
            "worktree",
            "create",
            "--yes",
            "--base",
            "main",
            "feature/test"
        ]),
        control::ControlCommand::Worktree(control::WorktreeCommand::Create {
            agent: None,
            prompt: None,
            backend: None,
            base: Some("main".into()),
            branch: Some("feature/test".into()),
            cwd: None,
            yes: true,
        })
    );
    // As in the dialog, the branch is generated and the base is `HEAD`.
    assert_eq!(
        create(&["worktree", "create", "--yes"]),
        control::ControlCommand::Worktree(control::WorktreeCommand::Create {
            agent: None,
            prompt: None,
            backend: None,
            base: None,
            branch: None,
            cwd: None,
            yes: true,
        })
    );
    // The flag goes anywhere, as other flags do.
    assert_eq!(
        create(&["worktree", "create", "feature/test", "--yes"]),
        create(&["worktree", "create", "--yes", "feature/test"])
    );
    assert!(LaunchOptions::parse(["worktree", "create", "--yes", "a", "b"]).is_err());
    assert!(LaunchOptions::parse(["worktree", "open", "--yes"]).is_err());
    assert!(LaunchOptions::parse(["worktree", "delete", "--yes"]).is_err());
}

#[test]
fn create_takes_another_repository_folder_made_absolute() {
    let absolute = std::path::absolute("other/repo")
        .unwrap()
        .display()
        .to_string();
    assert_eq!(
        create(&[
            "worktree",
            "create",
            "--yes",
            "--cwd",
            "other/repo",
            "--base",
            "origin/main",
            "fix"
        ]),
        control::ControlCommand::Worktree(control::WorktreeCommand::Create {
            agent: None,
            prompt: None,
            backend: None,
            base: Some("origin/main".into()),
            branch: Some("fix".into()),
            cwd: Some(absolute),
            yes: true,
        })
    );
    assert!(LaunchOptions::parse(["worktree", "create", "--cwd"]).is_err());
}

#[test]
fn worktree_chat_accepts_a_named_agent_and_an_optional_first_prompt() {
    let options = LaunchOptions::parse([
        "worktree",
        "create",
        "topic",
        "--agent",
        "codex",
        "--prompt",
        "Fix the parser",
        "--yes",
    ])
    .unwrap();
    let LaunchMode::Control(invocation) = options.mode else {
        panic!("control command")
    };
    assert!(matches!(
        invocation.command,
        control::ControlCommand::Worktree(control::WorktreeCommand::Create {
            branch: Some(branch), agent:Some(agent),prompt:Some(prompt),yes:true, ..
        }) if branch=="topic" && agent=="codex" && prompt=="Fix the parser"
    ));
    assert!(LaunchOptions::parse(["worktree", "create", "--agent", "claude"]).is_ok());
    for args in [
        vec!["--agent", "bogus"],
        vec!["--prompt", "who?"],
        vec!["--agent", "codex", "--prompt", " "],
    ] {
        assert!(LaunchOptions::parse(["worktree", "create"].into_iter().chain(args)).is_err());
    }
}

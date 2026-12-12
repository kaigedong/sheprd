use super::*;
use crate::{paths::Paths, report::By};
use std::{fs, process::ExitCode};

fn args(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

fn output(command: &Command, paths: &Paths) -> (ExitCode, String) {
    let mut out = Vec::new();
    let code = run::run_in(command, paths, &mut out).unwrap();
    (code, String::from_utf8(out).unwrap())
}

const NIGHTLY: &str = r#"
sheprd.caps { agents_per_run = 1, tokens_per_day = 2_000_000, wall_time = "3h" }
sheprd.at("03:00", { tz = "Europe/Paris" }, function(fire)
  pull("main")
  sh("just ci")
  agent { harness = "claude", worktree = "nightly-" .. fire.date, prompt = "Review main." }
end)
"#;

#[test]
fn parses_every_command() {
    let cases: Vec<(&[&str], Command)> = vec![
        (
            &["check", "a.luau", "--json"],
            Command::Check {
                file: "a.luau".into(),
                json: true,
            },
        ),
        (&["status"], Command::Status { json: false }),
        (&["list", "--json"], Command::Status { json: true }),
        (
            &["approve", "a.luau", "--hash", "abc"],
            Command::Approve {
                file: "a.luau".into(),
                hash: Some("abc".to_owned()),
                json: false,
            },
        ),
        (
            &["run-now", "a.luau", "--trigger", "deploy", "--json"],
            Command::RunNow {
                file: "a.luau".into(),
                trigger: Some("deploy".to_owned()),
                input: None,
                json: true,
            },
        ),
        (
            &[
                "run-now",
                "a.luau",
                "--trigger",
                "pr-gate",
                "--pane",
                "w1-p3",
            ],
            Command::RunNow {
                file: "a.luau".into(),
                trigger: Some("pr-gate".to_owned()),
                input: Some(RunInput::panes(["w1-p3".to_owned()])),
                json: false,
            },
        ),
        (
            &["pause", "--all"],
            Command::Pause {
                target: Target::All,
                json: false,
            },
        ),
        (
            &["resume", "a.luau"],
            Command::Resume {
                target: Target::Script("a.luau".into()),
                json: false,
            },
        ),
        (
            &["runs"],
            Command::Runs {
                script: None,
                json: false,
            },
        ),
        (
            &["runs", "show", "7", "--json"],
            Command::RunShow { id: 7, json: true },
        ),
        (
            &["log", "7", "--step", "2"],
            Command::Log {
                target: LogTarget::Run {
                    id: 7,
                    step: Some(2),
                },
                json: false,
                follow: false,
            },
        ),
        (
            &["log", "--daemon", "--lines", "99999", "--follow"],
            Command::Log {
                target: LogTarget::Daemon {
                    lines: MAX_LOG_LINES,
                },
                json: false,
                follow: true,
            },
        ),
        (
            &["stop", "3"],
            Command::Stop {
                run: 3,
                json: false,
            },
        ),
        (
            &["repo", "add", "/r"],
            Command::Repo {
                action: RepoAction::Add("/r".into()),
                json: false,
            },
        ),
        (
            &["repo"],
            Command::Repo {
                action: RepoAction::List,
                json: false,
            },
        ),
        (
            &["usage", "--since", "7d", "--by", "run"],
            Command::Usage {
                script: None,
                since: Since::Week,
                by: By::Run,
                json: false,
            },
        ),
        (&["serve"], Command::Serve),
        (&["start", "--json"], Command::Start { json: true }),
        (&["shutdown"], Command::Shutdown { json: false }),
        (
            &["install-service"],
            Command::InstallService { json: false },
        ),
        (&["watch"], Command::Watch),
        (&["--version"], Command::Version),
        (&["help"], Command::Help),
    ];
    for (input, expected) in cases {
        assert_eq!(parse(args(input)), Ok(expected), "{input:?}");
    }
}

#[test]
fn refuses_bad_usage() {
    assert_eq!(parse(args(&[])), Err(Error::NoCommand));
    assert_eq!(parse(args(&["check"])), Err(Error::Missing("file")));
    assert_eq!(
        parse(args(&["check", "a", "b"])),
        Err(Error::Unexpected("b".to_owned()))
    );
    assert_eq!(
        parse(args(&["status", "--hash", "x"])),
        Err(Error::Unexpected("--hash".to_owned()))
    );
    assert_eq!(
        parse(args(&["stop", "seven"])).unwrap_err().to_string(),
        "`run` does not take `seven`"
    );
    assert_eq!(parse(args(&["runs", "show"])), Err(Error::Missing("run")));
    assert!(parse(args(&["log", "--daemon", "--json", "--follow"])).is_err());
    assert!(parse(args(&["usage", "--since", "1y"])).is_err());
    assert_eq!(
        parse(args(&["chek"])),
        Err(Error::UnknownCommand("chek".to_owned()))
    );
    assert_eq!(
        parse(args(&["serve", "--json"])),
        Err(Error::Unexpected("--json".to_owned()))
    );
}

#[cfg(unix)]
#[test]
fn takes_paths_that_are_not_utf8() {
    use std::os::unix::ffi::OsStringExt;
    let path = OsString::from_vec(vec![b'a', 0xff, b'.', b'l']);
    assert_eq!(
        parse([OsString::from("check"), path.clone()]),
        Ok(Command::Check {
            file: PathBuf::from(path),
            json: false,
        })
    );
}

#[test]
fn check_prints_the_plan_and_its_hash() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::under(dir.path());
    let file = dir.path().join("nightly-validate.luau");
    fs::write(&file, NIGHTLY).unwrap();
    let (code, text) = output(&Command::Check { file, json: false }, &paths);
    assert_eq!(code, ExitCode::SUCCESS);
    assert!(text.starts_with("nightly-validate\n"), "{text}");
    assert!(
        text.contains("    2. sh `just ci` (arbitrary command)\n"),
        "{text}"
    );
    assert!(
        text.contains("OK: 1 trigger. Every trigger can also be started by hand."),
        "{text}"
    );
    assert!(text.contains("sha256 "), "{text}");
}

#[test]
fn errors_are_json_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::under(dir.path());
    let file = dir.path().join("broken.luau");
    fs::write(&file, "sheprd.manual(function() end)").unwrap();
    let (code, text) = output(&Command::Check { file, json: true }, &paths);
    assert_eq!(code, ExitCode::FAILURE);
    let value = serde_json::from_str::<serde_json::Value>(&text).unwrap();
    assert_eq!(value["ok"], false);
    assert!(
        value["message"].as_str().unwrap().contains("no caps"),
        "{value}"
    );
    let (code, text) = output(&Command::RunShow { id: 42, json: true }, &paths);
    assert_eq!(code, ExitCode::FAILURE);
    assert!(text.contains("\"message\":\"no run 42\""), "{text}");
}

#[test]
fn status_works_with_no_daemon_and_no_scripts() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::under(dir.path());
    let (code, text) = output(&Command::Status { json: true }, &paths);
    assert_eq!(code, ExitCode::SUCCESS);
    let status = serde_json::from_str::<sheprd_automation::report::Status>(&text).unwrap();
    assert!(!status.daemon.running);
    assert!(status.scripts.is_empty());
    assert_eq!(status.protocol, sheprd_automation::report::PROTOCOL);
    assert!(
        !paths.database().exists(),
        "read-only status should not create a database file on disk"
    );
}

#[test]
fn steps_lists_the_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let (_, text) = output(&Command::Steps { json: true }, &Paths::under(dir.path()));
    let value = serde_json::from_str::<serde_json::Value>(&text).unwrap();
    let names = value["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| step["name"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    let expected = sheprd_automation::Kind::ALL
        .iter()
        .map(|kind| kind.name().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(names, expected);
}

#[cfg(unix)]
#[test]
fn a_script_is_approved_by_hash_then_can_be_run_by_hand() {
    use crate::approve::{self, Mode};
    let fixture = crate::testing::Fixture::new();
    let repo = fixture.repo();
    let script = fixture.script(
        &repo,
        "deploy",
        "sheprd.manual(function() notify(\"go\") end)\n",
    );
    let paths = &fixture.paths;
    let repo_add = Command::Repo {
        action: RepoAction::Add(repo.clone()),
        json: false,
    };
    assert_eq!(output(&repo_add, paths).0, ExitCode::SUCCESS);
    let store = fixture.store();
    let source = sheprd_automation::Source::read(&script).unwrap();
    let approve = |hash: &str, panes: approve::Panes<'_>| {
        approve::approve(
            paths,
            &store,
            &fixture.herdr,
            &script,
            Mode::Hash(hash),
            panes,
            |_| Ok(None),
        )
    };
    assert!(matches!(
        approve(&"0".repeat(64), approve::Panes::default()),
        Err(crate::Error::Approve(approve::Error::Changed { .. }))
    ));
    // Inside a Herdr pane or a Herdr 2 terminal alike.
    for panes in [
        approve::Panes::of(Some("w1p1"), None),
        approve::Panes::of(Some(""), Some("t3")),
    ] {
        assert!(matches!(
            approve(&source.hash, panes),
            Err(crate::Error::Approve(approve::Error::HashInPane))
        ));
    }
    assert_eq!(
        approve(&source.hash, approve::Panes::default())
            .unwrap()
            .hash,
        source.hash
    );
    let (code, text) = output(&Command::Status { json: true }, paths);
    assert_eq!(code, ExitCode::SUCCESS);
    let status = serde_json::from_str::<sheprd_automation::report::Status>(&text).unwrap();
    assert_eq!(
        status.scripts.first().map(|script| script.state),
        Some(sheprd_automation::report::ScriptState::Active)
    );
    let run_now = Command::RunNow {
        file: script.clone(),
        trigger: None,
        input: None,
        json: true,
    };
    let (code, text) = output(&run_now, paths);
    assert_eq!(code, ExitCode::SUCCESS, "{text}");
    assert!(text.contains("the daemon is not running"), "{text}");
    // Changing the script takes the approval away.
    fs::write(
        &script,
        format!("{}-- changed\n", fs::read_to_string(&script).unwrap()),
    )
    .unwrap();
    store
        .put_script(&crate::scan::plan_row(
            &sheprd_automation::Source::read(&script).unwrap(),
            script
                .canonicalize()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            None,
            0,
        ))
        .unwrap();
    let (code, text) = output(&run_now, paths);
    assert_eq!(code, ExitCode::FAILURE);
    assert!(text.contains("not approved"), "{text}");
}

#[test]
fn commands_that_leave_scripts_to_run_start_the_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let with_scripts = dir.path().join("with");
    fs::create_dir_all(with_scripts.join(".herdr/automations")).unwrap();
    fs::write(with_scripts.join(".herdr/automations/nightly.luau"), "").unwrap();
    let without = dir.path().join("without");
    fs::create_dir_all(&without).unwrap();
    let repo_add = |repo: &Path| Command::Repo {
        action: RepoAction::Add(repo.to_path_buf()),
        json: false,
    };
    assert!(run::leaves_scripts_to_run(&repo_add(&with_scripts)));
    assert!(!run::leaves_scripts_to_run(&repo_add(&without)));
    for command in [
        Command::Approve {
            file: "a.luau".into(),
            hash: None,
            json: true,
        },
        Command::RunNow {
            file: "a.luau".into(),
            trigger: None,
            input: None,
            json: false,
        },
    ] {
        assert!(run::leaves_scripts_to_run(&command), "{command:?}");
    }
    for command in [
        Command::Status { json: false },
        Command::Steps { json: false },
        Command::Samples { json: false },
    ] {
        assert!(!run::leaves_scripts_to_run(&command), "{command:?}");
    }
}

#[cfg(unix)]
#[test]
fn samples_list_and_install_sample_into_repository() {
    let fixture = crate::testing::Fixture::new();
    let repo = fixture.repo();
    let paths = &fixture.paths;

    let (code, text) = output(&Command::Samples { json: true }, paths);
    assert_eq!(code, ExitCode::SUCCESS);
    let listed: serde_json::Value = serde_json::from_str(&text).unwrap();
    let ids: Vec<&str> = listed["samples"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"pr-greptile-five"), "{ids:?}");
    assert!(ids.contains(&"pr-fix-ci"), "{ids:?}");
    assert!(ids.contains(&"triage-issues"), "{ids:?}");

    let install = Command::InstallSample {
        id: "pr-greptile-five".to_owned(),
        repo: Some(repo.clone()),
        json: true,
    };
    let (code, text) = output(&install, paths);
    assert_eq!(code, ExitCode::SUCCESS, "{text}");
    assert!(
        repo.join(".herdr/automations/pr-greptile-five.luau")
            .is_file()
    );

    // Installing again refuses rather than overwriting local edits.
    let (code, text) = output(&install, paths);
    assert_eq!(code, ExitCode::FAILURE, "{text}");
    assert!(text.contains("already exists"), "{text}");

    // Status immediately sees the registered repo and the new awaiting-approval script.
    let (code, text) = output(&Command::Status { json: true }, paths);
    assert_eq!(code, ExitCode::SUCCESS);
    let status: sheprd_automation::report::Status = serde_json::from_str(&text).unwrap();
    assert_eq!(status.repos.len(), 1);
    assert!(
        status.scripts.iter().any(|s| s.name == "pr-greptile-five"
            && s.state == sheprd_automation::report::ScriptState::AwaitingApproval),
        "{:?}",
        status.scripts
    );
}

#[cfg(unix)]
#[test]
fn install_sample_without_repo_makes_a_personal_script() {
    let fixture = crate::testing::Fixture::new();
    let paths = &fixture.paths;
    let install = Command::InstallSample {
        id: "nightly-ci".to_owned(),
        repo: None,
        json: true,
    };
    let (code, text) = output(&install, paths);
    assert_eq!(code, ExitCode::SUCCESS, "{text}");
    assert!(paths.personal().join("nightly-ci.luau").is_file());

    // A personal sample registers no repository and waits for approval.
    let (code, text) = output(&Command::Status { json: true }, paths);
    assert_eq!(code, ExitCode::SUCCESS);
    let status: sheprd_automation::report::Status = serde_json::from_str(&text).unwrap();
    assert!(status.repos.is_empty(), "{:?}", status.repos);
    assert!(
        status.scripts.iter().any(|s| s.name == "nightly-ci"
            && s.repo.is_none()
            && s.state == sheprd_automation::report::ScriptState::AwaitingApproval),
        "{:?}",
        status.scripts
    );
    assert_eq!(
        parse(args(&["install-sample", "pr-gate"])).unwrap(),
        Command::InstallSample {
            id: "pr-gate".to_owned(),
            repo: None,
            json: false,
        }
    );
}

#[test]
fn repo_remove_takes_every_path_given() {
    assert_eq!(
        parse(args(&["repo", "remove", "/code/app", "/wt/app/pr-1"])).unwrap(),
        Command::Repo {
            action: RepoAction::Remove(vec!["/code/app".into(), "/wt/app/pr-1".into()]),
            json: false,
        }
    );
    assert!(parse(args(&["repo", "remove"])).is_err());
}

#[test]
fn parses_the_token_cap() {
    assert_eq!(
        parse(args(&["caps", "tokens-per-day", "20000000", "--json"])).unwrap(),
        Command::SetTokensPerDay {
            tokens: 20_000_000,
            json: true,
        }
    );
    assert!(parse(args(&["caps", "tokens-per-day", "lots"])).is_err());
    assert!(parse(args(&["caps", "agents", "3"])).is_err());
    assert!(parse(args(&["caps"])).is_err());
}

#[test]
fn parses_repeatable_run_now_input_flags_and_refuses_mixed_kinds() {
    let parsed = parse(args(&[
        "run-now",
        "a.luau",
        "--pr",
        "org/app#1862",
        "--pr",
        "#1870",
    ]))
    .unwrap();
    assert_eq!(
        parsed,
        Command::RunNow {
            file: "a.luau".into(),
            trigger: None,
            input: Some(RunInput::new(
                InputKind::Pr,
                vec![
                    ItemRef::Pr {
                        repo: Some("org/app".to_owned()),
                        number: Some(1862),
                        pane: None,
                    },
                    ItemRef::Pr {
                        repo: None,
                        number: Some(1870),
                        pane: None,
                    },
                ],
            )),
            json: false,
        }
    );

    let spaces = parse(args(&[
        "run-now", "a.luau", "--space", "w1", "--space", "/tmp/wt",
    ]))
    .unwrap();
    let expected_wt = std::path::absolute("/tmp/wt")
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        spaces,
        Command::RunNow {
            file: "a.luau".into(),
            trigger: None,
            input: Some(RunInput::new(
                InputKind::Space,
                vec![
                    ItemRef::Space {
                        id: Some("w1".to_owned()),
                        path: None,
                        name: None,
                    },
                    ItemRef::Space {
                        id: None,
                        path: Some(expected_wt),
                        name: None,
                    },
                ],
            )),
            json: false,
        }
    );

    let issues = parse(args(&[
        "run-now",
        "a.luau",
        "--issue",
        "org/app#42",
        "--issue",
        "99",
    ]))
    .unwrap();
    assert_eq!(
        issues,
        Command::RunNow {
            file: "a.luau".into(),
            trigger: None,
            input: Some(RunInput::new(
                InputKind::Issue,
                vec![
                    ItemRef::Issue {
                        repo: Some("org/app".to_owned()),
                        number: 42,
                    },
                    ItemRef::Issue {
                        repo: None,
                        number: 99,
                    },
                ],
            )),
            json: false,
        }
    );

    let files = parse(args(&[
        "run-now", "a.luau", "--file", "a.rs", "--file", "b.rs",
    ]))
    .unwrap();
    let expected_a = std::path::absolute("a.rs")
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let expected_b = std::path::absolute("b.rs")
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        files,
        Command::RunNow {
            file: "a.luau".into(),
            trigger: None,
            input: Some(RunInput::new(
                InputKind::File,
                vec![
                    ItemRef::File { path: expected_a },
                    ItemRef::File { path: expected_b },
                ],
            )),
            json: false,
        }
    );

    let repo_arg = std::path::absolute("my-repo")
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let repos = parse(args(&["run-now", "a.luau", "--repo", &repo_arg])).unwrap();
    assert_eq!(
        repos,
        Command::RunNow {
            file: "a.luau".into(),
            trigger: None,
            input: Some(RunInput::new(
                InputKind::Repo,
                vec![ItemRef::Repo { path: repo_arg }],
            )),
            json: false,
        }
    );

    assert!(
        parse(args(&[
            "run-now", "a.luau", "--space", "w1", "--issue", "42"
        ]))
        .is_err()
    );
    assert!(parse(args(&["run-now", "a.luau", "--pr", "0"])).is_err());
    assert!(parse(args(&["run-now", "a.luau", "--pr", "abc"])).is_err());
}

#[test]
fn personal_put_and_remove_manage_synced_scripts_safely() {
    assert_eq!(
        parse(args(&["personal", "put", "review", "--sha256", "abc"])).unwrap(),
        Command::Personal {
            action: PersonalAction::Put {
                name: "review".to_owned(),
                sha256: Some("abc".to_owned()),
            },
            json: false,
        }
    );
    assert_eq!(
        parse(args(&["personal", "remove", "review.luau", "--json"])).unwrap(),
        Command::Personal {
            action: PersonalAction::Remove {
                name: "review.luau".to_owned(),
            },
            json: true,
        }
    );

    let temp = tempfile::tempdir().unwrap();
    let paths = &Paths::under(temp.path());
    let store = crate::store::Store::open(&paths.database()).unwrap();
    let body = "sheprd.caps { agents_per_run = 0, tokens_per_day = 0, wall_time = \"5m\" }\n\
                sheprd.action({ name = \"review\", accepts = \"space\" }, function() sh(\"true\") end)\n";
    let expected_hash = sheprd_automation::Source::new("review", body).hash;

    // Traversal and bad hash are refused.
    assert!(
        personal::put_from_reader(paths, &store, "../escape.luau", None, &mut body.as_bytes())
            .is_err()
    );
    assert!(
        personal::put_from_reader(
            paths,
            &store,
            "review",
            Some("deadbeef"),
            &mut body.as_bytes()
        )
        .is_err()
    );

    // Valid put writes atomically into automations/synced/ and registers as AwaitingApproval.
    let msg = personal::put_from_reader(
        paths,
        &store,
        "review",
        Some(&expected_hash),
        &mut body.as_bytes(),
    )
    .unwrap();
    assert!(msg.contains("synced personal script review.luau"), "{msg}");
    let synced_path = paths.synced_personal().join("review.luau");
    assert!(synced_path.is_file());
    let found = crate::scan::find(paths, &store).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].repo, None);
    let scripts = store.scripts().unwrap();
    assert_eq!(scripts.len(), 1);
    assert_eq!(scripts[0].hash, expected_hash);

    // Removing deletes only from synced/ and clears from store.
    let removed = personal::remove(paths, &store, "review").unwrap();
    assert!(
        removed.contains("removed synced personal script"),
        "{removed}"
    );
    assert!(!synced_path.exists());
    assert!(store.scripts().unwrap().is_empty());
}

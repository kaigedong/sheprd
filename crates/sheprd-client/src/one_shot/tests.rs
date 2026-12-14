use crate::one_shot::*;

#[test]
fn claude_runs_with_no_tools_mcp_servers_project_settings_or_session() {
    let claude = claude_args("Summarize");
    assert!(
        claude
            .windows(2)
            .any(|pair| pair[0] == "--tools" && pair[1].is_empty())
    );
    assert!(claude.contains(&"--no-session-persistence".into()));
    assert!(claude.contains(&"--strict-mcp-config".into()));
    assert!(
        claude
            .windows(2)
            .any(|pair| pair[0] == "--setting-sources" && pair[1] == "user")
    );
    let stdin = claude_stdin_args();
    assert_eq!(stdin.len() + 1, claude.len());
    assert_eq!(&claude[..stdin.len()], stdin.as_slice());
    assert_eq!(claude.last().unwrap(), "Summarize");
}

#[test]
fn claude_returns_only_the_answer_or_a_safe_status() {
    let candidate = summary_candidates(Agent::Claude).pop().unwrap();
    assert!(
        candidate
            .args
            .windows(2)
            .any(|pair| pair[0] == "--output-format" && pair[1] == "json")
    );
    assert_eq!(
        claude_result(br#"{"is_error":false,"result":"Fixed CI"}"#, true).unwrap(),
        "Fixed CI"
    );
    let failure =
        br#"{"is_error":true,"subtype":"success","result":"private","api_error_status":429}"#;
    for success in [false, true] {
        assert!(matches!(
            claude_result(failure, success),
            Err(Error::Api(429))
        ));
    }
    for bytes in [
        b"private".as_slice(),
        br#"{"is_error":false,"result":"private"}"#,
    ] {
        assert!(matches!(claude_result(bytes, false), Err(Error::Failed)));
    }
}

#[test]
fn codex_runs_with_no_shell_files_user_config_or_session() {
    let codex = codex_stdin_args();
    for flag in [
        "--ignore-user-config",
        "--ignore-rules",
        "--ephemeral",
        "--json",
    ] {
        assert!(codex.contains(&flag.into()), "{flag}");
    }
    let pairs = |option: &str, value: &str| {
        codex
            .windows(2)
            .any(|pair| pair[0] == option && pair[1] == value)
    };
    assert!(pairs("-c", "project_doc_max_bytes=0"));
    assert!(pairs("--disable", "shell_tool"));
    assert!(pairs("--disable", "unified_exec"));
    assert!(pairs(
        "-c",
        "permissions.sheprd-naming.filesystem={\":root\"=\"none\"}"
    ));
    assert!(pairs("-c", "default_permissions=\"sheprd-naming\""));
    assert_eq!(codex.last().unwrap(), "-", "the prompt is on its input");
}

#[test]
fn codex_events_give_its_message_and_tell_when_it_acts() {
    use codex::{Event, event};
    let message = br#"{"type":"item.completed","item":{"id":"i0","type":"agent_message","text":"Fix login loop"}}"#;
    assert_eq!(event(message), Event::Message("Fix login loop".into()));
    for quiet in [
        &br#"{"type":"thread.started","thread_id":"t"}"#[..],
        br#"{"type":"turn.completed","usage":{}}"#,
        br#"{"type":"item.completed","item":{"type":"reasoning","text":"hm"}}"#,
        br#"{"type":"item.updated","item":{"type":"agent_message","text":"Fix"}}"#,
        b"not json",
    ] {
        assert_eq!(event(quiet), Event::Quiet);
    }
    // Any other item, including one a later Codex adds, is acting.
    for acted in [
        &br#"{"type":"item.started","item":{"type":"command_execution","command":"cat"}}"#[..],
        br#"{"type":"item.started","item":{"type":"mcp_tool_call"}}"#,
        br#"{"type":"item.started","item":{"type":"some_future_tool"}}"#,
        br#"{"type":"item.started","item":{}}"#,
    ] {
        assert_eq!(event(acted), Event::Acted);
    }
}

#[test]
fn claude_answers_for_agents_that_cannot_run_alone_and_backs_codex() {
    let programs = |agent| {
        summary_candidates(agent)
            .into_iter()
            .map(|candidate| (candidate.output.agent(), candidate.program))
            .collect::<Vec<_>>()
    };
    assert_eq!(programs(Agent::Claude), [(Agent::Claude, "claude".into())]);
    assert_eq!(
        programs(Agent::Codex),
        [
            (Agent::Codex, "codex".into()),
            (Agent::Claude, "claude".into())
        ]
    );
    for agent in Agent::ALL.iter().copied() {
        if agent != Agent::Codex {
            assert_eq!(programs(agent), [(Agent::Claude, "claude".into())]);
        }
    }
}

#[test]
fn naming_uses_a_small_model_of_the_same_agent_only() {
    for (agent, model) in [
        (Agent::Claude, "haiku"),
        (Agent::Codex, "gpt-6-luna"),
        (Agent::Copilot, "claude-haiku-4.5"),
    ] {
        assert_eq!(naming_agent(agent.name()), Some(agent));
        assert_eq!(naming_agent(agent.display_name()), Some(agent));
        let candidate = naming_candidate(agent).unwrap();
        assert_eq!(candidate.program, agent.name());
        assert_eq!(candidate.output.agent(), agent);
        assert!(
            candidate
                .args
                .windows(2)
                .any(|pair| pair[0] == "--model" && pair[1] == model)
        );
    }
    assert!(naming_candidate(Agent::Gemini).is_none());
    assert_eq!(naming_agent("custom"), None);
    let copilot = naming_candidate(Agent::Copilot).unwrap();
    assert!(!copilot.args.contains(&"-p".into()));
    for flag in [
        "--disable-builtin-mcps",
        "--available-tools=sheprd_no_tools",
        "--no-custom-instructions",
    ] {
        assert!(copilot.args.contains(&flag.into()));
    }
}

#[cfg(unix)]
fn sh(script: &str) -> (OsString, Vec<OsString>) {
    ("sh".into(), vec!["-c".into(), script.into()])
}

#[cfg(unix)]
#[test]
fn what_the_agent_leaves_running_does_not_hold_the_run() {
    let started = Instant::now();
    let text = run_first(
        [sh("cat > /dev/null; sleep 30 & echo Done.")],
        "x",
        WAIT,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(text, "Done.");
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[cfg(unix)]
#[test]
fn the_answer_is_one_bounded_line() {
    let text = run_first(
        [sh("cat > /dev/null; printf '  Fixed the\\n  login.  '")],
        "Person: hi",
        WAIT,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(text, "Fixed the login.");
    let long = run_first(
        [sh("cat > /dev/null; yes word | head -c 20000")],
        "x",
        WAIT,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(long.chars().count(), MAX_ANSWER_CHARS);
}

#[cfg(unix)]
#[test]
fn a_missing_agent_falls_to_the_next() {
    let missing = ("sheprd-no-such-agent".into(), Vec::new());
    assert_eq!(
        run_first(
            [missing, sh("echo Done.")],
            "x",
            WAIT,
            &AtomicBool::new(false)
        )
        .unwrap(),
        "Done."
    );
    let only_missing = ("sheprd-no-such-agent".into(), Vec::new());
    assert!(matches!(
        run_first([only_missing], "x", WAIT, &AtomicBool::new(false)),
        Err(Error::NoAgent)
    ));
}

#[cfg(unix)]
#[test]
fn a_failing_agent_falls_to_the_next_but_a_slow_one_does_not() {
    assert_eq!(
        run_first(
            [sh("exit 55"), sh("echo Done.")],
            "x",
            WAIT,
            &AtomicBool::new(false)
        )
        .unwrap(),
        "Done."
    );
    assert_eq!(
        run_first(
            [sh("true"), sh("echo Done.")],
            "x",
            WAIT,
            &AtomicBool::new(false)
        )
        .unwrap(),
        "Done."
    );
    let slow = run_first(
        [sh("sleep 5"), sh("echo Done.")],
        "x",
        Duration::from_millis(200),
        &AtomicBool::new(false),
    );
    assert!(matches!(slow, Err(Error::TimedOut)));
    // The last failure is the one told.
    let missing = ("sheprd-no-such-agent".into(), Vec::new());
    assert!(matches!(
        run_first([missing, sh("exit 1")], "x", WAIT, &AtomicBool::new(false)),
        Err(Error::Failed)
    ));
}

#[cfg(unix)]
#[test]
fn failures_are_told_apart() {
    assert!(matches!(
        run_first([sh("exit 3")], "x", WAIT, &AtomicBool::new(false)),
        Err(Error::Failed)
    ));
    assert!(matches!(
        run_first([sh("printf '  '")], "x", WAIT, &AtomicBool::new(false)),
        Err(Error::Empty)
    ));
    let started = Instant::now();
    let slow = run_first(
        [sh("sleep 5")],
        "x",
        Duration::from_millis(200),
        &AtomicBool::new(false),
    );
    assert!(matches!(slow, Err(Error::TimedOut)));
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[cfg(unix)]
#[test]
fn a_cancelled_run_stops_at_once_with_what_it_started() {
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = cancelled.clone();
    let stopper = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        flag.store(true, Ordering::Release);
    });
    let started = Instant::now();
    let stopped = run_first([sh("sleep 30 & sleep 30")], "x", WAIT, &cancelled);
    stopper.join().unwrap();
    assert!(matches!(stopped, Err(Error::Cancelled)));
    assert!(started.elapsed() < Duration::from_secs(10));
    // Already cancelled: nothing starts.
    assert!(matches!(
        run_first([sh("echo Done.")], "x", WAIT, &cancelled),
        Err(Error::Cancelled)
    ));
}

#[cfg(unix)]
fn codex_sh(script: &str) -> Candidate {
    let (program, args) = sh(script);
    Candidate {
        output: Output::CodexEvents,
        program,
        args,
    }
}

#[cfg(unix)]
#[test]
fn codex_answers_with_its_last_message() {
    let script = r#"cat > /dev/null
echo '{"type":"turn.started"}'
echo '{"type":"item.completed","item":{"type":"reasoning","text":"thinking"}}'
echo '{"type":"item.completed","item":{"type":"agent_message","text":"Fix login loop"}}'
echo '{"type":"turn.completed"}'"#;
    let answer = run_candidates([codex_sh(script)], "x", WAIT, &AtomicBool::new(false));
    assert_eq!(answer.unwrap(), "Fix login loop");
}

#[cfg(unix)]
#[test]
fn codex_acting_is_stopped_at_once_and_claude_answers_instead() {
    let script = r#"cat > /dev/null
echo '{"type":"item.started","item":{"type":"command_execution","command":"cat ~/.ssh/id"}}'
sleep 30
echo '{"type":"item.completed","item":{"type":"agent_message","text":"secret"}}'"#;
    let started = Instant::now();
    let acted = run_candidates([codex_sh(script)], "x", WAIT, &AtomicBool::new(false));
    assert!(matches!(
        acted,
        Err(Unanswered {
            agent: Agent::Codex,
            error: Error::Failed
        })
    ));
    assert!(started.elapsed() < Duration::from_secs(10));
    let (program, args) = sh("cat > /dev/null; echo Claude name");
    let claude = Candidate {
        output: Output::Text(Agent::Claude),
        program,
        args,
    };
    let answer = run_candidates(
        [codex_sh(script), claude],
        "x",
        WAIT,
        &AtomicBool::new(false),
    );
    assert_eq!(answer.unwrap(), "Claude name");
}

#[cfg(unix)]
#[test]
fn a_failed_fallback_names_the_agent_that_failed_last() {
    let missing = Candidate {
        output: Output::Text(Agent::Claude),
        program: "sheprd-no-such-agent".into(),
        args: Vec::new(),
    };
    let failure = run_candidates(
        [codex_sh("exit 1"), missing],
        "x",
        WAIT,
        &AtomicBool::new(false),
    )
    .unwrap_err();
    assert_eq!(failure.agent, Agent::Claude);
    assert!(matches!(failure.error, Error::NoAgent));
}

/// Exercise the installed CLI and its sign-in with synthetic context only.
#[test]
#[ignore = "set SHEPRD_TEST_NAMING_AGENT to an installed agent, consumes one model request"]
fn live_naming_session_reads_its_stdin() {
    use sheprd_chat_protocol::naming::{
        SPACE_PROMPT, SpaceName, render_space_prompt, space_title_from,
    };
    let agent = naming_agent(&std::env::var("SHEPRD_TEST_NAMING_AGENT").unwrap()).unwrap();
    let prompt = render_space_prompt(
        SPACE_PROMPT,
        "Person: Fix the sidebar flicker when opening a tab.\nAgent: Fixed the sidebar flicker.",
    );
    let answer = ask_agent(agent, &prompt, &AtomicBool::new(false)).unwrap();
    assert!(
        matches!(space_title_from(&answer), SpaceName::Name(name)
        if name.to_lowercase().contains("sidebar") && !name.starts_with('●')),
        "{agent:?}: {answer}"
    );
}

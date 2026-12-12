#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

mod briefs;
mod choose;
mod connect;
mod find;
mod library;
mod mirror;
mod restore;
mod session_helpers;
mod t3;
mod traces;
mod transcripts;

fn args(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

fn run(list: &[&str]) -> Options {
    match parse(args(list)).unwrap() {
        Parsed::Run(options) => options,
        other => panic!("expected options, got {other:?}"),
    }
}

#[test]
fn a_builtin_agent_with_its_own_arguments() {
    let options = run(&["--cwd", "/tmp", "claude", "--", "--model", "opus"]);
    assert_eq!(
        options.agent,
        AgentChoice::Builtin {
            agent: Agent::Claude,
            args: args(&["--model", "opus"]),
        }
    );
    assert_eq!(options.cwd, Some(PathBuf::from("/tmp")));
    assert!(options.attach);
    assert!(!options.headless);
}

#[test]
fn a_custom_command_after_the_separator() {
    let options = run(&[
        "--headless",
        "--no-attach",
        "--name",
        "Goose",
        "--",
        "goose",
        "acp",
    ]);
    assert_eq!(
        options.agent,
        AgentChoice::Command {
            program: OsString::from("goose"),
            args: args(&["acp"]),
        }
    );
    assert_eq!(options.name.as_deref(), Some("Goose"));
    assert!(options.headless);
    assert!(!options.attach);
}

#[test]
fn acp_asks_for_the_adapter() {
    assert!(!run(&["claude"]).adapter);
    assert!(run(&["--acp", "claude"]).adapter);
    assert!(run(&["claude", "--acp"]).adapter);
}

#[test]
fn load_takes_a_session_id() {
    assert_eq!(
        run(&["codex", "--load", "abc"]).load.as_deref(),
        Some("abc")
    );
}

#[test]
fn help_and_version_win_over_everything_else() {
    assert_eq!(parse(args(&["claude", "--help"])).unwrap(), Parsed::Help);
    assert_eq!(parse(args(&["-V"])).unwrap(), Parsed::Version);
}

#[test]
fn mistakes_are_named() {
    assert_eq!(parse(args(&[])), Err(Error::MissingAgent));
    assert_eq!(
        parse(args(&["cursor"])),
        Err(Error::UnknownAgent("cursor".to_owned()))
    );
    assert_eq!(
        parse(args(&["--frob"])),
        Err(Error::UnknownOption(OsString::from("--frob")))
    );
    assert_eq!(parse(args(&["--cwd"])), Err(Error::MissingValue("--cwd")));
    assert_eq!(parse(args(&["--"])), Err(Error::EmptyCommand));
    assert_eq!(
        parse(args(&["claude", "codex"])),
        Err(Error::UnknownOption(OsString::from("codex")))
    );
    assert!(Error::MissingAgent.to_string().contains("claude"));
}

#[cfg(unix)]
#[test]
fn non_utf8_paths_are_accepted_where_paths_go() {
    use std::os::unix::ffi::OsStringExt;
    let odd = OsString::from_vec(vec![b'/', 0xff]);
    let options = match parse(vec![OsString::from("--cwd"), odd.clone(), "gemini".into()]).unwrap()
    {
        Parsed::Run(options) => options,
        other => panic!("{other:?}"),
    };
    assert_eq!(options.cwd, Some(PathBuf::from(odd.clone())));
    assert_eq!(
        parse(vec![OsString::from("--load"), odd]),
        Err(Error::NotUtf8("--load"))
    );
}

#[test]
fn thread_keeps_a_continued_session_in_its_thread() {
    let id = sheprd_chat_protocol::thread::ThreadId::random();
    let options = run(&["--resume", "abc", "--thread", &id.to_string(), "claude"]);
    assert_eq!(options.thread, Some(id));
    assert_eq!(run(&["claude"]).thread, None);
    assert_eq!(
        parse(args(&["--resume", "abc", "--thread", "nope", "claude"])),
        Err(Error::InvalidThread("nope".to_owned()))
    );
    // Until a thread can be continued without its session, it takes one.
    assert_eq!(
        parse(args(&["--thread", &id.to_string(), "claude"])),
        Err(Error::ThreadWithoutLoad)
    );
    assert_eq!(
        parse(args(&[
            "--resume",
            "abc",
            "--thread",
            &id.to_string(),
            "--",
            "my-agent"
        ])),
        Err(Error::ThreadWithoutLoad)
    );
}

#[test]
fn resume_loads_a_session_and_requires_it() {
    let options = run(&["--resume", "abc", "--acp", "claude"]);
    assert_eq!(options.load.as_deref(), Some("abc"));
    assert!(options.require_load);
    assert!(options.adapter);
    let options = run(&["--load", "abc", "claude"]);
    assert!(!options.require_load);
    assert_eq!(
        parse(args(&["claude", "--resume"])),
        Err(Error::MissingValue("--resume"))
    );
}

#[test]
fn mcp_servers_given_to_the_agent() {
    let diagrams =
        r#"{"name": "diagrams", "command": "/bin/moonframe", "args": ["mcp"], "env": []}"#;
    let notes = r#"{"name": "notes", "command": "/bin/notes", "args": [], "env": []}"#;
    let options = run(&[
        "--headless",
        "--mcp-server",
        diagrams,
        "--mcp-server",
        notes,
        "--choose",
        "claude",
    ]);
    let names: Vec<&str> = options
        .mcp_servers
        .iter()
        .map(|server| server.name.as_str())
        .collect();
    assert_eq!(names, ["diagrams", "notes"]);
    assert_eq!(options.mcp_servers[0].args, ["mcp"]);
    assert_eq!(
        parse(args(&[
            "--mcp-server",
            diagrams,
            "--mcp-server",
            diagrams,
            "claude"
        ])),
        Err(Error::DuplicateMcpServer("diagrams".to_owned()))
    );
    assert_eq!(
        parse(args(&["claude", "--mcp-server"])),
        Err(Error::MissingValue("--mcp-server"))
    );
    assert!(matches!(
        parse(args(&["--mcp-server", "{}", "claude"])),
        Err(Error::InvalidMcpServer(_))
    ));
    assert!(HELP.contains("--mcp-server JSON"));
}

#[test]
fn continuation_is_exclusive_to_fresh_chats() {
    let id = sheprd_chat_protocol::thread::ThreadId::random();
    let ticket = id.to_string();
    assert_eq!(
        run(&["--continuation", &ticket, "codex"]).continuation,
        Some(id)
    );
    for other in [
        &["--resume", "session"][..],
        &["--acp"],
        &["--load", "session"],
    ] {
        let argv = [&["--continuation", &ticket][..], other, &["codex"]].concat();
        assert_eq!(parse(args(&argv)), Err(Error::Continuation));
    }
}

use super::*;
use crate::traces::{Command, DEFAULT_DAYS, DEFAULT_LIMIT};
use sheprd_client::herdr::AgentKind;

#[test]
fn traces_commands_and_their_options() {
    assert_eq!(
        parse(args(&["traces", "exchange"])),
        Ok(Parsed::Traces(Command::Exchange { stream: false }))
    );
    assert_eq!(
        parse(args(&["traces", "exchange", "--stream"])),
        Ok(Parsed::Traces(Command::Exchange { stream: true }))
    );
    assert_eq!(
        parse(args(&["traces", "peers", "--json"])),
        Ok(Parsed::Traces(Command::Peers { json: true }))
    );
    assert_eq!(
        parse(args(&["traces", "index"])),
        Ok(Parsed::Traces(Command::Index { json: false }))
    );
    assert_eq!(
        parse(args(&[
            "traces", "list", "--agent", "codex", "--limit", "5", "--json"
        ])),
        Ok(Parsed::Traces(Command::List {
            agent: Some(AgentKind::Codex),
            limit: 5,
            json: true,
        }))
    );
    assert_eq!(
        parse(args(&["traces", "list"])),
        Ok(Parsed::Traces(Command::List {
            agent: None,
            limit: DEFAULT_LIMIT,
            json: false,
        }))
    );
    assert_eq!(
        parse(args(&["traces", "activity", "--days", "7"])),
        Ok(Parsed::Traces(Command::Activity {
            days: 7,
            json: false
        }))
    );
    assert_eq!(
        parse(args(&["traces", "activity"])),
        Ok(Parsed::Traces(Command::Activity {
            days: DEFAULT_DAYS,
            json: false
        }))
    );
    assert_eq!(
        parse(args(&[
            "traces", "overlap", "--agent", "codex", "--host", "box", "--days", "7", "--at", "42",
            "--json"
        ])),
        Ok(Parsed::Traces(Command::Overlap {
            days: 7,
            agent: Some(AgentKind::Codex),
            host: Some("box".into()),
            at: Some(42),
            json: true
        }))
    );
    assert_eq!(
        parse(args(&[
            "traces", "usage", "--range", "7d", "--host", "box", "--json"
        ])),
        Ok(Parsed::Traces(Command::Usage {
            range: sheprd_traces::usage::summary::Range::Week,
            host: Some("box".into()),
            card: None,
            design: sheprd_traces::usage::card::Design::Classic,
            json: true,
        }))
    );
    assert_eq!(
        parse(args(&["traces", "usage"])),
        Ok(Parsed::Traces(Command::Usage {
            range: sheprd_traces::usage::summary::Range::Month,
            host: None,
            card: None,
            design: sheprd_traces::usage::card::Design::Classic,
            json: false,
        }))
    );
    assert_eq!(
        parse(args(&["traces", "credit", "--days", "7", "--json"])),
        Ok(Parsed::Traces(Command::Credit {
            days: 7,
            factors: false,
            json: true,
        }))
    );
    assert_eq!(
        parse(args(&["traces", "credit", "--factors"])),
        Ok(Parsed::Traces(Command::Credit {
            days: 30,
            factors: true,
            json: false,
        }))
    );
    assert_eq!(
        parse(args(&["traces", "credit", "--range", "7d"])),
        Err(Error::UnknownOption("--range".into()))
    );
    assert_eq!(
        parse(args(&[
            "traces",
            "usage",
            "--card",
            "/tmp/cost.png",
            "--design",
            "receipt"
        ])),
        Ok(Parsed::Traces(Command::Usage {
            range: sheprd_traces::usage::summary::Range::Month,
            host: None,
            card: Some("/tmp/cost.png".into()),
            design: sheprd_traces::usage::card::Design::Receipt,
            json: false,
        }))
    );
    // The cost card has no story design.
    assert_eq!(
        parse(args(&["traces", "usage", "--design", "story"])),
        Err(Error::MissingValue("--design"))
    );
    assert_eq!(
        parse(args(&["traces", "usage", "--range", "1y"])),
        Err(Error::MissingValue("--range"))
    );
    assert_eq!(
        parse(args(&["traces", "habits", "--range", "365d", "--json"])),
        Ok(Parsed::Traces(Command::Habits {
            range: sheprd_traces::habits::Range::Year,
            host: None,
            card: None,
            design: sheprd_traces::habits::card::Design::Classic,
            json: true,
        }))
    );
    assert_eq!(
        parse(args(&[
            "traces",
            "habits",
            "--card",
            "/tmp/you.png",
            "--design",
            "receipt"
        ])),
        Ok(Parsed::Traces(Command::Habits {
            range: sheprd_traces::habits::Range::Month,
            host: None,
            card: Some("/tmp/you.png".into()),
            design: sheprd_traces::habits::card::Design::Receipt,
            json: false,
        }))
    );
    assert_eq!(
        parse(args(&["traces", "habits", "--design", "poster"])),
        Err(Error::MissingValue("--design"))
    );
    assert_eq!(
        parse(args(&["traces", "habits", "--range", "24h"])),
        Err(Error::MissingValue("--range"))
    );
    assert_eq!(parse(args(&["traces", "--help"])), Ok(Parsed::Help));
}

#[test]
fn traces_mistakes_are_named() {
    assert_eq!(
        parse(args(&["traces", "exchange", "--json"])),
        Err(Error::UnknownOption("--json".into()))
    );
    assert_eq!(
        parse(args(&["traces"])),
        Err(Error::MissingValue("traces command"))
    );
    assert_eq!(
        parse(args(&["traces", "share"])),
        Err(Error::UnknownOption("share".into()))
    );
    // Options belong to their own command.
    assert_eq!(
        parse(args(&["traces", "index", "--days", "3"])),
        Err(Error::UnknownOption("--days".into()))
    );
    assert_eq!(
        parse(args(&["traces", "list", "--agent", "nope"])),
        Err(Error::UnknownAgent("nope".into()))
    );
    assert_eq!(
        parse(args(&["traces", "list", "--limit", "many"])),
        Err(Error::MissingValue("--limit"))
    );
}

use super::*;
use crate::traces::{Command, DEFAULT_DAYS, DEFAULT_LIMIT};
use sheprd_client::herdr::AgentKind;

/// Host indexing, queries, and the bounded replication exchange.
pub(super) fn parse(args: impl Iterator<Item = OsString>) -> Result<Parsed, Error> {
    let Some(mut args) = unless_help(args) else {
        return Ok(Parsed::Help);
    };
    let action = utf8(args.next(), "traces command")?;
    let (mut json, mut stream, mut agent, mut limit, mut days) =
        (false, false, None, DEFAULT_LIMIT, DEFAULT_DAYS);
    let mut at = None;
    let mut host = None;
    let mut range = sheprd_traces::usage::summary::Range::default();
    let mut span = sheprd_traces::habits::Range::default();
    let mut card = None;
    let mut factors = false;
    let mut design = None;
    while let Some(arg) = args.next() {
        match (action.as_str(), arg.to_str()) {
            (
                "index" | "watch" | "list" | "activity" | "overlap" | "peers" | "usage" | "habits"
                | "credit",
                Some("--json"),
            ) => json = true,
            ("exchange", Some("--stream")) => stream = true,
            ("credit", Some("--factors")) => factors = true,
            ("list" | "overlap", Some("--agent")) => {
                let name = utf8(args.next(), "--agent")?;
                agent = Some(AgentKind::parse(&name).ok_or(Error::UnknownAgent(name))?);
            }
            ("list", Some("--limit")) => limit = number(args.next(), "--limit")?,
            ("overlap" | "usage" | "habits", Some("--host")) => {
                host = Some(utf8(args.next(), "--host")?)
            }
            ("usage", Some("--range")) => {
                let name = utf8(args.next(), "--range")?;
                range = sheprd_traces::usage::summary::Range::parse(&name)
                    .ok_or(Error::MissingValue("--range"))?;
            }
            ("habits" | "usage", Some("--card")) => {
                card = Some(PathBuf::from(
                    args.next().ok_or(Error::MissingValue("--card"))?,
                ));
            }
            ("habits" | "usage", Some("--design")) => design = Some(utf8(args.next(), "--design")?),
            ("habits", Some("--range")) => {
                let name = utf8(args.next(), "--range")?;
                span = sheprd_traces::habits::Range::parse(&name)
                    .ok_or(Error::MissingValue("--range"))?;
            }
            ("overlap", Some("--at")) => at = Some(number(args.next(), "--at")?),
            ("activity" | "overlap" | "credit", Some("--days")) => {
                days = number(args.next(), "--days")?
            }
            _ => return Err(Error::UnknownOption(arg)),
        }
    }
    let command = match action.as_str() {
        "exchange" => Command::Exchange { stream },
        "peers" => Command::Peers { json },
        "index" => Command::Index { json },
        "watch" => Command::Watch { json },
        "list" => Command::List { agent, limit, json },
        "overlap" => Command::Overlap {
            days,
            agent,
            host,
            at,
            json,
        },
        "activity" => Command::Activity { days, json },
        "usage" => Command::Usage {
            range,
            host,
            card,
            design: named(design, sheprd_traces::usage::card::Design::parse)?,
            json,
        },
        "credit" => Command::Credit {
            days,
            factors,
            json,
        },
        "habits" => Command::Habits {
            range: span,
            host,
            card,
            design: named(design, sheprd_traces::habits::card::Design::parse)?,
            json,
        },
        _ => return Err(Error::UnknownOption(action.into())),
    };
    Ok(Parsed::Traces(command))
}

/// The card design `name` names, the default without one.
fn named<D: Default>(name: Option<String>, parse: impl Fn(&str) -> Option<D>) -> Result<D, Error> {
    name.map_or_else(
        || Ok(D::default()),
        |name| parse(&name).ok_or(Error::MissingValue("--design")),
    )
}

fn number<T: std::str::FromStr>(value: Option<OsString>, option: &'static str) -> Result<T, Error> {
    utf8(value, option)?
        .parse()
        .map_err(|_| Error::MissingValue(option))
}

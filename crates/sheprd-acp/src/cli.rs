//! Command-line parsing, pure and on OS strings so paths need not be UTF-8.

use std::{
    ffi::{OsStr, OsString},
    num::{NonZeroU32, NonZeroU64},
    path::PathBuf,
};

use crate::{agents::Agent, mirror::transcript::TranscriptAgent};

mod display;
mod library;
mod session_helpers;
mod traces;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("name an agent ({}) or give a command after `--`", Agent::names())]
    MissingAgent,
    #[error("unknown agent `{0}`; known agents are {names}", names = Agent::names())]
    UnknownAgent(String),
    #[error("unknown option `{}`", .0.to_string_lossy())]
    UnknownOption(OsString),
    #[error("`{0}` needs a value")]
    MissingValue(&'static str),
    #[error("`{0}` must be valid UTF-8")]
    NotUtf8(&'static str),
    #[error("give the agent command after `--`")]
    EmptyCommand,
    #[error("this command needs a chat's endpoint id")]
    MissingEndpoint,
    #[error("`{0}` is not a chat endpoint id")]
    InvalidEndpoint(String),
    #[error("mirror and observe support only codex and claude transcripts")]
    TranscriptAgent,
    #[error("observe needs a Codex/Claude session UUID, positive PID and process start ticks")]
    ObserveIdentity,
    #[error("`--choose` starts a built-in agent, not a custom command")]
    ChooseCommand,
    #[error("`{0}` is not a thread id")]
    InvalidThread(String),
    #[error("--continuation needs a fresh built-in chat without a brief or adapter")]
    Continuation,
    #[error("`--thread` continues a built-in agent's session named by `--load` or `--resume`")]
    ThreadWithoutLoad,
    #[error("terminal must be a nonempty local identifier without routing or whitespace")]
    InvalidTerminal,
    #[error("unknown session agent `{0}`")]
    SessionAgent(String),
    #[error(transparent)]
    T3Mode(#[from] sheprd_t3::launch::UnknownMode),
    #[error("`--branch` needs `--base`")]
    BranchWithoutBase,
    #[error("`--mcp-server` takes an ACP McpServerStdio as JSON: {0}")]
    InvalidMcpServer(String),
    #[error("`--mcp-server` names `{0}` twice")]
    DuplicateMcpServer(String),
    #[error(
        "unknown steer-pop format `{0}`; expected {names}",
        names = crate::steer_hook::Format::NAMES
    )]
    InvalidSteerFormat(String),
    #[error(
        "unknown steer-install agent `{0}`; expected {names}",
        names = crate::steer_hook::Target::NAMES
    )]
    InvalidSteerTarget(String),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Parsed {
    Run(Options),
    #[cfg(feature = "integration-test")]
    Mockup {
        file: PathBuf,
        headless: bool,
    },
    #[cfg(feature = "integration-test")]
    MockupServe(PathBuf),
    /// Carry a client connection to a running chat over stdin and stdout.
    Connect(sheprd_chat_protocol::EndpointId),
    /// Carry many client connections to this host's chats over stdin and
    /// stdout at once.
    Multiplex,
    /// Continue the exact chat belonging to this kept core terminal.
    Restore(sheprd_chat_protocol::EndpointId),
    /// Watch an existing CLI transcript without starting or driving an agent.
    Mirror(MirrorOptions),
    /// Project one verified running CLI process over standard streams.
    Observe(ObserveOptions),
    /// Follow and steer a T3 Code thread, without starting any agent.
    T3(T3Options),
    /// List or stream this host's desktop displays and attached ADB Android devices.
    Display(crate::display::Command),
    /// List the agents installed here, one name per line or as JSON with
    /// cached models, modes, and picks.
    Agents {
        json: bool,
    },
    Session(crate::session_helpers::Command),
    /// What this host's chats sent, for the computers that read it.
    Library(crate::library::Command),
    /// This host's index of agent sessions.
    Traces(crate::traces::Command),
    /// Serve a thread's transcript file to its agent over MCP on stdio.
    ThreadMcp(sheprd_chat_protocol::thread::ThreadId),
    /// Serve right-sidebar panel tools for a chat endpoint over MCP on stdio.
    RailMcp(sheprd_chat_protocol::EndpointId),
    /// Pop any pending hook-steered prompts from the active chat endpoint.
    SteerPop(crate::steer_hook::PopOptions),
    /// Install or remove this host's hook-based steering integration.
    SteerInstall(crate::steer_hook::InstallOptions),
    Help,
    Version,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Options {
    /// Reach a built-in agent through its ACP adapter even where `herdr-acp`
    /// can speak to the agent itself.
    pub adapter: bool,
    pub agent: AgentChoice,
    /// Listen for Sheprd and other clients.
    pub attach: bool,
    /// A file holding the first prompt, another agent's brief, which this
    /// program reads, removes, and sends once the session opens.
    pub brief_file: Option<PathBuf>,
    /// The agent that wrote the brief.
    pub brief_from: Option<Agent>,
    /// Let a client switch to another installed agent until the first
    /// prompt reaches this one.
    pub choose: bool,
    pub continuation: Option<sheprd_chat_protocol::thread::ThreadId>,
    pub cwd: Option<PathBuf>,
    /// A file holding a search that found nothing and what its client
    /// knows, which this program reads, removes, and looks with; the chat
    /// is temporary.
    pub find_file: Option<PathBuf>,
    /// Run without the in-pane chat view.
    pub headless: bool,
    /// The agent's session to continue instead of starting a new one.
    pub load: Option<String>,
    /// Stdio MCP servers given to the agent besides the chat's own.
    pub mcp_servers: Vec<crate::mcp::Server>,
    /// The display name for a custom command.
    pub name: Option<String>,
    /// The pi-family program a Pi chat starts, overriding its environment
    /// when set; a restore sets it from the record of the chat it continues.
    pub pi_program: Option<sheprd_chat_protocol::PiProgram>,
    /// Stop rather than start a new session when the agent cannot continue
    /// `load`, as `--resume` asks.
    pub require_load: bool,
    /// The thread the continued session belongs to, kept on as that thread
    /// rather than a new one.
    pub thread: Option<sheprd_chat_protocol::thread::ThreadId>,
}

impl Options {
    pub(crate) fn command(program: OsString, args: Vec<OsString>) -> Self {
        Self {
            adapter: false,
            agent: AgentChoice::Command { program, args },
            attach: true,
            brief_file: None,
            brief_from: None,
            choose: false,
            continuation: None,
            cwd: None,
            find_file: None,
            headless: false,
            load: None,
            mcp_servers: Vec::new(),
            name: None,
            pi_program: None,
            require_load: false,
            thread: None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AgentChoice {
    Builtin {
        agent: Agent,
        args: Vec<OsString>,
    },
    Command {
        program: OsString,
        args: Vec<OsString>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MirrorOptions {
    pub agent: TranscriptAgent,
    pub endpoint: Option<sheprd_chat_protocol::EndpointId>,
    pub pane: Option<String>,
    pub path: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct T3Options {
    pub endpoint: Option<sheprd_chat_protocol::EndpointId>,
    pub pane: Option<String>,
    /// The server's address; by default the one running on this computer.
    pub server: Option<String>,
    pub thread: T3Thread,
    /// The access token `sheprd-t3 pair` kept.
    pub token_file: PathBuf,
}

/// The thread `sheprd-acp t3` follows.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum T3Thread {
    /// One that exists, by id.
    Existing(String),
    /// One it starts first.
    New(sheprd_t3::launch::Request),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ObserveOptions {
    pub agent: TranscriptAgent,
    pub pane: Option<String>,
    pub pid: u32,
    pub session: String,
    /// The process's start time in clock ticks, which a reused PID lacks.
    pub started: u64,
}

pub(crate) const HELP: &str = "\
Runs an ACP agent in this terminal and shares the conversation with Sheprd.

Usage:
  sheprd-acp [OPTIONS] AGENT [-- AGENT_ARGS...]
  sheprd-acp [OPTIONS] -- COMMAND [ARGS...]
  sheprd-acp connect ID   Attach stdin and stdout to the running chat ID
                         (Sheprd runs this over SSH for remote chats)
  sheprd-acp multiplex    Carry many chats' connections over stdin and stdout
                         at once (Sheprd runs this over one SSH channel)
  sheprd-acp display list [--json]
                        List this host's desktop displays and ADB Android devices.
  sheprd-acp display stream --target host[:ID]|android:SERIAL [--width W] [--quality Q] [--fps F]
                        Push SHFM JPEG frames on stdout and read SHCF control on stdin.
  sheprd-acp display frame --target host[:ID]|android:SERIAL [--width W] [--quality Q] [--since HASH]
                        Capture one conditional scaled JPEG frame as JSON.
  sheprd-acp agents [--json]
                         List the agents installed here (one per line, or JSON
                         with cached models, thinking levels, modes, and picks)
  sheprd-acp restore ID   Resume this kept Herdr 2 terminal's exact chat
                         (run at its shell prompt after unexpected loss)
  sheprd-acp session-report AGENT
                        Report bounded session JSON from stdin for HC_TERMINAL_ID.
  sheprd-acp session-install claude|codex|copilot|opencode|pi|omp|letta [--locks]
                        Explicitly install this host's session reporter (Linux/macOS).
  sheprd-acp session-discover TERMINAL AGENT
                        Print the local terminal's verified session binding as JSON.
  sheprd-acp session-convert TERMINAL AGENT
                        Move an idle local agent into a chat; print its endpoint.
  sheprd-acp observe codex|claude SESSION_ID PID START_TICKS [--pane ID]
                        Render the existing Linux agent over stdin/stdout.
                        Starts no agent; input stays in its original terminal.
  sheprd-acp traces index [--json]
                        Index this host's Claude Code, Codex, Pi and omp sessions,
                        reading only what changed; secrets are redacted.
  sheprd-acp traces watch [--json]
                        Index, then keep indexing as agents write; print each
                        changed session (JSON lines with --json) until stopped.
  sheprd-acp traces list [--agent AGENT] [--limit N] [--json]
                        The most recently updated indexed sessions.
  sheprd-acp traces overlap [--days N] [--agent NAME] [--host ID] [--at UNIX_MS] [--json]
                        Recent count and daily peaks, or active sessions at an instant.
  sheprd-acp traces activity [--days N] [--json]
                        Sessions and messages per day and agent.
  sheprd-acp traces usage [--range 24h|7d|30d|90d] [--host ID] [--card FILE]
                         [--design classic|receipt] [--json]
                        Tokens and estimated API cost by agent, model, machine,
                        and project, with the previous range for comparison;
                        --card writes the cost card as a PNG in --design's look.
  sheprd-acp traces credit [--days N] [--factors] [--json]
                        What the credit ledger kept: each plan limit window's
                        reads and each chat prompt's model and thinking level;
                        --factors prints what each model and thinking level
                        costs in plan credit, learned from the last 14 days.
  sheprd-acp traces habits [--range 7d|30d|90d|365d] [--host ID] [--card FILE]
                         [--design classic|receipt|story|grid] [--json]
                        Your prompts, estimated hours, streaks, and the app's
                        own counts, from every session the index holds; --card
                        writes the share card as a PNG in --design's look.
  sheprd-acp traces peers [--json]
                        Last acknowledged replication progress for each host route.
  sheprd-acp traces exchange
                        One bounded replication request on stdin and reply on stdout;
                        used by connected Sheprd hosts over authenticated transport.
  sheprd-acp library export [--after N] [--replica ID]
                        One page of what this host's chats sent, as JSON; used by
                        connected Sheprd hosts over authenticated transport.
  sheprd-acp library fetch ITEM
                        Write an item's kept copy to stdout.
  sheprd-acp library purge --before UNIX_MS [--dry-run]
                        Remove the kept copies of what was sent before a time,
                        or count them; their captions and thumbnails stay.
  sheprd-acp thread-mcp --thread ID
                        Serve thread ID's conversation to its agent over MCP
                        on stdin/stdout, read-only (chats start it themselves).
  sheprd-acp steer-pop [--format antigravity|claude|copilot|gemini|plain] [--endpoint ID] [--session-id ID]
                        Pop pending steered prompts from SHEPRD_CHAT_ENDPOINT
                        for the active agent session and print hook output.
  sheprd-acp steer-install [--uninstall] antigravity|claude|copilot|gemini
                        Explicitly install (or remove) this host's hook for
                        mid-turn steering without cancelling the running turn.
  sheprd-acp mirror codex|claude FILE [--pane ID] [--endpoint ID]
                        Watch an existing JSONL transcript, read-only; starts
                        no agent and changes no Herdr pane metadata. Prints
                        its endpoint ID once ready. Stop with Ctrl+C.
  sheprd-acp t3 THREAD|--new --token-file FILE [--server URL] [--pane ID]
                [--endpoint ID]
                        Follow a T3 Code thread live and pass on its chat's
                        prompts, answers, stops, and model changes, with the
                        token `sheprd-t3 pair` kept in FILE; starts no agent.
                        Prints its endpoint ID once ready. Stop with Ctrl+C.
                        With --new, first start a thread in a checkout, as
                        `sheprd-t3 new` does: [--cwd PATH] [--prompt TEXT]
                        [--title TEXT] [--provider ID] [--model SLUG]
                        [--mode MODE] [--plan] [--base REF [--branch NAME]].

Agents:
  antigravity agy acp
  claude     claude itself, or with --acp claude-agent-acp
             (or npx @agentclientprotocol/claude-agent-acp)
  codex      codex app-server, or with --acp codex-acp
             (or npx @agentclientprotocol/codex-acp)
  copilot    copilot --acp
  gemini     gemini --acp
  kimi       kimi acp
  muse       muse acp
  opencode   opencode acp
  pi         pi-family --mode rpc: the one SHEPRD_PI_PROGRAM names
             (Sheprd's Settings > Chat > Pi program picks it, default
             pi), else the first of pi, pi-bolt, pig installed; with
             --acp pi-acp (or npx pi-acp)

Options:
  --acp          Use the agent's ACP adapter, not the agent itself
                 (also HERDR_ACP_ADAPTER=1)
  --choose       Let clients switch to another installed agent whenever
                 the agent is idle (default for built-in agents; Ctrl+O here)
  --cwd DIR      Run the session in DIR instead of the current directory
  --load ID      Continue the agent's session ID instead of starting a new one
  --resume ID    Continue session ID, and stop rather than start a new one
                 when the agent cannot (Sheprd restores chats with it)
  --continuation ID  Start from a private one-use context prepared by Sheprd
  --thread ID    Keep the continued session in thread ID, its transcript
                 and agents, rather than a new thread
  --name NAME    The name to show for a custom command
  --mcp-server JSON
                 Also give the agent this stdio MCP server, as ACP's
                 McpServerStdio: {\"name\": NAME, \"command\": PATH,
                 \"args\": [..], \"env\": [{\"name\": VAR, \"value\": TEXT}]}.
                 Repeatable; ACP agents get it in their sessions, Claude
                 and Codex on their command lines, Pi not at all
  --brief-file FILE
                 Send FILE's text as the first prompt, marked as another
                 agent's brief, then remove FILE (sheprd chat new --prompt)
  --brief-from AGENT
                 The agent that wrote the brief
  --find-file FILE
                 Look for what a search in FILE did not find, then remove
                 FILE; the chat ends by itself after 30 idle minutes
  --headless     Draw nothing; clients such as Sheprd drive the session
  --no-attach    Do not listen for Sheprd
  -h, --help     Show this help
  -V, --version  Show the version

Keys:
  Enter          Send the prompt, or queue it while the agent works
  Alt+Enter      New line
  Esc            Cancel the running turn
  /              Complete the agent's commands: Tab takes one, Up/Down choose
  Up/Down        Recall earlier prompts from an empty prompt
  Shift+Tab      Next session mode
  Ctrl+O         Settings: agent (built-in agents), model, thinking level,
                 mode (Left/Right change)
  PgUp/PgDn, mouse wheel  Scroll the transcript
  Ctrl+D         Quit when the prompt is empty
";

pub(crate) fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Parsed, Error> {
    let mut args = args.into_iter().peekable();
    // A subcommand word is consumed before its own arguments are parsed.
    match args.peek().and_then(|arg| arg.to_str()) {
        Some("session-report" | "session-discover" | "session-convert" | "session-install") => {
            return session_helpers::parse(args);
        }
        #[cfg(feature = "integration-test")]
        Some("mockup" | "mockup-serve") => {
            let serve = args.next().is_some_and(|arg| arg == "mockup-serve");
            let headless = !serve && args.next_if(|arg| arg == "--headless").is_some();
            let file = args.next().ok_or(Error::MissingValue("mockup FILE"))?;
            if file == "--help" || file == "-h" {
                return Ok(Parsed::Help);
            }
            if let Some(extra) = args.next() {
                return Err(Error::UnknownOption(extra));
            }
            return Ok(if serve {
                Parsed::MockupServe(file.into())
            } else {
                Parsed::Mockup {
                    file: file.into(),
                    headless,
                }
            });
        }
        Some("display") => {
            args.next();
            return display::parse(args);
        }
        Some("agents") => {
            args.next();
            let mut json = false;
            for arg in args {
                match arg.to_str() {
                    Some("--json") => json = true,
                    Some("-h" | "--help") => return Ok(Parsed::Help),
                    _ => return Err(Error::UnknownOption(arg)),
                }
            }
            return Ok(Parsed::Agents { json });
        }
        Some("multiplex") => {
            args.next();
            return match args.next() {
                Some(extra) => Err(Error::UnknownOption(extra)),
                None => Ok(Parsed::Multiplex),
            };
        }
        Some("connect" | "restore") => {
            let restoring = args.next().is_some_and(|arg| arg == "restore");
            let id = utf8(args.next(), "connect").map_err(|_| Error::MissingEndpoint)?;
            if let Some(extra) = args.next() {
                return Err(Error::UnknownOption(extra));
            }
            return id
                .parse()
                .map(|id| {
                    if restoring {
                        Parsed::Restore(id)
                    } else {
                        Parsed::Connect(id)
                    }
                })
                .map_err(|_| Error::InvalidEndpoint(id));
        }
        Some("t3") => {
            args.next();
            return t3(args);
        }
        Some("mirror") => {
            args.next();
            return mirror(args);
        }
        Some("library") => {
            args.next();
            return library::parse(args);
        }
        Some("traces") => {
            args.next();
            return traces::parse(args);
        }
        Some(crate::thread_mcp::COMMAND) => {
            args.next();
            return crate::thread_mcp::parse(args).map(Parsed::ThreadMcp);
        }
        Some(crate::rail_mcp::COMMAND) => {
            args.next();
            return crate::rail_mcp::parse(args).map(Parsed::RailMcp);
        }
        Some(crate::steer_hook::POP_COMMAND) => {
            args.next();
            return crate::steer_hook::parse_pop(args);
        }
        Some(crate::steer_hook::INSTALL_COMMAND) => {
            args.next();
            return crate::steer_hook::parse_install(args);
        }
        Some("observe") => {
            args.next();
            return observe(args);
        }
        _ => {}
    }
    let mut options = Options::command(OsString::new(), Vec::new());
    let mut agent = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => return Ok(Parsed::Help),
            Some("-V" | "--version") => return Ok(Parsed::Version),
            Some("--acp") => options.adapter = true,
            Some("--choose") => options.choose = true,
            Some("--headless") => options.headless = true,
            Some("--no-attach") => options.attach = false,
            Some("--cwd") => {
                options.cwd = Some(args.next().ok_or(Error::MissingValue("--cwd"))?.into());
            }
            Some("--load") => options.load = Some(utf8(args.next(), "--load")?),
            Some("--resume") => {
                options.load = Some(utf8(args.next(), "--resume")?);
                options.require_load = true;
            }
            Some("--name") => options.name = Some(utf8(args.next(), "--name")?),
            Some("--mcp-server") => {
                let server = crate::mcp::Server::parse(&utf8(args.next(), "--mcp-server")?)?;
                if options
                    .mcp_servers
                    .iter()
                    .any(|given| given.name == server.name)
                {
                    return Err(Error::DuplicateMcpServer(server.name));
                }
                options.mcp_servers.push(server);
            }
            Some("--continuation") => {
                let id = utf8(args.next(), "--continuation")?;
                options.continuation = Some(id.parse().map_err(|_| Error::InvalidThread(id))?);
            }
            Some("--thread") => {
                let id = utf8(args.next(), "--thread")?;
                options.thread = Some(id.parse().map_err(|_| Error::InvalidThread(id))?);
            }
            Some("--brief-file") => {
                options.brief_file = Some(
                    args.next()
                        .ok_or(Error::MissingValue("--brief-file"))?
                        .into(),
                );
            }
            Some("--find-file") => {
                options.find_file = Some(
                    args.next()
                        .ok_or(Error::MissingValue("--find-file"))?
                        .into(),
                );
            }
            Some("--brief-from") => {
                let name = utf8(args.next(), "--brief-from")?;
                options.brief_from = Some(name.parse().map_err(|_| Error::UnknownAgent(name))?);
            }
            Some("--") => {
                let rest: Vec<OsString> = args.by_ref().collect();
                options.agent = match agent {
                    Some(agent) => AgentChoice::Builtin { agent, args: rest },
                    None => {
                        let mut rest = rest.into_iter();
                        let program = rest.next().ok_or(Error::EmptyCommand)?;
                        AgentChoice::Command {
                            program,
                            args: rest.collect(),
                        }
                    }
                };
                return choosable(options);
            }
            Some(name) if !name.starts_with('-') && agent.is_none() => {
                agent = Some(
                    name.parse::<Agent>()
                        .map_err(|_| Error::UnknownAgent(name.to_owned()))?,
                );
            }
            _ => return Err(Error::UnknownOption(arg)),
        }
    }
    let agent = agent.ok_or(Error::MissingAgent)?;
    options.agent = AgentChoice::Builtin {
        agent,
        args: Vec::new(),
    };
    choosable(options)
}

/// `options`, with agent switching enabled for every built-in agent and
/// refused only for a custom command (`-- COMMAND`).
fn choosable(mut options: Options) -> Result<Parsed, Error> {
    if options.continuation.is_some()
        && (options.load.is_some()
            || options.thread.is_some()
            || options.brief_file.is_some()
            || options.find_file.is_some()
            || options.adapter
            || matches!(options.agent, AgentChoice::Command { .. }))
    {
        return Err(Error::Continuation);
    }
    if options.thread.is_some()
        && (options.load.is_none() || matches!(options.agent, AgentChoice::Command { .. }))
    {
        return Err(Error::ThreadWithoutLoad);
    }
    match &options.agent {
        AgentChoice::Builtin { .. } => options.choose = true,
        AgentChoice::Command { .. } if options.choose => return Err(Error::ChooseCommand),
        AgentChoice::Command { .. } => options.choose = false,
    }
    Ok(Parsed::Run(options))
}

/// A subcommand's arguments, or `None` when any of them asks for help.
fn unless_help(args: impl Iterator<Item = OsString>) -> Option<std::vec::IntoIter<OsString>> {
    let args: Vec<OsString> = args.collect();
    let help = args
        .iter()
        .any(|arg| matches!(arg.to_str(), Some("-h" | "--help")));
    (!help).then(|| args.into_iter())
}

/// The agent whose native transcript `mirror` or `observe` reads.
fn transcript_agent(name: Option<&OsStr>) -> Result<TranscriptAgent, Error> {
    name.and_then(OsStr::to_str)
        .and_then(|name| name.parse::<Agent>().ok())
        .and_then(|agent| TranscriptAgent::try_from(agent).ok())
        .ok_or(Error::TranscriptAgent)
}

fn mirror(args: impl Iterator<Item = OsString>) -> Result<Parsed, Error> {
    let Some(mut args) = unless_help(args) else {
        return Ok(Parsed::Help);
    };
    let agent = transcript_agent(args.next().as_deref())?;
    let path = args.next().ok_or(Error::MissingValue("mirror FILE"))?;
    let mut options = MirrorOptions {
        agent,
        endpoint: None,
        pane: None,
        path: path.into(),
    };
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--pane") => options.pane = Some(utf8(args.next(), "--pane")?),
            Some("--endpoint") => {
                let id = utf8(args.next(), "--endpoint")?;
                options.endpoint = Some(id.parse().map_err(|_| Error::InvalidEndpoint(id))?);
            }
            _ => return Err(Error::UnknownOption(arg)),
        }
    }
    Ok(Parsed::Mirror(options))
}

fn t3(args: impl Iterator<Item = OsString>) -> Result<Parsed, Error> {
    let Some(mut args) = unless_help(args) else {
        return Ok(Parsed::Help);
    };
    let first = utf8(args.next(), "t3 THREAD")?;
    let mut new = (first == "--new").then(|| sheprd_t3::launch::Request {
        cwd: PathBuf::from("."),
        ..sheprd_t3::launch::Request::default()
    });
    let mut base = None;
    let mut branch = None;
    let mut endpoint = None;
    let mut pane = None;
    let mut server = None;
    let mut token_file = None;
    while let Some(arg) = args.next() {
        if let Some(new) = &mut new {
            match arg.to_str() {
                Some("--cwd") => {
                    new.cwd = PathBuf::from(args.next().ok_or(Error::MissingValue("--cwd"))?);
                    continue;
                }
                Some("--prompt") => {
                    new.prompt = Some(utf8(args.next(), "--prompt")?);
                    continue;
                }
                Some("--provider") => {
                    new.provider = Some(utf8(args.next(), "--provider")?);
                    continue;
                }
                Some("--model") => {
                    new.model = Some(utf8(args.next(), "--model")?);
                    continue;
                }
                Some("--title") => {
                    new.title = Some(utf8(args.next(), "--title")?);
                    continue;
                }
                Some("--mode") => {
                    new.runtime_mode = utf8(args.next(), "--mode")?.parse()?;
                    continue;
                }
                Some("--plan") => {
                    new.interaction_mode = sheprd_t3::launch::InteractionMode::Plan;
                    continue;
                }
                Some("--base") => {
                    base = Some(utf8(args.next(), "--base")?);
                    continue;
                }
                Some("--branch") => {
                    branch = Some(utf8(args.next(), "--branch")?);
                    continue;
                }
                _ => {}
            }
        }
        match arg.to_str() {
            Some("--pane") => pane = Some(utf8(args.next(), "--pane")?),
            Some("--server") => server = Some(utf8(args.next(), "--server")?),
            Some("--token-file") => {
                token_file = Some(PathBuf::from(
                    args.next().ok_or(Error::MissingValue("--token-file"))?,
                ));
            }
            Some("--endpoint") => {
                let id = utf8(args.next(), "--endpoint")?;
                endpoint = Some(id.parse().map_err(|_| Error::InvalidEndpoint(id))?);
            }
            _ => return Err(Error::UnknownOption(arg)),
        }
    }
    let thread = match new {
        Some(mut new) => {
            new.worktree = match (base, branch) {
                (Some(base), branch) => Some(sheprd_t3::launch::NewWorktree { base, branch }),
                (None, Some(_)) => return Err(Error::BranchWithoutBase),
                (None, None) => None,
            };
            T3Thread::New(new)
        }
        None => T3Thread::Existing(first),
    };
    Ok(Parsed::T3(T3Options {
        endpoint,
        pane,
        server,
        thread,
        token_file: token_file.ok_or(Error::MissingValue("--token-file"))?,
    }))
}

fn observe(args: impl Iterator<Item = OsString>) -> Result<Parsed, Error> {
    let Some(mut args) = unless_help(args) else {
        return Ok(Parsed::Help);
    };
    let agent = transcript_agent(args.next().as_deref())?;
    let session = utf8(args.next(), "observe SESSION_ID")?;
    uuid::Uuid::parse_str(&session).map_err(|_| Error::ObserveIdentity)?;
    let pid = utf8(args.next(), "observe PID")?
        .parse::<NonZeroU32>()
        .map_err(|_| Error::ObserveIdentity)?
        .get();
    let started = utf8(args.next(), "observe START_TICKS")?
        .parse::<NonZeroU64>()
        .map_err(|_| Error::ObserveIdentity)?
        .get();
    let mut pane = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--pane") => pane = Some(utf8(args.next(), "--pane")?),
            _ => return Err(Error::UnknownOption(arg)),
        }
    }
    Ok(Parsed::Observe(ObserveOptions {
        agent,
        pane,
        pid,
        session,
        started,
    }))
}

fn utf8(value: Option<OsString>, option: &'static str) -> Result<String, Error> {
    value
        .ok_or(Error::MissingValue(option))?
        .into_string()
        .map_err(|_| Error::NotUtf8(option))
}

#[cfg(test)]
mod tests;

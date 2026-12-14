//! Demo mode (`docs/demo-mode-plan.md`). `sheprd --demo` starts a second
//! app in a profile of its own, under this user's state directory, and
//! exits. That app's environment names only the profile: its home, config,
//! state, and the herdr-core socket, where a made-up core
//! (`sheprd_demo::Server`) answers, and a Herdr 1 socket that does not exist.
//! It reads no login shell, never touches the keyring, and starts no daemon,
//! so the person's own sessions, sign-ins, and settings are out of its reach;
//! what its requests would have done goes to the profile's `journal.jsonl`.
//! `sheprd demo` lists, stops, and reads demos from outside.
#![forbid(unsafe_code)]
// The demo launches on Unix only (`Error::Unsupported` elsewhere), so on
// Windows its profile and launcher go unused.
#![cfg_attr(not(unix), allow(dead_code, unused_imports))]
// i18n: migrated

pub(crate) mod automations;
mod error;
pub(crate) mod journal_tab;
pub(crate) mod phone;
mod profile;
mod seed;
pub(crate) mod ui;
mod window;

pub(crate) use error::Error;
pub(crate) use profile::{Profile, launch, launch_with, profiles, resolve_explicit_profile};

use std::{ffi::OsString, path::PathBuf, process::ExitCode, sync::OnceLock};

/// The first argument that asks for the demo.
pub(crate) const FLAG: &str = "--demo";
/// The demo's own icon, violet like its banner, for the Dock and About.
const ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/sheprd-demo-1024.png"); // i18n: data
#[cfg(target_os = "macos")]
const ICON_ICNS: &[u8] = include_bytes!("../../../assets/icons/Sheprd-demo.icns"); // i18n: data
#[cfg(not(target_os = "macos"))]
const ICON_ICNS: &[u8] = &[];

/// What the demo app keeps running while it is open: a made-up core for
/// each scene, the first this computer's.
struct Active {
    profile: Profile,
    options: sheprd_demo::LaunchOptions,
    servers: Vec<(sheprd_demo::Scene, sheprd_demo::Server)>,
}

static ACTIVE: OnceLock<Active> = OnceLock::new();

/// The preset the demo app opened with; `None` outside the demo.
pub(crate) fn preset() -> Option<sheprd_demo::Preset> {
    ACTIVE.get().map(|active| active.options.preset)
}

/// Full launch options the demo app opened with; `None` outside the demo.
pub(crate) fn launch_options() -> Option<&'static sheprd_demo::LaunchOptions> {
    ACTIVE.get().map(|active| &active.options)
}

/// Whether this demo was started with `--bare` (banner hidden for captures).
pub(crate) fn bare() -> bool {
    ACTIVE.get().is_some_and(|active| active.options.bare)
}

/// Maximum simulation ticks accepted by a single `demo tick` request.
pub(crate) const MAX_TICK_STEPS: u32 = 10_000;

/// Advances all demo servers by `steps` ticks (clamped to `1..=MAX_TICK_STEPS`);
/// returns the local server's cumulative tick count.
pub(crate) fn tick(steps: u32) -> u64 {
    let steps = steps.clamp(1, MAX_TICK_STEPS);
    let Some(active) = ACTIVE.get() else {
        return 0;
    };
    let mut local_ticks = 0;
    for (index, (_, server)) in active.servers.iter().enumerate() {
        let t = server.tick(steps);
        if index == 0 {
            local_ticks = t;
        }
    }
    local_ticks
}

/// Forces matching agents across all demo servers into `state`.
pub(crate) fn set_agent_state(agent: &str, state: sheprd_demo::AgentState) -> usize {
    let Some(active) = ACTIVE.get() else {
        return 0;
    };
    active
        .servers
        .iter()
        .map(|(_, server)| server.set_agent_state(agent, state))
        .sum()
}

/// Aggregated runtime metrics across all demo servers for `sheprd demo stats`.
pub(crate) fn stats() -> Option<sheprd_control_protocol::protocol::demo::DemoStats> {
    let active = ACTIVE.get()?;
    let mut terminals = 0;
    let mut agents = 0;
    let mut chats = 0;
    let mut streams_in_flight = 0;
    let mut ticks = 0;
    let mut events_sent = 0;
    let mut events_missed = 0;
    for (index, (_, server)) in active.servers.iter().enumerate() {
        let s = server.stats();
        terminals += s.terminals;
        agents += s.agents;
        chats += s.chats;
        streams_in_flight += s.streams_in_flight;
        if index == 0 {
            ticks = s.ticks;
        }
        events_sent += s.events_sent;
        events_missed += s.events_missed;
    }
    let journal_entries = active
        .servers
        .first()
        .map_or(0, |(_, s)| s.journal().deliveries().len());
    Some(sheprd_control_protocol::protocol::demo::DemoStats {
        preset: active.options.preset.name().to_owned(),
        scenario: active.options.scenario.clone(),
        clock: active.options.clock.name().to_owned(),
        bare: active.options.bare,
        seed: active.options.seed,
        hosts: active.servers.len(),
        terminals,
        agents,
        chats,
        streams_in_flight,
        ticks,
        events_sent,
        events_missed,
        journal_entries,
    })
}

/// Whether this process is the demo app.
pub(crate) fn active() -> bool {
    ACTIVE.get().is_some()
}

/// The demo app's own profile; `None` outside the demo.
pub(crate) fn current() -> Option<&'static Profile> {
    ACTIVE.get().map(|active| &active.profile)
}

/// The demo's shared journal; `None` outside the demo.
pub(crate) fn journal() -> Option<sheprd_demo::Journal> {
    ACTIVE
        .get()
        .and_then(|active| active.servers.first())
        .map(|(_, server)| server.journal().clone())
}

/// Records in the demo's journal what an action of the app's own would
/// have done, such as stopping a process; nothing outside the demo.
pub(crate) fn record(effect: sheprd_demo::Effect, detail: String) {
    if let Some((scene, server)) = ACTIVE.get().and_then(|active| active.servers.first()) {
        server.journal().record(effect, scene.host(), None, detail);
    }
}

/// The demo's other hosts, by name, in the order the device list shows
/// them; none outside the demo.
pub(crate) fn remote_hosts() -> Vec<&'static str> {
    ACTIVE.get().map_or_else(Vec::new, |active| {
        active
            .servers
            .iter()
            .skip(1)
            .map(|(scene, _)| scene.host())
            .collect()
    })
}

/// A new connection to the demo host `host`'s core, served in this
/// process. Blocking only briefly: it makes a socket pair.
#[cfg(unix)]
pub(crate) fn connect(host: &str) -> Result<sheprd_client::Stream, Error> {
    let active = ACTIVE.get().ok_or(Error::NotRunning)?;
    let (_, server) = active
        .servers
        .iter()
        .find(|(scene, _)| scene.host() == host)
        .ok_or(Error::NotRunning)?;
    Ok(server.connect()?)
}

#[cfg(not(unix))]
pub(crate) fn connect(_host: &str) -> Result<sheprd_client::Stream, Error> {
    Err(Error::Unsupported)
}

/// Where demo profiles are kept: beside the demo app's own profile inside
/// it; else `SHEPRD_DEMO_HOME`, which tests set; else under this user's
/// state directory when its sockets fit there, and a private folder in
/// `/tmp` when they would not.
pub(crate) fn home() -> Result<PathBuf, Error> {
    if let Some(parent) = current().and_then(|profile| profile.root().parent()) {
        return Ok(parent.to_owned());
    }
    if let Some(home) = std::env::var_os(profile::HOME_VARIABLE).filter(|home| !home.is_empty()) {
        return Ok(PathBuf::from(home));
    }
    let state = sheprd_client::local_path::state_dir().ok_or(Error::NoState)?;
    profile::home_in(state.join("demo"))
}

/// Handles `--demo` before anything else reads the environment: the
/// launcher starts the demo app and returns its exit status; the demo app
/// starts its core and returns `None` to open its window. The demo app is
/// started without arguments, in its profile's environment. Otherwise
/// this does nothing.
pub(crate) fn enter(args: &mut Vec<OsString>) -> Option<ExitCode> {
    if args.first().is_some_and(|arg| arg == FLAG) {
        args.remove(0);
    } else if !args.is_empty() || std::env::var_os(profile::VARIABLE).is_none() {
        return None;
    }
    // Otherwise this is the demo app its launcher started, which it starts
    // without arguments: the Luau window's Moonframe reads the process's own
    // and refuses any it does not know, `--demo` included.
    let (launch_opts, phone, explicit_profile) = match options(args) {
        Ok(parsed) => parsed,
        Err(word) => {
            eprintln!(
                // i18n: data
                "sheprd --demo: {word:?} is not --preset, --scenario, --seed, --hosts, --agents, --tps, --clock, --bare, --profile, --phone, or --lan"
            );
            return Some(ExitCode::from(2));
        }
    };
    let result = match std::env::var_os(profile::VARIABLE) {
        None => home()
            .and_then(|home| launch_with(&home, &launch_opts, phone, explicit_profile))
            .map(|profile| {
                // i18n: data
                println!("Started the Sheprd demo in {}", profile.root().display());
                if profile.phone() == Some(phone::Reach::Network) {
                    eprintln!("{}", phone::LAN_WARNING);
                }
                Some(ExitCode::SUCCESS)
            }),
        Some(root) => start(Profile::new(PathBuf::from(root))).map(|()| None),
    };
    result.unwrap_or_else(|error| {
        // i18n: data
        eprintln!("sheprd --demo: {error}");
        Some(ExitCode::FAILURE)
    })
}

/// The launcher's options at the head of `args`, taken from them.
fn options(
    args: &mut Vec<OsString>,
) -> Result<
    (
        sheprd_demo::LaunchOptions,
        Option<phone::Reach>,
        Option<PathBuf>,
    ),
    String,
> {
    let mut opts = sheprd_demo::LaunchOptions::default();
    let (mut phone, mut lan) = (false, false);
    let mut explicit_profile = None;
    let take_next = |args: &mut Vec<OsString>| -> String {
        if args.is_empty() {
            String::new()
        } else {
            args.remove(0).to_string_lossy().into_owned()
        }
    };
    while let Some(word) = args.first().map(|arg| arg.to_string_lossy().into_owned()) {
        match word.as_str() {
            "--preset" => {
                args.remove(0);
                let name = take_next(args);
                opts.preset = sheprd_demo::Preset::parse(&name).ok_or(name)?;
            }
            "--scenario" => {
                args.remove(0);
                let name = take_next(args);
                if name.is_empty() {
                    return Err("--scenario".to_owned());
                }
                opts.scenario = Some(name);
            }
            "--seed" => {
                args.remove(0);
                let raw = take_next(args);
                opts.seed = raw.parse().map_err(|_| raw)?;
                opts.seed_explicit = true;
            }
            "--hosts" => {
                args.remove(0);
                let raw = take_next(args);
                let n: usize = raw.parse().map_err(|_| raw.clone())?;
                if n == 0 || n > 32 {
                    return Err(raw);
                }
                opts.hosts = Some(n);
            }
            "--agents" => {
                args.remove(0);
                let raw = take_next(args);
                let n: usize = raw.parse().map_err(|_| raw.clone())?;
                if n == 0 || n > 500 {
                    return Err(raw);
                }
                opts.agents = Some(n);
            }
            "--tps" => {
                args.remove(0);
                let raw = take_next(args);
                let n: u32 = raw.parse().map_err(|_| raw.clone())?;
                if n == 0 || n > 2000 {
                    return Err(raw);
                }
                opts.tps = Some(n);
            }
            "--clock" => {
                args.remove(0);
                let raw = take_next(args);
                opts.clock = sheprd_demo::ClockMode::parse(&raw).ok_or(raw)?;
            }
            "--bare" => {
                args.remove(0);
                opts.bare = true;
            }
            "--profile" => {
                args.remove(0);
                let raw = take_next(args);
                if raw.is_empty() {
                    return Err("--profile".to_owned());
                }
                explicit_profile = Some(PathBuf::from(raw));
            }
            "--phone" => {
                args.remove(0);
                phone = true;
            }
            "--lan" => {
                args.remove(0);
                lan = true;
            }
            _ => break,
        }
    }
    let reach = match (phone || lan, lan) {
        (false, _) => None,
        (true, false) => Some(phone::Reach::ThisComputer),
        (true, true) => Some(phone::Reach::Network),
    };
    Ok((opts, reach, explicit_profile))
}

/// Inside the demo app: seals it off and starts its core.
fn start(profile: Profile) -> Result<(), Error> {
    // The core replaces a socket file at its path, so it must be the
    // profile's own, never one the person's environment named.
    let socket = profile.core_socket();
    if !profile.root().is_absolute()
        || !profile.projects().is_dir()
        || std::env::var_os("HC_SOCKET").as_deref() != Some(socket.as_os_str())
    {
        return Err(Error::Profile(profile.root().to_owned()));
    }
    sheprd_client::login_env::isolate();
    sheprd_credentials::seal_keyring();
    sheprd_usage::demo_only();
    // No feature may run Git, SSH, a shell, or an agent here: only this
    // executable, for Start Over, and the phone daemon a `--phone` demo runs.
    let mut allowed: Vec<PathBuf> = std::env::current_exe().into_iter().collect();
    if profile.phone().is_some() {
        allowed.extend(crate::bundled::locate("sheprd-remote-control"));
    }
    sheprd_client::seal_commands(allowed);
    crate::app_icon::set_host(ICON_PNG, ICON_ICNS);
    let journal = sheprd_demo::Journal::to_file(&profile.journal())?;
    let resolved = sheprd_demo::Preset::resolve(&profile.options())?;
    let options = resolved.options;
    let failing_pr_checks = resolved.failing_pr_checks;
    let mut servers = Vec::new();
    for scene in resolved.scenes {
        // Chats listen where the app looks for this computer's; another
        // host's agents stay in their terminals.
        let chats = servers
            .is_empty()
            .then(sheprd_chat_protocol::endpoint_dir)
            .flatten();
        let host = sheprd_demo::Host {
            name: scene.host().to_owned(),
            scene: scene.clone(),
            projects: profile.projects().join(scene.host()),
            chats,
        };
        let server = sheprd_demo::Server::new_with_options(&host, journal.clone(), &options)?;
        // This computer's core is found at its socket, as a real one is.
        if servers.is_empty() {
            server.listen(&socket)?;
        }
        servers.push((scene, server));
    }
    // Tells `sheprd demo status` and the opt-in demo check which process
    // to look at.
    std::fs::write(profile.root().join("pid"), std::process::id().to_string())?;
    if let Some((scene, _)) = servers.first() {
        let local_projects = scene.projects();
        seed::install(
            &profile,
            scene.host(),
            &local_projects,
            &journal,
            failing_pr_checks,
        );
    }
    phone::start(&profile)?;
    let _ = ACTIVE.set(Active {
        profile,
        options,
        servers,
    });
    Ok(())
}

#[cfg(test)]
mod tests;

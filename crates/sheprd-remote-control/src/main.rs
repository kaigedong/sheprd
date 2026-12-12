//! `sheprd-remote-control serve`: the remote control daemon. Sheprd installs it as
//! a user service when Remote control is on; see `--help`.
// On Windows the logon task would otherwise open a console window for the
// life of the daemon. The cost: `--help` and errors print nowhere there.
#![cfg_attr(windows, windows_subsystem = "windows")]

use sheprd_remote_control::{
    app::{
        enroll, favorites, presence, pull_requests, push_status, read, relay_enroll, relay_info,
        share, shortcuts, tags,
    },
    control::{self, DeviceId},
    desktop, fleet,
    server::{self, FleetAction, Invocation},
    shared_relays, sharing, signing,
};
use std::{io::Read, path::PathBuf, process::ExitCode, time::Duration};

/// The largest `enroll` request read: a key and names, or, from an older
/// Sheprd, those and its APNs files, which are ignored.
const MAX_INPUT: u64 = 64 * 1024;
/// How long Tokio waits for leftover blocking tasks when the daemon exits so
/// a wedged blocking call cannot prevent a restart.
const RUNTIME_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

fn main() -> ExitCode {
    let options = match server::parse(std::env::args_os()) {
        Ok(Invocation::Serve(options)) => *options,
        Ok(Invocation::Enroll { state_dir }) => return host(state_dir, run_enroll),
        Ok(Invocation::Call { name }) => return call(&name),
        Ok(Invocation::RelayEnroll { state_dir }) => {
            return host(state_dir, |state_dir| {
                let mut text = String::new();
                std::io::stdin().take(MAX_INPUT).read_to_string(&mut text)?;
                let request = serde_json::from_str(&text).map_err(std::io::Error::from)?;
                print_json(&relay_enroll::relay_enroll(&request, state_dir))
            });
        }
        Ok(Invocation::PushStatus { state_dir }) => {
            // Nothing printed when no daemon answers: the caller reads that
            // as unknown, as it does an older build that refuses the verb.
            return host(state_dir, |state_dir| match push_status::read(state_dir) {
                Some(status) => print_json(&status),
                None => Ok(()),
            });
        }
        Ok(Invocation::PullRequests { state_dir }) => {
            // As `push-status`: nothing printed when no daemon answers.
            return host(state_dir, |state_dir| {
                match pull_requests::read(state_dir) {
                    Some(shown) => print_json(&shown),
                    None => Ok(()),
                }
            });
        }
        Ok(Invocation::RelayInfo { state_dir }) => {
            return host(state_dir, |state_dir| match relay_info::read(state_dir) {
                Some(report) => print_json(&report),
                None => Ok(()),
            });
        }
        Ok(Invocation::Share { state_dir }) => {
            return host(state_dir, |state_dir| {
                let mut text = String::new();
                std::io::stdin().take(MAX_INPUT).read_to_string(&mut text)?;
                let request = serde_json::from_str(&text).map_err(std::io::Error::from)?;
                match share::run(state_dir, request) {
                    Some(response) => print_json(&response),
                    None => Ok(()),
                }
            });
        }
        Ok(Invocation::ShareOpen) => return share_open(),
        Ok(Invocation::Presence {
            state_dir,
            device,
            near,
        }) => {
            return host(state_dir, |state_dir| {
                presence::set(state_dir, DeviceId(device), near)?;
                Ok(())
            });
        }
        Ok(Invocation::Revoke { state_dir, device }) => {
            return host(state_dir, |state_dir| {
                enroll::revoke(state_dir, DeviceId(device))?;
                Ok(())
            });
        }
        Ok(Invocation::Relays { state_dir, offer }) => {
            return host(state_dir, |state_dir| {
                let offer = read_offer(offer, MAX_INPUT)?;
                print_json(&relays(state_dir, offer)?)
            });
        }
        Ok(Invocation::Labels { command, json }) => {
            let Some(dir) = enroll::default_state_dir() else {
                return fail(&sheprd_remote_control::app::Error::NoStateDir);
            };
            return match command.run(&dir) {
                Ok(tags) if json => match print_json(&serde_json::json!({"tags":tags})) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => fail(&error),
                },
                Ok(tags) => {
                    for tag in tags {
                        println!("{tag}");
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => fail(&error),
            };
        }
        Ok(Invocation::Favorites { state_dir, offer }) => {
            return host(state_dir, |state_dir| {
                let change = read_offer(offer, MAX_INPUT)?;
                print_json(&favorites::exchange(state_dir, change)?)
            });
        }
        Ok(Invocation::Read { state_dir, offer }) => {
            return host(state_dir, |state_dir| {
                let change = read_offer(offer, MAX_INPUT)?;
                match read::exchange(state_dir, change)? {
                    Some(unread) => print_json(&unread),
                    None => Ok(()),
                }
            });
        }
        Ok(Invocation::Shortcuts { state_dir, offer }) => {
            return host(state_dir, |state_dir| {
                let limit = control::shortcuts::MAX_WIRE_BYTES as u64;
                let offer = read_offer(offer, limit)?;
                print_json(&shortcuts::exchange(state_dir, offer)?)
            });
        }
        Ok(Invocation::Tags { state_dir, offer }) => {
            return host(state_dir, |state_dir| {
                let offer = read_offer(offer, MAX_INPUT)?;
                print_json(&tags::exchange(state_dir, offer)?)
            });
        }
        Ok(Invocation::Fleet { state_dir, action }) => {
            return host(state_dir, |state_dir| match action {
                FleetAction::Apply => {
                    let limit = control::fleet::sync::MAX_REQUEST_BYTES as u64;
                    let mut text = String::new();
                    std::io::stdin().take(limit).read_to_string(&mut text)?;
                    let apply = serde_json::from_str(&text).map_err(std::io::Error::from)?;
                    print_json(&fleet::run_apply(state_dir, apply)?)
                }
                FleetAction::Bundle { fleet: id, auto } => {
                    let ask = if auto {
                        control::fleet::sync::Ask::AutoBundle { fleet: id }
                    } else {
                        control::fleet::sync::Ask::Bundle { fleet: id }
                    };
                    print_json(&fleet::run_ask(state_dir, ask)?)
                }
                FleetAction::Intro => print_json(&fleet::run_ask(
                    state_dir,
                    control::fleet::sync::Ask::Intro,
                )?),
                FleetAction::Status => print_json(&fleet::run_ask(
                    state_dir,
                    control::fleet::sync::Ask::Status,
                )?),
                FleetAction::Admit => {
                    let mut text = String::new();
                    std::io::stdin().take(MAX_INPUT).read_to_string(&mut text)?;
                    let admission: control::fleet::sync::Admission =
                        serde_json::from_str(&text).map_err(std::io::Error::from)?;
                    print_json(&fleet::run_admit(state_dir, admission)?)
                }
                FleetAction::Scrub => {
                    fleet::run_scrub(state_dir)?;
                    print_json(&serde_json::json!({ "scrubbed": true }))
                }
                FleetAction::Checkpoint => {
                    let pruned = fleet::run_checkpoint(state_dir)?;
                    print_json(&serde_json::json!({ "pruned": pruned }))
                }
            });
        }
        Ok(Invocation::DesktopPair {
            state_dir,
            name,
            link,
        }) => {
            return desktop::run_pair(state_dir.as_deref(), name, link);
        }
        Ok(Invocation::DesktopKeys { state_dir }) => {
            return desktop::run_keys(state_dir.as_deref());
        }
        Ok(Invocation::DesktopSave { state_dir }) => {
            return desktop::run_save(state_dir.as_deref());
        }
        Ok(Invocation::DesktopEnroll { state_dir }) => {
            return host(state_dir, run_desktop_enroll);
        }
        Ok(Invocation::RelayConnect { state_dir, host }) => {
            return desktop::run_connect(state_dir.as_deref(), &host);
        }
        Ok(Invocation::RelayBroker { state_dir }) => {
            return desktop::run_broker(state_dir.as_deref());
        }
        Ok(Invocation::SignGit(args)) => return signing::helper::run(&args),
        Ok(Invocation::SigningKey) => return signing::helper::print_key(),
        Ok(Invocation::Help) => {
            print!("{}", server::USAGE);
            return ExitCode::SUCCESS;
        }
        Ok(Invocation::Version) => {
            println!("sheprd-remote-control {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("herdr-remote: {error}\n\n{}", server::USAGE);
            return ExitCode::from(2);
        }
    };
    // Standard error is the service's log file (`daemon.log`).
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::INFO)
        .with_writer(std::io::stderr)
        .init();
    server::raise_nofile();
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("herdr-remote-control")
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("herdr-remote: could not start: {error}");
            return ExitCode::FAILURE;
        }
    };
    let result = runtime.block_on(server::run(options));
    runtime.shutdown_timeout(RUNTIME_SHUTDOWN_TIMEOUT);
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(&error),
    }
}

/// Runs `enroll` or `revoke` against `state_dir`, or the state directory
/// Sheprd on this computer would use.
fn host(
    state_dir: Option<PathBuf>,
    run: impl FnOnce(&std::path::Path) -> sheprd_remote_control::Result<()>,
) -> ExitCode {
    let Some(state_dir) = state_dir.or_else(enroll::default_state_dir) else {
        eprintln!("herdr-remote: this computer has no state directory; pass --state-dir");
        return ExitCode::from(2);
    };
    match run(&state_dir) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(&error),
    }
}

fn run_enroll(state_dir: &std::path::Path) -> sheprd_remote_control::Result<()> {
    let mut text = String::new();
    std::io::stdin().take(MAX_INPUT).read_to_string(&mut text)?;
    let input: enroll::Input = serde_json::from_str(&text).map_err(std::io::Error::from)?;
    let program = std::env::current_exe()?;
    let enrolled = enroll::enroll(&input, state_dir, program)?;
    println!(
        "{}",
        serde_json::to_string(&enrolled).map_err(std::io::Error::from)?
    );
    Ok(())
}

fn run_desktop_enroll(state_dir: &std::path::Path) -> sheprd_remote_control::Result<()> {
    let mut text = String::new();
    std::io::stdin().take(MAX_INPUT).read_to_string(&mut text)?;
    let input: control::desktop::DesktopEnroll =
        serde_json::from_str(&text).map_err(std::io::Error::from)?;
    let program = std::env::current_exe()?;
    let enrolled = enroll::enroll_desktop(&input, state_dir, program)?;
    print_json(&enrolled)
}

/// `relays`: shares `offer` with the daemon, or with no offer reads what it
/// listens on; either way, its own relays and the shared ones.
fn relays(
    state_dir: &std::path::Path,
    offer: Option<control::relays::Offer>,
) -> sheprd_remote_control::Result<serde_json::Value> {
    let relays = match offer {
        Some(offer) => shared_relays::share(state_dir, offer)?,
        None => shared_relays::listened(state_dir)?,
    };
    Ok(serde_json::json!({ "relays": relays }))
}

/// The offer on standard input, at most `limit` bytes, when `offer` asks
/// for one.
fn read_offer<T: serde::de::DeserializeOwned>(
    offer: bool,
    limit: u64,
) -> sheprd_remote_control::Result<Option<T>> {
    let offer = offer
        .then(|| {
            let mut text = String::new();
            std::io::stdin().take(limit).read_to_string(&mut text)?;
            serde_json::from_str(&text).map_err(std::io::Error::from)
        })
        .transpose()?;
    Ok(offer)
}

/// Prints what stands, as one line of JSON.
fn print_json(value: &impl serde::Serialize) -> sheprd_remote_control::Result<()> {
    println!(
        "{}",
        serde_json::to_string(value).map_err(std::io::Error::from)?
    );
    Ok(())
}

/// `share-open`: the link comes on stdin, as its fragment is the secret.
/// Failures print one line without the link or its causes, which could
/// quote it, and exit with the code the error names.
fn share_open() -> ExitCode {
    let opened = sharing::open::read_link(std::io::stdin().lock())
        .and_then(|link| sharing::open::run(&link));
    let error = match opened {
        Ok(opened) => match print_json(&opened) {
            Ok(()) => return ExitCode::SUCCESS,
            Err(error) => return fail(&error),
        },
        Err(error) => error,
    };
    eprintln!("herdr-remote: share-open: {error}");
    ExitCode::from(error.exit_code())
}

/// Prints `error` with its causes and fails.
fn fail(error: &dyn std::error::Error) -> ExitCode {
    let mut message = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        message.push_str(&format!(": {cause}"));
        source = cause.source();
    }
    eprintln!("herdr-remote: {message}");
    ExitCode::FAILURE
}

/// `call NAME`: one operation for a client's `Link`. The reply, an answer or
/// a refusal, is always printed; only a broken pipe fails the command.
fn call(name: &str) -> ExitCode {
    let mut request = Vec::new();
    if std::io::stdin()
        .take(sheprd_remote_control::ops::MAX_REQUEST)
        .read_to_end(&mut request)
        .is_err()
    {
        return ExitCode::FAILURE;
    }
    let reply = sheprd_remote_control::ops::call(name, &request);
    match std::io::Write::write_all(&mut std::io::stdout().lock(), &reply) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

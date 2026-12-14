//! The control endpoint Sheprd talks to: one request per connection,
//! answered from the daemon's state. A blocking thread accepts and each
//! connection gets its own, bounded by a deadline on the request.

use crate::{
    control::{self, DeviceId, ErrorCode, Request, Response, Status},
    web::{State, now_ms},
};
use sheprd_chat_protocol::{read_frame, write_frame};
use sheprd_client::private_endpoint::Listener;
use std::{
    io::{BufReader, BufWriter, Write},
    net::IpAddr,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tokio::{runtime::Handle, sync::watch};

pub(super) mod sharing;
pub(super) mod test_push;

/// How long a client may take to send its request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the check for a daemon already serving waits.
const PROBE_TIMEOUT: Duration = Duration::from_millis(500);
/// Pause after a failed `accept` so the control listener thread does not spin.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(50);

/// Clears the liveness flag if the control accept thread exits or unwinds.
struct AliveGuard(Arc<AtomicBool>);

impl Drop for AliveGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// The version Sheprd compares to restart an older daemon.
pub(crate) fn version() -> &'static str {
    option_env!("HERDR_RELEASE_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// Whether a daemon already serves `state_dir`: its control socket answers.
pub(super) fn serving(state_dir: &Path) -> bool {
    control::answers(&control::address(state_dir), PROBE_TIMEOUT)
}

pub(super) fn serve(
    state_dir: &Path,
    state: Arc<State>,
    stop: watch::Sender<bool>,
) -> std::io::Result<Arc<AtomicBool>> {
    let address = control::address(state_dir);
    // A daemon already serving this state answers here; taking its socket
    // would leave it running where Sheprd can no longer reach it.
    if serving(state_dir) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AddrInUse,
            "another herdr-remote-control serves this state directory",
        ));
    }
    control::release(state_dir);
    let listener = Listener::bind(&address)?;
    // Test pushes are sent on the daemon's runtime; a socket served
    // without one, as some tests do, refuses them.
    let runtime = Handle::try_current().ok();
    let alive = Arc::new(AtomicBool::new(true));
    let thread_alive = Arc::clone(&alive);
    // Accepts for the life of the process; not joined.
    thread::Builder::new()
        .name("herdr-remote-control".into())
        .spawn(move || {
            let _alive = AliveGuard(thread_alive);
            loop {
                let connection = match listener.accept() {
                    Ok(connection) => connection,
                    Err(error) => {
                        tracing::warn!(%error, "Control socket accept failed");
                        thread::sleep(ACCEPT_BACKOFF);
                        continue;
                    }
                };
                let (state, stop, runtime) = (state.clone(), stop.clone(), runtime.clone());
                let _ = thread::Builder::new()
                    .name("herdr-remote-control-client".into())
                    .spawn(move || {
                        let Ok((mut reader, writer, closer)) = connection.split() else {
                            return;
                        };
                        let _ = reader.set_timeout(Some(REQUEST_TIMEOUT));
                        if let Ok(Some(request)) =
                            read_frame::<_, Request>(&mut BufReader::new(reader))
                        {
                            let response = match (request, &runtime) {
                                (Request::TestPush, Some(runtime)) => {
                                    Response::TestPushed(test_push::answer(&state, runtime))
                                }
                                (request, Some(runtime)) if sharing::handles(&request) => {
                                    sharing::answer(&state, runtime, request)
                                }
                                (request, _) => answer(&state, &stop, request),
                            };
                            let mut writer = BufWriter::new(writer);
                            let _ = write_frame(&mut writer, &response);
                            let _ = writer.flush();
                        }
                        closer.close();
                    });
            }
        })?;
    Ok(alive)
}

pub(crate) fn answer(state: &State, stop: &watch::Sender<bool>, request: Request) -> Response {
    let now = now_ms();
    let result = match request {
        Request::VerifyAutomationSpace { space } => {
            return if !state.demo
                && crate::native::automations::still_current(&state.hub.layout(), &space)
            {
                Response::Done
            } else {
                Response::Error {
                    code: ErrorCode::Other,
                    message: "The confirmed workspace is no longer available.".into(),
                }
            };
        }
        Request::Status => {
            // Sheprd asks this while it is open, whether or not it is
            // waiting for phones' questions yet.
            state.changes.seen();
            return Response::Status(status(state));
        }
        Request::DelegatedLaunch {
            owner,
            child,
            label,
        } => {
            if !state.apns.is_off() {
                state.launches.report(owner, child, label, now);
            }
            return Response::Done;
        }
        Request::PushStatus => return Response::PushStatus(state.pushes.status(&state.apns)),
        Request::ShownPullRequests => {
            return Response::ShownPullRequests(state.pull_requests.borrow().as_ref().clone());
        }
        Request::RelayInfo => {
            let Some(info) = state
                .relay
                .as_ref()
                .and_then(|relay| relay.offer())
                .filter(control::host_relay::Info::valid)
            else {
                return Response::Error {
                    code: ErrorCode::Other,
                    message: "this computer listens on no relay".into(), // i18n: data
                };
            };
            return Response::RelayInfo(Box::new(control::RelayInfoReport {
                computer: state.computer.clone(),
                fingerprint: state.fingerprint.clone(),
                origins: state.origins(),
                identity: info.identity,
                route: info.route,
                relays: info.relays,
            }));
        }
        Request::InstallLink { file } => {
            use crate::relay::install::{Refusal, open};
            return match open(state, &file) {
                Ok(opened) => Response::InstallLink(opened.link),
                Err(refusal) => Response::Error {
                    code: match refusal {
                        Refusal::Gone => ErrorCode::Other,
                        Refusal::NotAnApp(_) => ErrorCode::NotAnApp,
                        Refusal::NoRelay | Refusal::Full => ErrorCode::NoRelays,
                    },
                    message: refusal.to_string(),
                },
            };
        }
        // `serve` answers these on the daemon's runtime; here there is none.
        Request::TestPush
        | Request::ShareList
        | Request::SharePreview { .. }
        | Request::ShareCreate { .. }
        | Request::ShareRelayInfo { .. }
        | Request::ShareRevoke { .. }
        | Request::ShareStopAll => {
            return Response::Error {
                code: ErrorCode::Unsupported,
                message: "this request needs the daemon's runtime".into(),
            };
        }
        Request::Phone(ask) => return Response::Phone(crate::native::drive::answer(state, ask)),
        Request::Signing(ask) => return Response::Signing(crate::signing::answer(state, ask)),
        Request::VoiceAsks => {
            return Response::VoiceAsks {
                asks: state.changes.take_voice(),
            };
        }
        Request::VoiceAnswer { id, answer } => {
            state.changes.answer_voice(id, answer);
            return Response::Done;
        }
        Request::ChangeAsks => {
            let (asks, layout) = state.changes.take(control::ASK_WAIT);
            return Response::ChangeAsks { asks, layout };
        }
        Request::ChangeAnswer { id, answer } => {
            state.changes.answer(id, answer);
            return Response::Done;
        }
        Request::LayoutAnswer { id, answer } => {
            state.changes.answer_layout(id, answer);
            return Response::Done;
        }
        Request::GitHubLeaseAsks { login } => {
            state.changes.seen();
            let asks = state.lending.asks.take(login, control::ASK_WAIT);
            return Response::GitHubLeaseAsks { asks };
        }
        Request::GitHubLease { id, answer } => {
            state.lending.asks.answer(id, answer);
            return Response::Done;
        }
        Request::ShareGitHub { device, share } => {
            let changed = state.auth().devices_mut().set_share_github(&device, share);
            match changed {
                Ok(true) => {
                    state.lending.shares_changed();
                    Ok(Response::Done)
                }
                Ok(false) => {
                    return Response::Error {
                        code: ErrorCode::UnknownDevice,
                        message: "no such device".into(),
                    };
                }
                Err(error) => Err(error),
            }
        }
        Request::Pair => {
            let mut origins = state.origins();
            let details = super::addresses::current(&mut origins);
            state
                .auth()
                .mint(now, &origins, &state.fingerprint)
                .map(|mut offer| {
                    offer.address_details = details;
                    Response::Offer(offer)
                })
        }
        Request::Pairing { id } => state.auth().pairing(&id, now).map(Response::Pairing),
        Request::Approve {
            id,
            allow,
            code,
            hosts,
            declined,
            share_github,
            fleet,
        } => {
            let answered = crate::fleet::bluetooth::answer(state, &id, allow, fleet, now, || {
                state.auth().answer_with_hosts(
                    &id,
                    allow,
                    &code,
                    &hosts,
                    &declined,
                    share_github,
                    now,
                )
            })
            .map(Response::Pairing);
            // An approved phone that sent relay keys reaches this computer
            // through them at once.
            if let (Ok(_), Some(relay)) = (&answered, &state.relay) {
                relay.devices_changed();
            }
            answered
        }
        Request::PairLink { id } => {
            let linked = {
                // Read before the auth lock: the two never nest.
                let hint = state
                    .fleet
                    .as_deref()
                    .and_then(crate::fleet::bluetooth::hint);
                let mut auth = state.auth();
                crate::relay::refresh_offer(state.relay.as_deref(), &mut auth);
                auth.pair_link(&id, &state.computer, &state.fingerprint, hint, now)
                    .map(|(link, expires_in_ms)| Response::PairLink {
                        link,
                        expires_in_ms,
                    })
            };
            crate::relay::open_pairing(state);
            linked
        }
        Request::CancelPairing { id } => state.auth().cancel(&id).map(|()| Response::Done),
        // Sheprd relays these from a phone over Bluetooth; the code the
        // phone shows is what authenticates it, as over the network.
        Request::NearbyStart { public_key } => state
            .auth()
            .nearby_start(None, &public_key, &state.computer, &state.fingerprint, now)
            .map(Response::NearbyStarted),
        Request::NearbyReveal { session, nonce } => {
            let origins = state.origins();
            let revealed = {
                // Read before the auth lock: the two never nest.
                let hint = state
                    .fleet
                    .as_deref()
                    .and_then(crate::fleet::bluetooth::hint);
                let mut auth = state.auth();
                crate::relay::refresh_offer(state.relay.as_deref(), &mut auth);
                auth.pairings().offer_hint(hint);
                auth.nearby_reveal(&session, &nonce, &state.fingerprint, &origins, now)
                    .map(Response::NearbyRevealed)
            };
            crate::relay::open_pairing(state);
            revealed
        }
        Request::PresenceChallenge { hint } => presence_challenge(state, &hint, now),
        Request::PresenceProve { nonce, signature } => {
            // A daemon on the user's own certificate holds no CA key, so it
            // never gave out a nonce to answer.
            let fingerprint = crate::auth::nearby::fingerprint_bytes(&state.fingerprint)
                .filter(|_| state.authority.is_some());
            let proven = fingerprint
                .ok_or(crate::auth::Error::UnknownPresence)
                .and_then(|fingerprint| {
                    state
                        .auth()
                        .presence_prove(&nonce, &signature, &fingerprint, now)
                });
            proven.map(|device| Response::PresenceProven {
                addresses: sealed_addresses(state, &device),
                device,
            })
        }
        Request::PresenceSet { device, near } => {
            if state.auth().devices().get(&device).is_none() {
                return Response::Error {
                    code: ErrorCode::UnknownDevice,
                    message: "no such device".into(),
                };
            }
            state.near().set(&device, near, now);
            Ok(Response::Done)
        }
        Request::Devices => {
            let connected = state.connected().clone();
            return Response::Devices {
                devices: state
                    .auth()
                    .device_list(|device| connected.contains_key(device), now),
            };
        }
        Request::Hosts { hosts } => state.auth().set_hosts(hosts).map(|()| Response::Done),
        Request::HostPairings => Ok(Response::HostPairings {
            pairings: state.auth().take_host_pairings(now),
        }),
        Request::HostPaired {
            device,
            host,
            public_key,
            outcome,
        } => state
            .auth()
            .host_paired(&device, &host, public_key.as_deref(), outcome, now)
            .map(|()| Response::Done),
        Request::HostRevokes => Ok(Response::HostRevokes {
            revokes: state.auth().host_revokes(),
        }),
        Request::HostRevoked(revoke) => state.auth().host_revoked(&revoke).map(|()| Response::Done),
        Request::Enroll(enroll) => state.auth().enroll(&enroll, now).map(|device| {
            let interfaces = super::addresses::system_interfaces();
            let pairs: Vec<(&str, IpAddr)> = interfaces
                .iter()
                .map(|(name, ip)| (name.as_str(), *ip))
                .collect();
            Response::Enrolled(enrolled(state, device, &pairs))
        }),
        Request::DesktopEnroll(enroll) => return desktop_enroll(state, *enroll, now),
        Request::HostRelays => Ok(Response::HostRelays {
            jobs: state.auth().take_host_relays(now),
        }),
        Request::HostRelayed {
            device,
            relay,
            outcome,
        } => state
            .auth()
            .host_relayed(&device, &relay, *outcome, now)
            .map(|()| Response::Done),
        Request::RelayEnroll(request) => return relay_enroll(state, &request, now),
        Request::Fleet(ask) => return fleet(state, *ask, now),
        Request::Revoke { device } => {
            // Bound first, so the auth lock is released before the joins
            // are locked: auth, released, then joins, never nested.
            let revoked = state.auth().revoke(&device);
            match revoked {
                Ok(true) => {
                    // A join it asked for ends with it.
                    if let Some(fleet) = &state.fleet {
                        fleet.joins().forget_device(&device);
                    }
                    Ok(Response::Done)
                }
                Ok(false) => {
                    return Response::Error {
                        code: ErrorCode::UnknownDevice,
                        message: "no such device".into(),
                    };
                }
                Err(error) => Err(error),
            }
        }
        Request::Tags { offer } => {
            let Some(offer) = offer else {
                return Response::Tags(state.tags.current());
            };
            return match state.tags.offer(offer, now) {
                Ok(tags) => Response::Tags(tags),
                Err(error) => Response::Error {
                    code: ErrorCode::Unsaved,
                    message: error.to_string(),
                },
            };
        }
        Request::ShareRelays(offer) => {
            let Some(relay) = &state.relay else {
                return Response::Error {
                    code: ErrorCode::Unsupported,
                    message: "this computer cannot listen on relays".into(),
                };
            };
            return match relay.share(offer) {
                Ok(relays) => Response::Relays { relays },
                Err(error) => Response::Error {
                    code: ErrorCode::Unsaved,
                    message: error.to_string(),
                },
            };
        }
        Request::RelayTokens => {
            let Some(relay) = &state.relay else {
                return Response::Error {
                    code: ErrorCode::Unsupported,
                    message: "this computer cannot listen on relays".into(),
                };
            };
            relay.reload_tokens();
            return Response::Done;
        }
        Request::Read { change } => {
            return match change {
                None => Response::Read(control::read::Unread {
                    panes: state.seen().unread,
                }),
                Some(change) if change.valid() => Response::Read(state.mark_read(&change)),
                Some(_) => Response::Error {
                    code: ErrorCode::Other,
                    message: "a read change names one to 1024 pane ids".into(),
                },
            };
        }
        Request::Labels {
            target,
            worktree,
            edit,
        } => return state.labels.answer(&state.hub, target, worktree, edit),
        Request::Favorites { change } => {
            let Some(change) = change else {
                return Response::Favorites(state.favorites.current());
            };
            return match state.favorites.change(change) {
                Ok(favorites) => Response::Favorites(favorites),
                Err(error) => Response::Error {
                    code: ErrorCode::Unsaved,
                    message: error.to_string(),
                },
            };
        }
        Request::Shortcuts { offer } => {
            let Some(offer) = offer else {
                return Response::Shortcuts(state.shortcuts.current());
            };
            return match state.shortcuts.offer(offer, now) {
                Ok(shortcuts) => Response::Shortcuts(shortcuts),
                Err(error) => Response::Error {
                    code: ErrorCode::Unsaved,
                    message: error.to_string(),
                },
            };
        }
        Request::Indicators { set } => {
            return match state.look.set(crate::web::Indicators::from_config(&set)) {
                Ok(()) => Response::Done,
                Err(error) => Response::Error {
                    code: ErrorCode::Other,
                    message: error.to_string(),
                },
            };
        }
        Request::AppUpdate { instance, update } => {
            if !update.valid() {
                return Response::Error {
                    code: ErrorCode::Unsupported,
                    message: "Invalid update report".into(),
                };
            }
            return Response::AppUpdate {
                requested: state.updates().report(instance, update, Instant::now()),
            };
        }
        Request::Shutdown => {
            stop.send_replace(true);
            return Response::Done;
        }
        Request::BrowserTabs { snapshot } => {
            if !snapshot.valid() {
                return Response::Error {
                    code: ErrorCode::Unsupported,
                    message: "Invalid browser tabs".into(),
                };
            }
            if snapshot.boot_id != state.hub.layout().boot {
                return Response::Error {
                    code: ErrorCode::Other,
                    message: "The daemon layout changed".into(),
                };
            }
            if state.browser_tabs.borrow().as_ref() != &snapshot {
                state.browser_tabs.send_replace(Arc::new(snapshot));
            }
            return Response::Done;
        }
        Request::SecretRequests(offer) => {
            if !offer.valid() {
                return Response::Error {
                    code: ErrorCode::Unsupported,
                    message: "Invalid secret requests".into(),
                };
            }
            return Response::SecretRequests {
                answered: state.vault.offered(offer),
            };
        }
        Request::Displays { snapshot } => {
            if !snapshot.valid() {
                return Response::Error {
                    code: ErrorCode::Unsupported,
                    message: "Invalid display sessions".into(),
                };
            }
            if snapshot.boot_id != state.hub.layout().boot {
                return Response::Error {
                    code: ErrorCode::Other,
                    message: "The daemon layout changed".into(),
                };
            }
            state.display_frames.seen();
            if state.displays.borrow().as_ref() != &snapshot {
                state.displays.send_replace(Arc::new(snapshot));
            }
            return Response::Done;
        }
        Request::BrowserLiveAsk => {
            return Response::BrowserLiveAsk {
                ask: state.changes.take_browser(control::ASK_WAIT),
            };
        }
        Request::BrowserLiveAnswer { boot, id, answer } => {
            if boot == state.hub.layout().boot {
                state.changes.answer_browser(id, answer);
            }
            return Response::Done;
        }
        Request::DeviceLiveAsk => {
            return Response::DeviceLiveAsk {
                ask: state.changes.take_simulator(control::ASK_WAIT),
            };
        }
        Request::DeviceLiveAnswer { boot, id, answer } => {
            if boot == state.hub.layout().boot {
                state.changes.answer_simulator(id, answer);
            }
            return Response::Done;
        }
        Request::DisplayFrameAsks => {
            return Response::DisplayFrameAsks {
                asks: state.display_frames.take(control::ASK_WAIT),
            };
        }
        Request::DisplayFrameAnswer { id, answer } => {
            if !answer.valid() {
                return Response::Error {
                    code: ErrorCode::Unsupported,
                    message: "Invalid display frame answer".into(),
                };
            }
            state.display_frames.answer(id, answer);
            return Response::Done;
        }
        Request::Usage { snapshot } => {
            if !snapshot.valid() {
                return Response::Error {
                    code: ErrorCode::Unsupported,
                    message: "Invalid usage snapshot".into(),
                };
            }
            let refresh_requested = state.usage.report_desktop(snapshot, Instant::now());
            return Response::Usage { refresh_requested };
        }
        Request::Machines { snapshot } => {
            if !snapshot.valid() {
                return Response::Error {
                    code: ErrorCode::Unsupported,
                    message: "Invalid virtual machine sessions".into(),
                };
            }
            if snapshot.boot_id != state.hub.layout().boot {
                return Response::Error {
                    code: ErrorCode::Other,
                    message: "The daemon layout changed".into(),
                };
            }
            state.machine_frames.seen();
            if state.machines.borrow().as_ref() != &snapshot {
                state.machines.send_replace(Arc::new(snapshot));
            }
            return Response::Done;
        }
        Request::MachineFrameAsks => {
            return Response::MachineFrameAsks {
                asks: state.machine_frames.take(control::ASK_WAIT),
            };
        }
        Request::MachineFrameAnswer { id, answer } => {
            if !answer.valid() {
                return Response::Error {
                    code: ErrorCode::Unsupported,
                    message: "Invalid virtual machine frame answer".into(),
                };
            }
            state.machine_frames.answer(id, answer);
            return Response::Done;
        }
        Request::PullRequests { snapshot } => {
            if !snapshot.valid() {
                return Response::Error {
                    code: ErrorCode::Unsupported,
                    message: "Invalid pull request presentation data".into(),
                };
            }
            let layout = state.hub.layout();
            if snapshot.boot_id != layout.boot {
                return Response::Error {
                    code: ErrorCode::Other,
                    message: "The daemon layout changed".into(),
                };
            }
            if state.github.enabled() {
                state.pull_requests.send_if_modified(|current| {
                    // The daemon's own lookups decide which workspaces have
                    // a pull request, and which have none.
                    let mut merged = snapshot.clone();
                    if current.boot_id == snapshot.boot_id {
                        merged.entries.clone_from(&current.entries);
                        merged.absent.clone_from(&current.absent);
                    } else {
                        merged.entries = Vec::new();
                        merged.absent = Vec::new();
                    }
                    if current.as_ref() == &merged {
                        return false;
                    }
                    *current = Arc::new(merged);
                    true
                });
            } else if state.pull_requests.borrow().as_ref() != &snapshot {
                state.pull_requests.send_replace(Arc::new(snapshot));
            }
            return Response::Done;
        }
    };
    result.unwrap_or_else(|error| Response::Error {
        code: ErrorCode::from(&error),
        message: error.to_string(),
    })
}

/// Keeps a phone's relay keys carried here from another computer, and
/// answers with this computer's relays, signed with its CA's key so the
/// phone knows the answer is this computer's.
/// Answers what Sheprd asks about the fleet; a failure is the fleet's
/// own error text, which names the rule and nothing it carried.
fn fleet(state: &State, ask: control::fleet::sync::Ask, now: u64) -> Response {
    let Some(fleet) = &state.fleet else {
        // A fleet that did not load is what a scrub clears.
        if matches!(ask, control::fleet::sync::Ask::Scrub { .. }) {
            return match crate::fleet::scrub::unloaded(state) {
                Ok(()) => Response::Fleet(Box::new(control::fleet::sync::Answer::Done)),
                Err(error) => Response::Error {
                    code: ErrorCode::Other,
                    message: error.to_string(),
                },
            };
        }
        return Response::Error {
            code: ErrorCode::Unsupported,
            message: "this computer could not load its fleet key".into(), // i18n: data
        };
    };
    match crate::fleet::ask::answer(state, fleet, ask, now) {
        Ok(answer) => Response::Fleet(Box::new(answer)),
        Err(error) => Response::Error {
            code: ErrorCode::Other,
            message: error.to_string(),
        },
    }
}

fn relay_enroll(state: &State, request: &control::host_relay::Request, now: u64) -> Response {
    use control::host_relay::{Info, Outcome, Proof};
    let failed = |reason: &str| {
        Response::Relayed(Outcome::Failed {
            reason: reason.to_owned(),
        })
    };
    let Some(fingerprint) = crate::auth::nearby::fingerprint_bytes(&state.fingerprint) else {
        return failed("this computer has no fingerprint"); // i18n: data
    };
    // A computer serving the user's own certificate has no CA key to sign
    // with, as for presence.
    let Some(authority) = &state.authority else {
        return failed("this computer cannot sign with its certificate authority"); // i18n: data
    };
    match state.auth().keep_relay(request, &fingerprint, now) {
        Ok(true) => {}
        Ok(false) => return Response::Relayed(Outcome::Elsewhere),
        Err(error) => return failed(&error.to_string()),
    }
    let unsigned = Proof {
        certificate: crate::auth::encode(authority.ca_der()),
        key: String::new(),
        signature: String::new(),
    };
    let mut outcome = match &state.relay {
        Some(relay) => {
            relay.devices_changed();
            // Labels are not signed; the phone reads them once it gets through.
            match relay.offer().filter(Info::valid) {
                Some(info) => Outcome::Relayed {
                    info,
                    proof: unsigned,
                },
                None => Outcome::Kept { proof: unsigned },
            }
        }
        None => Outcome::Kept { proof: unsigned },
    };
    let signed = outcome
        .message(request)
        .and_then(|message| Some((authority.public_key()?, authority.sign(&message)?)));
    let Some((key, signature)) = signed else {
        return failed("this computer could not sign its answer"); // i18n: data
    };
    if let Outcome::Relayed { proof, .. } | Outcome::Kept { proof } = &mut outcome {
        proof.key = crate::auth::encode(&key);
        proof.signature = crate::auth::encode(&signature);
    }
    Response::Relayed(outcome)
}

/// Admits a desktop over SSH (`desktop-enroll`), returning this computer's
/// relay record and SSH login details so the desktop reaches it through its
/// relays without direct SSH.
fn desktop_enroll(state: &State, enroll: control::desktop::DesktopEnroll, now: u64) -> Response {
    // Check SSH server and host keys without holding the auth lock.
    let access = match state.auth().ssh_access() {
        Ok(access) => access.clone(),
        Err(error) => {
            return Response::Error {
                code: ErrorCode::Unsupported,
                message: error.to_string(),
            };
        }
    };
    if !access.server_listening() {
        return Response::Error {
            code: ErrorCode::Other,
            message: crate::ssh_access::Error::ServerOff.to_string(),
        };
    }
    let login = match crate::ssh_access::Login::here(&access.host_key_dir) {
        Ok(login) if !login.host_keys.is_empty() => login,
        Ok(_) => {
            return Response::Error {
                code: ErrorCode::Unsupported,
                message: "this computer has no SSH host keys to pin".into(),
            };
        }
        Err(error) => {
            return Response::Error {
                code: ErrorCode::Other,
                message: error.to_string(),
            };
        }
    };
    let Some(relay) = &state.relay else {
        return Response::Error {
            code: ErrorCode::NoRelays,
            message: "this computer listens on no relay".into(),
        };
    };
    let info = match relay.info() {
        Some(info) => info,
        None => {
            if let Some(offer) = enroll.relay_offer.clone()
                && let Err(error) = relay.share(offer)
            {
                return Response::Error {
                    code: ErrorCode::Other,
                    message: error.to_string(),
                };
            }
            match relay.info() {
                Some(info) => info,
                None => {
                    return Response::Error {
                        code: ErrorCode::NoRelays,
                        message: "this computer listens on no relay".into(),
                    };
                }
            }
        }
    };
    if let Err(error) = state.auth().enroll_desktop(&enroll, now) {
        return Response::Error {
            code: ErrorCode::Other,
            message: error.to_string(),
        };
    }
    relay.devices_changed();
    let mut enrolled = control::desktop::DesktopEnrolled {
        computer: state.computer.clone(),
        identity: info.identity,
        relays: info.relays,
        route: info.route,
        user: login.user,
        host_keys: login.host_keys,
        attestation: None,
    };
    enrolled.attestation = relay.attest_desktop_enroll(&enrolled, &enroll.dial, &enroll.tunnel);
    Response::DesktopEnrolled(enrolled)
}

/// A nonce for the phone whose hint is `hint`, signed with this computer's
/// CA key, so the phone knows which computer asks before it signs.
fn presence_challenge(state: &State, hint: &str, now: u64) -> Result<Response, crate::auth::Error> {
    let Some(authority) = &state.authority else {
        return Err(crate::auth::Error::UnknownPresence);
    };
    let challenge = state.auth().presence_challenge(hint, now)?;
    let message = crate::auth::presence::challenge_message(&challenge.nonce, &challenge.device);
    let signature = authority
        .sign(&message)
        .ok_or(crate::auth::Error::UnknownPresence)?;
    Ok(Response::PresenceChallenge {
        certificate: crate::auth::encode(authority.ca_der()),
        nonce: crate::auth::encode(&challenge.nonce),
        signature: crate::auth::encode(&signature),
    })
}

/// What a proven phone gets: the origins it can reach this computer at,
/// sealed to the key it registered for alerts, so only it reads them.
fn sealed_addresses(state: &State, device: &DeviceId) -> Option<String> {
    #[derive(serde::Serialize)]
    struct Addresses {
        origins: Vec<String>,
    }
    let registration = crate::apns::Registration::from_stored(
        state
            .auth()
            .devices()
            .get(device)
            .and_then(|record| record.apns.as_ref()),
    );
    let key = registration.notify_key.as_ref()?.key().to_owned();
    let plaintext = serde_json::to_vec(&Addresses {
        origins: state.origins(),
    })
    .ok()?;
    let sealed =
        crate::apns::seal::seal(&key, &plaintext, crate::apns::seal::ADDRESSES_INFO).ok()?;
    Some(crate::auth::encode(&sealed))
}

/// Builds an `Enrolled` answer from `state`, ranked with `interfaces` as for a
/// QR (Tailscale, the LAN, then bridges and loopback) and trimmed to
/// `MAX_ORIGINS` (`Enrolled::valid`), so a host with many Docker bridges drops
/// the origins a phone is least likely to reach.
pub(super) fn enrolled(
    state: &State,
    device: DeviceId,
    interfaces: &[(&str, IpAddr)],
) -> control::hosts::Enrolled {
    let mut origins = state.origins();
    super::addresses::with_interfaces(&mut origins, interfaces);
    origins.truncate(control::hosts::MAX_ORIGINS);
    control::hosts::Enrolled {
        device,
        computer: state.computer.clone(),
        fingerprint: state.fingerprint.clone(),
        origins,
    }
}

fn status(state: &State) -> Status {
    let layout = state.hub.layout();
    let mut addresses = state.origins();
    let address_details = super::addresses::current(&mut addresses);
    Status {
        boot_id: layout.boot.clone(),
        address_details,
        version: version().to_owned(),
        port: state.port,
        port_held_by: state
            .port_held
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone(),
        addresses,
        fingerprint: state.fingerprint.clone(),
        computer: state.computer.clone(),
        herdr: layout.connected,
        chats: layout.chats().count(),
        devices: state.auth().devices().len(),
        connected: state.connected().len(),
        github_asks: state.lending.asks.queued(),
        voice_asks: state.changes.voice_count(),
        web: state
            .relay
            .as_ref()
            .and_then(|relay| relay.web_share())
            .map(|web| Box::new(web.status())),
        relays: state
            .relay
            .as_ref()
            .map(|relay| relay.status())
            .unwrap_or_default(),
        shares: state
            .sharing
            .as_ref()
            .map(|sharing| sharing.watching())
            .unwrap_or_default(),
    }
}

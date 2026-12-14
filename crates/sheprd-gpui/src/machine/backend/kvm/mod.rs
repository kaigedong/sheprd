//! Linux QEMU/KVM host backend for Linux desktop, Windows 11, and Custom QEMU
//! virtual machines.
//!
//! Spawns one QEMU child process per running VM with QMP control (`qmp.sock`),
//! local RFB display (`display.sock`), and serialized virtio-serial or
//! token-authenticated TCP guest-agent transport (`agent.sock`), requiring no
//! root privileges or `libvirtd`.

pub(crate) mod args;
pub(crate) mod custom;
pub(crate) mod probe;
pub(crate) mod process;
pub(crate) mod qmp;
pub(crate) mod rfb;
pub(crate) mod swtpm;

use super::StopReason;
use crate::machine::{
    Error, Name, Result, agent,
    configuration::Bundle,
    metadata::{AgentTransport, BootMetadata},
    store, vm,
};
use gpui::{App, AsyncApp, Task};
use std::{
    net::TcpStream,
    os::unix::net::UnixStream,
    path::Path,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

pub(crate) use probe::HostCapabilities;
pub(crate) use rfb::{RfbInput, RfbSession};

/// One live Linux KVM virtual machine handle.
#[derive(Clone)]
pub(crate) struct KvmVm {
    name: Name,
    folder: std::path::PathBuf,
    spec: args::LaunchSpec,
    runtime: args::RuntimePaths,
    swtpm_bin: Option<std::path::PathBuf>,
    state: Arc<Mutex<RunningState>>,
    /// Serializes virtio-serial guest-agent exchanges and keeps a persistent
    /// connection to QEMU's single-client `agent.sock` so the guest kernel's
    /// `virtio_console` driver stays connected (`host_connected=1`) across
    /// back-to-back CLI/agent requests.
    agent_stream: Arc<Mutex<Option<UnixStream>>>,
    /// True when this Custom QEMU VM started with an empty sparse disk and no
    /// attached CD-ROM ISO, so the display tab can guide the user to Settings.
    custom_unbootable_hint: bool,
}

#[derive(Default)]
struct RunningState {
    process: Option<process::QemuProcess>,
    qmp: Option<qmp::QmpClient>,
    rfb: Option<RfbSession>,
    agent_tcp_host_port: Option<u16>,
    /// Set once the guest TCP listener has proven it rejects unauthenticated
    /// requests, preventing unauthenticated listeners from exposing the guest
    /// to other local users or sibling SLIRP VMs.
    tcp_auth_verified: bool,
    stopping_intentionally: bool,
}

impl KvmVm {
    /// Validates host capabilities and constructs a stopped `KvmVm` ready to boot.
    pub(in crate::machine) fn create(name: Name, bundle: &Bundle) -> Result<Self> {
        let folder = store::folder(&name)?;
        let host = HostCapabilities::probe();
        let custom = match &bundle.guest.boot {
            BootMetadata::LinuxKvm {
                profile: crate::machine::metadata::KvmProfile::Custom,
                ..
            } => Some(custom::read_in(&folder)?),
            _ => None,
        };
        let runtime = process::prepare_runtime(&name, &folder)?;
        let spec = args::build(&folder, bundle, &host, &runtime, custom.as_ref())?;
        let custom_unbootable_hint = custom.as_ref().is_some_and(|cfg| {
            custom::attached_iso(cfg).is_none() && store::disk_is_empty(&folder)
        });
        Ok(Self {
            name,
            folder,
            spec,
            runtime,
            swtpm_bin: host.swtpm,
            state: Arc::new(Mutex::new(RunningState::default())),
            agent_stream: Arc::new(Mutex::new(None)),
            custom_unbootable_hint,
        })
    }

    /// Starts QEMU, connects QMP and local RFB off the UI thread, and invokes `done`.
    pub(crate) fn start(
        &self,
        app: AsyncApp,
        done: impl FnOnce(Option<String>, &mut App) + 'static,
    ) {
        let vm = self.clone();
        let name = self.name.clone();
        let state = self.state.clone();
        let (stop_tx, stop_rx) = mpsc::sync_channel::<StopReason>(1);
        let (frame_tx, frame_rx) = mpsc::sync_channel::<()>(1);

        // Bridge background QMP stop and RFB frame signals onto GPUI's main thread
        // without depending on optional feature-gated channel crates.
        let stop_wait = app
            .background_executor()
            .spawn(async move { stop_rx.recv().ok() });
        app.spawn(async move |_: &mut AsyncApp| {
            if let Some(reason) = stop_wait.await {
                // `on_backend_stopped` calls `app.update(...)` itself; wrapping
                // it in an outer `cx.update(...)` would borrow `App` twice.
                vm::on_backend_stopped(name, reason);
            }
        })
        .detach();

        let frame_bg = app.background_executor().clone();
        let frame_rx = Arc::new(Mutex::new(frame_rx));
        app.spawn(async move |cx: &mut AsyncApp| {
            loop {
                let rx = frame_rx.clone();
                let next = frame_bg
                    .spawn(async move { rx.lock().ok().and_then(|guard| guard.recv().ok()) })
                    .await;
                if next.is_none() {
                    break;
                }
                cx.update(|cx| cx.refresh_windows());
            }
        })
        .detach();

        let task = app.background_executor().spawn(async move {
            let proc = process::QemuProcess::spawn(&vm.spec, vm.swtpm_bin.as_deref(), &vm.runtime)
                .map_err(|e| e.to_string())?;

            let stop_state = state.clone();
            let stop_agent = vm.agent_stream.clone();
            let qmp = qmp::QmpClient::connect(vm.runtime.qmp_sock.clone(), move |failure| {
                let (intentional, rfb, proc) = match stop_state.lock() {
                    Ok(mut guard) => {
                        guard.qmp = None;
                        guard.agent_tcp_host_port = None;
                        guard.tcp_auth_verified = false;
                        (
                            guard.stopping_intentionally,
                            guard.rfb.take(),
                            guard.process.take(),
                        )
                    }
                    Err(_) => (false, None, None),
                };
                // Close RFB and reap/stop QEMU *after* releasing `stop_state`
                // so display rendering and `force_stop_sync()` can never block
                // or deadlock waiting on the mutex (e.g. `-no-shutdown` guests).
                if let Some(rfb) = rfb {
                    rfb.close();
                }
                if let Some(proc) = proc {
                    proc.wait_stopped();
                }
                if let Ok(mut stream) = stop_agent.try_lock() {
                    *stream = None;
                }
                if intentional {
                    return;
                }
                let reason = match failure {
                    None => StopReason::GuestStopped,
                    Some(msg) => StopReason::Failed(msg),
                };
                let _ = stop_tx.try_send(reason);
            });

            let qmp = match qmp {
                Ok(client) => client,
                Err(error) => {
                    let detail = proc.try_exit_status().unwrap_or_else(|| error.to_string());
                    proc.force_stop();
                    return Err(detail);
                }
            };

            let agent_tcp_host_port = if let Some(guest_port) = vm.spec.tcp_agent_guest_port {
                match qmp.query_hostfwd_port(guest_port) {
                    Ok(port) => Some(port),
                    Err(error) => {
                        let _ = qmp.quit();
                        proc.force_stop();
                        return Err(error.to_string());
                    }
                }
            } else {
                None
            };

            let rfb = RfbSession::start(vm.runtime.display_sock.clone(), move || {
                let _ = frame_tx.try_send(());
            })
            .map_err(|e| e.to_string())?;

            if let Ok(mut guard) = state.lock() {
                guard.process = Some(proc);
                guard.qmp = Some(qmp);
                guard.rfb = Some(rfb);
                guard.agent_tcp_host_port = agent_tcp_host_port;
            }
            Ok(())
        });

        app.spawn(async move |cx: &mut AsyncApp| {
            let result = task.await;
            cx.update(|cx| done(result.err(), cx));
        })
        .detach();
    }

    /// Sends ACPI `system_powerdown` via QMP so the guest shuts down cleanly.
    pub(crate) fn request_stop(&self) -> Result<()> {
        let qmp = self
            .state
            .lock()
            .ok()
            .and_then(|guard| guard.qmp.clone())
            .ok_or_else(|| Error::Framework("VM is not running".to_owned()))?;
        qmp.system_powerdown()
    }

    /// Synchronously force-stops QEMU and `swtpm`, used by app-quit cleanup
    /// after the graceful ACPI budget expires so no guest can outlive Sheprd.
    pub(crate) fn force_stop_sync(&self) {
        let (qmp, rfb, proc) = match self.state.lock() {
            Ok(mut guard) => {
                guard.stopping_intentionally = true;
                guard.agent_tcp_host_port = None;
                guard.tcp_auth_verified = false;
                (guard.qmp.take(), guard.rfb.take(), guard.process.take())
            }
            Err(_) => return,
        };
        if let Some(rfb) = rfb {
            rfb.close();
        }
        if let Some(qmp) = qmp {
            let _ = qmp.quit();
        }
        if let Some(proc) = proc {
            proc.force_stop();
        }
        if let Ok(mut stream) = self.agent_stream.try_lock() {
            *stream = None;
        }
    }

    /// Forcefully stops QEMU and reaps its child process off the UI thread.
    pub(crate) fn stop(
        &self,
        app: AsyncApp,
        done: impl FnOnce(Option<String>, &mut App) + 'static,
    ) {
        let vm = self.clone();
        let task = app.background_executor().spawn(async move {
            vm.force_stop_sync();
        });
        app.spawn(async move |cx: &mut AsyncApp| {
            task.await;
            cx.update(|cx| done(None, cx));
        })
        .detach();
    }

    /// Returns the live RFB display session handle for rendering & input in GPUI.
    pub(crate) fn display_session(&self) -> Option<RfbSession> {
        self.state.lock().ok().and_then(|guard| guard.rfb.clone())
    }

    /// True when this Custom QEMU VM booted with an empty disk and no attached ISO.
    pub(crate) fn custom_unbootable_hint(&self) -> bool {
        self.custom_unbootable_hint
    }

    /// Performs one framed JSON request/reply over the configured guest-agent
    /// transport. For `virtio-serial`, reuses a single persistent Unix socket
    /// connection inside `agent_stream` so QEMU never tears down `host_connected`
    /// between sequential commands.
    pub(crate) fn exchange_agent(
        &self,
        name: &Name,
        request: agent::Request,
        read_timeout: Duration,
        write_timeout: Duration,
        cx: &mut App,
    ) -> Task<agent::Result<Vec<u8>>> {
        let transport = self.spec.agent_transport.clone();
        let agent_sock = self.runtime.agent_sock.clone();
        let state = self.state.clone();
        let agent_stream = self.agent_stream.clone();
        let name = name.clone();

        cx.background_executor().spawn(async move {
            match transport {
                AgentTransport::VirtioSerial => exchange_virtio_serial(
                    &agent_stream,
                    &agent_sock,
                    &name,
                    &request,
                    read_timeout,
                    write_timeout,
                ),
                AgentTransport::Tcp { auth_token, .. } => {
                    if let Err(reason) = (AgentTransport::Tcp {
                        guest_port: 1,
                        auth_token: auth_token.clone(),
                    })
                    .validate()
                    {
                        return Err(agent::Error::Unreachable {
                            name,
                            reason: reason.to_owned(),
                        });
                    }
                    let (tcp_port, already_verified) = state
                        .lock()
                        .ok()
                        .map(|guard| (guard.agent_tcp_host_port, guard.tcp_auth_verified))
                        .unwrap_or((None, false));
                    let Some(port) = tcp_port else {
                        return Err(agent::Error::Unreachable {
                            name,
                            reason: "no forwarded TCP port configured".to_owned(),
                        });
                    };
                    if !already_verified {
                        verify_tcp_agent_enforces_auth(port, &name, read_timeout, write_timeout)?;
                        if let Ok(mut guard) = state.lock() {
                            guard.tcp_auth_verified = true;
                        }
                    }
                    exchange_tcp_once(
                        port,
                        &name,
                        &request,
                        Some(&auth_token),
                        read_timeout,
                        write_timeout,
                    )
                }
                AgentTransport::Vsock => Err(agent::Error::Unreachable {
                    name,
                    reason: "AF_VSOCK transport is not active; configure virtio_serial".to_owned(),
                }),
                AgentTransport::None => Err(agent::Error::Unreachable {
                    name,
                    reason: "guest agent transport is disabled in qemu.json".to_owned(),
                }),
            }
        })
    }

    /// Folder path of this VM on disk.
    #[allow(dead_code)]
    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }
}

/// Generates a fresh 16-byte random machine identity for deterministic MAC
/// address and cloud-init `instance-id` derivation.
pub(crate) fn new_identity() -> Vec<u8> {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    bytes.to_vec()
}

fn exchange_tcp_once(
    port: u16,
    name: &Name,
    request: &agent::Request,
    auth: Option<&str>,
    read_timeout: Duration,
    write_timeout: Duration,
) -> agent::Result<Vec<u8>> {
    let stream = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), agent::CONNECT)
        .map_err(|error| agent::Error::Unreachable {
            name: name.clone(),
            reason: error.to_string(),
        })?;
    stream
        .set_read_timeout(Some(read_timeout))
        .map_err(agent::Error::Io)?;
    stream
        .set_write_timeout(Some(write_timeout))
        .map_err(agent::Error::Io)?;
    sheprd_machine_protocol::exchange_with_auth(&stream, request, auth).map_err(agent::Error::from)
}

/// Probes the guest TCP listener with an unauthenticated `hello` request and
/// refuses the transport unless the guest explicitly rejects it (`ok: false`).
/// This ensures sibling SLIRP VMs (`10.0.2.2`) and other local users cannot
/// drive a guest whose listener was started without `--auth-token`.
fn verify_tcp_agent_enforces_auth(
    port: u16,
    name: &Name,
    read_timeout: Duration,
    write_timeout: Duration,
) -> agent::Result<()> {
    let probe_timeout = read_timeout.min(Duration::from_secs(5));
    let raw = exchange_tcp_once(
        port,
        name,
        &agent::Request::Hello,
        None,
        probe_timeout,
        write_timeout,
    )?;
    let value: serde_json::Value =
        serde_json::from_slice(&raw).map_err(sheprd_machine_protocol::Error::Reply)?;
    if value.get("ok").and_then(serde_json::Value::as_bool) != Some(false) {
        return Err(agent::Error::Unreachable {
            name: name.clone(),
            reason: "guest TCP agent accepted an unauthenticated probe; configure --auth-token on the guest listener".to_owned(),
        });
    }
    Ok(())
}

/// Copies the host OVMF/AAVMF NVRAM template into `efi_vars` so each VM gets
/// its own writable UEFI variable store.
pub(crate) fn create_efi_vars(efi_vars: &Path, secure_boot: bool) -> Result<()> {
    let host = HostCapabilities::probe();
    let pair = if secure_boot {
        host.ovmf_secboot
            .as_ref()
            .ok_or_else(|| Error::Framework(host.missing_for_windows().join("; ")))?
    } else {
        host.ovmf
            .as_ref()
            .ok_or_else(|| Error::Framework(host.missing_for_linux().join("; ")))?
    };
    std::fs::copy(&pair.vars_template, efi_vars)
        .map(|_| ())
        .map_err(|source| store::write_error(efi_vars, source))
}

fn connect_agent_socket(agent_sock: &Path, name: &Name) -> agent::Result<UnixStream> {
    let deadline = Instant::now() + agent::CONNECT;
    loop {
        match UnixStream::connect(agent_sock) {
            Ok(stream) => return Ok(stream),
            Err(error) => {
                if Instant::now() >= deadline {
                    return Err(agent::Error::Unreachable {
                        name: name.clone(),
                        reason: error.to_string(),
                    });
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    }
}

fn exchange_virtio_serial(
    slot: &Mutex<Option<UnixStream>>,
    agent_sock: &Path,
    name: &Name,
    request: &agent::Request,
    read_timeout: Duration,
    write_timeout: Duration,
) -> agent::Result<Vec<u8>> {
    let mut guard = slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut reused = guard.is_some();
    loop {
        if guard.is_none() {
            *guard = Some(connect_agent_socket(agent_sock, name)?);
        }
        let Some(stream) = guard.as_ref() else {
            return Err(agent::Error::Unreachable {
                name: name.clone(),
                reason: "virtio-serial agent stream closed".to_owned(),
            });
        };
        if let Err(error) = stream
            .set_read_timeout(Some(read_timeout))
            .and_then(|()| stream.set_write_timeout(Some(write_timeout)))
        {
            *guard = None;
            return Err(agent::Error::Io(error));
        }
        match sheprd_machine_protocol::exchange(stream, request) {
            Ok(reply) => return Ok(reply),
            Err(error) => {
                // Drop the broken or out-of-sync stream so stale bytes cannot
                // desynchronize subsequent framed exchanges.
                *guard = None;
                // Only auto-retry a read-only `Hello` probe once on a reused
                // stream so side-effecting ops (`Exec`/`Click`/`Type`/`Key`)
                // are never executed twice.
                let retryable = reused
                    && matches!(request, agent::Request::Hello)
                    && matches!(error, sheprd_machine_protocol::Error::Io(_));
                if retryable {
                    reused = false;
                    continue;
                }
                return Err(error.into());
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use std::{
        io::{Read as _, Write as _},
        os::unix::net::UnixListener,
        sync::atomic::{AtomicUsize, Ordering},
    };

    fn read_frame(stream: &mut UnixStream) -> std::io::Result<Vec<u8>> {
        let mut hdr = [0u8; 4];
        stream.read_exact(&mut hdr)?;
        let len = u32::from_be_bytes(hdr) as usize;
        let mut body = vec![0u8; len];
        stream.read_exact(&mut body)?;
        Ok(body)
    }

    fn write_frame(stream: &mut UnixStream, body: &[u8]) -> std::io::Result<()> {
        let len = u32::try_from(body.len()).unwrap_or(0);
        stream.write_all(&len.to_be_bytes())?;
        stream.write_all(body)?;
        stream.flush()
    }

    #[test]
    fn virtio_serial_reuses_single_persistent_connection_across_requests() {
        let dir = tempfile::tempdir().expect("tempdir");
        let sock = dir.path().join("agent.sock");
        let listener = UnixListener::bind(&sock).expect("bind unix listener");
        let accepted = Arc::new(AtomicUsize::new(0));
        let accepted_bg = accepted.clone();

        let server = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().expect("accept");
            accepted_bg.fetch_add(1, Ordering::SeqCst);
            for _ in 0..3 {
                let req = read_frame(&mut conn).expect("read req");
                assert!(!req.is_empty());
                write_frame(&mut conn, br#"{"ok":true}"#).expect("write reply");
            }
        });

        let slot = Mutex::new(None);
        let name = Name::try_from("ubuntu-dev".to_owned()).expect("name");
        for _ in 0..3 {
            let reply = exchange_virtio_serial(
                &slot,
                &sock,
                &name,
                &agent::Request::Hello,
                Duration::from_secs(2),
                Duration::from_secs(2),
            )
            .expect("exchange");
            assert_eq!(reply, br#"{"ok":true}"#);
        }

        server.join().expect("server thread");
        assert_eq!(accepted.load(Ordering::SeqCst), 1);
        assert!(slot.lock().expect("lock").is_some());
    }

    #[test]
    fn virtio_serial_reconnects_once_for_hello_when_reused_stream_closes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let sock = dir.path().join("agent.sock");
        let listener = UnixListener::bind(&sock).expect("bind unix listener");
        let accepted = Arc::new(AtomicUsize::new(0));
        let accepted_bg = accepted.clone();

        let server = std::thread::spawn(move || {
            // Connection 1 serves one Hello then drops.
            let (mut conn1, _) = listener.accept().expect("accept 1");
            accepted_bg.fetch_add(1, Ordering::SeqCst);
            let _ = read_frame(&mut conn1).expect("read 1");
            write_frame(&mut conn1, br#"{"ok":true,"n":1}"#).expect("write 1");
            drop(conn1);

            // Connection 2 serves the retried Hello after reconnect.
            let (mut conn2, _) = listener.accept().expect("accept 2");
            accepted_bg.fetch_add(1, Ordering::SeqCst);
            let _ = read_frame(&mut conn2).expect("read 2");
            write_frame(&mut conn2, br#"{"ok":true,"n":2}"#).expect("write 2");
        });

        let slot = Mutex::new(None);
        let name = Name::try_from("ubuntu-dev".to_owned()).expect("name");
        let r1 = exchange_virtio_serial(
            &slot,
            &sock,
            &name,
            &agent::Request::Hello,
            Duration::from_secs(2),
            Duration::from_secs(2),
        )
        .expect("first hello");
        assert_eq!(r1, br#"{"ok":true,"n":1}"#);

        let r2 = exchange_virtio_serial(
            &slot,
            &sock,
            &name,
            &agent::Request::Hello,
            Duration::from_secs(2),
            Duration::from_secs(2),
        )
        .expect("reconnected hello");
        assert_eq!(r2, br#"{"ok":true,"n":2}"#);

        server.join().expect("server thread");
        assert_eq!(accepted.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn tcp_auth_probe_rejects_unauthenticated_listener_and_accepts_enforcing_listener() {
        use std::net::TcpListener;

        let name = Name::try_from("custom-tcp".to_owned()).expect("name");

        // Case 1: insecure guest listener accepts unauthenticated `hello` -> refused.
        let bad_listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind bad");
        let bad_port = bad_listener.local_addr().expect("addr").port();
        let bad_server = std::thread::spawn(move || {
            let (mut conn, _) = bad_listener.accept().expect("accept bad");
            let mut hdr = [0u8; 4];
            conn.read_exact(&mut hdr).expect("hdr");
            let len = u32::from_be_bytes(hdr) as usize;
            let mut body = vec![0u8; len];
            conn.read_exact(&mut body).expect("body");
            let reply = br#"{"ok":true,"version":1}"#;
            conn.write_all(&(reply.len() as u32).to_be_bytes())
                .expect("len");
            conn.write_all(reply).expect("reply");
        });
        let bad_res = verify_tcp_agent_enforces_auth(
            bad_port,
            &name,
            Duration::from_secs(2),
            Duration::from_secs(2),
        );
        assert!(matches!(bad_res, Err(agent::Error::Unreachable { .. })));
        bad_server.join().expect("bad server");

        // Case 2: enforcing guest listener rejects unauthenticated `hello` (`ok: false`) -> verified.
        let good_listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind good");
        let good_port = good_listener.local_addr().expect("addr").port();
        let good_server = std::thread::spawn(move || {
            let (mut conn, _) = good_listener.accept().expect("accept good");
            let mut hdr = [0u8; 4];
            conn.read_exact(&mut hdr).expect("hdr");
            let len = u32::from_be_bytes(hdr) as usize;
            let mut body = vec![0u8; len];
            conn.read_exact(&mut body).expect("body");
            let reply = br#"{"ok":false,"error":"invalid","message":"missing auth"}"#;
            conn.write_all(&(reply.len() as u32).to_be_bytes())
                .expect("len");
            conn.write_all(reply).expect("reply");
        });
        let good_res = verify_tcp_agent_enforces_auth(
            good_port,
            &name,
            Duration::from_secs(2),
            Duration::from_secs(2),
        );
        assert!(good_res.is_ok());
        good_server.join().expect("good server");
    }
}

//! Live virtual machine lifecycle state on the main thread.
//!
//! A machine belongs to the app, not to a window or a tab: its tab can close
//! or move to another window while it runs. All Apple Virtualization.framework
//! types and unsafe calls stay behind [`super::backend::apple`]; this module
//! owns lifecycle transitions, view attachment policy, capacity admission, and
//! capability checks.

#[cfg(target_os = "macos")]
use super::backend::apple::{self, AppleVm as HostVm, View};
#[cfg(target_os = "linux")]
use super::backend::kvm::{KvmVm as HostVm, RfbSession};
use super::{
    Display, Error, Name, Result, agent, backend::StopReason, configuration::Bundle,
    metadata::MachineCapabilities, quit, store,
};
use gpui::{App, AsyncApp, Task};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::HashMap,
    rc::Rc,
};
#[cfg(target_os = "macos")]
use std::{os::fd::OwnedFd, path::PathBuf};

/// A machine that exists, its backend handle, and its active capabilities.
#[derive(Clone)]
struct Live {
    vm: HostVm,
    os: super::metadata::GuestOs,
    capabilities: MachineCapabilities,
    /// Guest RAM allocation in GiB, used to enforce host memory headroom.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    memory_gib: u16,
    /// Whether the user asked for the display to follow the tab.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fit: bool,
}

impl Live {
    #[cfg(target_os = "macos")]
    fn auto_resize(&self) -> bool {
        self.fit && self.capabilities.dynamic_display
    }
}

enum Phase {
    Stopped,
    /// Files are being read, or the machine is booting or resuming.
    Starting(Option<Live>),
    Running(Live),
    /// Its state is being written; it stops once that is done.
    Saving(Live),
    Failed(String),
}

impl Phase {
    fn live(&self) -> Option<&Live> {
        match self {
            Self::Running(live) | Self::Saving(live) | Self::Starting(Some(live)) => Some(live),
            Self::Stopped | Self::Starting(None) | Self::Failed(_) => None,
        }
    }
}

/// What a machine is doing, for the window to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Stopped,
    Starting,
    Running,
    Saving,
    Failed(String),
}

struct Entry {
    phase: Phase,
    /// Every tab's native view on it (macOS), each shown once it runs.
    #[cfg(target_os = "macos")]
    views: Vec<View>,
    /// Its files are going, so nothing may start it.
    held: bool,
}

impl Default for Entry {
    fn default() -> Self {
        Self {
            phase: Phase::Stopped,
            #[cfg(target_os = "macos")]
            views: Vec::new(),
            held: false,
        }
    }
}

thread_local! {
    static MACHINES: RefCell<HashMap<Name, Entry>> = RefCell::default();
    /// For the backend's callbacks, which arrive with no `App` at hand.
    static APP: OnceCell<AsyncApp> = const { OnceCell::new() };
    /// Set as the app quits, so no machine starts that the quit does not know.
    static CLOSED: Cell<bool> = const { Cell::new(false) };
}

/// Called by the host backend when a live VM stops on its own or fails.
pub(super) fn on_backend_stopped(name: Name, reason: StopReason) {
    let phase = match reason {
        StopReason::GuestStopped => Phase::Stopped,
        StopReason::Failed(message) => Phase::Failed(message),
    };
    if let Some(app) = app() {
        app.update(|cx| set_phase(&name, phase, cx));
    }
}

/// Starts no machine from now on: the app is quitting.
pub(super) fn close() {
    CLOSED.set(true);
}

pub(super) fn reopen() {
    CLOSED.set(false);
}

/// Whether machine `name` may start.
fn startable(name: &Name) -> bool {
    !CLOSED.get() && !with(name, |machine| machine.held)
}

pub(super) fn app() -> Option<AsyncApp> {
    APP.with(|app| app.get().cloned())
}

fn with<T>(name: &Name, read: impl FnOnce(&mut Entry) -> T) -> T {
    MACHINES.with(|machines| read(machines.borrow_mut().entry(name.clone()).or_default()))
}

/// What machine `name` is doing.
pub(crate) fn status(name: &Name) -> Status {
    MACHINES.with(
        |machines| match machines.borrow().get(name).map(|m| &m.phase) {
            None | Some(Phase::Stopped) => Status::Stopped,
            Some(Phase::Starting(_)) => Status::Starting,
            Some(Phase::Running(_)) => Status::Running,
            Some(Phase::Saving(_)) => Status::Saving,
            Some(Phase::Failed(message)) => Status::Failed(message.clone()),
        },
    )
}

/// Capabilities reported by a currently live machine, or `None` when stopped.
pub(super) fn live_capabilities(name: &Name) -> Option<MachineCapabilities> {
    MACHINES.with(|machines| {
        machines
            .borrow()
            .get(name)
            .and_then(|entry| entry.phase.live())
            .map(|live| live.capabilities)
    })
}

/// Guest OS of a currently live machine, or `None` when stopped.
pub(crate) fn guest_os(name: &Name) -> Option<super::metadata::GuestOs> {
    MACHINES.with(|machines| {
        machines
            .borrow()
            .get(name)
            .and_then(|entry| entry.phase.live())
            .map(|live| live.os)
    })
}

/// Opens a raw vsock connection to the guest agent in running machine `name`
/// for persistent binary streaming (`op: "stream"`).
#[cfg(target_os = "macos")]
pub(super) fn connect_agent(name: &Name, port: u32, cx: &mut App) -> Task<agent::Result<OwnedFd>> {
    let vm = MACHINES.with(
        |machines| match machines.borrow().get(name).map(|m| &m.phase) {
            Some(Phase::Running(live)) => Some(live.vm.clone()),
            _ => None,
        },
    );
    match vm {
        Some(vm) => vm.connect_vsock(name, port, cx),
        None => Task::ready(Err(agent::Error::NotRunning(name.clone()))),
    }
}

/// Exchanges one framed JSON request/reply with the guest agent in running
/// machine `name`, handling transport serialization inside the host backend.
pub(super) fn exchange_agent(
    name: &Name,
    port: u32,
    request: agent::Request,
    read_timeout: std::time::Duration,
    write_timeout: std::time::Duration,
    cx: &mut App,
) -> Task<agent::Result<Vec<u8>>> {
    let vm = MACHINES.with(
        |machines| match machines.borrow().get(name).map(|m| &m.phase) {
            Some(Phase::Running(live)) => Some(live.vm.clone()),
            _ => None,
        },
    );
    match vm {
        #[cfg(target_os = "macos")]
        Some(vm) => {
            let task = vm.connect_vsock(name, port, cx);
            let background = cx.background_executor().clone();
            cx.spawn(async move |_: &mut AsyncApp| {
                let fd = task.await?;
                background
                    .spawn(async move {
                        let stream = std::os::unix::net::UnixStream::from(fd);
                        stream
                            .set_read_timeout(Some(read_timeout))
                            .map_err(agent::Error::Io)?;
                        stream
                            .set_write_timeout(Some(write_timeout))
                            .map_err(agent::Error::Io)?;
                        sheprd_machine_protocol::exchange(&stream, &request)
                            .map_err(agent::Error::from)
                    })
                    .await
            })
        }
        #[cfg(target_os = "linux")]
        Some(vm) => {
            let _ = port;
            vm.exchange_agent(name, request, read_timeout, write_timeout, cx)
        }
        None => Task::ready(Err(agent::Error::NotRunning(name.clone()))),
    }
}

/// Live local RFB display session for a running Linux KVM VM, if active.
#[cfg(target_os = "linux")]
pub(crate) fn display_session(name: &Name) -> Option<RfbSession> {
    MACHINES.with(|machines| {
        machines
            .borrow()
            .get(name)
            .and_then(|entry| entry.phase.live())
            .and_then(|live| live.vm.display_session())
    })
}

/// True when `name` is a running Custom QEMU VM booted with an empty disk and
/// no attached installer ISO.
#[cfg(target_os = "linux")]
pub(crate) fn custom_unbootable_hint(name: &Name) -> bool {
    MACHINES.with(|machines| {
        machines
            .borrow()
            .get(name)
            .and_then(|entry| entry.phase.live())
            .is_some_and(|live| live.vm.custom_unbootable_hint())
    })
}

/// The machines taking this host's memory and CPU, whether a tab shows them
/// or not, by name.
pub(crate) fn running() -> Vec<Name> {
    let mut names: Vec<Name> = MACHINES.with(|machines| {
        machines
            .borrow()
            .iter()
            .filter(|(_, machine)| {
                matches!(
                    machine.phase,
                    Phase::Starting(_) | Phase::Running(_) | Phase::Saving(_)
                )
            })
            .map(|(name, _)| name.clone())
            .collect()
    });
    names.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    names
}

/// Starting and saving guests still occupy a slot. Called on the app thread.
pub(crate) fn capacity() -> crate::control::protocol::tabs::MachineCapacity {
    let in_use = u32::try_from(running().len())
        .unwrap_or(u32::MAX)
        .saturating_add(u32::from(crate::machine::install::occupies_slot()));
    #[cfg(target_os = "linux")]
    {
        let limit = super::Limits::host_kvm_slot_limit(super::settings::configured_max_active());
        crate::control::protocol::tabs::MachineCapacity::new_with_limit(in_use, limit)
    }
    #[cfg(not(target_os = "linux"))]
    {
        crate::control::protocol::tabs::MachineCapacity::new(in_use)
    }
}

/// Opening an already active guest needs no new slot.
pub(crate) fn check_capacity(name: &Name) -> Result<()> {
    check_capacity_for(status(name), capacity())
}

/// [`check_capacity`] against `capacity`, which also counts other
/// programs' VMs ([`super::lend::Survey`]).
pub(crate) fn check_capacity_in(
    name: &Name,
    capacity: crate::control::protocol::tabs::MachineCapacity,
) -> Result<()> {
    check_capacity_for(status(name), capacity)
}

fn check_capacity_for(
    status: Status,
    capacity: crate::control::protocol::tabs::MachineCapacity,
) -> Result<()> {
    if matches!(status, Status::Stopped | Status::Failed(_)) && capacity.available == 0 {
        return Err(Error::Capacity {
            in_use: capacity.in_use,
            limit: capacity.limit,
        });
    }
    Ok(())
}

/// A new view on machine `name`, started if it is not running.
#[cfg(target_os = "macos")]
pub(crate) fn view(name: &Name, cx: &mut App) -> Result<View> {
    let view = apple::create_view()?;
    with(name, |machine| {
        if let Some(live) = machine.phase.live() {
            apple::attach_view(&view, &live.vm, live.auto_resize());
        }
        machine.views.push(view.clone());
    });
    start(name, cx);
    Ok(view)
}

/// Forgets `view`, whose tab closed. The machine goes on running.
#[cfg(target_os = "macos")]
pub(crate) fn release(view: &View) {
    MACHINES.with(|machines| {
        for machine in machines.borrow_mut().values_mut() {
            machine.views.retain(|held| !std::ptr::eq(&**held, &**view));
        }
    });
    apple::detach_view(view);
}

/// Records what machine `name` does now, and redraws what shows it. A machine
/// that stopped leaves its views.
fn set_phase(name: &Name, phase: Phase, cx: &mut App) {
    with(name, |machine| {
        #[cfg(target_os = "macos")]
        if machine.phase.live().is_some() && phase.live().is_none() {
            for view in &machine.views {
                apple::detach_view(view);
            }
        }
        machine.phase = phase;
    });
    cx.refresh_windows();
}

fn fail(name: &Name, error: &Error, cx: &mut App) {
    tracing::warn!(%name, %error, "Machine failed");
    let message = crate::i18n::Localize::localize(error);
    set_phase(name, Phase::Failed(message), cx);
}

pub(crate) fn install_quit(cx: &mut App) {
    APP.with(|app| {
        app.get_or_init(|| cx.to_async());
    });
    quit::install(cx);
}

/// Starts machine `name` unless it is already on its way, resuming it if it
/// was saved. A failure shows through [`status`].
pub(crate) fn start(name: &Name, cx: &mut App) {
    let free = with(name, |machine| {
        matches!(machine.phase, Phase::Stopped | Phase::Failed(_))
    });
    if !free || !startable(name) {
        return;
    }
    if let Err(error) = check_capacity(name) {
        return fail(name, &error, cx);
    }
    install_quit(cx);
    set_phase(name, Phase::Starting(None), cx);
    let name = name.clone();
    let read = cx.background_executor().spawn({
        let name = name.clone();
        async move { Bundle::read(&name) }
    });
    cx.spawn(async move |cx: &mut AsyncApp| {
        let bundle = read.await;
        cx.update(|cx| {
            // A quit or a delete came while the files were read. Nothing runs
            // yet, so the start just ends here.
            if !startable(&name) {
                return set_phase(&name, Phase::Stopped, cx);
            }
            if let Some(bundle) = bundle.as_ref().ok()
                && let Some(opening) = bundle.guide
            {
                super::guide::begin_for(&name, bundle.guest.os, opening, cx);
            }
            let watch_linux = bundle
                .as_ref()
                .is_ok_and(|bundle| bundle.guest.os == super::metadata::GuestOs::Linux);
            if let Err(error) = bundle.and_then(|bundle| build(&name, &bundle, cx)) {
                fail(&name, &error, cx);
            } else if watch_linux {
                super::readiness::begin(&name, cx);
            }
        });
    })
    .detach();
}

/// Total RAM (in GiB) committed to currently active guests other than `excluding`.
#[cfg(target_os = "linux")]
fn allocated_memory_gib(excluding: &Name) -> u32 {
    MACHINES.with(|machines| {
        machines
            .borrow()
            .iter()
            .filter(|(other, _)| *other != excluding)
            .filter_map(|(_, entry)| entry.phase.live())
            .fold(0u32, |acc, live| {
                acc.saturating_add(u32::from(live.memory_gib))
            })
    })
}

/// Builds machine `name` from `bundle`, shows it in the views waiting for it,
/// and boots or resumes it.
fn build(name: &Name, bundle: &Bundle, cx: &mut App) -> Result<()> {
    agent::reset_frame_capability(name);
    super::stream::reset_capability(name.as_str(), cx);
    #[cfg(target_os = "linux")]
    super::Limits::host_check_memory_budget(
        allocated_memory_gib(name),
        bundle.settings.memory_gib,
    )?;
    let vm = HostVm::create(name.clone(), bundle)?;
    let live = Live {
        vm,
        os: bundle.guest.os,
        capabilities: bundle.capabilities(),
        memory_gib: bundle.settings.memory_gib,
        fit: bundle.settings.display == Display::Fit,
    };
    #[cfg(target_os = "macos")]
    with(name, |machine| {
        for view in &machine.views {
            apple::attach_view(view, &live.vm, live.auto_resize());
        }
    });
    set_phase(name, Phase::Starting(Some(live.clone())), cx);
    #[cfg(target_os = "macos")]
    match &bundle.saved {
        Some(state) if live.capabilities.save_restore => restore(name, live, state.clone(), cx),
        _ => boot(name, live, cx),
    }
    #[cfg(target_os = "linux")]
    boot(name, live, cx);
    Ok(())
}

fn boot(name: &Name, live: Live, cx: &mut App) {
    let vm = live.vm.clone();
    vm.start(cx.to_async(), started(name.clone(), live));
}

/// What ends a start or a resume.
fn started(name: Name, live: Live) -> impl FnOnce(Option<String>, &mut App) + 'static {
    move |error, cx| match error {
        None => set_phase(&name, Phase::Running(live), cx),
        Some(message) => fail(&name, &Error::Framework(message), cx),
    }
}

/// Removes machine `name`'s saved state off the main thread, then calls `then`.
#[cfg(target_os = "macos")]
fn discard(name: Name, cx: &mut App, then: impl FnOnce(Name, Result<()>, &mut App) + 'static) {
    let removal = cx.background_executor().spawn({
        let name = name.clone();
        async move { store::discard_state(&name) }
    });
    cx.spawn(async move |cx: &mut AsyncApp| {
        let removed = removal.await;
        cx.update(|cx| then(name, removed, cx));
    })
    .detach();
}

/// Gives up on a machine whose saved state cannot be removed. Its guest must
/// not run while that state remains: the next launch would resume it over a
/// disk that moved on. Stopped here the two still match.
#[cfg(target_os = "macos")]
fn abandon(name: Name, live: &Live, error: Error, cx: &mut App) {
    halt(live, cx, move |refusal, cx| {
        if let Some(message) = refusal {
            tracing::warn!(%name, %message, "Cannot stop a machine");
        }
        fail(&name, &error, cx);
    });
}

/// Resumes from `state`. The state goes before the guest runs: resumed twice,
/// it would no longer match the disk. One that cannot be read boots afresh,
/// as after a power cut.
#[cfg(target_os = "macos")]
fn restore(name: &Name, live: Live, state: PathBuf, cx: &mut App) {
    let vm = live.vm.clone();
    let name = name.clone();
    vm.restore(&state, cx.to_async(), move |error, cx| {
        // A quit or a delete came during the restore. The guest has not run,
        // so the state still matches the disk: it stays for the next launch.
        if !startable(&name) {
            return force_stop(&name, &live, cx);
        }
        discard(name, cx, move |name, removed, cx| {
            if let Err(removal) = removed {
                return abandon(name, &live, removal, cx);
            }
            match error {
                None => {
                    let vm = live.vm.clone();
                    vm.resume(cx.to_async(), started(name, live));
                }
                Some(message) => {
                    tracing::warn!(%name, %message, "Cannot resume a machine; booting it");
                    boot(&name, live, cx);
                }
            }
        });
    });
}

/// Saves machine `name` and stops it, so it next resumes where it was. One
/// that is not running has nothing to save. Returns an unsupported-capability
/// error if the guest/backend does not support save/restore.
pub(crate) fn suspend(name: &Name, cx: &mut App) -> Result<()> {
    let live = with(name, |machine| match &machine.phase {
        Phase::Running(live) => Some(live.clone()),
        _ => None,
    });
    let Some(live) = live else {
        return Ok(());
    };
    if !live.capabilities.save_restore {
        return Err(Error::UnsupportedCapability {
            name: name.clone(),
            capability: "save/restore",
        });
    }
    #[cfg(target_os = "macos")]
    {
        let state = store::state_file(name)?;
        set_phase(name, Phase::Saving(live.clone()), cx);
        let name = name.clone();
        let vm = live.vm.clone();
        vm.pause(cx.to_async(), move |error, cx| match error {
            Some(message) => refused(&name, &live, &message, cx),
            None => save(name, live, &state, cx),
        });
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        let _ = cx;
        Err(Error::UnsupportedCapability {
            name: name.clone(),
            capability: "save/restore",
        })
    }
}

/// Writes the paused machine to `state`, then stops it.
#[cfg(target_os = "macos")]
fn save(name: Name, live: Live, state: &std::path::Path, cx: &mut App) {
    let vm = live.vm.clone();
    vm.save_state(state, cx.to_async(), move |error, cx| {
        let Some(message) = error else {
            return force_stop(&name, &live, cx);
        };
        // Half a state must not be resumed.
        discard(name, cx, move |name, removed, cx| {
            if let Err(removal) = removed {
                return abandon(name, &live, removal, cx);
            }
            let vm = live.vm.clone();
            vm.resume(cx.to_async(), move |_, cx| {
                refused(&name, &live, &message, cx);
            });
        });
    });
}

#[cfg(target_os = "macos")]
fn refused(name: &Name, live: &Live, message: &str, cx: &mut App) {
    tracing::warn!(%name, %message, "Cannot save a machine");
    set_phase(name, Phase::Running(live.clone()), cx);
}

/// Stops the machine at once, as a power cut would. `then` hears any refusal.
fn halt(live: &Live, cx: &mut App, then: impl FnOnce(Option<String>, &mut App) + 'static) {
    live.vm.stop(cx.to_async(), then);
}

/// Stops a machine whose state is saved, or whose graceful shutdown timed out.
fn force_stop(name: &Name, live: &Live, cx: &mut App) {
    let name = name.clone();
    halt(live, cx, move |error, cx| {
        if let Some(message) = error {
            tracing::warn!(%name, %message, "Cannot stop a machine");
        }
        set_phase(&name, Phase::Stopped, cx);
    });
}

/// Force-stops a running machine on app quit when save/restore is unavailable
/// and graceful shutdown did not complete in time.
pub(super) fn force_stop_running(name: &Name, cx: &mut App) {
    let live = with(name, |machine| match &machine.phase {
        Phase::Running(live) => Some(live.clone()),
        _ => None,
    });
    if let Some(live) = live {
        set_phase(name, Phase::Saving(live.clone()), cx);
        force_stop(name, &live, cx);
    }
}

/// Synchronously terminates every active Linux KVM guest during app quit so no
/// QEMU or `swtpm` process can outlive Sheprd.
#[cfg(target_os = "linux")]
pub(super) fn force_stop_all_sync() {
    let vms: Vec<HostVm> = MACHINES.with(|machines| {
        let mut map = machines.borrow_mut();
        let mut live_vms = Vec::new();
        for entry in map.values_mut() {
            if let Some(live) = entry.phase.live() {
                live_vms.push(live.vm.clone());
                entry.phase = Phase::Stopped;
            }
        }
        live_vms
    });
    std::thread::scope(|scope| {
        for vm in &vms {
            scope.spawn(move || vm.force_stop_sync());
        }
    });
}

/// Asks the guest to shut down, as its power button would. It may ask its
/// user first; the machine stops when it has, which the backend delegate hears.
pub(crate) fn shut_down(name: &Name) -> Result<()> {
    let live = with(name, |machine| machine.phase.live().cloned());
    let Some(live) = live else {
        return Ok(());
    };
    live.vm.request_stop()
}

/// Stops machine `name` if it runs, then deletes everything it holds. Nothing
/// starts it meanwhile. `done` hears how that went.
pub(crate) fn delete(name: &Name, cx: &mut App, done: impl FnOnce(Result<()>, &mut App) + 'static) {
    if with(name, |machine| std::mem::replace(&mut machine.held, true)) {
        return done(Err(Error::Busy(name.clone())), cx);
    }
    let name = name.clone();
    cx.spawn(async move |cx: &mut AsyncApp| {
        let removed = match stop_for_delete(&name, cx).await {
            Ok(()) => {
                let name = name.clone();
                cx.background_executor()
                    .spawn(async move { store::delete(&name) })
                    .await
            }
            Err(error) => Err(error),
        };
        cx.update(|cx| {
            if removed.is_ok() {
                // Tabs still naming it keep their views, so a machine made
                // later under this name shows in them.
                MACHINES.with(|machines| {
                    if let Some(entry) = machines.borrow_mut().get_mut(&name) {
                        *entry = Entry {
                            #[cfg(target_os = "macos")]
                            views: std::mem::take(&mut entry.views),
                            ..Entry::default()
                        };
                    }
                });
                // A machine made later under this name starts its setup over.
                super::guide::forget(&name);
                super::readiness::forget(&name);
            } else {
                with(&name, |machine| machine.held = false);
            }
            cx.refresh_windows();
            done(removed, cx);
        });
    })
    .detach();
}

/// Keeps stopped machine `name` as image `image`. Nothing starts it meanwhile.
/// `done` hears how that went.
pub(crate) fn save_image(
    name: &Name,
    image: Name,
    cx: &mut App,
    done: impl FnOnce(Result<()>, &mut App) + 'static,
) {
    if status(name) != Status::Stopped
        || with(name, |machine| std::mem::replace(&mut machine.held, true))
    {
        return done(Err(Error::Busy(name.clone())), cx);
    }
    let name = name.clone();
    cx.spawn(async move |cx: &mut AsyncApp| {
        let source = name.clone();
        let saved = cx
            .background_executor()
            .spawn(async move { super::image::save(&source, &image) })
            .await;
        cx.update(|cx| {
            with(&name, |machine| machine.held = false);
            done(saved, cx);
        });
    })
    .detach();
}

/// Sees machine `name` stopped, as its disk stays open until then. A start or
/// a save in progress is waited out: the framework refuses to stop a machine
/// midway through one, and their completions would write over the phase.
async fn stop_for_delete(name: &Name, cx: &mut AsyncApp) -> Result<()> {
    let refusal = Rc::new(Cell::new(None));
    loop {
        if let Some(message) = refusal.take() {
            return Err(Error::Framework(message));
        }
        let next = with(name, |machine| match &machine.phase {
            Phase::Stopped | Phase::Failed(_) => None,
            Phase::Running(live) => Some(Some(live.clone())),
            Phase::Starting(_) | Phase::Saving(_) => Some(None),
        });
        match next {
            None => return Ok(()),
            Some(Some(live)) => cx.update(|cx| {
                // Saving, so that this stop is asked for once.
                set_phase(name, Phase::Saving(live.clone()), cx);
                let name = name.clone();
                let refusal = refusal.clone();
                halt(&live.clone(), cx, move |error, cx| {
                    let phase = match error {
                        None => Phase::Stopped,
                        Some(_) => Phase::Running(live),
                    };
                    refusal.set(error);
                    set_phase(&name, phase, cx);
                });
            }),
            Some(None) => cx.background_executor().timer(quit::POLL).await,
        }
    }
}

#[cfg(test)]
mod tests;

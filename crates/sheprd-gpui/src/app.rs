//! Process bootstrap and window opening. CLI parsing and the updater helper
//! run before GPUI starts, so an invalid option or `--build-info` exits without
//! ever creating a window.
// i18n: migrated

use crate::i18n::{Localize, fl};
use crate::{
    APP_VERSION, Hide, HideOthers, Quit, SheprdWindow, ShowAll, ShowLogs, WINDOW_TITLE, app_icon,
    bind_keys, cli,
    config::{Config, Theme},
    diagnostics, icons, log_window, menus, titlebar, updater,
};
#[cfg(feature = "integration-test")]
use crate::{performance, smoke};
#[cfg(feature = "integration-test")]
use anyhow::Result;
use gpui::{prelude::*, *};
use sheprd_client::ConnectTarget;

mod stores;

pub(crate) use stores::Stores;

/// The first frame must not use default density while disk settings load.
/// Load before the UI event loop; later windows reuse the last validated pair.
#[derive(Clone, Default)]
pub(crate) struct InitialAppearance {
    pub config: Config,
    pub theme: Theme,
    pub error: Option<String>,
}

impl Global for InitialAppearance {}

impl InitialAppearance {
    fn load(load: impl FnOnce() -> crate::Result<Config>, light: bool) -> Self {
        match load().and_then(|config| Ok((config.theme(light)?, config))) {
            Ok((theme, config)) => Self {
                config,
                theme,
                error: None,
            },
            Err(error) => Self {
                error: Some(fl!("app-load-config-failed", error = error.localize())),
                ..Self::default()
            },
        }
    }
}

/// Whether the system appearance is light, which picks the side of a
/// `light:…,dark:…` theme and Herdr's light palette.
pub(crate) fn light_appearance(cx: &App) -> bool {
    matches!(
        cx.window_appearance(),
        WindowAppearance::Light | WindowAppearance::VibrantLight
    )
}

/// Startup reads settings before the event loop, when the system appearance
/// is not yet known, so a theme that follows it has both sides resolved and
/// the first frame picks one without any disk work on the UI thread.
pub(crate) struct StartupAppearance {
    dark: InitialAppearance,
    light: Option<Theme>,
}

impl StartupAppearance {
    pub(crate) fn load(load: impl FnOnce() -> crate::Result<Config>) -> Self {
        let dark = InitialAppearance::load(load, false);
        let light = (dark.error.is_none()
            && crate::config::ThemeName::follows_system(&dark.config.theme))
        .then(|| dark.config.theme(true))
        .and_then(|theme| {
            theme
                .inspect_err(|error| tracing::warn!(%error, "Could not load the light theme"))
                .ok()
        });
        Self { dark, light }
    }

    pub(crate) fn select(self, light: bool) -> InitialAppearance {
        match self.light {
            Some(theme) if light => InitialAppearance { theme, ..self.dark },
            _ => self.dark,
        }
    }
}

/// Opens one main window onto `target`. Every window is an independent client
/// of that daemon: its own connection, surface lease, and workspace focus.
/// Dropping the task before it ends cancels the window.
#[cfg(feature = "integration-test")]
pub(crate) fn open_window(
    target: ConnectTarget,
    updater: updater::Updater,
    cx: &mut App,
    fixture: bool,
) -> Task<Result<WindowHandle<SheprdWindow>>> {
    let options = window_options(None, cx);
    cx.open_window(options, build_window(target, updater, fixture))
}

/// Where a window opens and the display its bounds refer to.
pub(crate) type Placement = (Bounds<Pixels>, Option<DisplayId>);

/// A main window's options at `placement`, or where the next one goes.
fn window_options(placement: Option<Placement>, cx: &mut App) -> WindowOptions {
    let (bounds, display_id) = placement.unwrap_or_else(|| {
        // Cascade rather than stack windows exactly, so a new one is visible at once.
        let existing = cx
            .windows()
            .iter()
            .filter(|handle| handle.downcast::<SheprdWindow>().is_some())
            .count();
        let step = px(28. * existing.min(6) as f32);
        let mut bounds = Bounds::centered(None, size(px(1200.), px(780.)), cx);
        bounds.origin += point(step, step);
        crate::window_state::WindowState::placement(bounds, cx)
    });
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id,
        window_min_size: Some(size(px(640.), px(400.))),
        titlebar: Some(titlebar::options(WINDOW_TITLE)),
        app_owns_titlebar_drag: cfg!(target_os = "macos"),
        app_id: Some(crate::constants::LINUX_APP_ID.into()),
        ..Default::default()
    }
}

/// Builds a main window's view onto `target`.
fn build_window(
    target: ConnectTarget,
    updater: updater::Updater,
    #[cfg(feature = "integration-test")] fixture: bool,
) -> impl FnOnce(&mut Window, &mut App) -> Entity<SheprdWindow> + 'static {
    move |window, cx| {
        crate::taskbar::mark(window, cx);
        cx.new(|cx| {
            let mut view = SheprdWindow::new(
                target,
                window,
                cx,
                #[cfg(feature = "integration-test")]
                fixture,
            );
            view.updater = updater;
            crate::window_state::WindowState::observe(window, cx);
            view
        })
    }
}

/// What every run of the app sets up once its stores and first-frame
/// appearance are installed, whichever window shows it: the app's own, or a
/// host's (see [`crate::embed`]), so the two never differ in what they answer
/// or show. `personal` is false for the native test modes, which answer no
/// agents and start nothing of the user's.
pub(crate) fn install_services(personal: bool, cx: &mut App) {
    // Only the user's own app answers agents; native test modes stay private.
    if personal {
        crate::control::install(cx);
        crate::window::system_notifications::install(cx);
        // Nor do they start VS Code.
        crate::code_server::Launcher::install(cx);
        crate::code_server::Hosts::install(cx);
        crate::px0::Launcher::install(cx);
        // Nor do they, or the demo, install or ask the remote control
        // service, or reach other machines. A secondary app leaves what acts
        // for the whole machine to the primary (`instance.rs`).
        let demo = crate::demo::active();
        let primary = !crate::instance::is_secondary();
        if !demo && primary {
            crate::remote::Supervisor::install(cx);
        }
        // Machines added over Bluetooth are reached through their relays, from
        // either app; only the primary keeps the relay broker warm.
        if !demo {
            crate::remote::nearby::desktop::install(cx, primary);
        }
        crate::device_tags::DeviceTags::install(cx);
        // Sheprd's announcements; the demo shows a fixed one offline.
        crate::announcements::Announcements::install(cx);
        crate::remote::host_pull_requests::HostPullRequests::install(cx);
        crate::agent_favorites::AgentFavorites::install(cx);
        crate::agent_read::AgentRead::install(cx);
        if !demo {
            crate::changelog::Changelog::install(cx);
        }
        if !demo && primary {
            crate::relay_sharing::RelaySharing::install(cx);
            crate::fleet::Fleet::install(cx);
        }
        // Nor do they read the user's agent sessions.
        crate::traces::service::Service::install(cx);
        // Nor do they, or the demo, count the person's clicks and keys.
        if !demo {
            crate::habits::install(cx);
        }
        crate::library::service::Service::install(cx);
        crate::text_shortcuts::Store::install(cx);
        #[cfg(feature = "cloud")]
        if !demo && primary {
            crate::cloud::install_idle_checks(cx);
        }
        // Nor do they follow the user's saved SSH host choices.
        let ssh = cx.global::<InitialAppearance>().config.ssh.clone();
        crate::config::ssh_hosts::install(&ssh, cx);
        #[cfg(target_os = "linux")]
        {
            let machine = cx.global::<InitialAppearance>().config.machine.clone();
            crate::machine::install_config(&machine, cx);
        }
    }
    let language = cx.global::<InitialAppearance>().config.language.clone();
    crate::i18n::install(&language, cx);
    app_icon::install();
    #[cfg(target_os = "macos")]
    crate::accessibility::window_focus::install();
    let still_motion = cx.global::<InitialAppearance>().config.power.still_motion;
    crate::motion::set_power_policy(still_motion, cx);
    crate::motion::follow_system(cx);
    crate::contrast::follow_system(cx);
    crate::config::follow_system_accent(cx);
    crate::caffeine::install(cx);
    let start_keep_awake = personal
        && !crate::instance::is_secondary()
        && cx
            .global::<InitialAppearance>()
            .config
            .status_bar
            .keep_awake_on_launch;
    if start_keep_awake {
        crate::caffeine::toggle(cx, |error, _| {
            tracing::warn!(category = "caffeine", %error, "could not start keep-awake on launch");
        });
    }
    crate::endpoint::watch_network();
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    crate::app_badge::install(cx);
    // A Dock quit can arrive before any virtual machine has started.
    #[cfg(target_os = "macos")]
    crate::machine::install_quit(cx);
    cx.on_action(|_: &Quit, cx| crate::machine::request_quit(cx));
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &ShowLogs, cx| log_window::open(cx));
    cx.on_action(|action: &crate::actions::TryDemo, cx| {
        crate::demo::ui::try_demo(action.preset, cx);
    });
    cx.on_action(|_: &crate::actions::ResetDemo, cx| crate::demo::ui::reset(cx));
    cx.on_action(|_: &crate::actions::ExitDemo, cx| cx.quit());
    // The demo's phone daemon is the demo app's own child: it ends with it.
    if crate::demo::active() {
        cx.on_app_quit(|_| {
            crate::demo::phone::stop();
            async {}
        })
        .detach();
    }
    cx.on_action(|action: &crate::actions::TogglePseudoLocale, cx| {
        crate::i18n::toggle_pseudo(action.pseudo, cx);
    });
    cx.on_action(|_: &crate::actions::ToggleSlowAnimations, cx| {
        crate::motion::set_slow(!crate::motion::is_slow());
        // The menu shows the switch checked while it is on.
        menus::install(cx);
        cx.refresh_windows();
    });
    bind_keys(cx);
    menus::install(cx);
}

/// The app's one sound worker. Each window holds its own connection and the
/// daemon sends every notification to each of them, so a worker per window
/// played one notification once per open window.
struct SharedSound(std::rc::Rc<crate::sound::Service>);

impl Global for SharedSound {}

pub(crate) fn shared_sound(cx: &mut App) -> std::rc::Rc<crate::sound::Service> {
    if let Some(shared) = cx.try_global::<SharedSound>() {
        return shared.0.clone();
    }
    let sound = std::rc::Rc::new(crate::sound::Service::new());
    cx.set_global(SharedSound(sound.clone()));
    sound
}

/// Opens another window from inside the focused window's own update.
pub(crate) fn open_additional_window(target: ConnectTarget, cx: &mut App) {
    open_additional_window_then(target, None, |_, _, _| {}, |_| {}, cx);
}

/// Opens another window at `placement` from inside a window's own update,
/// then runs `then` on it before it is shown in front, or `failed` when it
/// cannot be opened.
pub(crate) fn open_additional_window_then(
    target: ConnectTarget,
    placement: Option<Placement>,
    then: impl FnOnce(&mut SheprdWindow, &mut Window, &mut Context<SheprdWindow>) + 'static,
    failed: impl FnOnce(&mut App) + 'static,
    cx: &mut App,
) {
    cx.defer(move |cx| {
        // After any window still opening, which the next one's place counts.
        crate::opening::settled(
            move |cx| open_additional_window_now(target, placement, then, failed, cx),
            cx,
        );
    });
}

fn open_additional_window_now(
    target: ConnectTarget,
    placement: Option<Placement>,
    then: impl FnOnce(&mut SheprdWindow, &mut Window, &mut Context<SheprdWindow>) + 'static,
    failed: impl FnOnce(&mut App) + 'static,
    cx: &mut App,
) {
    let options = window_options(placement, cx);
    crate::opening::window(
        options,
        build_window(
            target,
            updater::Updater::secondary(),
            #[cfg(feature = "integration-test")]
            false,
        ),
        move |opened, cx| {
            let sound = shared_sound(cx);
            match opened {
                Ok(handle) => {
                    let _ = handle.update(cx, |view, window, cx| {
                        view.use_sound(sound);
                        then(view, window, cx);
                        window.activate_window();
                    });
                }
                Err(_) => {
                    tracing::error!("Unable to open an additional Sheprd window");
                    failed(cx);
                }
            }
        },
        cx,
    );
}

/// The private entry points the app starts itself as (the clipboard reader,
/// the updater's helper, restarts, setup and exec relays), run before
/// anything else reads the command line. Every executable that is the app,
/// the Moonframe build's included, must run them first: the app starts
/// `current_exe()` with these arguments and waits for its answer.
pub(crate) fn run_helpers(args: &mut Vec<std::ffi::OsString>) -> Option<std::process::ExitCode> {
    // `sheprd-notify` posts as the app through this while no window runs.
    if let Some(exit) = crate::window::system_notifications::run_post_helper(args) {
        return Some(exit);
    }
    #[cfg(target_os = "macos")]
    if let Some(exit) = crate::window::run_clipboard_helper(args) {
        return Some(exit);
    }
    if let Some(exit) = updater::run_helper(args) {
        return Some(exit);
    }
    // Restart Manager restarts this executable itself; see `restart_manager`.
    if let Some(exit) = crate::restart_manager::hand_off(args) {
        return Some(exit);
    }
    #[cfg(unix)]
    if let Some(exit) = crate::setup_relay::run_helper(args) {
        return Some(exit);
    }
    // The exec relays below read their provider's table, so they need the
    // loader too; setting it reads nothing yet.
    sheprd_remote::config::set_loader(Config::load_remote);
    #[cfg(feature = "azure")]
    if let Some(exit) = crate::azure::sandbox::relay::run_helper(args) {
        return Some(exit);
    }
    #[cfg(feature = "boxd")]
    if let Some(exit) = crate::boxd::relay::run_helper(args) {
        return Some(exit);
    }
    #[cfg(feature = "sprites")]
    if let Some(exit) = crate::sprites::relay::run_helper(args) {
        return Some(exit);
    }
    #[cfg(feature = "opensandbox")]
    if let Some(exit) = crate::opensandbox::relay::run_helper(args) {
        return Some(exit);
    }
    None
}

pub(crate) fn run() -> std::process::ExitCode {
    use cli::{LaunchMode, LaunchOptions};
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(exit) = run_helpers(&mut args) {
        return exit;
    }
    // Before anything reads the environment the demo app replaces.
    if let Some(exit) = crate::demo::enter(&mut args) {
        return exit;
    }
    // A build with the `moonframe` feature opens the Luau window on a plain
    // launch, when the user chose Moonframe; everything else stays
    // the app's own.
    #[cfg(feature = "moonframe")]
    if crate::luau_window::wanted(&args, crate::luau_window::chosen) {
        if let Some(exit) = crate::instance::relaunch_for_moonframe(&args) {
            return exit;
        }
        // Windows reopens it after an update or a restart, as the app's
        // own window; a `--check` of the layout and a second app beside
        // the running one are no such launch.
        if args.is_empty() && !crate::instance::relaunched() {
            crate::restart_manager::register();
        }
        #[cfg(target_os = "macos")]
        crate::metal_latency::install();
        return crate::luau_window::run();
    }
    // A control command asked for JSON gets its usage errors as JSON too.
    let json_errors = cli::control::wants_json(&args);
    let LaunchOptions { target, mut mode } = match LaunchOptions::parse(&args) {
        Ok(options) => options,
        Err(error) if json_errors => {
            println!(
                "{}",
                serde_json::json!({ "error": { "code": "usage", "message": error.to_string() } })
            );
            return std::process::ExitCode::from(2);
        }
        Err(error) => {
            eprintln!(
                // i18n: data
                "{error}\nUsage: sheprd [--classic] [--new-instance] [--socket CLIENT_SOCKET | --session NAME [--dev]]\n       sheprd browser open URL [--workspace ID] [--no-focus]\n       sheprd COMMAND ... (see sheprd --help)"
            );
            return std::process::ExitCode::from(2);
        }
    };
    if let LaunchMode::Control(invocation) = mode {
        return crate::control::run(invocation);
    }
    // A link goes to the app already running, or starts the app with it.
    let mut pending_link = None;
    if let LaunchMode::Link(link) = mode {
        match crate::control::send_link(&link) {
            Ok(_) => return std::process::ExitCode::SUCCESS,
            Err(crate::Error::Control(crate::control::Error::Unavailable { .. })) => {
                // A shared session's secret must not stay in this
                // process's arguments for as long as the app runs.
                #[cfg(any(windows, target_os = "linux"))]
                if crate::link::handoff::wanted(&link)
                    && let Some(exit) = crate::link::handoff::through_new_app(&link)
                {
                    return exit;
                }
                pending_link = Some(link);
                mode = LaunchMode::Normal;
            }
            Err(error) => {
                tracing::warn!(%error, "The running app refused a link");
                eprintln!("{error}");
                return std::process::ExitCode::from(crate::control::exit_status(&error));
            }
        }
    }
    // On Windows and Linux a plain second launch, from the Start menu or
    // desktop launcher, brings the running app forward rather than starting
    // another beside it that could not take the control socket or saved-tab
    // lock. A link it could not hand over starts the app with that link
    // instead.
    // `--new-instance` asks for a secondary app beside it instead.
    #[cfg(any(windows, target_os = "linux"))]
    if pending_link.is_none()
        && !crate::instance::wants_new(&args)
        && let Some(exit) = focus_running(&mode, &target, crate::control::send_focus)
    {
        return exit;
    }
    // A separate app of its own: no daemon, control socket, stores, or updater.
    #[cfg(feature = "mockup")]
    if let LaunchMode::Mockup(options) = mode {
        return crate::mockup::run(options);
    }
    if mode == LaunchMode::BuildInfo {
        print!("{}", cli::build_info());
        return std::process::ExitCode::SUCCESS;
    }
    if mode == LaunchMode::Help {
        println!(
            // i18n: data
            "sheprd [--classic] [--new-instance] [--socket CLIENT_SOCKET | --session NAME [--dev]]\nConnects to Local and saved SSH hosts; never installs remote software.\nStarts the local Herdr daemon if needed; never stops it.\nExplicit --socket and --dev targets are attach-only; --socket isolates the GUI to one existing daemon."
        );
        println!(
            // i18n: data
            "  --build-info        Print the executable's build identity without starting the GUI"
        );
        println!(
            // i18n: data
            "  --classic           Open the classic window rather than the Moonframe one"
        );
        println!(
            // i18n: data
            "  --new-instance      Open another app beside the running one; it saves no app state"
        );
        println!(
            // i18n: data
            "  --demo              Open a demo with made-up projects and agents; touches nothing of yours"
        );
        println!(
            // i18n: data
            "  browser open URL    Show URL in a browser tab of the running app (see browser --help)"
        );
        // i18n: data
        println!("\nCommands for the running app (each with --help):");
        for (name, summary) in cli::control::FAMILIES {
            println!("  {name:<18}{summary}");
        }
        #[cfg(feature = "integration-test")]
        println!(
            // i18n: data
            "  --integration-test  Run native GUI checks (requires explicit --socket)\n  --sidebar-test      Run native sidebar fixtures without connecting to a daemon\n  --performance-test  Measure native dense-terminal hover/scroll without a daemon"
        );
        #[cfg(feature = "mockup")]
        println!(
            // i18n: data
            "  --mockup [--feedback PATH]\n                      Compare the UI variants built in from HERDR_MOCKUP_FILE; must come first"
        );
        return std::process::ExitCode::SUCCESS;
    }
    #[cfg(feature = "integration-test")]
    let integration_test = mode == LaunchMode::Integration;
    #[cfg(feature = "integration-test")]
    let sidebar_test = mode == LaunchMode::Sidebar;
    #[cfg(feature = "integration-test")]
    let performance_test = mode == LaunchMode::Performance;
    #[cfg(feature = "integration-test")]
    if mode != LaunchMode::Normal {
        smoke::EXIT_CODE.store(1, std::sync::atomic::Ordering::SeqCst);
    }
    let startup_failed = std::rc::Rc::new(std::cell::Cell::new(false));
    if let Err(error) = diagnostics::init(crate::log_targets::LOG_TARGETS) {
        // i18n: data
        eprintln!("Unable to initialize diagnostics: {error}");
        return std::process::ExitCode::FAILURE;
    }
    // After the log, which a panic's record goes to.
    crate::crash::install(APP_VERSION);
    // SSH children use the login shell's `ssh` and agent, as the daemon does:
    // launchd's would miss keys such as a security key held by another agent.
    sheprd_client::set_command_environment(crate::login_env::apply);
    tracing::info!(
        version = APP_VERSION,
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH,
        "GPUI client starting"
    );
    if mode == LaunchMode::Normal {
        crate::restart_manager::register();
    }
    // Only read first-frame settings here. Migration, defaults refresh, and font
    // discovery run after opening; CLI and fixtures skip personal settings.
    let appearance = if mode == LaunchMode::Normal {
        // Before anything resolves a config path or the daemon's socket.
        crate::login_env::adopt_config_home();
        let started = std::time::Instant::now();
        let appearance = StartupAppearance::load(Config::load_startup);
        tracing::debug!(
            elapsed_us = started.elapsed().as_micros() as u64,
            "Startup appearance loaded"
        );
        appearance
    } else {
        StartupAppearance {
            dark: InitialAppearance::default(),
            light: None,
        }
    };
    let failed = startup_failed.clone();
    let stores = match Stores::load(mode == LaunchMode::Normal) {
        Ok(stores) => stores,
        Err(error) => {
            tracing::error!(%error, "Cannot acquire saved-tab ownership");
            // i18n: data
            eprintln!("Cannot open saved tabs: {error}");
            return std::process::ExitCode::FAILURE;
        }
    };
    #[cfg(target_os = "macos")]
    crate::metal_latency::install();
    crate::composition::application(&appearance.dark.config)
        .with_assets(icons::Icons)
        .run(move |cx| {
            let window_count = stores.window_count();
            stores.install(cx);
            if let Some(link) = pending_link {
                crate::link::follow::defer(link, cx);
            }
            cx.set_global(appearance.select(light_appearance(cx)));
            install_services(mode == LaunchMode::Normal, cx);
            cx.on_window_closed(move |cx, _| {
                if cx.windows().is_empty() {
                    #[cfg(feature = "integration-test")]
                    if performance_test {
                        std::process::exit(1);
                    }
                    crate::machine::request_quit(cx);
                }
            })
            .detach();
            // Native test modes, CLI invocations, and the demo never start
            // an updater worker.
            let updater = if mode == LaunchMode::Normal
                && !crate::demo::active()
                && !crate::instance::is_secondary()
            {
                let updates = cx.global::<InitialAppearance>().config.updates;
                let mut updater = updater::Updater::start(updates.channel);
                updater.set_auto_update(updates.auto_update);
                updater
            } else {
                updater::Updater::default()
            };
            let options = window_options(None, cx);
            let build = build_window(
                target.clone(),
                updater,
                #[cfg(feature = "integration-test")]
                {
                    sidebar_test || performance_test
                },
            );
            crate::opening::window(
                options,
                build,
                move |opened, cx| {
                    match opened {
                        Ok(_window) => {
                            if mode == LaunchMode::Normal {
                                let sound = shared_sound(cx);
                                let _ = _window.update(cx, |view, _, cx| {
                                    view.use_sound(sound);
                                    view.note_secondary(cx);
                                });
                                for _ in 1..window_count {
                                    open_additional_window(target.clone(), cx);
                                }
                            }
                            #[cfg(feature = "integration-test")]
                            if performance_test {
                                performance::start(_window, cx);
                            }
                            #[cfg(feature = "integration-test")]
                            if integration_test {
                                smoke::start(_window, cx);
                            }
                            #[cfg(feature = "integration-test")]
                            if sidebar_test {
                                smoke::start_sidebar(_window, cx);
                            }
                        }
                        Err(error) => {
                            tracing::error!("Unable to open main window");
                            // i18n: data
                            eprintln!("Unable to open Sheprd window: {error}");
                            failed.set(true);
                            #[cfg(feature = "integration-test")]
                            if performance_test {
                                std::process::exit(1);
                            }
                            cx.quit();
                        }
                    }
                    cx.activate(true);
                },
                cx,
            );
        });
    if startup_failed.get() {
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}

/// For a plain launch, the Local target with nothing else asked, asks the
/// running app to come forward with `send` and returns this process's exit
/// status once it has. `None` starts the app: none answers, or the one that
/// does could not come forward (another version, or a hung window), and a
/// second app beats leaving the click with nothing to show.
#[cfg(any(windows, target_os = "linux", test))]
fn focus_running(
    mode: &cli::LaunchMode,
    target: &ConnectTarget,
    send: impl FnOnce() -> crate::Result<String>,
) -> Option<std::process::ExitCode> {
    if *mode != cli::LaunchMode::Normal || *target != ConnectTarget::Local {
        return None;
    }
    match send() {
        Ok(_) => Some(std::process::ExitCode::SUCCESS),
        Err(crate::Error::Control(crate::control::Error::Unavailable { .. })) => None,
        Err(error) => {
            tracing::warn!(%error, "The running app did not come forward");
            None
        }
    }
}

#[cfg(test)]
mod tests;

//! All of Sheprd in a window Moonframe lays out from `moonframe/app/main.luau`:
//! release builds include the `moonframe` feature. A plain launch opens this
//! window when the user opts in. See [`wanted`].
//! Release builds run the layout compiled into the binary; `moonframe-studio`
//! reads it from this checkout instead, so saving a file reloads it.

use {
    crate::embed::{Action, Drag, Host, HostedState, Menu, Region, Sizes, Stamp, Startup},
    async_channel::{Receiver, Sender, bounded},
    futures_lite::future::or,
    moonframe::{
        Data, Handle, HostView, Moonframe, Native, ViewInit,
        gpui_kit::{component::window_paddings, prelude::*, *},
    },
    serde_json::Value,
    std::{
        cell::RefCell,
        process::ExitCode,
        rc::Rc,
        sync::{Arc, Mutex},
        time::{Duration, Instant},
    },
};

mod budget;
mod details;
mod layouts;
mod material;
mod native_region;
mod new_worktree;
mod theme;

/// Moonframe's name for the app, which names its folders: `~/.config/sheprd`
/// (the user's copies of the layout's files), `~/.cache/sheprd` (the layout
/// written out to run) and `~/.local/state/sheprd` (where the window was, and
/// each mod's state). The classic window keeps its own under `herdr`, so
/// neither reads or writes the other's. Moonframe finds these through `HOME`
/// or the XDG variables, which Windows does not set for apps it starts.
const NAME: &str = "sheprd";
/// The layout, compiled in: a release has no checkout to read it from.
#[cfg(not(feature = "moonframe-studio"))]
#[derive(moonframe::rust_embed::RustEmbed)]
#[crate_path = "moonframe::rust_embed"]
#[folder = "moonframe/app"]
#[exclude = ".DS_Store"]
#[exclude = "*/.DS_Store"]
struct Layout;
/// How often state is read anyway: the machine's load, the activity counts
/// and Git's marks change without the window saying so.
const REFRESH: Duration = Duration::from_secs(2);
/// Actions waiting for the UI: clicks, so few. More are dropped, not queued.
const ACTION_QUEUE: usize = 64;
/// One provider's data: `app.<name>`, published as it changes. Each part of
/// the state has its own, so a change runs only the views that read that part.
#[derive(Clone, Default)]
struct Feed {
    handle: Arc<Mutex<Option<Handle>>>,
    wake: Option<Sender<()>>,
}

impl Feed {
    fn new(wake: Sender<()>) -> Self {
        Self {
            handle: Arc::default(),
            wake: Some(wake),
        }
    }

    /// Whether the provider has started and took `state`.
    fn publish(&self, state: &Value) -> bool {
        let Ok(handle) = self.handle.lock() else {
            return false;
        };
        let Some(handle) = handle.as_ref() else {
            return false;
        };
        handle.publish_json(state);
        true
    }

    /// Publishes `state` unless it is what `last` holds. Whether mods have it:
    /// a provider not started yet gets it when it does.
    fn offer(&self, last: &mut Option<Value>, mut state: Value) -> bool {
        budget::fit(&mut state);
        if last.as_ref() == Some(&state) {
            return true;
        }
        let taken = self.publish(&state);
        if taken {
            *last = Some(state);
        }
        taken
    }
}

impl Native for Feed {
    fn start(&mut self, host: &Handle) -> Result<(), String> {
        if let Ok(mut handle) = self.handle.lock() {
            *handle = Some(host.clone());
        }
        // What was read before this provider started never reached it.
        if let Some(wake) = &self.wake {
            let _ = wake.try_send(());
        }
        Ok(())
    }

    fn tick(&mut self, _: &Handle) {}

    fn receive(&mut self, _: &Handle, _: &str, _: Data) {}
}

/// The `sheprd` provider: `app.sheprd`, and what mods send it.
#[derive(Clone)]
struct Bridge {
    actions: Sender<Action>,
    feed: Feed,
}

impl Native for Bridge {
    fn start(&mut self, host: &Handle) -> Result<(), String> {
        self.feed.start(host)
    }

    fn tick(&mut self, _: &Handle) {}

    fn receive(&mut self, _: &Handle, _: &str, message: Data) {
        if let Some(action) = action(&message) {
            let _ = self.actions.try_send(action);
        }
    }
}

/// The providers state is published through.
#[derive(Clone)]
struct Feeds {
    details_scope: details::Scope,
    device_load: Feed,
    load: Feed,
    main: Feed,
    new_worktree: Feed,
    theme: Feed,
}

/// What each of [`Feeds`] last took.
#[derive(Default)]
struct Published {
    device_load: Option<Value>,
    load: Option<Value>,
    main: Option<Value>,
    new_worktree: Option<Value>,
    theme: Option<Value>,
}

impl Feeds {
    /// Whether every provider has `state`.
    fn offer(&self, last: &mut Published, state: HostedState) -> bool {
        // `palette` is for the toolkit, not mods.
        let enabled =
            state.main["moonframe_tools"] == true && state.main["details_visible"] == true;
        let scope = state.main["workspaces"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["focused"] == true))
            .and_then(|row| row["local_folder"].as_str())
            .filter(|path| enabled && std::path::Path::new(path).is_absolute());
        if let Ok(mut current) = self.details_scope.lock() {
            *current = scope.map(str::to_owned);
        }
        let device_load = self
            .device_load
            .offer(&mut last.device_load, state.device_load);
        let load = self.load.offer(&mut last.load, state.load);
        let main = self.main.offer(&mut last.main, state.main);
        let new_worktree = self
            .new_worktree
            .offer(&mut last.new_worktree, state.new_worktree);
        let theme = self.theme.offer(&mut last.theme, state.theme);
        device_load && load && main && new_worktree && theme
    }
}

/// What a mod's message to `provider:sheprd` asks for, if anything. A row
/// on another device names it with `endpoint`; without one the selected
/// device's is meant.
fn project_group_action(message: &Data) -> Option<Action> {
    let field = |key| message.get(key).and_then(Data::as_str);
    let id = || uuid::Uuid::parse_str(field("id")?).ok();
    match field("project_group")? {
        "create" => Some(Action::CreateProjectGroup(field("name")?.to_owned())),
        "remove" => Some(Action::RemoveProjectGroup(id()?)),
        "fold" => Some(Action::ToggleProjectGroup(id()?)),
        "open" => Some(Action::OpenProjectGroup(id()?)),
        "move" => Some(Action::AssignProjectGroup {
            workspace: field("workspace")?.to_owned(),
            group: if message.get("id").is_some() {
                Some(id()?)
            } else {
                None
            },
        }),
        _ => None,
    }
}

fn action(message: &Data) -> Option<Action> {
    let text = |key: &str| message.get(key).and_then(Data::as_str).map(str::to_owned);
    let flag = |key: &str| message.get(key).and_then(Data::as_bool);
    let endpoint = text("endpoint");
    let menu = |kind: &str| match kind {
        "agent" => text("pane").map(|pane| Menu::Agent {
            endpoint: endpoint.clone(),
            pane,
        }),
        "device" => endpoint.clone().map(Menu::Device),
        "workspace" => text("workspace").map(|workspace| Menu::Workspace {
            endpoint: endpoint.clone(),
            workspace,
        }),
        _ => None,
    };
    text("command")
        .map(Action::Command)
        .or_else(|| {
            text("focus_workspace").map(|workspace| Action::FocusWorkspace {
                endpoint: endpoint.clone(),
                workspace,
            })
        })
        .or_else(|| {
            text("focus_pane").map(|pane| Action::FocusPane {
                endpoint: endpoint.clone(),
                pane,
            })
        })
        .or_else(|| text("panel").map(Action::Panel))
        .or_else(|| text("menu").and_then(|kind| menu(&kind)).map(Action::Menu))
        .or_else(|| {
            text("note").map(|workspace| Action::EditNote {
                endpoint: endpoint.clone(),
                workspace,
            })
        })
        .or_else(|| {
            text("toggle_repository").map(|key| Action::ToggleRepository {
                endpoint: endpoint.clone(),
                key,
            })
        })
        .or_else(|| {
            let target = text("target")?;
            text("move_workspace").map(|workspace| Action::MoveWorkspace {
                workspace,
                target,
                after: flag("after").unwrap_or(false),
            })
        })
        .or_else(|| sidebar_width(message))
        .or_else(|| device_line(message))
        .or_else(|| chat_turn(message))
        .or_else(|| flag("device_picker").map(|_| Action::DevicePicker))
        .or_else(|| flag("device_picker_dismiss").map(|_| Action::DevicePickerDismiss))
        .or_else(|| text("device_key").map(Action::DevicePickerKey))
        .or_else(|| flag("devices_overview").map(|_| Action::DevicesOverview))
        .or_else(|| text("toggle_device").map(Action::ToggleDevice))
        .or_else(|| text("select_device").map(Action::SelectDevice))
        .or_else(|| project_group_action(message))
        .or_else(|| flag("fold_all").map(Action::FoldAll))
        .or_else(|| flag("toggle_agent_sort").map(|_| Action::ToggleAgentSort))
        .or_else(|| flag("toggle_merge_hosts").map(|_| Action::ToggleMergeHosts))
        .or_else(|| {
            text("set_merge_hosts")
                .and_then(|mode| match mode.as_str() {
                    "by_host" => Some(crate::config::MergeHosts::ByHost),
                    "merged" => Some(crate::config::MergeHosts::Merged),
                    "hide_host" => Some(crate::config::MergeHosts::HideHost),
                    _ => None,
                })
                .map(Action::SetMergeHosts)
        })
        .or_else(|| flag("set_antigravity_sessions").map(Action::SetAntigravitySessionsView))
        .or_else(|| flag("three_pane").map(Action::SetThreePane))
        .or_else(|| {
            text("reveal_workspace").map(|workspace| Action::RevealWorkspace {
                endpoint: endpoint.clone(),
                workspace: Some(workspace),
            })
        })
        .or_else(|| {
            flag("clear_reveal_workspace").map(|_| Action::RevealWorkspace {
                endpoint: None,
                workspace: None,
            })
        })
        .or_else(|| flag("open_build_pr").map(|_| Action::OpenBuildPullRequest))
        .or_else(|| main_ci(message))
        .or_else(|| new_worktree::action(message))
        .or_else(|| text("usage").map(Action::Usage))
        .or_else(|| flag("usage_refresh").map(|_| Action::UsageRefresh))
}

/// A click in the Details pane's CI block: `open_main_ci = true` opens the
/// branch's runs, and with `check = n` (from 1, as Luau counts) that check.
fn main_ci(message: &Data) -> Option<Action> {
    message.get("open_main_ci").and_then(Data::as_bool)?;
    let check = match message.get("check").and_then(Data::as_f64) {
        Some(n) if n >= 1.0 && n.fract() == 0.0 => Some(n as usize - 1),
        Some(_) => return None,
        None => None,
    };
    Some(Action::OpenMainCi(check))
}

/// A drag of the sidebar's edge: `pointer = { sidebar_width = true }` sends
/// its `phase`, its `dx` since the press, and the press's `clicks`.
fn sidebar_width(message: &Data) -> Option<Action> {
    message.get("sidebar_width").and_then(Data::as_bool)?;
    let dx = message.get("dx").and_then(Data::as_f64).unwrap_or(0.0) as f32;
    let phase = match message.get("phase").and_then(Data::as_str)? {
        "down" => Drag::Down {
            reset: message.get("clicks").and_then(Data::as_f64) == Some(2.0),
        },
        "move" => Drag::Move,
        "up" => Drag::Up,
        _ => return None,
    };
    Some(Action::SidebarWidth { phase, dx })
}

/// A tick of a chat's turns: `chat_turn` names its pane, and the timeline
/// adds the prompt's entry id as `revision`.
fn chat_turn(message: &Data) -> Option<Action> {
    let pane = message.get("chat_turn").and_then(Data::as_str)?.to_owned();
    let entry = message
        .get("revision")
        .and_then(Data::as_str)?
        .parse()
        .ok()?;
    Some(Action::ChatTurn { pane, entry })
}

/// A device picker line's click or hover: `device_line` is its ordinal,
/// `key` its identity, and `how` what was done to it.
fn device_line(message: &Data) -> Option<Action> {
    let ordinal = message.get("device_line").and_then(Data::as_f64)?;
    if ordinal < 0.0 || ordinal.fract() != 0.0 {
        return None;
    }
    let key = message.get("key").and_then(Data::as_str)?.to_owned();
    let action = message
        .get("how")
        .and_then(Data::as_str)
        .and_then(crate::menu::LineAction::named)?;
    Some(Action::DeviceLine {
        ordinal: ordinal as usize,
        key,
        action,
    })
}

/// What is read before the event loop, and the host the first region makes.
struct Shared {
    actions: Receiver<Action>,
    feeds: Feeds,
    host: Option<Host>,
    /// True once the shell mounted a dedicated `region "host"` anchor so
    /// sizes, overlays, and state publishing stay alive even when a
    /// full-canvas layout zooms away `region "body"`.
    host_region: bool,
    /// Ensures `take_actions` and `publish_state` are spawned once per window.
    services_started: bool,
    /// Whether the layout draws the new worktree dialog's form, read before
    /// the event loop; see `new_worktree::layout_draws`.
    new_worktree: bool,
    startup: Option<Startup>,
    /// Told the window changed, or a provider started.
    wake: Sender<()>,
    woken: Receiver<()>,
}

/// Whether this launch opens the Luau window: a plain launch while `chosen`
/// says the user keeps it, or Moonframe's own `--check` of the layout.
/// Anything else (a `sheprd` command for the running app, `--classic`,
/// `--socket`, `--session`) is the app's, as without the feature.
pub(crate) fn wanted(args: &[std::ffi::OsString], chosen: impl FnOnce() -> bool) -> bool {
    match args {
        [] => chosen(),
        // A second app beside the running one opens the same window.
        [only] if only == crate::instance::NEW_INSTANCE => chosen(),
        [first, ..] => first == "--check",
    }
}

/// Whether this plain launch opens the Luau window: the `moonframe_window`
/// setting under `[features]`, or the other window while ⌥ Option is held
/// as the app starts, to try one without changing the setting. The setting
/// is read as the first frame's settings are, writing nothing; a file that
/// does not parse leaves the default, and the app reports it.
pub(crate) fn chosen() -> bool {
    // Development, benchmarks and recordings can select it for a single launch.
    if std::env::var_os("SHEPRD_MOONFRAME").as_deref() == Some(std::ffi::OsStr::new("1")) {
        return true;
    }
    // A launch from Finder or a desktop launcher may lack the login shell's
    // `XDG_CONFIG_HOME`; without adopting it first, this would read another
    // folder's settings and miss the user's window preference. Both startups
    // adopt it again, which then finds it already set.
    crate::login_env::adopt_config_home();
    let kept = crate::config::Config::load_startup().map_or_else(
        |_| crate::config::Features::default().moonframe_window,
        |config| config.features.moonframe_window,
    );
    choose(kept, other_window_held())
}

/// The window a launch opens: the one the setting keeps, or the other.
fn choose(kept: bool, other: bool) -> bool {
    kept != other
}

/// Whether ⌥ Option is down as the app starts, read from the keyboard's
/// state, so a launch from Finder, the Dock or `open` can ask for it.
#[cfg(target_os = "macos")]
fn other_window_held() -> bool {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags};
    NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Option)
}

/// Elsewhere a launch has no key to read; `--classic` and the setting choose.
#[cfg(not(target_os = "macos"))]
fn other_window_held() -> bool {
    false
}

/// Runs the app in the Luau window until it quits. The app's private entry
/// points (`app::run_helpers`) have already had their turn.
pub(crate) fn run() -> ExitCode {
    // Read before the event loop, as the app's own startup does.
    let startup = match crate::embed::prepare() {
        Ok(startup) => startup,
        Err(error) => {
            tracing::error!(%error, "Cannot acquire saved-tab ownership");
            // i18n: data
            eprintln!("Cannot open saved tabs: {error}");
            return ExitCode::FAILURE;
        }
    };
    let (actions, received) = bounded(ACTION_QUEUE);
    // One is enough: a wake only says to look.
    let (wake, woken) = bounded(1);
    let details = details::Details::default();
    let layouts = layouts::Layouts::default();
    let feeds = Feeds {
        details_scope: details.scope.clone(),
        device_load: Feed::new(wake.clone()),
        load: Feed::new(wake.clone()),
        main: Feed::new(wake.clone()),
        new_worktree: Feed::new(wake.clone()),
        theme: Feed::new(wake.clone()),
    };
    let bridge = Bridge {
        actions,
        feed: feeds.main.clone(),
    };
    let (device_load, load, new_worktree, theme) = (
        feeds.device_load.clone(),
        feeds.load.clone(),
        feeds.new_worktree.clone(),
        feeds.theme.clone(),
    );
    let shared = Rc::new(RefCell::new(Shared {
        actions: received,
        feeds,
        host: None,
        host_region: false,
        services_started: false,
        new_worktree: new_worktree::layout_draws(),
        startup: Some(startup),
        wake,
        woken,
    }));
    // Sheprd's identity: its name in the menu bar and its release version. The
    // id is what Moonframe gives its windows, the Wayland app ID and X11
    // WM_CLASS that Sheprd's desktop entry matches; the bundle and the
    // notifications keep the bundle's own (`APP_ID`).
    let moonframe = Moonframe::new(NAME)
        .title(crate::constants::WINDOW_TITLE)
        .app_id(crate::constants::LINUX_APP_ID)
        .version(crate::constants::APP_VERSION)
        // The sparkles: ask an agent to change the layout or add something.
        // Over the compiled-in layout it writes to `~/.config/sheprd`, the
        // user's copies, never the release's own files.
        .keep(["feedback"]);
    // The sources, so saving reloads and the agent edits them in place.
    #[cfg(feature = "moondata")]
    let moonframe = moonframe.app_dir(concat!(env!("OUT_DIR"), "/moondata-app"));
    #[cfg(all(feature = "moonframe-studio", not(feature = "moondata")))]
    let moonframe = moonframe.app_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/moonframe/app"));
    #[cfg(not(feature = "moonframe-studio"))]
    let moonframe = moonframe
        .project_dir(env!("CARGO_MANIFEST_DIR"))
        .embedded_app::<Layout>();
    let worktree_host = shared.clone();
    moonframe
        .icon(crate::app_icon::PNG)
        .assets(crate::embed::assets())
        // Sheprd's own menu bar, as its window has it, with Moonframe's
        // Developer menu.
        .menus(crate::embed::menus)
        // Sheprd's log file, which its Logs window reads, beside stderr.
        .log_layer(crate::embed::log_layer())
        .native("material", material::Material::default)
        .native("sheprd", move || bridge.clone())
        .native("sheprd_details", move || details.clone())
        .native("sheprd_device_load", move || device_load.clone())
        .native("sheprd_layouts", move || layouts.clone())
        .native("sheprd_load", move || load.clone())
        .native("sheprd_new_worktree", move || new_worktree.clone())
        .native("sheprd_theme", move || theme.clone())
        .view("worktree_window", move |init, _, _| {
            new_worktree::Lifecycle::new(init, worktree_host.borrow().host.clone())
        })
        .view("sheprd", move |init: &ViewInit, window, cx| {
            SheprdRegion::new(init, &shared, window, cx)
        })
        .run()
}

/// The key context of every Sheprd region, which Moonframe knows: its Escape
/// binding leaves a terminal's alone.
const TERMINAL_CONTEXT: &str = "Terminal";

/// One region of the main window, where Luau placed it.
struct SheprdRegion {
    /// Over the whole window, for the host/main region; see `render`.
    overlay: Option<AnyView>,
    /// The main region's watch on the keyboard; see `keep_terminal_focus`.
    _focus: Vec<Subscription>,
    _sizes: Option<Subscription>,
    view: Option<AnyView>,
}

impl SheprdRegion {
    fn new(
        init: &ViewInit,
        shared: &Rc<RefCell<Shared>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let host = host(shared, window, cx);
        let name = init.props().get("region").and_then(Data::as_str);
        let is_host_anchor = name == Some("host");
        let region = match name {
            Some("activity") => Some(Region::ActivityBar),
            Some("activity_editor") => Some(Region::ActivityBarWithEditor),
            Some("worktree_listing") => Some(Region::WorktreeListing),
            Some("worktrees")
                if init.props().get("hosted_header").and_then(Data::as_bool) == Some(true) =>
            {
                Some(Region::WorktreesHostedHeader)
            }
            Some("worktrees") => Some(Region::Worktrees),
            Some("antigravity_sessions") => Some(Region::AntigravitySessions),
            Some("agents") => Some(Region::Agents),
            Some("sidebar_actions") => Some(Region::SidebarActions),
            Some("build") => Some(Region::Build),
            Some("devices") => Some(Region::Devices),
            Some("full_header") => Some(Region::FullHeader),
            Some("header") => Some(Region::Header),
            Some("menu_bar") => Some(Region::MenuBar),
            Some("panel") => Some(Region::Panel),
            Some("sidebar") => Some(Region::Sidebar),
            Some("sidebar_title") => Some(Region::SidebarTitle),
            Some("status") => Some(Region::StatusBar),
            Some("titlebar") => Some(Region::TitleBar),
            _ => None,
        };
        let is_main = !is_host_anchor && region.is_none();
        if is_host_anchor {
            shared.borrow_mut().host_region = true;
        }
        // Start state publishing and action handling once per window, regardless
        // of which region mounts first (e.g. launching directly into a
        // full-canvas layout where `region "body"` is zoomed away).
        let should_start_services = {
            let mut s = shared.borrow_mut();
            if s.services_started {
                false
            } else {
                s.services_started = true;
                true
            }
        };
        if should_start_services {
            let s = shared.borrow();
            take_actions(host.clone(), s.actions.clone(), window, cx);
            publish_state(host.clone(), s.feeds.clone(), s.woken.clone(), window, cx);
            let _ = s.wake.try_send(());
        }
        let view = if is_host_anchor {
            None
        } else {
            Some(match region {
                Some(region) => host.region(region, cx),
                None => host.layout_main(name == Some("body"), cx),
            })
        };
        #[cfg(feature = "integration-test")]
        if let Some(view) = view.as_ref().filter(|_| is_main) {
            drive(view, window, cx);
        }
        // Attach shell size reporting and the window-wide overlay on `region "host"`,
        // or fall back to `region "body"` / `"main"` for custom layouts without it.
        let owns_shell_hooks = is_host_anchor || (is_main && !shared.borrow().host_region);
        let sizes = owns_shell_hooks.then(|| {
            let messenger = init.messenger();
            let mut last = None;
            let mut report = move |sizes: Sizes| {
                if last.replace(sizes) != Some(sizes) {
                    messenger.send(Data::map([
                        ("activity_bar", f64::from(sizes.activity_bar).into()),
                        ("build", f64::from(sizes.build).into()),
                        ("devices", f64::from(sizes.devices).into()),
                        ("full_header", sizes.full_header.into()),
                        ("header", f64::from(sizes.header).into()),
                        ("header_right", f64::from(sizes.header_right).into()),
                        ("header_top", f64::from(sizes.header_top).into()),
                        ("height", f64::from(sizes.height).into()),
                        ("left", f64::from(sizes.left).into()),
                        ("menu_bar", f64::from(sizes.menu_bar).into()),
                        ("panel", f64::from(sizes.panel).into()),
                        ("sidebar_region", sizes.sidebar_region.into()),
                        ("zen", sizes.zen.into()),
                        ("sidebar_title", f64::from(sizes.sidebar_title).into()),
                        ("status_bar", f64::from(sizes.status_bar).into()),
                        ("titlebar", f64::from(sizes.titlebar).into()),
                    ]));
                }
            };
            report(host.sizes(window, cx));
            let wake = shared.borrow().wake.clone();
            host.observe_sizes(window, cx, move |_, sizes, _| {
                let _ = wake.try_send(());
                report(sizes);
            })
        });
        let overlay = owns_shell_hooks.then(|| host.region(Region::Overlay, cx));
        let focus = if is_main {
            keep_terminal_focus(host.clone(), window, cx)
        } else {
            Vec::new()
        };
        Self {
            overlay,
            _focus: focus,
            _sizes: sizes,
            view,
        }
    }
}

/// Keeps the keyboard on the terminals, as Sheprd's own window does: they
/// take it when the window opens, and whenever it would rest on nothing or
/// on what merely holds them. Moonframe focuses its window, which contains
/// the terminals, at start and on a click anywhere in the layout, which
/// would leave typing going nowhere until the terminal is clicked. A field
/// in the layout, or one of Sheprd's own, has a focus of its own that does
/// not contain the terminals, and keeps the keyboard.
fn keep_terminal_focus<V: 'static>(
    host: Host,
    window: &mut Window,
    cx: &mut Context<V>,
) -> Vec<Subscription> {
    let terminal = host.focus_handle(cx);
    let menu = host.menu_focus_handle(cx);
    reclaim_focus(&host, window, cx);
    let (terminal_out, menu_out, lost, active) = (host.clone(), host.clone(), host.clone(), host);
    vec![
        cx.on_focus_out(&terminal, window, move |_, _, window, cx| {
            reclaim_focus(&terminal_out, window, cx);
        }),
        cx.on_focus_out(&menu, window, move |_, _, window, cx| {
            reclaim_focus(&menu_out, window, cx);
        }),
        cx.on_focus_lost(window, move |_, window, cx| {
            reclaim_focus(&lost, window, cx);
        }),
        cx.observe_window_activation(window, move |_, window, cx| {
            if window.is_window_active() {
                reclaim_focus(&active, window, cx);
            }
        }),
    ]
}

/// Once the focus settles, gives it to the open menu or `terminal` if it
/// rests on nothing or on something containing it.
fn reclaim_focus<V: 'static>(host: &Host, window: &mut Window, cx: &mut Context<V>) {
    let host = host.clone();
    window.defer(cx, move |window, cx| {
        let terminal = host.focus_handle(cx);
        let target = host.idle_focus_handle(cx);
        let idle = window.focused(cx).is_none_or(|focused| {
            focused != target
                && (focused.contains(&terminal, window) || focused.contains(&target, window))
        });
        if idle {
            window.focus(&target, cx);
        }
    });
}

/// Does what mods ask as it arrives: a click must not wait for a tick.
fn take_actions(
    host: Host,
    actions: Receiver<Action>,
    window: &mut Window,
    cx: &mut Context<SheprdRegion>,
) {
    cx.spawn_in(window, async move |_, cx| {
        while let Ok(action) = actions.recv().await {
            if cx
                .update(|window, cx| host.act(action, window, cx))
                .is_err()
            {
                break;
            }
        }
    })
    .detach();
}

/// Offers mods the window's state as soon as it changes. The window notifies
/// for every terminal frame, so its [`Stamp`] says first whether anything mods
/// show changed, and only then is state built. [`REFRESH`] covers the rest,
/// and keeps its time however busy the window is.
fn publish_state(
    host: Host,
    feeds: Feeds,
    woken: Receiver<()>,
    window: &mut Window,
    cx: &mut Context<SheprdRegion>,
) {
    cx.spawn_in(window, async move |_, cx| {
        let mut follow = theme::Follow::default();
        let mut last = Published::default();
        let mut stamp: Option<(Stamp, u64)> = None;
        let mut refresh = Instant::now() + REFRESH;
        loop {
            let wait = refresh.saturating_duration_since(Instant::now());
            let timer = cx.background_executor().timer(wait);
            let woke = or(async { Some(woken.recv().await) }, async {
                timer.await;
                None
            })
            .await;
            // The region went: nothing wakes this any more.
            if matches!(woke, Some(Err(_))) {
                break;
            }
            let due = Instant::now() >= refresh;
            if due {
                refresh = Instant::now() + REFRESH;
            }
            let alive = cx.update(|_, cx| {
                let now = (
                    host.stamp(cx),
                    cx.try_global::<crate::sidebar::hosted::project_groups::Groups>()
                        .map_or(0, |groups| groups.revision()),
                );
                if due || stamp.as_ref() != Some(&now) {
                    let state = host.state(cx);
                    follow.apply(&state.palette, cx);
                    let delivered = feeds.offer(&mut last, state);
                    stamp = delivered.then_some(now);
                }
            });
            if alive.is_err() {
                break;
            }
        }
    })
    .detach();
}

fn host(shared: &RefCell<Shared>, window: &mut Window, cx: &mut App) -> Host {
    let shared = &mut *shared.borrow_mut();
    let startup = &mut shared.startup;
    shared
        .host
        .get_or_insert_with(|| {
            // Before the host installs: from then on Sheprd's own changes to
            // its menus (a layout picked, the language) rebuild Moonframe's bar.
            crate::embed::keep_menus(moonframe::refresh_menus, cx);
            cx.bind_keys(terminal_keys());
            let host = Host::new(startup.take(), window, cx);
            host.draw_new_worktree(shared.new_worktree, cx);
            host
        })
        .clone()
}

/// Moonframe draws its windows inside the toolkit's `Root`, which binds Tab
/// and Shift-Tab to move between controls. Over Sheprd's regions they reach
/// the terminal instead, as in Sheprd's own window: its shell completes on
/// them. Sheprd's own fields still see them as keys.
fn terminal_keys() -> [KeyBinding; 2] {
    ["tab", "shift-tab"].map(|key| KeyBinding::new(key, NoAction, Some(TERMINAL_CONTEXT)))
}

impl HostView for SheprdRegion {}

/// The visible window frame inside any client-side shadow margin.
///
/// On Linux compositors without server-side decorations (such as GNOME
/// Wayland), Moonframe's `WindowBorder` pads untiled edges with a transparent
/// shadow band. Anchoring the window overlay to this frame keeps Edge Light,
/// toasts, menus, and backdrops flush with the visible window instead of
/// floating in the shadow margin.
fn overlay_bounds(window: &Window) -> Bounds<Pixels> {
    overlay_bounds_for(window.viewport_size(), window_paddings(window))
}

fn overlay_bounds_for(viewport: Size<Pixels>, paddings: Edges<Pixels>) -> Bounds<Pixels> {
    let width = (viewport.width - paddings.left - paddings.right).max(px(0.));
    let height = (viewport.height - paddings.top - paddings.bottom).max(px(0.));
    Bounds::new(point(paddings.left, paddings.top), size(width, height))
}

fn anchored_overlay(bounds: Bounds<Pixels>, overlay: impl IntoElement) -> Deferred {
    deferred(
        anchored()
            .position_mode(AnchoredPositionMode::Window)
            .position(bounds.origin)
            .child(
                div()
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    .child(overlay),
            ),
    )
}
impl Render for SheprdRegion {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // Menus and toasts use window coordinates and cover every region. They
        // are painted here rather than placed by Luau: they are not part of the
        // layout, and as an element they would cover it for Inspect.
        let overlay = self
            .overlay
            .clone()
            .map(|overlay| anchored_overlay(overlay_bounds(window), overlay));
        // `Terminal` keeps Moonframe's Escape off: it belongs to the terminal.
        native_region::NativeRegion(
            div()
                .key_context(TERMINAL_CONTEXT)
                .size_full()
                .children(self.view.clone())
                .children(overlay)
                .into_any_element(),
        )
    }
}

/// Sends `SPIKE_DRIVE` to the view, steps apart by `;` a second after each
/// other: `keys:a b enter`, `drag:x1,y1,x2,y2`, `hover:x,y`, `rclick:x,y`, or
/// `scroll:x,y,by`.
#[cfg(feature = "integration-test")]
fn drive(view: &AnyView, window: &Window, cx: &mut App) {
    use crate::embed::Drive;
    let Ok(steps) = std::env::var("SPIKE_DRIVE") else {
        return;
    };
    let start: u64 = std::env::var("SPIKE_DRIVE_DELAY")
        .ok()
        .and_then(|seconds| seconds.parse().ok())
        .unwrap_or(7);
    for (index, step) in steps.split(';').enumerate() {
        let numbers = |spec: &str| -> Vec<f32> {
            spec.split(',')
                .filter_map(|number| number.parse().ok())
                .collect()
        };
        let input = if let Some(keys) = step.strip_prefix("keys:") {
            Drive::Keys(keys.to_owned())
        } else if let Some(at) = step.strip_prefix("scroll:") {
            let [x, y, by] = numbers(at)[..] else {
                continue;
            };
            Drive::Scroll { at: (x, y), y: by }
        } else if let Some(at) = step.strip_prefix("hover:") {
            let [x, y] = numbers(at)[..] else { continue };
            Drive::Hover { at: (x, y) }
        } else if let Some(at) = step.strip_prefix("rclick:") {
            let [x, y] = numbers(at)[..] else { continue };
            Drive::RightClick { at: (x, y) }
        } else {
            let [x1, y1, x2, y2] = numbers(step.trim_start_matches("drag:"))[..] else {
                continue;
            };
            Drive::Drag {
                from: (x1, y1),
                to: (x2, y2),
            }
        };
        let delay = Duration::from_secs(start + index as u64);
        crate::embed::drive(view.clone(), input, delay, window, cx);
    }
}

#[cfg(test)]
mod tests;

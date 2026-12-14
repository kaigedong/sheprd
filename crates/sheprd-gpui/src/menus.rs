//! Shared definitions for the macOS native and the Linux and Windows
//! in-window menu bars.
//! Every item dispatches the same action the palette and the keymap use.
// i18n: migrated

mod catalog;
pub(crate) mod in_window;

use crate::i18n::fl;
use crate::{
    CheckForUpdates, PlaySound, Quit, RunCommand, SetUpAllHosts, ShowHerdrNotDetected, ShowLogs,
    ShowUpdatePreview, UpdateAllSheprd,
    actions::{
        Copy, Cut, Paste, RingBellPreview, SelectAll, SetChatLayout, SetLayout, SetTabLayout,
        ShowToastPreview, ShowUpdateDownloadPreview, ShowUpdateHomebrewPreview, TogglePseudoLocale,
        ToggleSlowAnimations,
    },
    config::{ChatLayoutMode, Config, LayoutMode, TabLayoutMode},
    controls::Command,
};
#[cfg(target_os = "macos")]
use crate::{Hide, HideOthers, Minimize, ShowAll};
use gpui::{App, Menu, MenuItem, OsAction};
use sheprd_client::protocol::SemanticNotificationKind;
use sheprd_i18n::Pseudo;

/// Linux and Windows have no global menu bar, so each window draws its own.
pub(crate) const IN_WINDOW: bool = cfg!(any(target_os = "linux", windows));

/// Only headings are needed while the in-window menus are closed.
struct Headings(Vec<(gpui::SharedString, bool)>);
impl gpui::Global for Headings {}

/// A host that keeps the menu bar itself (Moonframe lays out the window and
/// adds its Developer menu): told to build it again instead of the bar
/// being set here, so the two never overwrite each other.
pub(crate) struct HostMenus(pub(crate) std::rc::Rc<dyn Fn(&mut App)>);
impl gpui::Global for HostMenus {}

/// The menu bar for the latest config: its layouts checked.
pub(crate) fn bar(cx: &App) -> Vec<Menu> {
    cx.try_global::<crate::app::InitialAppearance>()
        .map_or_else(
            || menus(&Config::default()),
            |appearance| menus(&appearance.config),
        )
}

/// The macOS Dock (and Windows taskbar) menu: demo entry outside the demo,
/// reset/exit inside it.
pub(crate) fn dock_menu() -> Vec<MenuItem> {
    crate::demo::ui::menu_items()
}

/// Installs the menu bar, checking the layout the latest config picked.
pub(crate) fn install(cx: &mut App) {
    let menus = bar(cx);
    cx.set_global(Headings(
        menus
            .iter()
            .map(|menu| (menu.name.clone(), menu.disabled))
            .collect(),
    ));
    cx.set_dock_menu(dock_menu());
    if let Some(host) = cx.try_global::<HostMenus>().map(|host| host.0.clone()) {
        host(cx);
        // The host may have inserted menus (e.g. Developer) before Window.
        // Keep the painted headings in the same order as the installed actions.
        if let Some(installed) = hosted_menus(cx) {
            cx.set_global(Headings(
                installed
                    .into_iter()
                    .map(|menu| (menu.name, menu.disabled))
                    .collect(),
            ));
        }
        return;
    }
    cx.set_menus(menus);
}

fn hosted_menus(cx: &App) -> Option<Vec<gpui::OwnedMenu>> {
    if IN_WINDOW && cx.has_global::<HostMenus>() {
        return cx.get_menus().filter(|menus| !menus.is_empty());
    }
    None
}

/// View > Layout: Herdr's densities, their rounded versions, the layouts
/// with a design of their own, then Devices, which lists agents by device;
/// the one in use checked.
fn layout_menu(current: LayoutMode) -> MenuItem {
    let items = LayoutMode::ALL
        .iter()
        .enumerate()
        .flat_map(|(index, &mode)| {
            let group = matches!(index, 3 | 6 | 9).then(MenuItem::separator);
            group.into_iter().chain([
                MenuItem::action(mode.label(), SetLayout { mode }).checked(mode == current)
            ])
        });
    MenuItem::submenu(Menu::new(fl!("menus-layout")).items(items))
}

/// View > Tab Layout: how tab strips draw their tabs, the one in use checked.
fn tab_layout_menu(current: TabLayoutMode) -> MenuItem {
    let items = TabLayoutMode::ALL.iter().map(|&mode| {
        MenuItem::action(mode.label(), SetTabLayout { mode }).checked(mode == current)
    });
    MenuItem::submenu(Menu::new(fl!("menus-tab-layout")).items(items))
}

/// View > Agent Layout: how chat views draw, the one in use checked.
fn chat_layout_menu(current: ChatLayoutMode) -> MenuItem {
    let items = ChatLayoutMode::ALL.iter().map(|&mode| {
        MenuItem::action(mode.label(), SetChatLayout { mode }).checked(mode == current)
    });
    MenuItem::submenu(Menu::new(fl!("menus-chat-layout")).items(items))
}

/// Whether the menu bar built from `new` differs from the one built from
/// `old`, so a config reload knows to install it again.
pub(crate) fn changed(old: &Config, new: &Config) -> bool {
    old.layout.mode != new.layout.mode
        || old.tab_layout != new.tab_layout
        || old.chat.layout != new.chat.layout
        || old.features.onboarding_tour != new.features.onboarding_tour
        || old.features.qa_menu != new.features.qa_menu
}

/// The menu bar, with the config's layout checked under View > Layout, its
/// tab layout under View > Tab Layout, and its chat layout under View >
/// Agent Layout, and QA last when `features.qa_menu` is on.
pub(crate) fn menus(config: &Config) -> Vec<Menu> {
    let mut menus = vec![
        Menu {
            name: fl!("menus-herdr").into(),
            disabled: false,
            items: vec![
                MenuItem::action(
                    fl!("menus-about-herdr"),
                    RunCommand {
                        command: Command::About,
                    },
                ),
                MenuItem::separator(),
                MenuItem::action(
                    fl!("menus-command-palette"),
                    RunCommand {
                        command: Command::Palette,
                    },
                ),
                MenuItem::action(
                    fl!("menus-settings"),
                    RunCommand {
                        command: Command::Settings,
                    },
                ),
                MenuItem::action(
                    fl!("menus-keyboard-shortcuts"),
                    RunCommand {
                        command: Command::Keybinds,
                    },
                ),
                MenuItem::action(fl!("menus-check-for-updates"), CheckForUpdates),
                MenuItem::action(fl!("menus-update-all-sheprd"), UpdateAllSheprd),
                MenuItem::action(fl!("menus-set-up-all-hosts"), SetUpAllHosts),
                // macOS reserves Hide for every app; without these items
                // Cmd-H has no key equivalent and does nothing.
                #[cfg(target_os = "macos")]
                MenuItem::separator(),
                #[cfg(target_os = "macos")]
                MenuItem::action(fl!("menus-hide-herdr"), Hide),
                #[cfg(target_os = "macos")]
                MenuItem::action(fl!("menus-hide-others"), HideOthers),
                #[cfg(target_os = "macos")]
                MenuItem::action(fl!("menus-show-all"), ShowAll),
                MenuItem::separator(),
                MenuItem::action(fl!("menus-quit-herdr"), Quit),
            ],
        },
        Menu {
            name: fl!("menus-file").into(),
            disabled: false,
            items: vec![
                MenuItem::action(
                    fl!("menus-new-workspace"),
                    RunCommand {
                        command: Command::Workspace,
                    },
                ),
                MenuItem::action(
                    fl!("menus-new-worktree"),
                    RunCommand {
                        command: Command::NewWorktree,
                    },
                ),
                MenuItem::action(
                    fl!("menus-new-tab"),
                    RunCommand {
                        command: Command::Tab,
                    },
                ),
                MenuItem::action(
                    fl!("menus-go-to"),
                    RunCommand {
                        command: Command::WorkspacePicker,
                    },
                ),
                MenuItem::action(
                    fl!("menus-go-to-symbol"),
                    RunCommand {
                        command: Command::GoToSymbol,
                    },
                ),
                MenuItem::action(
                    fl!("menus-go-to-file"),
                    RunCommand {
                        command: Command::GoToFile,
                    },
                ),
                MenuItem::separator(),
                MenuItem::action(
                    fl!("menus-close-pane"),
                    RunCommand {
                        command: Command::ClosePane,
                    },
                ),
                MenuItem::action(
                    fl!("menus-close-tab"),
                    RunCommand {
                        command: Command::CloseTab,
                    },
                ),
                MenuItem::action(
                    fl!("menus-reopen-closed-tab"),
                    RunCommand {
                        command: Command::ReopenClosedTab,
                    },
                ),
            ],
        },
        // OS actions also route these items to native text fields, such as
        // the file panels, the way every macOS app's Edit menu does.
        Menu {
            name: fl!("menus-edit").into(),
            disabled: false,
            items: vec![
                MenuItem::os_action(fl!("menus-cut"), Cut, OsAction::Cut),
                MenuItem::os_action(fl!("menus-copy"), Copy, OsAction::Copy),
                MenuItem::os_action(fl!("menus-paste"), Paste, OsAction::Paste),
                MenuItem::separator(),
                MenuItem::os_action(fl!("menus-select-all"), SelectAll, OsAction::SelectAll),
            ],
        },
        catalog::view(Menu {
            name: fl!("menus-view").into(),
            disabled: false,
            items: vec![
                MenuItem::action(
                    fl!("menus-increase-font-size"),
                    RunCommand {
                        command: Command::IncreaseFontSize,
                    },
                ),
                MenuItem::action(
                    fl!("menus-decrease-font-size"),
                    RunCommand {
                        command: Command::DecreaseFontSize,
                    },
                ),
                MenuItem::separator(),
                MenuItem::action(
                    fl!("menus-reset-font-size"),
                    RunCommand {
                        command: Command::ResetFontSize,
                    },
                ),
                MenuItem::separator(),
                layout_menu(config.layout.mode),
                tab_layout_menu(config.tab_layout),
                chat_layout_menu(config.chat.layout),
                MenuItem::action(
                    fl!("menus-devices-overview"),
                    RunCommand {
                        command: Command::DevicesOverview,
                    },
                ),
                MenuItem::separator(),
                MenuItem::action(
                    fl!("menus-toggle-full-screen"),
                    RunCommand {
                        command: Command::ToggleFullScreen,
                    },
                ),
                MenuItem::action(
                    fl!("menus-toggle-zen-mode"),
                    RunCommand {
                        command: Command::ToggleZenMode,
                    },
                ),
            ],
        }),
        catalog::terminal(Menu {
            name: fl!("menus-terminal").into(),
            disabled: false,
            items: vec![
                MenuItem::action(
                    fl!("menus-split-vertically-right"),
                    RunCommand {
                        command: Command::SplitRight,
                    },
                ),
                MenuItem::action(
                    fl!("menus-split-horizontally-down"),
                    RunCommand {
                        command: Command::SplitDown,
                    },
                ),
                MenuItem::separator(),
                MenuItem::action(
                    fl!("menus-back"),
                    RunCommand {
                        command: Command::Back,
                    },
                ),
                MenuItem::action(
                    fl!("menus-forward"),
                    RunCommand {
                        command: Command::Forward,
                    },
                ),
                MenuItem::action(
                    fl!("menus-toggle-pane-zoom"),
                    RunCommand {
                        command: Command::Zoom,
                    },
                ),
                MenuItem::action(
                    fl!("menus-clear-pane"),
                    RunCommand {
                        command: Command::ClearPane,
                    },
                ),
                MenuItem::action(
                    fl!("menus-find"),
                    RunCommand {
                        command: Command::Find,
                    },
                ),
                MenuItem::action(
                    fl!("menus-find-next"),
                    RunCommand {
                        command: Command::FindNext,
                    },
                ),
                MenuItem::action(
                    fl!("menus-find-previous"),
                    RunCommand {
                        command: Command::FindPrevious,
                    },
                ),
                MenuItem::action(
                    fl!("menus-copy-mode"),
                    RunCommand {
                        command: Command::CopyMode,
                    },
                ),
                MenuItem::action(
                    fl!("menus-open-scrollback-in-editor"),
                    RunCommand {
                        command: Command::EditScrollback,
                    },
                ),
                MenuItem::action(
                    fl!("menus-open-notification-target"),
                    RunCommand {
                        command: Command::OpenNotificationTarget,
                    },
                ),
                MenuItem::action(
                    fl!("menus-toggle-sidebar"),
                    RunCommand {
                        command: Command::ToggleSidebar,
                    },
                ),
                MenuItem::action(
                    fl!("menus-toggle-status-bar"),
                    RunCommand {
                        command: Command::ToggleStatusBar,
                    },
                ),
                // Only the in-window bar can hide; macOS owns its own.
                #[cfg(not(target_os = "macos"))]
                MenuItem::action(
                    fl!("menus-toggle-menu-bar"),
                    RunCommand {
                        command: Command::ToggleMenuBar,
                    },
                ),
                MenuItem::action(
                    fl!("menus-open-vs-code"),
                    RunCommand {
                        command: Command::OpenCode,
                    },
                ),
                MenuItem::action(
                    fl!("menus-open-px0"),
                    RunCommand {
                        command: Command::OpenPx0,
                    },
                ),
                MenuItem::separator(),
            ],
        }),
    ];
    menus.extend(catalog::desktop());
    menus.extend([
        Menu {
            name: fl!("menus-window").into(),
            disabled: false,
            items: vec![
                // Without this item Cmd-M has no key equivalent and does
                // nothing; the pane zoom above is unrelated to the window.
                #[cfg(target_os = "macos")]
                MenuItem::action(fl!("menus-minimize"), Minimize),
                #[cfg(target_os = "macos")]
                MenuItem::separator(),
                MenuItem::action(
                    fl!("menus-new-window"),
                    RunCommand {
                        command: Command::NewWindow,
                    },
                ),
                MenuItem::action(
                    fl!("menus-cycle-through-windows"),
                    RunCommand {
                        command: Command::CycleWindows,
                    },
                ),
                MenuItem::action(
                    fl!("menus-close-window"),
                    RunCommand {
                        command: Command::CloseWindow,
                    },
                ),
                MenuItem::separator(),
                MenuItem::action(fl!("menus-logs"), ShowLogs),
            ],
        },
        Menu {
            name: fl!("menus-help").into(),
            disabled: false,
            items: config
                .features
                .onboarding_tour
                .then(|| {
                    MenuItem::action(
                        fl!("menus-take-the-tour"),
                        RunCommand {
                            command: Command::TakeTour,
                        },
                    )
                })
                .into_iter()
                .chain(crate::demo::ui::menu_items())
                .collect(),
        },
    ]);
    // Below About and its separator: the demo's own items in the demo,
    // else the way into it, then a separator of their own.
    if let Some(app) = menus.first_mut() {
        let at = app.items.len().min(2);
        let mut demo = crate::demo::ui::menu_items();
        demo.push(MenuItem::separator());
        app.items.splice(at..at, demo);
    }
    if config.features.qa_menu {
        menus.push(qa_menu());
    }
    menus
}

/// Previews and test actions for checking the app's surfaces by hand.
fn qa_menu() -> Menu {
    let pseudo = crate::i18n::shown_pseudo();
    Menu {
        name: fl!("menus-qa").into(),
        disabled: false,
        items: vec![
            MenuItem::action(fl!("menus-qa-herdr-not-detected"), ShowHerdrNotDetected),
            MenuItem::action(fl!("menus-qa-update-available"), ShowUpdatePreview),
            MenuItem::action(fl!("menus-qa-update-download"), ShowUpdateDownloadPreview),
            MenuItem::action(fl!("menus-qa-update-homebrew"), ShowUpdateHomebrewPreview),
            MenuItem::action(fl!("menus-qa-play-sound"), PlaySound),
            MenuItem::action(fl!("menus-qa-ring-bell"), RingBellPreview),
            MenuItem::action(fl!("menus-qa-slow-animations"), ToggleSlowAnimations)
                .checked(crate::motion::is_slow()),
            MenuItem::action(
                fl!("menus-qa-pseudo-accented"),
                TogglePseudoLocale {
                    pseudo: Pseudo::Accented,
                },
            )
            .checked(pseudo == Some(Pseudo::Accented)),
            MenuItem::action(
                fl!("menus-qa-pseudo-bidi"),
                TogglePseudoLocale {
                    pseudo: Pseudo::Bidi,
                },
            )
            .checked(pseudo == Some(Pseudo::Bidi)),
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            MenuItem::action(
                fl!("menus-qa-badge-enable"),
                crate::actions::SetBadgePreview { enabled: true },
            ),
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            MenuItem::action(
                fl!("menus-qa-badge-disable"),
                crate::actions::SetBadgePreview { enabled: false },
            ),
            MenuItem::separator(),
            MenuItem::action(
                fl!("menus-qa-toast-needs-attention"),
                ShowToastPreview {
                    kind: SemanticNotificationKind::NeedsAttention,
                },
            ),
            MenuItem::action(
                fl!("menus-qa-toast-finished"),
                ShowToastPreview {
                    kind: SemanticNotificationKind::Finished,
                },
            ),
            MenuItem::action(
                fl!("menus-qa-toast-update-installed"),
                ShowToastPreview {
                    kind: SemanticNotificationKind::UpdateInstalled,
                },
            ),
            MenuItem::action(
                fl!("menus-qa-toast-custom"),
                ShowToastPreview {
                    kind: SemanticNotificationKind::Custom,
                },
            ),
            MenuItem::separator(),
            MenuItem::action(
                fl!("menus-qa-notification"),
                crate::actions::ShowSystemNotificationPreview,
            ),
        ],
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

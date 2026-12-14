//! Additional desktop menus. Keep labels (including numbered commands) and
//! build-dependent command availability in the same catalog as the palette.
// i18n: migrated

use super::*;
use crate::controls::COMMANDS;

fn item(command: Command) -> Option<MenuItem> {
    let info = COMMANDS.iter().find(|info| info.command == command)?;
    Some(MenuItem::action(
        crate::i18n::command(info),
        RunCommand { command },
    ))
}

fn grouped(name: String, groups: &[&[Command]]) -> Menu {
    let mut menu = Menu::new(name);
    for group in groups {
        let mut items = group.iter().copied().filter_map(item).peekable();
        if items.peek().is_some() && !menu.items.is_empty() {
            menu.items.push(MenuItem::separator());
        }
        menu.items.extend(items);
    }
    menu
}

fn numbered(label: String, command: fn(u8) -> Command) -> MenuItem {
    let items = COMMANDS
        .iter()
        .filter(|info| {
            info.command
                .number()
                .is_some_and(|n| info.command == command(n))
        })
        .map(|info| {
            MenuItem::action(
                crate::i18n::command(info),
                RunCommand {
                    command: info.command,
                },
            )
        });
    MenuItem::submenu(Menu::new(label).items(items))
}

pub(super) fn desktop() -> Vec<Menu> {
    use Command::*;
    let mut workspace = grouped(
        fl!("menus-workspace"),
        &[
            &[NextWorkspace, PreviousWorkspace],
            &[RenameWorkspace, CloseWorkspace],
            &[OpenWorktree, WorktreeNotes, EditWorktreeNote],
            &[RemoveWorktree, RemoveMergedWorktrees],
        ],
    );
    workspace
        .items
        .insert(2, numbered(fl!("menus-focus-workspace"), WorkspaceNumber));

    let mut tabs = grouped(
        fl!("menus-tab"),
        &[
            &[NewBrowserTab, RenameTab],
            &[NextTab, PreviousTab, MoveTabPrevious, MoveTabNext],
        ],
    );
    tabs.items.push(numbered(fl!("menus-focus-tab"), TabNumber));

    let mut panes = grouped(
        fl!("menus-pane"),
        &[
            &[RenamePane, MovePane],
            &[
                NextPane,
                PreviousPane,
                LastPane,
                RecentPane,
                RecentPaneReverse,
            ],
            &[FocusLeft, FocusRight, FocusUp, FocusDown],
            &[ResizeMode, EqualizeSplits],
        ],
    );
    panes.items.extend([
        MenuItem::submenu(grouped(
            fl!("menus-resize-pane"),
            &[&[ResizeLeft, ResizeRight, ResizeUp, ResizeDown]],
        )),
        MenuItem::submenu(grouped(
            fl!("menus-swap-pane"),
            &[&[SwapLeft, SwapRight, SwapUp, SwapDown]],
        )),
    ]);

    let mut agents = grouped(
        fl!("menus-agent"),
        &[
            &[ResumeChat, ConvertToChat, AnnotateSelection],
            &[NextAgent, PreviousAgent],
        ],
    );
    agents
        .items
        .push(numbered(fl!("menus-focus-agent"), AgentNumber));

    let tools = grouped(
        fl!("menus-tools"),
        &[
            &[GitMenu, ReviewChanges, OpenOrchestrator, SplitEditor],
            &[ToggleAnnotate, InstallBrowserSkill],
            &[NotificationHistory, ClearAllNotifications],
            &[RemotePair, ToggleAllHosts, TogglePauseRemoteHosts],
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            &[OpenMachine, NewMachine],
            &[Sessions, ResumePalette, ReloadConfig],
        ],
    );
    vec![workspace, tabs, panes, agents, tools]
}

pub(super) fn terminal(mut menu: Menu) -> Menu {
    use Command::*;
    let providers = [NewCoreTerminal, NewTmuxTerminal, MirrorCorePane]
        .into_iter()
        .filter_map(item)
        .chain([MenuItem::separator()]);
    menu.items.splice(..0, providers);
    menu.items.extend(item(Detach));
    menu.items.push(MenuItem::action(
        fl!("menus-reconnect"),
        RunCommand { command: Reconnect },
    ));
    menu
}

pub(super) fn view(mut menu: Menu) -> Menu {
    use Command::*;
    menu.items.push(MenuItem::separator());
    menu.items.extend(
        [Themes, ToggleModPanel, FocusNextRegion, FocusPreviousRegion]
            .into_iter()
            .filter_map(item),
    );
    menu
}

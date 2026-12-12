# Terminals that herdr-core (Herdr 2) runs, drawn by the app in tabs.

core-terminals-open-workspace = Open a workspace first
# The app keeps Herdr 2 workspaces for this computer only.
core-terminals-workspaces-need-core = herdr-core is not installed on this host, so it keeps no Herdr 2 workspaces. Choose Install Herdr 2 in the host's menu to add it
# A new tab on an SSH host, cloud machine, or WSL distribution without
# herdr-core runs in the host's Herdr instead.
core-terminals-host-without-core = herdr-core is not installed on this host, so the tab runs in its Herdr. Choose Install Herdr 2 in the host's menu to add it
core-terminals-too-many-tabs = Too many tabs are open
# A change to a kept Herdr 2 workspace or tab that the host's shared copy,
# which every computer and phone showing the host reads, refused. $reason is
# the error, in English or from herdr-core.
core-terminals-shared-refused = The host's other clients will not see this change: { $reason }
# A new tab or split in one of the Herdr desktop app's spaces, which that app
# owns and Sheprd only shows.
core-terminals-herdr-app-read-only = This space belongs to the Herdr app. Open new tabs and splits there, or in a Sheprd workspace
# A rename, mirror, or pane close in one of the Herdr desktop app's tabs, which
# that app owns. Closing the whole tab hides it here.
core-terminals-herdr-app-owned = This tab belongs to the Herdr app, so change it there. Closing it only hides it here
# An automation's agent runs in this computer's Herdr 2, not on the host shown.
core-terminals-this-computer = This agent runs on this computer; show it to open the agent
core-terminals-connecting = Connecting to herdr-core...
# $reason is the error, in English or from herdr-core.
core-terminals-unavailable = herdr-core is unavailable: { $reason }
core-terminals-start-failed = Could not start a terminal: { $reason }
# herdr-core (Herdr 2) was updated or rebuilt while it ran, so it starts no
# new terminals until it restarts. Each body is followed, on its own line, by
# the command that restarts it, the same in every language.
core-terminals-stale-title = Herdr 2 needs a restart
core-terminals-stale-body = It was updated or rebuilt while it ran and cannot start new terminals. Run this on its computer, then try again; running programs keep running.
# $reason is why the app's own restart failed, in English or from herdr-core.
core-terminals-stale-restart-failed = It was updated or rebuilt while it ran, and Sheprd could not restart it: { $reason }. Run this, then try again; running programs keep running.
core-terminals-exited = Exited with code { $code }
core-terminals-ended = Ended
# Shown over a terminal's last frame while the app reconnects to herdr-core.
core-terminals-reconnecting = Reconnecting...
core-terminals-input-dropped = Not connected to herdr-core: input not sent
core-terminals-pane-own-tab = Another window split this tab while it was full, so its new pane opened in a tab of its own
# What an agent in a split pane reports, beside its title.
core-terminals-state-blocked = blocked
core-terminals-state-done = done
core-terminals-state-idle = idle
core-terminals-state-working = working
core-terminals-mirror-needs-pane = Click a Herdr 2 pane to mirror first
# The pane menu's row that opens a watch-only view of the pane in a new tab.
core-terminals-menu-mirror = Mirror in New Tab
# Rename Pane or Move Pane on a watch-only mirror of a Herdr 2 pane.
core-terminals-mirror-only-watches = A mirror only watches: rename or move the pane where it types
# Move Pane on a Herdr 2 pane, or Move to Workspace on a tab, with no other
# tab or workspace to go to.
core-terminals-nowhere-to-move = No other tab or workspace to move this to
# Shown on a watch-only view of a terminal another view types into.
core-terminals-watching = Watching
core-terminals-edit-failed = Could not open the history in an editor
# Editing scrollback saves it on this computer, so it is refused for a pane
# running on another machine's Herdr 2.
core-terminals-edit-remote = Editing scrollback works only for panes on this computer
# Installing herdr-core (Herdr 2) on a saved device, from its menu.
# $device is the device's name; $version is herdr-core's version.
core-terminals-install-started = Installing Herdr 2 on { $device }...
core-terminals-install-installed = Herdr 2 (herdr-core { $version }) is installed on { $device }
core-terminals-install-present = { $device } already has Herdr 2
core-terminals-install-running = Herdr 2 is already being installed on { $device }
# $reason is why, in English or from the device.
core-terminals-install-failed = Could not install Herdr 2 on { $device }: { $reason }
core-terminals-install-local = this computer runs the herdr-core bundled with Sheprd
core-terminals-install-demo = this demo host's herdr-core is made up, so nothing is installed
core-terminals-tmux-disabled = This build does not include tmux support.
# An OSC 9 / 777 notification emitted by a program inside a terminal pane.
# Always prefixed so terminal output cannot impersonate app UI messages.
core-terminals-osc-notification = Terminal: { $message }
core-terminals-osc-notification-source = Terminal ({ $source }): { $message }
core-terminals-t3-imported = { $threads ->
        [one] Imported 1 thread
       *[other] Imported { $threads } threads
    } from T3 Code, in { $projects ->
        [one] 1 project
       *[other] { $projects } projects
    }
core-terminals-t3-failed = Couldn't connect to T3 Code
core-terminals-t3-failed-no-command = T3 Code is running, but Sheprd couldn't find the t3 command to sign in with. Put t3 on your PATH, then try again.
core-terminals-t3-failed-detail = Signing in with t3 auth pairing create failed. Try again, or run it in a terminal to see why.
core-terminals-t3-signed-out = T3 Code signed Sheprd out
core-terminals-t3-signed-out-detail = Reconnect to show its projects and threads again.
core-terminals-t3-retry = Try again
core-terminals-t3-reconnect = Reconnect
core-terminals-t3-connecting = Connecting…
core-terminals-t3-not-now = Not now
core-terminals-t3-opening = Opening { $title }…
core-terminals-t3-open-failed = Could not open the T3 Code thread
core-terminals-t3-read-only = This workspace is a T3 Code project. Start threads in T3 Code, or open a Sheprd workspace
core-terminals-t3-owned = This tab follows a T3 Code thread. Closing it only hides it here

//! Mods (`docs/mods-plan.md`): sandboxed Luau folders under
//! `<config>/sheprd/gpui-mods/` that add status bar items, sidebar sections,
//! and palette commands. `herdr-mods` loads and checks them; this module runs
//! each on a worker thread of its own and draws the trees they return.
//!
//! The UI thread never runs Lua or reads a mod's files. On each tick it
//! offers the window's state when it changed, passes on clicks, and takes
//! what workers left in their mailboxes: the latest tree, the latest error,
//! log lines, and the catalog commands a click asked for. A scanner thread
//! lists the folder, so a new mod starts and a removed one stops by itself.

mod activity;
pub(crate) mod chat_rail;
mod config;
mod error;
pub(crate) mod kit;
mod panel;
mod render;
mod scan;
mod state;
#[cfg(test)]
pub(crate) use state::MAX_CHAT_ITEMS;
mod worker;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

pub(crate) use config::Config;
pub(crate) use error::Error;
pub(crate) use render::{Axis, CHAT_COMPONENT_TARGET, Painter};

use crate::SheprdWindow;
use sheprd_mods::{Data, LogLine, Manifest, Node, Pace, State};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

/// How often the window's state is offered to mods at most; they run again
/// only when a topic they watch changed.
const STATE_GAP: Duration = Duration::from_millis(250);
/// Mods run at once, whatever the folder holds: the first by name of those
/// not turned off.
const MAX_MODS: usize = 32;
/// Log lines kept per mod for `sheprd mod logs`.
const LOG_LINES: usize = 200;

/// Every mod this window runs.
pub(crate) struct Mods {
    dir: Option<PathBuf>,
    scanner: Option<scan::Scanner>,
    entries: BTreeMap<String, Entry>,
    offered: Option<Arc<State>>,
    pace: Pace,
    /// The right-hand panel's sections and motion; see `panel`.
    panel: panel::PanelState,
    /// The built-in changed-files section in that panel.
    pub(crate) changes: crate::changes_panel::ChangesPanel,
    /// The Luau chat rail worker and per-pane trees.
    pub(crate) chat_rail: chat_rail::ChatRailHost,
    /// Fields being typed in and diagrams that trees drew.
    pub(crate) kit: kit::Kit,
}

impl Default for Mods {
    fn default() -> Self {
        // Unit tests never run the developer's own mods.
        let dir = crate::config::Config::mods_dir()
            .ok()
            .filter(|_| !cfg!(test));
        Self {
            dir,
            scanner: None,
            entries: BTreeMap::new(),
            offered: None,
            pace: Pace::new(STATE_GAP),
            panel: panel::PanelState::default(),
            changes: crate::changes_panel::ChangesPanel::default(),
            chat_rail: chat_rail::ChatRailHost::default(),
            kit: kit::Kit::default(),
        }
    }
}

/// One mod's worker and what it last reported.
pub(crate) struct Entry {
    worker: worker::Handle,
    pub(crate) manifest: Option<Manifest>,
    /// The activity bar icon's SVG text, when the mod declares `[activity]`.
    pub(crate) icon: Option<String>,
    /// That icon tinted for the bar, by the color it was drawn in.
    icon_image: std::cell::RefCell<Option<(u32, Arc<gpui::Image>)>>,
    /// What it last drew; `None` while loading or when it draws nothing.
    pub(crate) tree: Option<Node>,
    /// Messages it had heard when it drew that.
    heard: u64,
    /// It drew at least once, possibly nothing.
    pub(crate) drawn: bool,
    /// Why the last `update` or `view` failed.
    call_error: Option<sheprd_mods::Error>,
    /// Why the mod's files last failed to load; the last good mod runs on.
    load_error: Option<sheprd_mods::Error>,
    pub(crate) log: VecDeque<LogLine>,
}

/// What a poll found.
#[derive(Debug, Default)]
pub(crate) struct Polled {
    /// Something drawn changed.
    pub changed: bool,
    /// Catalog commands clicks asked for, in order.
    pub commands: Vec<sheprd_commands::Command>,
    /// Chat actions clicks asked for, in order.
    pub chat_effects: Vec<chat_rail::RailEffect>,
}

impl Mods {
    #[cfg(test)]
    pub(crate) fn in_dir(dir: PathBuf) -> Self {
        Self {
            dir: Some(dir),
            ..Self::default()
        }
    }

    /// Adds a mod that already drew `tree` (nothing, when `None`), for
    /// layout tests. Its worker watches a folder that does not exist, so it
    /// never draws again.
    #[cfg(test)]
    pub(crate) fn insert_drawn(&mut self, manifest: Manifest, tree: Option<Node>) {
        let missing = std::env::temp_dir()
            .join("herdr-mods-test-missing")
            .join(&manifest.name);
        let Ok(worker) = worker::Handle::spawn(missing) else {
            return;
        };
        self.entries.insert(
            manifest.name.clone(),
            Entry {
                worker,
                manifest: Some(manifest),
                icon: None,
                icon_image: Default::default(),
                tree,
                heard: 0,
                drawn: true,
                call_error: None,
                load_error: None,
                log: VecDeque::new(),
            },
        );
    }

    /// Starts and stops workers to match the folder and `config`, and takes
    /// what they reported.
    pub(crate) fn poll(&mut self, config: &Config) -> Polled {
        let mut polled = Polled::default();
        let names = self.wanted(config);
        let before = self.entries.len();
        self.entries.retain(|name, _| names.contains(name));
        polled.changed |= self.entries.len() != before;
        for name in names {
            if self.entries.contains_key(&name) {
                continue;
            }
            let Some(dir) = self.dir.as_ref().map(|dir| dir.join(&name)) else {
                continue;
            };
            match worker::Handle::spawn(dir) {
                Ok(worker) => {
                    if let Some(state) = &self.offered {
                        worker.offer(Arc::clone(state));
                    }
                    self.entries.insert(
                        name,
                        Entry {
                            worker,
                            manifest: None,
                            icon: None,
                            icon_image: Default::default(),
                            tree: None,
                            heard: 0,
                            drawn: false,
                            call_error: None,
                            load_error: None,
                            log: VecDeque::new(),
                        },
                    );
                }
                Err(error) => tracing::warn!(mod_name = %name, %error, "could not start mod"),
            }
        }
        for entry in self.entries.values_mut() {
            let report = entry.worker.take();
            polled.changed |= report.changed();
            if let Some(icon) = report.icon {
                entry.icon = icon;
                entry.icon_image.replace(None);
            }
            if let Some(manifest) = report.manifest {
                entry.manifest = Some(manifest);
            }
            if let Some(tree) = report.tree {
                entry.tree = tree;
                entry.heard = report.heard;
                entry.drawn = true;
            }
            if let Some(error) = report.load_error {
                entry.load_error = error;
            }
            if let Some(error) = report.error {
                entry.call_error = error;
            }
            for line in report.log {
                if entry.log.len() == LOG_LINES {
                    entry.log.pop_front();
                }
                entry.log.push_back(line);
            }
            polled.commands.extend(report.commands);
            polled.chat_effects.extend(report.chat_effects);
        }
        polled
    }

    /// Whether to build the window's state now: some mod runs and the last
    /// offer is old enough.
    pub(crate) fn wants_state(&self, now: Instant) -> bool {
        !self.entries.is_empty() && self.pace.wait(now).is_zero()
    }

    /// Offers the window's state to every worker, if it changed.
    pub(crate) fn offer(&mut self, state: State, now: Instant) {
        if !self.pace.take(now) || self.offered.as_deref() == Some(&state) {
            return;
        }
        let state = Arc::new(state);
        for entry in self.entries.values() {
            entry.worker.offer(Arc::clone(&state));
        }
        self.offered = Some(state);
    }

    /// Sends a message to a mod's `update`, as a click or palette command.
    pub(crate) fn send(&self, name: &str, msg: Data) -> Result<(), Error> {
        let entry = self
            .entries
            .get(name)
            .ok_or_else(|| Error::NotRunning(name.to_owned()))?;
        entry.worker.send(msg)
    }

    /// Whether the mod's tree was drawn after its latest message.
    pub(crate) fn answered(&self, name: &str) -> bool {
        self.entries
            .get(name)
            .is_some_and(|entry| entry.heard >= entry.worker.sent())
    }

    /// Reads a mod's files again now rather than at its next check.
    pub(crate) fn reload(&self, name: &str) -> Result<(), Error> {
        let entry = self
            .entries
            .get(name)
            .ok_or_else(|| Error::NotRunning(name.to_owned()))?;
        entry.worker.reload();
        Ok(())
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = (&str, &Entry)> {
        self.entries
            .iter()
            .map(|(name, entry)| (name.as_str(), entry))
    }

    pub(crate) fn get(&self, name: &str) -> Option<&Entry> {
        self.entries.get(name)
    }

    pub(crate) fn dir(&self) -> Option<&std::path::Path> {
        self.dir.as_deref()
    }

    /// Names of installed mods that declare `places = ["chat_rail"]`.
    pub(crate) fn chat_rail_mod_names(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter(|(_, entry)| entry.places().contains(&sheprd_mods::Place::ChatRail))
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// The mods to run: the folder's, minus those turned off. The scanner
    /// starts on first use and stops when mods are turned off.
    fn wanted(&mut self, config: &Config) -> BTreeSet<String> {
        if !config.enabled {
            self.scanner = None;
            return BTreeSet::new();
        }
        let Some(dir) = &self.dir else {
            return BTreeSet::new();
        };
        let scanner = self
            .scanner
            .get_or_insert_with(|| scan::Scanner::spawn(dir.clone()));
        scanner
            .names()
            .into_iter()
            .filter(|name| !config.disabled.contains(name))
            .take(MAX_MODS)
            .collect()
    }
}

impl SheprdWindow {
    /// Runs on every tick: offers state, takes reports, and runs the
    /// commands clicks asked for.
    pub(crate) fn poll_mods(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        let now = Instant::now();
        if self.update_mod_panel() {
            cx.notify();
        }
        if self.mods.wants_state(now) {
            let state = self.mods_state(window, cx);
            self.mods.offer(state, now);
        }
        let polled = self.mods.poll(&self.config.mods);
        for command in polled.commands {
            self.run_mod_command(command, window, cx);
        }
        for effect in polled.chat_effects {
            self.run_chat_rail_effect(None, effect, window, cx);
        }
        if polled.changed {
            cx.notify();
        }
    }

    /// Whether the active `[chat] rail` setting runs a custom Luau rail worker.
    /// Built-in modes (`"luau"` and `"classic"`) draw the native GPUI sidebar
    /// (with drag-and-drop section ordering, rich GitHub stats, and interactive
    /// agent panels); a custom mod turned off via `[mods] enabled = false` or
    /// `[mods] disabled` stops its worker and falls back to the native rail.
    pub(crate) fn chat_rail_uses_luau(&self) -> bool {
        match &self.config.chat.rail {
            crate::config::ChatRailMode::Classic | crate::config::ChatRailMode::Luau => false,
            crate::config::ChatRailMode::Mod(name) => {
                self.config.mods.enabled && !self.config.mods.disabled.contains(name)
            }
        }
    }

    /// Synchronizes the Luau chat rail worker with `[chat] rail` and visible
    /// chat panes, draining any updated trees or click effects.
    pub(crate) fn poll_chat_rail(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        let source = match &self.config.chat.rail {
            crate::config::ChatRailMode::Classic | crate::config::ChatRailMode::Luau => None,
            crate::config::ChatRailMode::Mod(name) => {
                if !self.config.mods.enabled || self.config.mods.disabled.contains(name) {
                    None
                } else {
                    self.mods
                        .dir()
                        .map(|dir| chat_rail::RailSource::Dir(dir.join(name)))
                }
            }
        };
        let mut changed = self.mods.chat_rail.sync(source);
        if !self.chat_rail_uses_luau() {
            let focused = self.focused_chat_pane_id(window, cx);
            for pane_id in focused.into_iter().chain(self.on_screen_chat_panes(cx)) {
                self.poll_chat_rail_pulls(&pane_id, cx);
                self.poll_chat_ci_steps(&pane_id, cx);
            }
        }
        {
            let focused = self.focused_chat_pane_id(window, cx);
            for pane_id in focused.into_iter().chain(self.on_screen_chat_panes(cx)) {
                self.poll_chat_main_ci(&pane_id, cx);
                self.poll_chat_home(&pane_id, cx);
            }
            self.poll_wanted_main_ci(cx);
        }
        #[cfg(feature = "reviews")]
        if !self.chat_rail_uses_luau() {
            let focused = self.focused_chat_pane_id(window, cx);
            for pane_id in focused.into_iter().chain(self.on_screen_chat_panes(cx)) {
                self.poll_chat_reviews(&pane_id, cx);
            }
        }
        if self.chat_rail_uses_luau() {
            let now_ms = crate::chat::now_ms();
            let on_screen = self.on_screen_chat_panes(cx);
            let painted = self.chat_turns.panes();
            let focused = self.focused_chat_pane_id(window, cx);
            let mut visible = Vec::new();
            for pane_id in focused.into_iter().chain(on_screen).chain(painted) {
                if visible.len() >= chat_rail::MAX_PANES {
                    break;
                }
                if !visible.contains(&pane_id) {
                    visible.push(pane_id);
                }
            }
            let live = self
                .chats
                .panes()
                .filter(|chat| chat.available())
                .map(|chat| chat.target.pane_id.clone())
                .collect();
            let locale = crate::i18n::shown_locale();
            #[cfg(feature = "reviews")]
            for pane_id in &visible {
                self.poll_chat_reviews(pane_id, cx);
            }
            let reviews_rev = {
                #[cfg(feature = "reviews")]
                {
                    self.review_services.revision()
                }
                #[cfg(not(feature = "reviews"))]
                {
                    0
                }
            };
            let visible_stamps = visible
                .into_iter()
                .filter_map(|pane_id| {
                    let chat = self.chats.pane(&pane_id).filter(|chat| chat.available())?;
                    let transcript = chat.session.transcript();
                    let own_pull = self.chat_own_pull_request(chat).map(|pull| pull.url);
                    let needs_second_tick = transcript.running().total() > 0
                        || !transcript.pull_requests.is_empty()
                        || own_pull.is_some();
                    let stamp = chat_rail::PaneStamp {
                        changes: chat.session.changes(),
                        changed_len: chat.prepared.changed().len(),
                        tick_sec: if needs_second_tick { now_ms / 1000 } else { 0 },
                        locale: locale.clone(),
                        reviews_rev,
                        own_pull,
                    };
                    Some((pane_id, stamp))
                })
                .collect();
            let mut host = std::mem::take(&mut self.mods.chat_rail);
            host.offer_stamped(visible_stamps, live, |pane_id| {
                let chat = self.chats.pane(pane_id).filter(|chat| chat.available())?;
                Some(self.chat_mod_state(chat, now_ms, cx))
            });
            self.mods.chat_rail = host;
        }
        let polled = self.mods.chat_rail.poll();
        changed |= polled.changed;
        for (pane_id, effect) in polled.effects {
            self.run_chat_rail_effect(Some(&pane_id), effect, window, cx);
        }
        changed
    }

    pub(crate) fn send_to_chat_rail(
        &mut self,
        pane_id: &str,
        msg: Data,
        cx: &mut gpui::Context<Self>,
    ) {
        if let Err(error) = self.mods.chat_rail.send(pane_id, msg) {
            self.show_flash(crate::window::Flash::warning(error.to_string()), cx);
        }
    }

    pub(crate) fn stop_chat_activity(
        &mut self,
        pane_id: &str,
        call_id: &str,
        cx: &mut gpui::Context<Self>,
    ) {
        let allowed = self.chats.pane(pane_id).is_some_and(|chat| {
            let transcript = chat.session.transcript();
            !transcript.read_only
                && transcript.activities.iter().any(|activity| {
                    activity.call_id == call_id && activity.is_running() && activity.stoppable
                })
        });
        if allowed {
            self.chat_send(
                pane_id,
                sheprd_chat_protocol::Command::StopActivity {
                    call_id: call_id.to_owned(),
                },
                cx,
            );
        }
    }

    /// Validates a mod-supplied `https://` URL through [`crate::browser::WebUrl`]
    /// before handing it to the OS URL opener.
    pub(crate) fn open_mod_external_url(&self, url: &str, cx: &mut gpui::Context<Self>) {
        let Ok(parsed) = crate::browser::WebUrl::try_from(url) else {
            return;
        };
        if parsed.as_str().starts_with("https://") {
            cx.open_url(parsed.as_str());
        }
    }

    fn run_chat_rail_effect(
        &mut self,
        pane_id: Option<&str>,
        effect: chat_rail::RailEffect,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        match effect {
            chat_rail::RailEffect::Command(command) => self.run_mod_command(command, window, cx),
            chat_rail::RailEffect::ChatInspect(call_id) => {
                let target = pane_id
                    .map(str::to_owned)
                    .or_else(|| self.focused_chat_pane_id(window, cx));
                if let Some(pane) = target {
                    self.go_to_chat_call(&pane, &call_id, cx);
                }
            }
            chat_rail::RailEffect::ChatStop(call_id) => {
                let target = pane_id
                    .map(str::to_owned)
                    .or_else(|| self.focused_chat_pane_id(window, cx));
                if let Some(pane) = target {
                    self.stop_chat_activity(&pane, &call_id, cx);
                }
            }
            chat_rail::RailEffect::OpenUrl(url) => self.open_mod_external_url(&url, cx),
            chat_rail::RailEffect::ChatDraftReview(finding_id) => {
                #[cfg(feature = "reviews")]
                {
                    let target = pane_id
                        .map(str::to_owned)
                        .or_else(|| self.focused_chat_pane_id(window, cx));
                    if let Some(pane) = target {
                        self.draft_review_fix_by_id(&pane, &finding_id, cx);
                        cx.notify();
                    }
                }
                #[cfg(not(feature = "reviews"))]
                let _ = finding_id;
            }
            chat_rail::RailEffect::ChatRefreshReviews => {
                #[cfg(feature = "reviews")]
                {
                    let target = pane_id
                        .map(str::to_owned)
                        .or_else(|| self.focused_chat_pane_id(window, cx));
                    if let Some(pane) = target {
                        self.refresh_chat_reviews(&pane, cx);
                    }
                }
            }
            chat_rail::RailEffect::ChatTriggerReview => {
                #[cfg(feature = "reviews")]
                {
                    let target = pane_id
                        .map(str::to_owned)
                        .or_else(|| self.focused_chat_pane_id(window, cx));
                    if let Some(pane) = target {
                        self.trigger_chat_review(&pane, cx);
                    }
                }
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn chat_rail_pending(&self) -> bool {
        self.chat_rail_uses_luau() && self.mods.chat_rail.is_pending()
    }
}

impl Entry {
    /// What is wrong with the mod now: its files first, since a broken save
    /// matters more than the old mod's last call.
    pub(crate) fn error(&self) -> Option<&sheprd_mods::Error> {
        self.load_error.as_ref().or(self.call_error.as_ref())
    }

    /// The activity bar app the mod declares, once it loaded.
    pub(crate) fn activity(&self) -> Option<&sheprd_mods::Activity> {
        self.manifest.as_ref()?.activity.as_ref()
    }

    pub(crate) fn places(&self) -> &[sheprd_mods::Place] {
        self.manifest
            .as_ref()
            .map_or(&[], |manifest| manifest.places.as_slice())
    }
}

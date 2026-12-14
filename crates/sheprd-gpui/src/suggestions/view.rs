//! A window's side of suggestions: noticing the person is back, then
//! taking, hiding, or dismissing a suggestion.

use crate::suggestions::{Action, Kind, Store, Suggestion, store::LATER_FOR};
use crate::{
    SheprdWindow,
    capacity::{Page as UsagePage, View},
    i18n::fl,
    sidebar::ActivityPanel,
    window::Flash,
};
use gpui::{Context, Window};
use sheprd_chat_protocol::Agent;
use std::time::{Duration, Instant, SystemTime};

/// Input this recent means the person is at the window.
const PRESENT: Duration = Duration::from_secs(60);

/// What a window shows of the suggestions.
#[derive(Default)]
pub(crate) struct Shown {
    /// The status bar chip's list is open.
    pub(crate) popover: bool,
    pub(super) selected: Option<String>,
    pub(super) scroll: gpui::ScrollHandle,
    /// Start of the one-shot wiggle. The tint lasts until the list opens.
    pub(super) returned: Option<Instant>,
    /// The store's revision this window last drew.
    revision: u64,
}

/// The suggestion offered after `gone` away, starting an agent with `prompt`.
pub(super) fn away(gone: Duration, prompt: String, now: SystemTime) -> Suggestion {
    let hours = (gone.as_secs() / 3600).max(1);
    Suggestion {
        key: format!(
            "away-{}",
            now.duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |since| since.as_secs())
        ),
        kind: Kind::Away,
        title: fl!("suggestions-away-title"),
        reason: fl!("suggestions-away-reason", hours = hours),
        action: Action::Chat {
            agent: None,
            prompt,
        },
        at: now,
        hidden_until: None,
    }
}

impl SheprdWindow {
    /// Runs every tick: records that the person is here, welcomes them back
    /// after an absence, reads usage when due, and redraws when the list
    /// changed.
    pub(crate) fn tick_suggestions(&mut self, cx: &mut Context<Self>) {
        let config = self.config.suggestions.clone();
        let present = self.active && self.last_input.is_some_and(|at| at.elapsed() < PRESENT);
        if present
            && let Some(gone) = Store::update(cx, |store| {
                store.seen(SystemTime::now(), config.away_after())
            })
        {
            let now = SystemTime::now();
            let prompt = config.away_prompt();
            let offered = Store::update(cx, |store| {
                store.retain_kinds(|kind| kind != Kind::Away);
                store.offer(away(gone, prompt, now))
            });
            self.suggestions.returned =
                (offered && !self.suggestions.popover).then(crate::motion::now);
        }
        Store::update(cx, |store| store.retain_kinds(|kind| config.offers(kind)));
        self.poll_usage_spike(cx);
        let revision = Store::of(cx).map_or(0, Store::revision);
        if revision != self.suggestions.revision {
            self.suggestions.revision = revision;
            self.refresh_suggestions(cx);
        }
    }

    /// How many suggestions the window shows now.
    pub(crate) fn suggestion_count(&self, cx: &gpui::App) -> usize {
        if !self.config.suggestions.enabled {
            return 0;
        }
        Store::of(cx).map_or(0, |store| store.shown(SystemTime::now()).count())
    }

    /// The suggestions the window shows now, newest first.
    pub(super) fn shown_suggestions(&self, cx: &gpui::App) -> Vec<Suggestion> {
        if !self.config.suggestions.enabled {
            return Vec::new();
        }
        Store::of(cx).map_or_else(Vec::new, |store| {
            store.shown(SystemTime::now()).cloned().collect()
        })
    }

    pub(crate) fn open_suggestions(&mut self, cx: &mut Context<Self>) {
        Store::update(cx, |store| store.opened(SystemTime::now()));
        self.suggestions.returned = None;
        self.suggestions.selected = self
            .shown_suggestions(cx)
            .into_iter()
            .next()
            .map(|item| item.key);
        self.suggestions.scroll = gpui::ScrollHandle::new();
        self.suggestions.popover = true;
        cx.notify();
    }

    /// Capture list keys before the focused terminal or composer can consume them.
    pub(crate) fn suggestion_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.suggestions.popover
            || self.menu.page.is_some()
            || self.menu.application.is_some()
            || self.tour_drawn()
            || self.agent_interaction_shown(window, cx)
            || event.keystroke.modifiers != gpui::Modifiers::default()
        {
            return;
        }
        let key = event.keystroke.key.as_str();
        if !matches!(key, "escape" | "up" | "down" | "enter") {
            return;
        }
        cx.stop_propagation();
        window.prevent_default();
        if key == "escape" {
            self.close_suggestions(cx);
            return;
        }
        let items = self.shown_suggestions(cx);
        let current = items
            .iter()
            .position(|item| Some(&item.key) == self.suggestions.selected.as_ref());
        if key == "enter" {
            if !event.is_held
                && let Some(item) = current.and_then(|index| items.get(index))
            {
                self.take_suggestion(&item.key, window, cx);
            }
            return;
        }
        let index = match (current, key) {
            (Some(i), "down") => (i + 1).min(items.len().saturating_sub(1)),
            (Some(i), _) => i.saturating_sub(1),
            (None, _) => 0,
        };
        if let Some(item) = items.get(index) {
            self.suggestions.selected = Some(item.key.clone());
            self.suggestions.scroll.scroll_to_item(index);
            cx.notify();
        }
    }

    pub(crate) fn close_suggestions(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.suggestions.popover {
            return false;
        }
        self.suggestions.popover = false;
        cx.notify();
        true
    }

    /// Takes the suggestion of `key`: does what it offers, and it goes.
    pub(super) fn take_suggestion(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hidden = Store::of(cx)
            .and_then(|store| store.all().iter().find(|item| item.key == key))
            .and_then(|item| match item.action {
                Action::Open { panel } => self.panel_unavailable(panel),
                Action::Chat { .. } => None,
            });
        // A section the window cannot show now keeps its suggestion, and
        // says why rather than closing on nothing.
        if let Some(why) = hidden {
            return self.show_flash(Flash::hint(why), cx);
        }
        let Some(suggestion) = Store::update(cx, |store| store.take(key)) else {
            return;
        };
        self.suggestions.popover = false;
        match suggestion.action {
            Action::Open { panel } => self.open_suggested_panel(panel, window, cx),
            Action::Chat { agent, prompt } => {
                self.start_suggested_chat(agent.as_deref(), prompt, cx);
            }
        }
        cx.notify();
    }

    /// Hides the suggestion of `key` for a few hours.
    pub(super) fn later_suggestion(&mut self, key: &str, cx: &mut Context<Self>) {
        let until = SystemTime::now() + LATER_FOR;
        Store::update(cx, |store| store.later(key, until));
        self.refresh_suggestions(cx);
    }

    /// Dismisses the suggestion of `key`; its key is not offered for a day.
    pub(super) fn dismiss_suggestion(&mut self, key: &str, cx: &mut Context<Self>) {
        let now = SystemTime::now();
        Store::update(cx, |store| store.dismiss(key, now));
        self.refresh_suggestions(cx);
    }

    fn refresh_suggestions(&mut self, cx: &mut Context<Self>) {
        if self.suggestions.popover {
            let items = self.shown_suggestions(cx);
            if !items
                .iter()
                .any(|item| Some(&item.key) == self.suggestions.selected.as_ref())
            {
                self.suggestions.selected = items.into_iter().next().map(|item| item.key);
                self.suggestions.scroll.scroll_to_item(0);
            }
            self.suggestions.popover = self.suggestions.selected.is_some();
        }
        if self.suggestions.returned.is_some()
            && !Store::of(cx).is_some_and(|store| {
                store
                    .shown(SystemTime::now())
                    .any(|item| item.kind == Kind::Away)
            })
        {
            self.suggestions.returned = None;
        }
        cx.notify();
    }

    /// Why the window cannot show `panel` now, if it cannot: its section is
    /// turned off, or the activity bar is off or hidden by zen mode.
    pub(super) fn panel_unavailable(&self, panel: ActivityPanel) -> Option<String> {
        let name = crate::sidebar::activity_label(panel).to_string();
        if !self.activity_panel_listed(panel) {
            return Some(fl!("suggestions-panel-hidden", panel = name));
        }
        (panel != ActivityPanel::Workspaces && !self.activity_bar_leads())
            .then(|| fl!("suggestions-panel-no-bar", panel = name))
    }

    fn open_suggested_panel(
        &mut self,
        panel: ActivityPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(why) = self.panel_unavailable(panel) {
            return self.show_flash(Flash::hint(why), cx);
        }
        if panel == ActivityPanel::Usage {
            let view = View {
                page: UsagePage::Tokens,
                ..self.machines.view
            };
            self.set_machines_view(view, cx);
        }
        self.show_activity_panel(panel, window, cx);
    }

    /// The agent a suggestion starts: the one it names, else Claude when the
    /// window offers it, else the first one offered.
    pub(super) fn suggested_agent(&self, named: Option<&str>) -> Option<Agent> {
        if let Some(name) = named {
            return name.parse().ok();
        }
        let agents = self.chat_agents();
        agents
            .iter()
            .copied()
            .find(|agent| *agent == Agent::Claude)
            .or_else(|| agents.first().copied())
    }

    /// Starts a chat with `prompt` as its first message. Says so at once,
    /// as the brief is written off the UI thread first.
    fn start_suggested_chat(
        &mut self,
        named: Option<&str>,
        prompt: String,
        cx: &mut Context<Self>,
    ) {
        let Some(agent) = self.suggested_agent(named) else {
            return self.show_flash(Flash::warning(fl!("suggestions-no-agent")), cx);
        };
        let starting = fl!("suggestions-starting", agent = agent.display_name());
        self.show_flash(Flash::hint(starting), cx);
        let write = cx
            .background_executor()
            .spawn(async move { crate::chat::brief::Brief::write(&prompt, None) });
        cx.spawn(async move |this, cx| {
            let written = write.await;
            this.update(cx, |this, cx| match written {
                Ok(brief) => this.start_chat_with_brief(agent, brief, cx),
                Err(error) => {
                    let text = fl!("chat-start-failed", error = error.to_string());
                    this.show_flash(Flash::warning(text), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// For captures: offers `suggestions` as if just found.
    #[cfg(any(test, feature = "integration-test"))]
    pub(crate) fn offer_suggestions(
        &mut self,
        suggestions: Vec<Suggestion>,
        cx: &mut Context<Self>,
    ) {
        Store::update(cx, |store| {
            for suggestion in suggestions.into_iter().rev() {
                store.offer(suggestion);
            }
        });
        cx.notify();
    }
}

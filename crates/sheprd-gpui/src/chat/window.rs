//! The window's side of chat panes: attaching to the panes its daemon
//! reports, moving the keyboard between a chat's composer and the terminal
//! as Herdr's focus moves, and sending what the user asks.

use super::{
    chats::{self, ChatInput, Connect},
    discovery,
};
use crate::{
    SheprdWindow,
    i18n::{Localize, fl},
    multiline_input::MultilineInput,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Command, Status};
use std::time::Instant;

mod attach;
mod attachments;
mod menu_keys;
mod origin_pulls;
pub(super) mod sign_in;
pub(super) mod space_title;
mod submit;
pub(super) mod visuals;

impl SheprdWindow {
    /// Runs every tick: attaches to the selected daemon's chat panes when it
    /// is local, applies what their programs sent, and keeps each composer
    /// styled and holding the keyboard while its pane is focused.
    pub(crate) fn poll_chats(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let program = self.chats.program.clone();
        self.prewarm_chat_multiplexers();
        self.poll_chats_with(
            &mut |target, since, resend| chats::connect(target, &program, since, resend),
            window,
            cx,
        );
    }

    /// [`Self::poll_chats`], connecting through `connect`.
    pub(super) fn poll_chats_with(
        &mut self,
        connect: &mut Connect<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Off, every chat is let go and its pane shows its terminal again.
        let enabled = self.config.features.acp_chats;
        let route = self
            .endpoints
            .get(self.selected_endpoint)
            .filter(|_| enabled)
            .and_then(|endpoint| discovery::route(&endpoint.connection.target, &self.live));
        let now = Instant::now();
        let scope = self
            .endpoints
            .get(self.selected_endpoint)
            .filter(|_| self.config.chat.render_existing && route.is_some())
            .and_then(|endpoint| {
                self.live
                    .snapshot
                    .as_ref()
                    .map(|snapshot| super::existing::Scope {
                        target: endpoint.connection.target.clone(),
                        boot: snapshot.boot_id.clone(),
                        selection: self.selection_epoch,
                        connection: endpoint.generation,
                    })
            });
        // The focused pane on screen (a core tab's, else the daemon's) comes
        // first wherever a bound applies, then the other panes on screen,
        // then those holding files for an unsent prompt, then those seen last.
        let on_screen = self.on_screen_chat_panes(cx);
        let focusing = self
            .focused_core_key(window, cx)
            .or_else(|| self.live.snapshot.as_ref()?.focused_pane_id.clone());
        let focused = focusing.clone().filter(|pane| on_screen.contains(pane));
        let shown = focused.iter().chain(&on_screen);
        self.chats.seen.note(shown.map(String::as_str));
        let holding: Vec<String> = self
            .chats
            .panes()
            .filter(|pane| pane.holds_unsent_files())
            .map(|pane| pane.target.pane_id.clone())
            .collect();
        let seen = &self.chats.seen;
        let rank = |pane: &str| seen.rank(pane, focused.as_deref(), &on_screen, &holding);
        let agents = self
            .live
            .snapshot
            .as_deref()
            .map(super::existing::candidates)
            .map(|agents| {
                discovery::bound_by(agents, super::existing::MAX_OBSERVED, |agent| {
                    rank(&agent.pane_id).min(2)
                })
            })
            .unwrap_or_default();
        let candidates: Vec<_> = agents.iter().map(|agent| agent.pane_id.clone()).collect();
        // A new conversation usually moves its pane's reported state, so the
        // daemon's change counters bring the next discovery probe forward.
        let activity = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            for agent in &agents {
                (&agent.pane_id, &agent.agent, agent.state_change_seq).hash(&mut hasher);
            }
            hasher.finish()
        };
        let discovered = self.chats.existing.poll(scope, &candidates, activity, now);
        if discovered && let Some(error) = self.chats.existing.error() {
            tracing::debug!(%error, "Existing agent discovery unavailable");
        }
        let targets = self
            .live
            .snapshot
            .as_deref()
            .map(|snapshot| {
                discovery::with_mirrors(
                    discovery::with_existing(
                        discovery::targets(snapshot, route.as_ref()),
                        snapshot,
                        route.as_ref(),
                        self.chats.existing.bindings(),
                    ),
                    snapshot,
                    route.as_ref(),
                    &self.config.chat.mirrors,
                    self.config.chat.render_existing,
                )
            })
            .unwrap_or_default();
        let core = enabled.then(|| self.core_chat_targets());
        let known = super::core_pane::with_core(targets, core.unwrap_or_default());
        let known = self.with_background_host_chats(known, enabled);
        let resting_known = self.resting_known_chat_targets(enabled, &known);
        let targets = discovery::bounded_targets(known.clone(), |target| {
            if target.surface == super::Surface::Herdr && route.as_ref() != Some(&target.route) {
                u8::MAX
            } else {
                rank(&target.pane_id)
            }
        });
        if enabled {
            self.locate_chat_program(cx);
            self.probe_chat_agents(cx);
        }
        self.poll_chat_restore(enabled, route.as_ref(), cx);
        self.poll_chat_start(cx);
        self.poll_chat_convert(cx);
        self.poll_chat_auto_convert(now);
        self.chats.set_selected_route(route.clone());
        self.chats
            .set_cache_enabled(super::cache::TranscriptCache::is_enabled(cx));
        self.chats
            .set_rail_starts_closed(!self.config.chat.rail_starts_open);
        let painted = self.chat_turns.panes();
        let shown_target = |target: &super::Target| {
            super::background::is_shown_target(target, route.as_ref(), &on_screen, &painted)
        };
        let mut changed =
            self.chats
                .reconcile_prioritized(targets, &resting_known, now, shown_target, connect)
                || discovered;
        self.dispatch_chat_cache_loads(cx);
        // A layout saved from Settings or the command line arrives here.
        changed |= self.chats.relayout(self.config.chat.layout);
        // The reading width, and whether the column leaves a ruler's gutter.
        changed |= self
            .chats
            .rewidth((self.config.chat.max_width, self.chat_ruler()));
        changed |= self.chats.recode(&self.config.chat);
        #[cfg(feature = "diagram")]
        {
            changed |= self.chats.rediagram(self.config.features.chat_diagrams);
        }
        changed |= self.chats.relocale(crate::i18n::shown_locale());
        for pane in self.chats.all_panes_mut() {
            if pane.effects.set_enabled(self.config.chat.message_effects) {
                pane.list.remeasure();
                changed = true;
            }
        }
        // Painted chats, the host layout's among them, prepare their views.
        let shown = |pane: &str| on_screen.iter().chain(&painted).any(|shown| shown == pane);
        changed |= self.chats.poll_targets(now, shown_target);
        self.poll_home_launches(window, cx);
        self.flush_chat_cache_writes(now, cx);
        let flushed_uses = self.chats.take_flushed_shortcut_uses();
        if !flushed_uses.is_empty() {
            crate::text_shortcuts::Store::record_uses(cx, &flushed_uses);
        }
        changed |= self.name_generated_core_spaces(cx);
        changed |= self.poll_chat_voice(shown, window, cx);
        self.sync_chat_interactions(window, cx);
        self.poll_chat_components(window, cx);
        self.chats.log_focused_attachment(
            focusing.as_deref(),
            &known,
            self.live.snapshot.as_deref(),
            self.selected_endpoint,
            enabled,
            route.as_ref(),
        );
        self.settle_chat_modes(cx);
        self.follow_chat_sign_ins(cx);
        changed |= self.chats.auto_accept(self.config.chat.auto_accept);
        changed |= self.list_chat_origin_pulls();
        // Observed panes, whether a discovered agent or a `[chat.mirrors]`
        // entry, take their status from the daemon; live chats ignore it.
        for pane in self.chats.panes_mut() {
            use sheprd_client::protocol::AgentStatus;
            let status = match self.live.agent_status(&pane.target.pane_id) {
                Some(AgentStatus::Idle | AgentStatus::Done) => Status::Idle,
                Some(AgentStatus::Working | AgentStatus::Blocked) => Status::Working,
                _ => Status::Starting,
            };
            changed |= pane.set_observed_status(status);
        }
        self.prepare_chat_visuals(window, cx);
        let font = self.chat_font();
        let theme = self.theme.clone();
        let shortcuts = crate::text_shortcuts::Store::current(cx);
        let resume = self.can_resume_chat();
        // What a composer about to be made starts with: the draft its chat
        // kept, read before the panes are borrowed.
        let drafts: Vec<(String, (String, u64))> = self
            .chats
            .panes()
            .filter(|pane| {
                pane.available() && pane.composer.is_none() && pane.input() == ChatInput::Composer
            })
            .filter_map(|pane| {
                let pane_id = &pane.target.pane_id;
                Some((pane_id.clone(), self.restored_chat_draft(pane_id, cx)?))
            })
            .collect();
        for pane in self.chats.panes_mut() {
            if !pane.available() {
                continue;
            }
            pane.text_focus.get_or_insert_with(|| {
                changed = true;
                cx.focus_handle()
            });
            match pane.input() {
                ChatInput::Composer => {}
                // An observed live agent still owns its original terminal
                // editor below the rich conversation. It needs no second
                // composer and must retain normal terminal focus and IME.
                ChatInput::Terminal => {
                    pane.read_only_focus = None;
                    continue;
                }
                ChatInput::ReadOnly => {
                    pane.read_only_focus.get_or_insert_with(|| {
                        changed = true;
                        cx.focus_handle()
                    });
                    continue;
                }
            }
            let composer = match &pane.composer {
                Some(composer) => composer.clone(),
                None => {
                    changed = true;
                    let composer = cx.new(MultilineInput::new);
                    let pane_id = pane.target.pane_id.clone();
                    pane.draft_seen = None;
                    pane.shared_draft = Default::default();
                    if let Some((_, (text, version))) = drafts.iter().find(|(id, _)| *id == pane_id)
                    {
                        composer.update(cx, |input, cx| input.set_text_at(text, text.len(), cx));
                        pane.draft_seen = Some(*version);
                        pane.shared_draft.restored(text);
                    }
                    pane.composer_typed = Some(cx.subscribe_in(
                        &composer,
                        window,
                        move |this, _, _: &crate::multiline_input::Changed, window, cx| {
                            this.save_chat_draft(&pane_id, cx);
                            this.shared_draft_typed(&pane_id, cx);
                            this.close_chat_menu_on_typing(&pane_id, window, cx);
                        },
                    ));
                    pane.composer = Some(composer.clone());
                    composer
                }
            };
            let accepts = pane.session.transcript().status.accepts_prompts();
            // An agent that exited starts again with the next prompt.
            let restarts = matches!(
                pane.session.transcript().status,
                Status::Exited { restarts: true, .. }
            )
            .then(|| pane.session.transcript().agent.clone());
            // The selected command shows as ghost text after the typed name.
            let text = composer.read(cx).text().to_owned();
            let send = pane.send_button(&text);
            if pane.send != send {
                pane.send = send;
                changed = true;
            }
            let found = super::shortcuts::completions(
                &shortcuts.shortcuts,
                pane.session.transcript(),
                &text,
                resume,
            );
            if pane.completion >= found.len() {
                pane.completion = 0;
            }
            // Only a command's name completes the text typed.
            let ghost = match found.get(pane.completion) {
                Some(super::shortcuts::Completion::Command(command)) => command
                    .name
                    .strip_prefix(text.get(1..).unwrap_or(""))
                    .map(str::to_owned),
                _ => None,
            };
            composer.update(cx, |input, cx| {
                input.set_completion(ghost, cx);
                input.set_appearance(font.clone(), theme.clone(), cx);
                input.set_placeholder_with(
                    move || {
                        if let Some(agent) = &restarts {
                            fl!("chat-composer-restart", agent = agent.as_str())
                        } else if accepts {
                            fl!("chat-composer-placeholder")
                        } else {
                            fl!("chat-composer-closed")
                        }
                    },
                    cx,
                );
            });
        }
        self.follow_shared_drafts(cx);
        // A running turn's timer moves once a second, and so does the time
        // of a shell that outlives its turn.
        let now_ms = super::now_ms();
        changed |= self.chats.age_clock.refresh_due(now_ms);
        let second = now_ms / 1000;
        if self.chats.panes().any(|pane| {
            let transcript = pane.session.transcript();
            transcript.turn.is_some() || transcript.running().total() > 0
        }) && self.chats.ticked != second
        {
            self.chats.ticked = second;
            changed = true;
        }
        self.follow_chat_focus(window, cx);
        self.follow_core_chat_focus(window, cx);
        changed |= self.poll_chat_rail(window, cx);
        // The cached sidebar and the tab strip show where each chat stands,
        // which a terminal-only redraw deliberately skips.
        let marks = self.chat_marks_stamp();
        if self.chats.marks != marks {
            self.chats.marks = marks;
            cx.notify();
        }
        // The views are drawn with the terminal, so a surface redraw shows
        // them without rebuilding the cached sidebar.
        if changed {
            self.redraw_terminal(cx);
        }
    }

    /// The keyboard destination of the visible, Herdr-focused chat. A mirror
    /// uses an inert focus target so its hidden terminal cannot receive input.
    fn focused_chat_handle(&self, window: &Window, cx: &App) -> Option<FocusHandle> {
        let surface = self.live.surface.as_deref()?;
        if surface.popup.is_some() || !self.live.surface_ready() {
            return None;
        }
        let pane_id = self.live.snapshot.as_ref()?.focused_pane_id.as_deref()?;
        if !self.chats.shown(pane_id) || !surface.panes.iter().any(|p| p.pane_id == pane_id) {
            return None;
        }
        let pane = self.chats.pane(pane_id)?;
        if let Some(focus) = pane.viewer.as_ref().and_then(|viewer| viewer.open_focus()) {
            return Some(focus.clone());
        }
        if let Some(focus) = pane.reader_focus(window, cx) {
            return Some(focus);
        }
        pane.input_focus(cx)
    }

    /// A visible chat owns the keyboard through its composer or inert mirror
    /// focus. Give it back once Herdr's focus moves on or a popup covers it.
    pub(super) fn follow_chat_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.focused_chat_handle(window, cx);
        // A herdr-core pane's chat keeps the keyboard as its terminal view
        // would; Herdr's focused pane has no say over it.
        let holding = self
            .chats
            .all_panes()
            .filter(|pane| pane.target.surface == super::Surface::Herdr)
            .find_map(|pane| {
                let focus = pane.focused_handle(window, cx)?;
                Some((focus, &pane.target))
            });
        // A click or a selection in another chat gives it the keyboard at
        // once and asks Herdr to focus its pane. Until Herdr answers, its
        // focused pane is still the old one: keep the keyboard where the user
        // put it, or Cmd-C would go to the old pane's composer.
        if let Some((_, target)) = &holding
            && self.chats.is_foreground_target(target)
            && self.chat_focus_landing(&target.pane_id)
        {
            return;
        }
        match (holding.map(|(focus, _)| focus), target) {
            (Some(holding), target) if target.as_ref() != Some(&holding) => {
                let focus = target.unwrap_or_else(|| self.focus.clone());
                window.focus(&focus, cx);
            }
            (None, Some(target))
                if self.focus.is_focused(window)
                    && self.menu.page.is_none()
                    && !self.copy_mode_active() =>
            {
                window.focus(&target, cx);
            }
            _ => {}
        }
    }

    /// Whether a focus change to `pane_id` is on its way to Herdr and has
    /// not failed.
    fn chat_focus_landing(&self, pane_id: &str) -> bool {
        self.live.activation.as_ref().is_some_and(|activation| {
            !activation.failed
                && matches!(
                    &activation.focus,
                    Some(crate::NavigationTarget::Pane(id)) if id == pane_id
                )
        })
    }

    /// Whether a chat owns the keyboard, so its hidden terminal cannot act
    /// on a keystroke bubbling out of the overlay or one of its fields.
    pub(crate) fn chat_focused(&self, window: &Window, cx: &App) -> bool {
        self.chats.all_panes().any(|pane| {
            pane.focused_handle(window, cx).is_some()
                || pane
                    .menu_search
                    .as_ref()
                    .is_some_and(|(search, _)| search.read(cx).focus.is_focused(window))
                || pane.widgets.focused(window, cx)
                || self.mods.kit.focused(&pane.target.pane_id, window, cx)
        })
    }

    /// Browser-style zoom while reading a rich conversation or typing in its
    /// original terminal editor. Other terminal panes keep their Ctrl keys,
    /// so these are fixed aliases beside the commands' keymap shortcuts.
    pub(crate) fn chat_zoom_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        let modifiers = key.modifiers;
        if !crate::controls::CTRL_SHORTCUTS
            || !modifiers.control
            || modifiers.alt
            || modifiers.platform
            || modifiers.function
            || event.prefer_character_input
        {
            return;
        }
        let command = match key.key.as_str() {
            "=" | "+" => crate::controls::Command::IncreaseFontSize,
            "-" if !modifiers.shift => crate::controls::Command::DecreaseFontSize,
            "0" if !modifiers.shift => crate::controls::Command::ResetFontSize,
            _ => return,
        };
        if self.menu.page.is_some()
            || self.copy_mode_active()
            || !(self.focus.is_focused(window) || self.chat_focused(window, cx))
            || self.keymap().pane_key(key).is_some()
        {
            return;
        }
        let Some(pane_id) = self
            .live
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.focused_pane_id.as_deref())
            .filter(|pane_id| self.chats.shown(pane_id))
        else {
            return;
        };
        if !self.live.surface.as_ref().is_some_and(|surface| {
            surface.popup.is_none() && surface.panes.iter().any(|pane| pane.pane_id == pane_id)
        }) {
            return;
        }
        self.command(command, window, cx);
        cx.stop_propagation();
        window.prevent_default();
    }

    /// Sends `command` to the chat over `pane_id`; a failure shows in the view.
    pub(crate) fn chat_send(&mut self, pane_id: &str, command: Command, cx: &mut Context<Self>) {
        self.remember_chat_mode(pane_id, &command, cx);
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        pane.error = pane.send(command).err().map(|error| error.localize());
        cx.notify();
    }

    /// Sends `command` to `pane_id` only if its attached chat still matches
    /// `target`, returning the command id so callers such as `chat switch`
    /// can wait for the matching `Ack`.
    pub(crate) fn chat_send_tracked(
        &mut self,
        pane_id: &str,
        target: &super::Target,
        command: Command,
        cx: &mut Context<Self>,
    ) -> super::Result<sheprd_chat_protocol::CommandId> {
        self.remember_chat_mode(pane_id, &command, cx);
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return Err(super::Error::NotAttached);
        };
        if pane.target != *target {
            return Err(super::Error::NotAttached);
        }
        let result = pane.send(command);
        pane.error = result.as_ref().err().map(|error| error.localize());
        cx.notify();
        result
    }

    /// Sends `command` to `pane_id` only if its attached chat still matches
    /// `target`, returning the submission result so callers such as the Command
    /// Deck do not mark failed sends as answered.
    pub(crate) fn chat_send_checked(
        &mut self,
        pane_id: &str,
        target: &super::Target,
        command: Command,
        cx: &mut Context<Self>,
    ) -> super::Result<()> {
        self.chat_send_tracked(pane_id, target, command, cx)
            .map(|_| ())
    }

    /// Enter sends the draft, Shift-Enter starts a new line of it, and
    /// Escape cancels a running turn.
    pub(super) fn chat_key_down(
        &mut self,
        pane_id: &str,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if Self::message_tab(event)
            && self.chats.pane(pane_id).is_some_and(|pane| {
                pane.menu.is_none()
                    && pane
                        .input_focus(cx)
                        .is_some_and(|focus| focus.is_focused(window))
                    && !pane
                        .composer
                        .as_ref()
                        .is_some_and(|input| input.read(cx).is_composing())
            })
            && self.step_message_file(pane_id, None, event.keystroke.modifiers.shift, window, cx)
            || self.chat_mode_key(pane_id, event, window, cx)
        {
            cx.stop_propagation();
            window.prevent_default();
            return;
        }
        if self.chat_reader_key(pane_id, event, window, cx) {
            return;
        }
        let resume = self.can_resume_chat();
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        if pane.widgets.focused(window, cx) || self.mods.kit.focused(pane_id, window, cx) {
            return;
        }
        match pane.input() {
            ChatInput::Composer => {}
            ChatInput::ReadOnly => {
                cx.stop_propagation();
                window.prevent_default();
                return;
            }
            ChatInput::Terminal => return,
        }
        if let Some(search) = pane
            .menu_search
            .as_ref()
            .map(|(search, _)| search.clone())
            .filter(|search| search.read(cx).focus.is_focused(window))
        {
            self.chat_menu_search_key(pane_id, &search, event, window, cx);
            return;
        }
        let Some(input) = pane.composer.clone() else {
            return;
        };
        if input.read(cx).is_composing() {
            return;
        }
        let modifiers = event.keystroke.modifiers;
        let shift_only =
            modifiers.shift && !modifiers.control && !modifiers.alt && !modifiers.platform;
        match event.keystroke.key.as_str() {
            "enter" if shift_only => {
                input.update(cx, |input, cx| {
                    input.replace_text_in_range(None, "\n", window, cx)
                });
            }
            "enter"
                if !modifiers.modified()
                    && resume
                    && super::resume::asked(input.read(cx).text()) =>
            {
                self.open_chat_resume(pane_id, window, cx);
            }
            "enter" if !modifiers.modified() => self.submit_chat_prompt(pane_id, &input, cx),
            "escape"
                if !modifiers.modified() && pane.session.transcript().status == Status::Working =>
            {
                self.chat_send(pane_id, Command::Cancel, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
        window.prevent_default();
        cx.notify();
    }

    /// Keys the composer would otherwise take: Tab and Up/Down choose a
    /// slash command while some match, and Up/Down recall earlier prompts
    /// from an empty composer.
    pub(super) fn chat_capture_key(
        &mut self,
        pane_id: &str,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A picture shown large takes the keyboard: Escape closes it, and
        // nothing typed reaches the composer hidden behind it.
        // Voice mode takes it the same way; Escape ends it.
        if self.chat_voice_open(pane_id) {
            if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                self.close_chat_voice(pane_id, window, cx);
            }
            cx.stop_propagation();
            window.prevent_default();
            return;
        }
        if self.chat_viewer_open(pane_id) {
            self.chat_viewer_key(pane_id, event, window, cx);
            cx.stop_propagation();
            window.prevent_default();
            return;
        }
        if self.chat_reader_key(pane_id, event, window, cx) {
            return;
        }
        if self.chats.pane(pane_id).is_some_and(|pane| {
            pane.widgets.focused(window, cx)
                || self.mods.kit.focused(pane_id, window, cx)
                || pane.input() != ChatInput::Composer
        }) {
            return;
        }
        if crate::actions::edit_modifiers(event.keystroke.modifiers)
            && event.keystroke.key == "v"
            && self.chat_paste(pane_id, window, cx)
        {
            cx.stop_propagation();
            window.prevent_default();
            return;
        }
        if event.keystroke.modifiers.modified() {
            return;
        }
        let resume = self.can_resume_chat();
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        // The menu's search field takes its own keys.
        if pane
            .menu_search
            .as_ref()
            .is_some_and(|(search, _)| search.read(cx).focus.is_focused(window))
        {
            return;
        }
        let Some(input) = pane.composer.clone() else {
            return;
        };
        if input.read(cx).is_composing() {
            return;
        }
        if !input.read(cx).focus.is_focused(window) {
            return;
        }
        let text = input.read(cx).text().to_owned();
        let shortcuts = crate::text_shortcuts::Store::current(cx);
        let completions = super::shortcuts::completions(
            &shortcuts.shortcuts,
            pane.session.transcript(),
            &text,
            resume,
        );
        let found = completions.len();
        let chosen = completions
            .get(pane.completion)
            .map(super::shortcuts::Completion::chosen);
        let key = event.keystroke.key.as_str();
        match key {
            "tab" if found > 0 => match chosen {
                Some(super::shortcuts::Chosen::Shortcut { id, text }) => {
                    let picked = super::shortcuts::Picked::Slash;
                    self.use_chat_shortcut(pane_id, &id, &text, picked, window, cx);
                }
                Some(super::shortcuts::Chosen::Command(name)) => {
                    self.complete_chat_command(pane_id, &name, window, cx);
                }
                Some(super::shortcuts::Chosen::Resume) => {
                    self.open_chat_resume(pane_id, window, cx);
                }
                None => return,
            },
            "enter" if chosen == Some(super::shortcuts::Chosen::Resume) => {
                self.open_chat_resume(pane_id, window, cx);
            }
            "up" | "down" if found > 0 => {
                pane.completion = if key == "up" {
                    pane.completion.saturating_sub(1)
                } else {
                    (pane.completion + 1).min(found - 1)
                };
            }
            "up" | "down" if text.is_empty() || pane.history.recalling() => {
                let recalled = if key == "up" {
                    pane.history.older(pane.session.transcript())
                } else {
                    pane.history.newer()
                };
                let Some(recalled) = recalled.map(str::to_owned) else {
                    return;
                };
                self.set_chat_prompt(&input, &recalled, window, cx);
            }
            _ => {
                if key != "up" && key != "down" {
                    pane.history.stop();
                }
                return;
            }
        }
        cx.stop_propagation();
        window.prevent_default();
        cx.notify();
    }

    /// Pastes the clipboard's text into the composer when it holds several
    /// lines, which the field takes as several lines, or attaches it as a
    /// `.txt` file when it is long. Whether it took the paste.
    pub(super) fn chat_paste(
        &mut self,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Nothing pastes into the composer hidden behind a picture.
        if self.chat_viewer_open(pane_id) || self.chat_voice_open(pane_id) {
            return true;
        }
        if self.chat_reader_focused(pane_id, window) {
            return true;
        }
        // An inert mirror focus still belongs to the chat. Consume Paste so
        // the terminal's action handler cannot paste beneath the overlay.
        if self.chats.pane(pane_id).is_some_and(|pane| {
            pane.input() == ChatInput::ReadOnly
                && pane
                    .input_focus(cx)
                    .is_some_and(|focus| focus.is_focused(window))
        }) {
            return true;
        }
        let Some(input) = self
            .chats
            .pane(pane_id)
            .and_then(|pane| pane.composer.clone())
        else {
            return false;
        };
        if !input.read(cx).focus.is_focused(window) {
            return false;
        }
        let Some(item) = cx.read_from_clipboard() else {
            return false;
        };
        // Files copied in a file manager carry their names as text too; they
        // attach as a drop would instead.
        if let Some(paths) = item.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::ExternalPaths(paths) if !paths.paths().is_empty() => {
                Some(paths.paths().to_vec())
            }
            _ => None,
        }) {
            self.attach_chat_files(pane_id, paths, window, cx);
            return true;
        }
        let Some(text) = item.text() else {
            // A picture alone, such as a copied screenshot, attaches as a file.
            let Some(image) = item.into_entries().find_map(|entry| match entry {
                ClipboardEntry::Image(image) => Some(image),
                _ => None,
            }) else {
                return false;
            };
            self.attach_chat_image(pane_id, image, window, cx);
            return true;
        };
        // Long text, such as a log, attaches as a file rather than flood the
        // composer, where the chat's host can take files from here.
        let long = super::pasted::is_long_text(&text, &self.config.chat);
        if long && self.chat_takes_pasted_files(pane_id) {
            self.attach_chat_text(pane_id, text, window, cx);
            return true;
        }
        if !text.contains(['\n', '\r']) {
            return false;
        }
        // Newlines paste as newlines into the multi-line field.
        input.update(cx, |input, cx| {
            input.replace_text_in_range(None, &text, window, cx)
        });
        self.redraw_terminal(cx);
        cx.notify();
        true
    }

    /// Whether a paste saved to a file here can reach the program of the
    /// chat over `pane_id`; where it cannot, long text pastes as text.
    fn chat_takes_pasted_files(&self, pane_id: &str) -> bool {
        match self.chats.pane(pane_id).map(|pane| &pane.target.route) {
            Some(super::Route::Local) => true,
            Some(super::Route::Remote(target)) => crate::core_terminals::files::can_upload(target),
            Some(super::Route::Ssh(host)) => {
                crate::core_terminals::files::can_upload(&sheprd_client::ConnectTarget::Ssh {
                    target: host.clone(),
                    session: String::new(),
                })
            }
            None => false,
        }
    }

    /// Puts `text` in the composer, replacing it; `text` may hold several lines.
    fn set_chat_prompt(
        &mut self,
        input: &Entity<MultilineInput>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        input.update(cx, |input, cx| {
            input.clear(cx);
            input.replace_text_in_range(None, text, window, cx);
        });
        self.redraw_terminal(cx);
        cx.notify();
    }

    /// Replaces the composer's text with `/name `, ready for its input.
    pub(super) fn complete_chat_command(
        &mut self,
        pane_id: &str,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        pane.completion = 0;
        let Some(input) = pane.composer.clone() else {
            return;
        };
        let text = format!("/{name} ");
        input.update(cx, |input, cx| {
            input.clear(cx);
            input.replace_text_in_range(None, &text, window, cx);
        });
        let focus = input.read(cx).focus.clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Shows the terminal under the chat over `pane_id`, or the chat again;
    /// `false` when the pane has no chat.
    pub(crate) fn set_chat_raw(
        &mut self,
        pane_id: &str,
        raw: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.chats.set_raw(pane_id, raw) {
            return false;
        }
        // A herdr-core pane gives the keyboard to whichever it shows now.
        if let Some(tab) = self.core_chat_tab(pane_id) {
            self.focus_core_terminal(tab, window, cx);
        } else if raw && self.chat_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
        self.follow_chat_focus(window, cx);
        cx.notify();
        true
    }
}

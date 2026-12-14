//! One set of choices for the composer's + menu and slash completion.

use crate::{
    SheprdWindow,
    chat::{
        chats::{ChatInput, ChatPane, Menu},
        next_steps, resume,
        view::sign_in,
    },
    i18n::fl,
    text_shortcuts::{self, Store},
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{OptionCategory, OptionKind, SlashCommand, Status, Transcript};
use sheprd_remote_control::control::shortcuts::TextShortcut;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Category {
    Commands,
    Shortcuts,
    Skills,
}

#[derive(Default)]
pub(super) struct Palette {
    pub(super) category: Option<Category>,
    pub(super) scroll: ScrollHandle,
    pub(super) dismissed: bool,
    // Only a browser opened from slash completion owns the typed query.
    slash_draft: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Completion<'a> {
    Shortcut(&'a TextShortcut),
    Resume,
    Suggestions,
    Model(&'a str),
    Command(&'a SlashCommand),
}

impl Completion<'_> {
    pub(super) fn category(self) -> Category {
        match self {
            Self::Shortcut(_) => Category::Shortcuts,
            Self::Command(command) if command.name.starts_with("skill:") => Category::Skills,
            _ => Category::Commands,
        }
    }

    pub(super) fn unavailable(self, chat: &ChatPane, cx: &App) -> Option<String> {
        let Self::Command(command) = self else {
            return None;
        };
        if self.category() == Category::Skills {
            return None;
        }
        let transcript = chat.session.transcript();
        if transcript.status == Status::Working {
            return Some(fl!("chat-shortcuts-palette-wait"));
        }
        if transcript.agent.eq_ignore_ascii_case("codex")
            && matches!(command.name.as_str(), "review" | "compact")
        {
            let draft = chat.composer.as_ref()?.read(cx).text();
            if !chat.attachments.is_empty()
                || chat.uploading > 0
                || (!chat.replaces_query(draft) && !draft.trim().is_empty())
            {
                return Some(fl!("chat-shortcuts-palette-standalone"));
            }
        }
        None
    }

    pub(super) fn choice(self) -> Choice {
        match self {
            Self::Shortcut(shortcut) => Choice::Shortcut(shortcut.id.clone()),
            Self::Resume => Choice::Resume,
            Self::Suggestions => Choice::Suggestions,
            Self::Model(id) => Choice::Model(id.to_owned()),
            Self::Command(command) => Choice::Command(command.name.clone()),
        }
    }
}

/// Re-resolve a click against the live pane before applying it.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Choice {
    Shortcut(String),
    Resume,
    Suggestions,
    Model(String),
    Command(String),
}

fn slash_query(text: &str) -> Option<&str> {
    text.strip_prefix('/')
        .filter(|q| !q.contains(|c: char| c.is_whitespace() || c == '/' || c == '\\'))
}

struct Filter<'a> {
    query: &'a str,
    category: Option<Category>,
    inline: bool,
    resume: bool,
    suggestions: bool,
    live: bool,
}

fn choices<'a>(
    shortcuts: &'a [TextShortcut],
    transcript: &'a Transcript,
    filter: Filter<'_>,
) -> Vec<Completion<'a>> {
    let query = filter.query.trim().trim_start_matches('/').to_lowercase();
    let includes = |category| filter.category.is_none_or(|selected| selected == category);
    let limit = if filter.category.is_some() {
        usize::MAX
    } else if query.is_empty() {
        2
    } else {
        6
    };
    let mut rows = Vec::new();
    let mut skills = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if filter.live {
        for command in &transcript.commands {
            let name = command.name.as_str();
            if name.is_empty()
                || name == "skill:"
                || name.contains(|c: char| c.is_whitespace() || c.is_control() || c == '/')
                || !seen.insert(name)
                || name == next_steps::COMMAND
                || (filter.resume && name == resume::COMMAND)
            {
                continue;
            }
            let row = Completion::Command(command);
            if !includes(row.category()) {
                continue;
            }
            let skill = name.strip_prefix("skill:");
            let matches = if filter.inline && skill.is_none() {
                name.to_lowercase().starts_with(&query)
            } else {
                skill
                    .filter(|_| !query.contains(':'))
                    .unwrap_or(name)
                    .to_lowercase()
                    .contains(&query)
            };
            if !matches
                && (filter.inline
                    || !(command.description.to_lowercase().contains(&query)
                        || command
                            .hint
                            .as_ref()
                            .is_some_and(|hint| hint.to_lowercase().contains(&query))))
            {
                continue;
            }
            let group = if skill.is_some() {
                &mut skills
            } else {
                &mut rows
            };
            if group.len() < limit {
                group.push(row);
            }
        }
    }
    if includes(Category::Commands) {
        if filter.live
            && transcript.status == Status::Idle
            && !seen.contains("model")
            && "model".starts_with(&query)
            && let Some(option) = transcript.option(OptionCategory::Model)
            && matches!(&option.kind, OptionKind::Select { choices, .. } if !choices.is_empty())
        {
            rows.push(Completion::Model(&option.id));
        }
        if filter.resume && resume::COMMAND.starts_with(&query) {
            rows.push(Completion::Resume);
        }
        if filter.suggestions && next_steps::COMMAND.starts_with(&query) {
            rows.push(Completion::Suggestions);
        }
        // Exact local commands take precedence over similarly named agent commands and shortcuts.
        if filter.inline && filter.resume && query == resume::COMMAND {
            return vec![Completion::Resume];
        }
        if filter.inline && filter.suggestions && query == next_steps::COMMAND {
            return vec![Completion::Suggestions];
        }
        rows.truncate(limit);
    }
    if includes(Category::Shortcuts) {
        rows.extend(
            found(shortcuts, &query)
                .take(limit)
                .map(Completion::Shortcut),
        );
    }
    rows.extend(skills);
    rows
}

fn found<'a>(shortcuts: &'a [TextShortcut], query: &str) -> impl Iterator<Item = &'a TextShortcut> {
    shortcuts
        .iter()
        .filter(move |s| !s.is_reserved() && text_shortcuts::matches(s, query))
}

impl ChatPane {
    pub(super) fn reset_palette_selection(&mut self) {
        self.completion = 0;
        self.palette.scroll.set_offset(point(px(0.), px(0.)));
    }

    fn replaces_query(&self, draft: &str) -> bool {
        self.menu.is_none() || self.palette.slash_draft.as_deref() == Some(draft)
    }

    pub(super) fn palette_rows<'a>(
        &'a self,
        shortcuts: &'a [TextShortcut],
        resume: bool,
        cx: &App,
    ) -> Vec<Completion<'a>> {
        let Some(input) = &self.composer else {
            return Vec::new();
        };
        let field = input.read(cx);
        let draft = field.text();
        if self.input() != ChatInput::Composer || sign_in::wants_code(self) || field.is_composing()
        {
            return Vec::new();
        }
        let inline = self.menu.is_none();
        let query = match &self.menu {
            Some(Menu::Shortcuts) => self
                .menu_search
                .as_ref()
                .map_or("", |(input, _)| input.read(cx).text()),
            None if !self.palette.dismissed
                && !self.long_form.preview
                && field.selection() == (draft.len()..draft.len()) =>
            {
                let Some(query) = slash_query(draft) else {
                    return Vec::new();
                };
                query
            }
            _ => return Vec::new(),
        };
        let transcript = self.session.transcript();
        let live = self.attached() && matches!(transcript.status, Status::Idle | Status::Working);
        choices(
            shortcuts,
            transcript,
            Filter {
                query,
                inline,
                category: if inline { None } else { self.palette.category },
                live,
                resume: resume && (draft.is_empty() || resume::offered(draft)),
                suggestions: draft.is_empty()
                    || slash_query(draft).is_some_and(|q| next_steps::COMMAND.starts_with(q)),
            },
        )
    }
}

impl SheprdWindow {
    pub(super) fn browse_chat_category(
        &mut self,
        pane_id: &str,
        category: Option<Category>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.pane(pane_id) else {
            return;
        };
        if pane.menu.is_none() {
            self.toggle_chat_shortcuts(pane_id, window, cx);
        }
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        if pane.menu != Some(Menu::Shortcuts) {
            return;
        }
        pane.palette.category = category;
        pane.reset_palette_selection();
        if let Some((search, _)) = &pane.menu_search {
            search.update(cx, |input, cx| input.clear(cx));
            window.focus(&search.read(cx).focus.clone(), cx);
        }
        cx.notify();
    }

    pub(super) fn chat_palette_key(
        &mut self,
        pane_id: &str,
        key: &str,
        stage: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let resume = self.can_resume_chat();
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return false;
        };
        let browser = pane.menu == Some(Menu::Shortcuts);
        if key == "escape" && pane.menu == Some(Menu::Automations) {
            self.toggle_chat_menu(pane_id, Menu::Automations, window, cx);
            return true;
        }
        if browser && key == "escape" {
            self.toggle_chat_shortcuts(pane_id, window, cx);
            return true;
        }
        let list = Store::current(cx);
        let rows = pane.palette_rows(&list.shortcuts, resume, cx);
        if rows.is_empty() {
            return browser;
        }
        let selected = pane.completion.min(rows.len() - 1);
        match key {
            "up" | "down" => {
                let index = if key == "up" {
                    selected.saturating_sub(1)
                } else {
                    (selected + 1).min(rows.len() - 1)
                };
                // Each category contributes one heading before its first row.
                let groups = rows
                    .windows(2)
                    .take(index)
                    .filter(|pair| pair[0].category() != pair[1].category())
                    .count()
                    + 1;
                pane.palette
                    .scroll
                    .scroll_to_item(if index == 0 { 0 } else { index + groups });
                pane.completion = index;
            }
            "escape" => pane.palette.dismissed = true,
            "enter" if pane.long_form.open && !browser => return false,
            "enter" | "tab" => {
                if let Some(row) = rows.get(selected) {
                    if stage && !matches!(row, Completion::Shortcut(_)) {
                        return false;
                    }
                    let choice = row.choice();
                    self.pick_palette_choice(pane_id, &choice, stage, window, cx);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(super) fn pick_palette_choice(
        &mut self,
        pane_id: &str,
        choice: &Choice,
        stage: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.pane(pane_id) else {
            return;
        };
        let list = Store::current(cx);
        let Some(row) = pane
            .palette_rows(&list.shortcuts, self.can_resume_chat(), cx)
            .into_iter()
            .find(|row| &row.choice() == choice)
        else {
            return;
        };
        let Some(input) = pane.composer.clone() else {
            return;
        };
        if row.unavailable(pane, cx).is_some() {
            return;
        }
        let browser = pane.menu == Some(Menu::Shortcuts);
        let draft = input.read(cx).text();
        let replace = pane.replaces_query(draft);
        let base = if replace { "" } else { draft };
        let (next, used) = match row {
            Completion::Suggestions => return self.open_chat_suggestions(pane_id, window, cx),
            Completion::Resume => {
                if pane.long_form.open {
                    self.toggle_chat_long_form(pane_id, window, cx);
                }
                return self.open_chat_resume(pane_id, window, cx);
            }
            Completion::Model(id) => {
                let menu = Menu::Setting(id.to_owned());
                if replace {
                    input.update(cx, |field, cx| field.clear(cx));
                }
                return self.toggle_chat_menu(pane_id, menu, window, cx);
            }
            Completion::Command(command) => (format!("/{} {base}", command.name), None),
            Completion::Shortcut(s) => {
                let text = if stage {
                    text_shortcuts::drafted_line(base, &s.text)
                } else {
                    text_shortcuts::drafted(base, &s.text)
                };
                (text, Some(s.id.clone()))
            }
        };
        let keep = stage && browser && used.is_some();
        if browser && !keep {
            self.toggle_chat_shortcuts(pane_id, window, cx);
        }
        input.update(cx, |field, cx| field.set_text_at(&next, next.len(), cx));
        if let Some(pane) = self.chats.pane_mut(pane_id) {
            pane.history.stop();
            pane.palette.slash_draft = None;
            pane.send = pane.send_button(&next);
            if let Some(id) = used {
                if keep {
                    pane.pending_shortcut_uses.push(id);
                } else {
                    Store::record_use(cx, &id);
                }
            }
        }
        if !keep {
            window.focus(&input.read(cx).focus.clone(), cx);
        }
        self.redraw_terminal(cx);
        cx.notify();
    }

    pub(super) fn flush_chat_shortcut_uses(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if let Some(pane) = self.chats.pane_mut(pane_id)
            && !pane.pending_shortcut_uses.is_empty()
        {
            Store::record_uses(cx, &std::mem::take(&mut pane.pending_shortcut_uses));
        }
    }

    pub(super) fn toggle_chat_shortcuts(
        &mut self,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.pane(pane_id) else {
            return;
        };
        if pane
            .composer
            .as_ref()
            .is_some_and(|field| field.read(cx).is_composing())
        {
            return;
        }
        let inline = pane.menu.is_none()
            && !pane
                .palette_rows(&Store::current(cx).shortcuts, self.can_resume_chat(), cx)
                .is_empty();
        if pane.long_form.preview {
            self.set_chat_long_form_preview(pane_id, false, window, cx);
        }
        self.toggle_chat_menu(pane_id, Menu::Shortcuts, window, cx);
        if inline && let Some(pane) = self.chats.pane_mut(pane_id) {
            pane.palette.slash_draft = pane
                .composer
                .as_ref()
                .map(|input| input.read(cx).text().to_owned());
        }
    }

    pub(super) fn edit_chat_shortcuts(
        &mut self,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .chats
            .pane(pane_id)
            .is_some_and(|p| p.menu == Some(Menu::Shortcuts))
        {
            self.toggle_chat_shortcuts(pane_id, window, cx);
        }
        crate::settings_window::open_text_shortcuts(cx.entity().downgrade(), cx);
    }
}

#[cfg(test)]
mod tests;

//! Shared composer palette anchored to the native editor.

use crate::chat::{
    chats::{ChatPane, Menu},
    shortcuts::{Category, Completion},
};
use crate::i18n::fl;
use crate::{
    SheprdWindow,
    config::{Theme, corners},
    notifications::safe_text,
    text_shortcuts::Store,
};
use gpui::{prelude::*, *};

pub(super) const TEXT_SHORTCUT_ICON: &str = "icons/note.svg";

/// How far the popover rises into place as it opens.
const RISE: f32 = 6.;
/// Maximum width in a wide split.
const WIDTH: f32 = 440.;
/// A shortcut's mark, a little smaller than its label.
const MARK: f32 = 12.;

/// A shortcut's text on one line, for a row too short to wrap it.
pub(in crate::chat) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The mark before a shortcut's label, the same as in the phones' menus: a
/// pin for a pinned one, a speech bubble for the rest. Screen readers hear
/// the pin as "Pinned"; the bubble says nothing the list does not.
pub(in crate::chat) fn shortcut_mark(
    row: &'static str,
    index: usize,
    pinned: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let (icon, kind) = if pinned {
        ("icons/pin.svg", "pin")
    } else {
        ("icons/chat.svg", "bubble")
    };
    div()
        .id("shortcut-mark")
        .debug_selector(move || format!("{row}-{kind}-{index}"))
        .when(pinned, |mark| {
            mark.role(Role::Image)
                .aria_label(fl!("chat-shortcuts-pinned"))
        })
        .flex_none()
        .flex()
        .items_center()
        .child(
            svg()
                .path(icon)
                .size(px(MARK))
                .text_color(rgb(theme.subtext())),
        )
}

/// How the popover says several shortcuts can be added to the draft before sending.
fn stage_hint() -> String {
    if cfg!(target_os = "macos") {
        fl!("chat-shortcuts-stage-macos")
    } else {
        fl!("chat-shortcuts-stage")
    }
}

fn title(category: Category) -> String {
    match category {
        Category::Commands => fl!("chat-shortcuts-commands-heading"),
        Category::Shortcuts => fl!("chat-shortcuts-button"),
        Category::Skills => fl!("chat-shortcuts-palette-skills"),
    }
}

impl SheprdWindow {
    fn palette_actions(&self, chat: &ChatPane, cx: &mut Context<Self>) -> Div {
        let pane = chat.target.pane_id.clone();
        let button = |id: &'static str, icon: &'static str, label: String| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .flex()
                .items_center()
                .min_w_0()
                .gap(px(6.))
                .px(px(8.))
                .py(px(5.))
                .rounded(px(corners::SMALL))
                .cursor_pointer()
                .hover(|row| row.bg(rgb(self.theme.active)))
                .child(
                    svg()
                        .path(icon)
                        .size(px(13.))
                        .flex_none()
                        .text_color(rgb(self.theme.subtext())),
                )
                .child(div().truncate().min_w_0().child(label))
        };
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .flex_none()
            .child(
                button(
                    "chat-attach-files",
                    "icons/file.svg",
                    fl!("chat-shortcuts-palette-files"),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.toggle_chat_shortcuts(&pane, window, cx);
                    this.browse_chat_files(&pane, window, cx);
                })),
            )
            .when(
                chat.attached()
                    && self
                        .chat_automations(&chat.target, crate::chat::view::chat_cwd(chat))
                        .is_some(),
                |bar| {
                    let pane = chat.target.pane_id.clone();
                    bar.child(
                        button(
                            "chat-automations",
                            "icons/automations.svg",
                            fl!("chat-automations-button"),
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.toggle_chat_menu(&pane, Menu::Automations, window, cx);
                            },
                        )),
                    )
                },
            )
    }

    fn palette_row(
        &self,
        chat: &ChatPane,
        row: Completion<'_>,
        index: usize,
        number: usize,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let browser = chat.menu == Some(Menu::Shortcuts);
        let pane = chat.target.pane_id.clone();
        let choice = row.choice();
        let mut staged = 0;
        let (selector, label, detail) = match row {
            Completion::Shortcut(s) => {
                staged = chat
                    .pending_shortcut_uses
                    .iter()
                    .filter(|id| **id == s.id)
                    .count();
                let name = if browser {
                    "chat-shortcut"
                } else {
                    "chat-shortcut-completion"
                };
                (
                    format!("{name}-{number}"),
                    s.label().to_string(),
                    if s.title.is_empty() {
                        String::new()
                    } else {
                        one_line(&s.text)
                    },
                )
            }
            Completion::Command(c) => {
                let (selector, label) = match c.name.strip_prefix("skill:") {
                    Some(skill) => (format!("chat-skill-{number}"), skill.to_owned()),
                    None => (format!("chat-completion-{number}"), format!("/{}", c.name)),
                };
                let detail = c
                    .hint
                    .iter()
                    .chain([&c.description])
                    .filter(|s| !s.is_empty())
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(" · ");
                (selector, label, detail)
            }
            Completion::Resume => (
                "chat-resume-completion".into(),
                "/resume".into(),
                fl!("chat-resume-command"),
            ),
            Completion::Suggestions => (
                "chat-suggestions-completion".into(),
                "/suggestions".into(),
                fl!("chat-suggestions-command"),
            ),
            Completion::Model(_) => (
                "chat-model-completion".into(),
                "/model".into(),
                fl!("chat-shortcuts-palette-model"),
            ),
        };
        let reason = row.unavailable(chat, cx);
        let disabled = reason.is_some();
        let detail = reason.unwrap_or(detail);
        let mark = match row {
            Completion::Shortcut(s) => shortcut_mark(
                if browser {
                    "chat-shortcut"
                } else {
                    "chat-shortcut-completion"
                },
                number,
                s.pinned,
                theme,
            )
            .into_any_element(),
            _ => svg()
                .path(if row.category() == Category::Skills {
                    "icons/sparkles.svg"
                } else {
                    "icons/code.svg"
                })
                .flex_none()
                .size(px(MARK))
                .text_color(rgb(theme.subtext()))
                .into_any_element(),
        };
        let hint = SharedString::from(safe_text(&format!("{label}  {detail}"), 400));
        let (foreground, surface) = (theme.foreground, theme.surface);
        div()
            .id(("chat-shortcuts-palette-row", index))
            .debug_selector(move || selector.clone())
            .flex_none()
            .flex()
            .items_center()
            .gap(px(7.))
            .min_w_0()
            .h(self.chat_small_text() + px(15.))
            .px(px(8.))
            .rounded(px(corners::SMALL))
            .when(disabled, |row| row.opacity(0.65))
            .when(!disabled, |row| {
                row.cursor_pointer().hover(|row| row.bg(rgb(theme.active)))
            })
            .when(selected, |row| row.bg(rgb(theme.active)))
            .tooltip(move |_, cx| {
                cx.new(|_| crate::menu::SettingsHint {
                    text: hint.clone(),
                    foreground,
                    surface,
                })
                .into()
            })
            .child(mark)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .when(row.category() == Category::Commands, |name| {
                        name.min_w(self.chat_small_text() * 6.)
                    })
                    .when(!detail.is_empty(), |name| {
                        name.max_w(relative(0.48)).flex_none()
                    })
                    .child(safe_text(&label, 100)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(self.chat_small_text())
                    .text_color(rgb(theme.subtext()))
                    .child(safe_text(&detail, 200)),
            )
            .when(staged > 0, |row| {
                row.child(
                    div()
                        .debug_selector(move || format!("chat-shortcut-staged-{number}"))
                        .child(if staged > 1 {
                            format!("✓ ×{staged}")
                        } else {
                            "✓".into()
                        }),
                )
            })
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(theme.subtext()))
                    .child(if disabled {
                        ""
                    } else if matches!(row, Completion::Shortcut(_) | Completion::Command(_)) {
                        "↖"
                    } else {
                        "›"
                    }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.pick_palette_choice(
                    &pane,
                    &choice,
                    crate::keymap::secondary(&event.modifiers()),
                    window,
                    cx,
                );
            }))
    }

    pub(super) fn render_chat_palette(
        &self,
        chat: &ChatPane,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = &self.theme;
        let now = crate::motion::now();
        let browser = chat.menu == Some(Menu::Shortcuts);
        let list = Store::current(cx);
        let found = chat.palette_rows(&list.shortcuts, self.can_resume_chat(), cx);
        let inline = !browser && !found.is_empty();
        let shown = if inline {
            1.
        } else if cfg!(test) {
            f32::from(u8::from(browser))
        } else {
            chat.shortcuts.shown(now)
        };
        if shown <= 0. || (!browser && chat.menu.is_some()) {
            return None;
        }
        let category = if inline { None } else { chat.palette.category };
        let small = self.chat_small_text();
        let pane = chat.target.pane_id.clone();
        let search = chat.menu_search.as_ref().map(|(search, _)| search.clone());
        let header = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.))
            .mb(px(4.))
            .when(category.is_none(), |head| {
                head.child(self.palette_actions(chat, cx))
            })
            .child(
                div()
                    .debug_selector(|| "chat-shortcuts-search".into())
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .mx(px(4.))
                    .px(px(6.))
                    .h(px(30.))
                    .rounded(px(corners::SMALL))
                    .border_1()
                    .border_color(rgb(theme.active))
                    .bg(rgb(theme.background))
                    .when(category.is_some(), |bar| {
                        bar.child(
                            div()
                                .id("chat-shortcuts-palette-back")
                                .debug_selector(|| "chat-shortcuts-palette-back".into())
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .flex_none()
                                .cursor_pointer()
                                .text_color(rgb(theme.primary()))
                                .child(
                                    svg()
                                        .path("icons/chevron-left.svg")
                                        .size(px(10.))
                                        .text_color(rgb(theme.primary())),
                                )
                                .child(fl!("menus-back"))
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.browse_chat_category(&pane, None, window, cx);
                                })),
                        )
                    })
                    .child(div().flex_1().min_w_0().children(search)),
            );
        let mut rows = Vec::new();
        let selected = chat.completion.min(found.len().saturating_sub(1));
        let mut previous = None;
        let mut number = 0;
        for (index, row) in found.iter().copied().enumerate() {
            let group = row.category();
            if previous != Some(group) {
                let pane = chat.target.pane_id.clone();
                let id = match group {
                    Category::Commands => "chat-all-commands",
                    Category::Shortcuts => "chat-all-shortcuts",
                    Category::Skills => "chat-all-skills",
                };
                rows.push(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(8.))
                        .py(px(3.))
                        .when(previous.is_some(), |head| {
                            head.mt(px(3.)).border_t_1().border_color(rgb(theme.active))
                        })
                        .text_size(small)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(theme.subtext()))
                        .child(title(group))
                        .when(category.is_none(), |head| {
                            head.child(
                                div()
                                    .id(id)
                                    .debug_selector(move || id.into())
                                    .text_color(rgb(theme.primary()))
                                    .cursor_pointer()
                                    .hover(|link| link.underline())
                                    .child(fl!("chat-shortcuts-palette-all"))
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.browse_chat_category(
                                                &pane,
                                                Some(group),
                                                window,
                                                cx,
                                            );
                                        },
                                    )),
                            )
                        })
                        .into_any_element(),
                );
                previous = Some(group);
                number = 0;
            }
            rows.push(
                self.palette_row(chat, row, index, number, index == selected, cx)
                    .into_any_element(),
            );
            number += 1;
        }
        let any = found
            .iter()
            .any(|row| row.category() == Category::Shortcuts);
        let empty = !list.shortcuts.iter().any(|s| !s.is_reserved());
        if found.is_empty() || (empty && browser && category.is_none()) {
            let note = if empty && category.is_none_or(|c| c == Category::Shortcuts) {
                fl!("chat-shortcuts-empty")
            } else {
                fl!("chat-settings-no-match")
            };
            rows.push(
                div()
                    .debug_selector(|| "chat-shortcuts-none".into())
                    .px(px(8.))
                    .py(px(4.))
                    .text_color(rgb(theme.muted))
                    .child(note)
                    .into_any_element(),
            );
        }
        let pane = chat.target.pane_id.clone();
        let footer = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .mt(px(4.))
            .pt(px(4.))
            .border_t_1()
            .border_color(rgb(theme.active))
            .child(
                div()
                    .id("chat-shortcuts-edit")
                    .debug_selector(|| "chat-shortcuts-edit".into())
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(corners::SMALL))
                    .text_color(rgb(theme.subtext()))
                    .cursor_pointer()
                    .hover(|row| row.bg(rgb(theme.active)))
                    .child(
                        svg()
                            .path("icons/pencil.svg")
                            .size(px(11.))
                            .text_color(rgb(theme.subtext())),
                    )
                    .child(fl!("chat-shortcuts-edit"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.edit_chat_shortcuts(&pane, window, cx);
                    })),
            )
            .when(any, |bar| {
                bar.child(
                    div()
                        .debug_selector(|| "chat-shortcuts-stage-hint".into())
                        .min_w_0()
                        .truncate()
                        .pr(px(8.))
                        .text_size(small)
                        .text_color(rgb(theme.muted))
                        .child(stage_hint()),
                )
            });
        let moving = !inline && !cfg!(test) && chat.shortcuts.moving(now);
        let max = if chat.shows_home() {
            height * 0.36
        } else {
            height * 0.58
        };
        Some(
            div()
                .absolute()
                .when(chat.long_form.open, |frame| frame.bottom(px(66.)))
                .when(!chat.long_form.open, |frame| frame.bottom(relative(1.)))
                .left(px(12.))
                .right(px(12.))
                .max_w(px(WIDTH))
                .child(
                    div()
                        .id("chat-shortcuts-popover")
                        .debug_selector(move || {
                            if inline {
                                "chat-completions".into()
                            } else {
                                "chat-shortcuts-popover".into()
                            }
                        })
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .relative()
                        .top(px((1. - shown) * RISE))
                        .opacity(shown)
                        .flex()
                        .flex_col()
                        .p(px(4.))
                        .max_h(max.min(px(if inline { 300. } else { 420. })))
                        .rounded(px(corners::CONTROL))
                        .border_1()
                        .border_color(rgb(theme.active))
                        .bg(rgb(theme.surface))
                        .shadow_md()
                        .when(!inline, |card| card.child(header))
                        .child(
                            div()
                                .id("chat-shortcuts-rows")
                                .min_h_0()
                                .flex()
                                .flex_col()
                                .overflow_y_scroll()
                                .track_scroll(&chat.palette.scroll)
                                .children(rows),
                        )
                        .when(
                            !inline && category.is_none_or(|c| c == Category::Shortcuts),
                            |card| card.child(footer),
                        ),
                )
                .when(moving, |frame| {
                    frame.child(
                        canvas(
                            |_, window, _| window.request_animation_frame(),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_0(),
                    )
                })
                .into_any_element(),
        )
    }
}

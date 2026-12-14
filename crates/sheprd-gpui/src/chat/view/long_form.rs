//! The long-form editor the composer grows into: Write and Preview tabs,
//! the Markdown toolbar, the draft's save state, the field filling the
//! card, its word count, and the composer's own controls underneath.

use super::{super::chats::ChatPane, layout::ComposerParts};
use crate::chat::{drafts::Kept, long_form::format::Mark};
use crate::i18n::fl;
use crate::{SheprdWindow, config::corners, release_notes};
use gpui::{prelude::*, *};

/// What a toolbar button shows: a short glyph or an icon, and its name.
fn face(mark: Mark) -> (Option<&'static str>, Option<&'static str>, String) {
    match mark {
        Mark::Heading => (Some("H"), None, fl!("chat-long-form-heading")),
        Mark::Bold => (Some("B"), None, fl!("chat-long-form-bold")),
        Mark::Italic => (Some("I"), None, fl!("chat-long-form-italic")),
        Mark::Code => (Some("</>"), None, fl!("chat-long-form-code")),
        Mark::Bullet => (Some("•"), None, fl!("chat-long-form-bullets")),
        Mark::Numbered => (Some("1."), None, fl!("chat-long-form-numbers")),
        Mark::Link => (None, Some("icons/link.svg"), fl!("chat-long-form-link")),
        Mark::CodeBlock => (
            None,
            Some("icons/code.svg"),
            fl!("chat-long-form-code-block"),
        ),
    }
}

/// A toolbar button's width, and the room between two.
const TOOL: f32 = 28.;
const TOOL_GAP: f32 = 2.;

fn selector(mark: Mark) -> &'static str {
    match mark {
        Mark::Heading => "chat-long-form-heading",
        Mark::Bold => "chat-long-form-bold",
        Mark::Italic => "chat-long-form-italic",
        Mark::Code => "chat-long-form-code",
        Mark::Bullet => "chat-long-form-bullets",
        Mark::Numbered => "chat-long-form-numbers",
        Mark::Link => "chat-long-form-link",
        Mark::CodeBlock => "chat-long-form-code-block",
    }
}

impl SheprdWindow {
    /// The composer's button that grows it into the long-form editor, or
    /// folds the editor back.
    pub(super) fn render_chat_long_form_button(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let open = chat.long_form.open;
        let pane_id = chat.target.pane_id.clone();
        let (path, hint) = if open {
            ("icons/collapse.svg", fl!("chat-long-form-collapse"))
        } else {
            ("icons/expand.svg", fl!("chat-long-form-expand"))
        };
        self.chat_composer_action("chat-long-form", path, theme.subtext())
            .aria_label(SharedString::from(hint.clone()))
            .tooltip(self.chat_hint(hint))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.toggle_chat_long_form(&pane_id, window, cx);
            }))
    }

    fn chat_hint(&self, hint: String) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let hint = SharedString::from(hint);
        let (foreground, surface) = (self.theme.foreground, self.theme.surface);
        move |_, cx| {
            cx.new(|_| crate::menu::SettingsHint {
                text: hint.clone(),
                foreground,
                surface,
            })
            .into()
        }
    }

    /// A mark's glyph or icon, as its toolbar button and menu row show it.
    fn chat_long_form_glyph(
        &self,
        mark: Mark,
        glyph: Option<&'static str>,
        icon: Option<&'static str>,
    ) -> Div {
        let theme = &self.theme;
        div()
            .flex()
            .items_center()
            .justify_center()
            .when(matches!(mark, Mark::Heading | Mark::Bold), |mark| {
                mark.font_weight(FontWeight::BOLD)
            })
            .when(mark == Mark::Italic, |mark| mark.italic())
            .children(glyph)
            .children(icon.map(|path| {
                svg()
                    .path(path)
                    .size(px(13.))
                    .text_color(rgb(theme.subtext()))
            }))
    }

    /// The "…" button holding the toolbar's buttons that do not fit, and
    /// its menu while open.
    fn render_chat_long_form_more(
        &self,
        chat: &ChatPane,
        rest: &[Mark],
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let open = chat.long_form.more;
        let pane_id = chat.target.pane_id.clone();
        let hint = fl!("chat-long-form-more");
        let button = {
            let pane_id = pane_id.clone();
            div()
                .id("chat-long-form-more")
                .debug_selector(|| "chat-long-form-more".into())
                .flex_none()
                .w(px(TOOL))
                .h(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(corners::SMALL))
                .cursor_pointer()
                .when(open, |button| button.bg(rgb(theme.active)))
                .hover(|button| button.bg(rgb(theme.active)))
                .aria_label(SharedString::from(hint.clone()))
                .tooltip(self.chat_hint(hint))
                .child(
                    svg()
                        .path("icons/more.svg")
                        .size(px(13.))
                        .text_color(rgb(theme.subtext())),
                )
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.set_chat_long_form_more(&pane_id, !open, cx);
                }))
        };
        let rows: Vec<_> = rest
            .iter()
            .map(|&mark| {
                let (glyph, icon, name) = face(mark);
                let id = selector(mark);
                let pane_id = pane_id.clone();
                div()
                    .id(id)
                    .debug_selector(move || id.into())
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(corners::SMALL))
                    .cursor_pointer()
                    .hover(|row| row.bg(rgb(theme.active)))
                    .child(
                        div()
                            .w(px(22.))
                            .text_color(rgb(theme.subtext()))
                            .child(self.chat_long_form_glyph(mark, glyph, icon)),
                    )
                    .child(name)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.format_chat_long_form(&pane_id, mark, window, cx);
                    }))
            })
            .collect();
        let menu = open.then(|| {
            deferred(
                anchored().snap_to_window_with_margin(px(8.)).child(
                    div()
                        .debug_selector(|| "chat-long-form-more-menu".into())
                        .occlude()
                        .mt(px(4.))
                        .p(px(4.))
                        .min_w(px(160.))
                        .flex()
                        .flex_col()
                        .rounded(px(corners::CONTROL))
                        .border_1()
                        .border_color(rgb(theme.active))
                        .bg(rgb(theme.surface))
                        .shadow_md()
                        .text_size(self.chat_small_text())
                        .text_color(rgb(theme.foreground))
                        .children(rows)
                        .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                            this.set_chat_long_form_more(&pane_id, false, cx);
                        })),
                ),
            )
            .with_priority(1)
        });
        div()
            .flex_none()
            .flex()
            .flex_col()
            .child(button)
            .child(div().w_full().h(px(1.)).children(menu))
    }

    /// The composer as the long-form editor, filling the height it is given.
    pub(super) fn render_chat_long_form(
        &self,
        chat: &ChatPane,
        parts: ComposerParts,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let long_form = &chat.long_form;
        let pane_id = chat.target.pane_id.clone();
        // As many buttons as the slot holds; the rest go under "…".
        // Until the first layout measures it, every button shows.
        let slot = long_form.toolbar.get();
        let fit = slot.map_or(Mark::ALL.len(), |slot| {
            (((slot + TOOL_GAP) / (TOOL + TOOL_GAP)).floor()).max(0.) as usize
        });
        let shown = if fit >= Mark::ALL.len() {
            Mark::ALL.len()
        } else {
            fit.saturating_sub(1)
        };
        let (front, rest) = Mark::ALL.split_at(shown);
        let more = (!rest.is_empty()).then(|| self.render_chat_long_form_more(chat, rest, cx));
        let tab = |id: &'static str, label: String, on: bool, preview: bool| {
            let pane_id = pane_id.clone();
            div()
                .id(id)
                .debug_selector(move || id.into())
                .px(px(8.))
                .py(px(2.))
                .rounded(px(corners::SMALL))
                .cursor_pointer()
                .when(on, |tab| {
                    tab.bg(rgb(theme.active)).text_color(rgb(theme.foreground))
                })
                .when(!on, |tab| {
                    tab.text_color(rgb(theme.muted))
                        .hover(|tab| tab.text_color(rgb(theme.foreground)))
                })
                .child(label)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.set_chat_long_form_preview(&pane_id, preview, window, cx);
                }))
        };
        let tools = front.iter().map(|&mark| {
            let (glyph, icon, hint) = face(mark);
            let id = selector(mark);
            let pane_id = pane_id.clone();
            div()
                .id(id)
                .debug_selector(move || id.into())
                .flex_none()
                .w(px(TOOL))
                .h(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(corners::SMALL))
                .cursor_pointer()
                .text_color(rgb(theme.subtext()))
                .hover(|tool| tool.bg(rgb(theme.active)))
                .aria_label(SharedString::from(hint.clone()))
                .tooltip(self.chat_hint(hint))
                .child(self.chat_long_form_glyph(mark, glyph, icon))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.format_chat_long_form(&pane_id, mark, window, cx);
                }))
        });
        let measure = {
            let toolbar = long_form.toolbar.clone();
            canvas(
                move |bounds, window, _| {
                    let width = f32::from(bounds.size.width);
                    if toolbar.get().is_none_or(|old| (old - width).abs() > 0.5) {
                        toolbar.set(Some(width));
                        window.refresh();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
        };
        let status = (long_form.words > 0).then(|| {
            let (icon, ink, label) = match long_form.kept {
                Kept::Saving => (None, theme.muted, fl!("chat-long-form-saving")),
                Kept::Saved => (
                    Some("icons/check.svg"),
                    theme.muted,
                    fl!("chat-long-form-saved"),
                ),
                Kept::Partly => (
                    Some("icons/error.svg"),
                    theme.ink(theme.palette[3]),
                    fl!("chat-long-form-partly"),
                ),
                Kept::Not => (
                    Some("icons/error.svg"),
                    theme.ink(theme.palette[1]),
                    fl!("chat-long-form-not-saved"),
                ),
            };
            let mark = if long_form.kept == Kept::Saved {
                theme.ink(theme.palette[2])
            } else {
                ink
            };
            div()
                .debug_selector(|| "chat-long-form-status".into())
                // It gives up its words before the toolbar its buttons.
                .flex_shrink(3.)
                .min_w(px(14.))
                .overflow_hidden()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(small)
                .text_color(rgb(ink))
                .children(icon.map(|path| {
                    svg()
                        .flex_none()
                        .path(path)
                        .size(px(11.))
                        .text_color(rgb(mark))
                }))
                .child(div().min_w_0().truncate().child(label))
        });
        let header = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .pb(px(8.))
            .border_b_1()
            .border_color(rgb(theme.active))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(2.))
                    .child(tab(
                        "chat-long-form-write",
                        fl!("chat-long-form-write"),
                        !long_form.preview,
                        false,
                    ))
                    .child(tab(
                        "chat-long-form-preview",
                        fl!("chat-long-form-preview"),
                        long_form.preview,
                        true,
                    )),
            )
            .child(
                div()
                    .debug_selector(|| "chat-long-form-toolbar".into())
                    .relative()
                    // Room for every button when there is; past that it
                    // shrinks with the save state, keeping one for "…".
                    .flex_grow(1.)
                    .flex_shrink(1.)
                    .flex_basis(px(Mark::ALL.len() as f32 * (TOOL + TOOL_GAP)))
                    .min_w(px(TOOL))
                    .flex()
                    .items_center()
                    .gap(px(TOOL_GAP))
                    .child(measure)
                    .children(tools)
                    .children(more),
            )
            .children(status);
        let body = if long_form.preview {
            let text = chat
                .composer
                .as_ref()
                .map(|input| input.read(cx).text().to_owned())
                .unwrap_or_default();
            let lines = long_form.preview(&text);
            div()
                .id("chat-long-form-rendered")
                .debug_selector(|| "chat-long-form-rendered".into())
                .when_some(long_form.preview_focus.as_ref(), |body, focus| {
                    body.track_focus(focus)
                })
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .map(|body| {
                    if lines.is_empty() {
                        body.text_color(rgb(theme.muted))
                            .child(fl!("chat-long-form-empty"))
                    } else {
                        body.child(release_notes::render(
                            "chat-long-form-rendered",
                            &lines,
                            theme,
                            &self.config.terminal,
                        ))
                    }
                })
        } else {
            div()
                .id("chat-long-form-field")
                .debug_selector(|| "chat-long-form-field".into())
                .flex_1()
                .min_h_0()
                .children(chat.composer.clone())
        };
        let words = div()
            .debug_selector(|| "chat-long-form-words".into())
            .flex()
            .justify_end()
            .text_size(small)
            .text_color(rgb(theme.muted))
            .child(fl!("chat-long-form-words", count = long_form.words));
        let controls = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(parts.attach)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .overflow_hidden()
                    .children(parts.settings),
            )
            .children(parts.usage)
            .child(parts.send);
        div()
            .debug_selector(|| "chat-long-form-editor".into())
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(12.))
            .rounded(px(corners::PANEL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .child(header)
            .children(parts.chips)
            .child(body)
            .child(words)
            .child(controls)
    }
}

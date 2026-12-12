//! Dropdown: a button that opens a floating list of choices beneath itself.
//! The list renders inside the button's subtree via `deferred(anchored(..))`,
//! so no bounds are passed around and it paints above the page. Each choice
//! may carry a detail, such as a commit's short hash, aligned to the trailing
//! edge. The list draws only the rows in view, so it stays fast however many
//! choices it holds.
use crate::{
    config::{Theme, corners},
    direction::Logical,
};
use gpui::{prelude::*, *};
use std::{cell::RefCell, collections::HashSet, rc::Rc};

thread_local! {
    /// Dropdowns whose list was open when the button went down; the click that
    /// follows closes instead of reopening.
    static CLOSING: RefCell<HashSet<&'static str>> = RefCell::new(HashSet::new());
}

/// The tallest the list grows before it scrolls.
const LIST_MAX_HEIGHT: f32 = 260.;
/// The longest rows measured for the list's width.
const SIZERS: usize = 8;

/// Row indices by their width, widest first, as `width` measures a run of
/// text: a label, or a detail when its flag is set. Invisible marks are
/// left out, as they take no room.
fn by_width(choices: &[Choice], width: impl Fn(&str, bool) -> f32) -> Vec<usize> {
    let visible_run =
        |text: &str| -> String { text.chars().filter(|ch| !invisible(*ch)).collect() };
    let widths: Vec<f32> = choices
        .iter()
        .map(|choice| {
            width(&visible_run(&choice.label), false)
                + choice
                    .detail
                    .as_ref()
                    .map_or(0., |detail| width(&visible_run(detail), true))
        })
        .collect();
    let mut ranked: Vec<usize> = (0..choices.len()).collect();
    ranked.sort_by(|a, b| widths[*b].total_cmp(&widths[*a]));
    ranked
}

/// Row indices by their visible characters, most first: the ranking of a
/// list whose face is not known, as in a monospace one.
fn by_characters(choices: &[Choice]) -> Vec<usize> {
    let mut ranked: Vec<usize> = (0..choices.len()).collect();
    ranked.sort_by_key(|index| {
        std::cmp::Reverse(choices.get(*index).map_or(0, |choice| {
            visible(&choice.label)
                + choice
                    .detail
                    .as_ref()
                    .map_or(0, |detail| visible(detail) + 2)
        }))
    });
    ranked
}

/// The characters of `text` that take room: Unicode's invisible formatting
/// marks, such as the isolation marks Fluent puts around a translated
/// message's arguments, take none.
fn visible(text: &str) -> usize {
    text.chars().filter(|ch| !invisible(*ch)).count()
}

/// Whether `ch` is one of Unicode's invisible formatting marks.
fn invisible(ch: char) -> bool {
    matches!(
        ch,
        '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}'
    )
}

/// One row of the list: its label, and a detail shown at the trailing edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    pub label: SharedString,
    pub detail: Option<SharedString>,
}

impl<T: Into<SharedString>> From<T> for Choice {
    fn from(label: T) -> Self {
        Self {
            label: label.into(),
            detail: None,
        }
    }
}

/// What a key did to the open list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    /// The selection moved.
    Moved,
    /// Enter picked the selected choice.
    Picked(usize),
    /// Escape asked to close the list.
    Dismissed,
    /// The list has no use for the key.
    Ignored,
}

/// An open list, which the view holds while it shows; `None` while closed.
pub(crate) struct Dropdown {
    /// The button's id, which is also its debug selector.
    pub id: &'static str,
    pub choices: Vec<Choice>,
    pub selected: usize,
    /// The font of the details, such as a monospace face for hashes; the
    /// list's own when `None`.
    detail_font: Option<SharedString>,
    /// The face the labels render in, which ranks the rows by their width.
    font: Option<Font>,
    /// Row indices, widest first, the head of which sizes the list.
    ranked: Vec<usize>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
}

impl Dropdown {
    /// Open the list for the button `id`, with `selected` highlighted, and
    /// give it the keyboard.
    pub(crate) fn open(
        id: &'static str,
        choices: Vec<Choice>,
        selected: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let scroll = UniformListScrollHandle::new();
        scroll.scroll_to_item(selected, ScrollStrategy::Center);
        let ranked = by_characters(&choices);
        Self {
            id,
            choices,
            selected,
            detail_font: None,
            font: None,
            ranked,
            focus,
            scroll,
        }
    }

    pub(crate) fn with_detail_font(mut self, family: SharedString) -> Self {
        self.detail_font = Some(family);
        self
    }

    /// Rank the rows by their width in `font`, the face their labels render
    /// in, and the details' own face, instead of by their characters.
    pub(crate) fn measured_in(mut self, font: Font, cx: &App) -> Self {
        self.font = Some(font);
        self.rank(cx);
        self
    }

    /// Show `choices` instead, with `selected` highlighted.
    pub(crate) fn set_choices(&mut self, choices: Vec<Choice>, selected: usize, cx: &App) {
        self.choices = choices;
        self.selected = selected;
        self.rank(cx);
    }

    #[cfg(test)]
    pub(crate) fn measured_font(&self) -> Option<&Font> {
        self.font.as_ref()
    }

    fn rank(&mut self, cx: &App) {
        let Some(face) = &self.font else {
            self.ranked = by_characters(&self.choices);
            return;
        };
        let text = cx.text_system();
        let label_font = text.resolve_font(face);
        let detail_font = self.detail_font.as_ref().map_or(label_font, |family| {
            text.resolve_font(&font(family.clone()))
        });
        // Glyphs scale with the size alike, so any size ranks the same.
        // Characters drawn from a fallback face (such as CJK or emoji) keep
        // an em-width estimate rather than collapsing to zero.
        let fallback = text
            .advance(label_font, px(16.), 'W')
            .map_or(16., |advance| f32::from(advance.width));
        self.ranked = by_width(&self.choices, |run, detail| {
            let font_id = if detail { detail_font } else { label_font };
            run.chars()
                .map(|ch| {
                    text.advance(font_id, px(16.), ch)
                        .map_or(fallback, |advance| f32::from(advance.width))
                })
                .sum()
        });
    }

    pub(crate) fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    /// Up and Down move the selection, wrapping; Enter picks it; Escape asks
    /// to close the list.
    pub(crate) fn key(&mut self, event: &KeyDownEvent) -> Key {
        let count = self.choices.len();
        match event.keystroke.key.as_str() {
            "down" if count > 0 => self.selected = (self.selected + 1) % count,
            "up" if count > 0 => self.selected = (self.selected + count - 1) % count,
            "enter" if self.selected < count => return Key::Picked(self.selected),
            "escape" => return Key::Dismissed,
            "up" | "down" | "enter" => return Key::Moved,
            _ => return Key::Ignored,
        }
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Center);
        Key::Moved
    }

    /// The widest rows, which size the list's width. Several are laid out,
    /// since the ranking by advances leaves out kerning and fallback faces.
    fn widest(&self) -> Vec<&Choice> {
        self.ranked
            .iter()
            .take(SIZERS)
            .filter_map(|index| self.choices.get(*index))
            .collect()
    }
}

/// The button showing `label`, plus its list when `open` is this dropdown.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dropdown(
    theme: &Theme,
    id: &'static str,
    label: impl IntoElement,
    enabled: bool,
    open: Option<&Dropdown>,
    on_open: impl Fn(&mut Window, &mut App) + 'static,
    on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
    on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let open = open.filter(|_| enabled);
    let was_open = open.is_some();
    let on_dismiss = Rc::new(on_dismiss);
    let dismiss_button = on_dismiss.clone();
    let dismiss_list = on_dismiss;
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .relative()
        .row()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .flex_none()
        .min_w(px(150.))
        .px(px(10.))
        .py(px(4.))
        .rounded(px(corners::CONTROL))
        .border_1()
        .border_color(rgb(theme.active))
        .bg(rgb(theme.surface))
        .text_color(rgb(theme.foreground))
        .when(!enabled, |button| button.opacity(0.5))
        .when(enabled, |button| {
            button
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    if was_open {
                        CLOSING.with(|closing| closing.borrow_mut().insert(id));
                        dismiss_button(window, cx);
                    } else {
                        // A press that never became a click leaves a stale flag.
                        CLOSING.with(|closing| closing.borrow_mut().remove(id));
                    }
                })
                .on_click(move |_, window, cx| {
                    if !CLOSING.with(|closing| closing.borrow_mut().remove(id)) {
                        on_open(window, cx);
                    }
                })
        })
        .child(div().flex_1().min_w_0().child(label))
        .child(
            svg()
                .debug_selector(move || format!("{id}-chevron"))
                .path("icons/chevron-down.svg")
                .size(px(12.))
                .flex_none()
                .text_color(rgb(theme.subtext())),
        )
        .children(open.map(|open| {
            // Pinned to the button's bottom edge: as a child of the centered
            // row, the list would start halfway down the button.
            div()
                .absolute()
                .inset_s(px(0.))
                .top_full()
                .mt(px(4.))
                .w_full()
                .h(px(1.))
                .child(
                    deferred(anchored().snap_to_window_with_margin(px(8.)).child(
                        crate::motion::pop_in(
                            popover_list(theme, open, on_pick, move |window, cx| {
                                dismiss_list(window, cx)
                            }),
                            SharedString::from(format!("{id}-list")),
                        ),
                    ))
                    .with_priority(1),
                )
        }))
}

/// An editable combobox: a free-form input `face` plus a chevron that opens the
/// same floating list [`dropdown`] uses. Typing stays free-form; picking a
/// choice fills the face. The chevron — not the face — is the open/close
/// trigger, so the input remains clickable for editing. The face keeps its own
/// frame; the chevron sits inside its trailing edge, tinted to hide text that
/// runs under it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn combobox(
    theme: &Theme,
    id: &'static str,
    face: impl IntoElement,
    enabled: bool,
    open: Option<&Dropdown>,
    on_open: impl Fn(&mut Window, &mut App) + 'static,
    on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
    on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let open = open.filter(|_| enabled);
    let was_open = open.is_some();
    let on_dismiss = Rc::new(on_dismiss);
    let dismiss_chevron = on_dismiss.clone();
    let dismiss_list = on_dismiss;
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .relative()
        .w_full()
        .when(!enabled, |field| field.opacity(0.5))
        // The framed input fills the field; clicking it types, it does not open.
        .child(face)
        // The chevron sits inset inside the frame so its tint never paints over
        // the input's 1px outline. It toggles the list with the same down-then-click
        // guard the plain dropdown uses so closing never immediately reopens.
        .child(
            div()
                .id(SharedString::from(format!("{id}-chevron")))
                .debug_selector(move || format!("{id}-chevron"))
                .absolute()
                .right(px(3.))
                .top(px(3.))
                .bottom(px(3.))
                .w(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .bg(rgb(theme.background))
                .when(enabled, |chevron| {
                    chevron
                        .cursor_pointer()
                        .hover(|style| style.bg(rgb(theme.surface)))
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            if was_open {
                                CLOSING.with(|closing| closing.borrow_mut().insert(id));
                                dismiss_chevron(window, cx);
                            } else {
                                CLOSING.with(|closing| closing.borrow_mut().remove(id));
                            }
                        })
                        .on_click(move |_, window, cx| {
                            if !CLOSING.with(|closing| closing.borrow_mut().remove(id)) {
                                on_open(window, cx);
                            }
                        })
                })
                .child(
                    svg()
                        .path("icons/chevron-down.svg")
                        .size(px(12.))
                        .text_color(rgb(theme.subtext())),
                ),
        )
        .children(open.map(|open| {
            deferred(
                anchored()
                    .snap_to_window_with_margin(px(8.))
                    .child(crate::motion::pop_in(
                        popover_list(theme, open, on_pick, move |window, cx| {
                            dismiss_list(window, cx)
                        }),
                        SharedString::from(format!("{}-list", open.id)),
                    )),
            )
            .with_priority(1)
        }))
}

/// The floating list; also usable on its own where the view wants it elsewhere.
pub(crate) fn popover_list(
    theme: &Theme,
    open: &Dropdown,
    on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
    on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let id = open.id;
    let on_pick = Rc::new(on_pick);
    let choices = Rc::new(open.choices.clone());
    let selected = open.selected;
    let style = RowStyle {
        foreground: theme.foreground,
        muted: theme.muted,
        active: theme.active,
        detail_font: open.detail_font.clone(),
    };
    // The list draws only the rows in view, so it cannot measure the rest:
    // invisible copies of the widest rows give it the width they all need.
    let sizers: Vec<Div> = open
        .widest()
        .into_iter()
        .map(|choice| {
            style
                .row(choice, false, None)
                .h(px(0.))
                .py(px(0.))
                .overflow_hidden()
        })
        .collect();
    let rows = choices.clone();
    div()
        .id(SharedString::from(format!("{id}-list")))
        .debug_selector(move || format!("{id}-list"))
        .absolute()
        .top_full()
        .inset_s(px(0.))
        .mt(px(4.))
        .min_w(px(180.))
        .p(px(4.))
        .rounded(px(corners::CONTROL))
        .border_1()
        .border_color(rgb(theme.active))
        .bg(rgb(theme.surface))
        .shadow_md()
        .occlude()
        .track_focus(&open.focus)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
        .on_mouse_down_out(move |_, window, cx| on_dismiss(window, cx))
        .children(sizers)
        // No width of its own: a virtual list reports the room it is given,
        // which would make the list as wide as that room, not its rows.
        .child(
            div().w(px(0.)).min_w_full().child(
                uniform_list(
                    SharedString::from(format!("{id}-options")),
                    choices.len(),
                    move |range: std::ops::Range<usize>, _, _| {
                        range
                            .filter_map(|index| {
                                let choice = rows.get(index)?;
                                let on_pick = on_pick.clone();
                                Some(
                                    style
                                        .row(
                                            choice,
                                            index == selected,
                                            Some(format!("{id}-option-{index}")),
                                        )
                                        .id((id, index))
                                        .debug_selector(move || format!("{id}-option-{index}"))
                                        .cursor_pointer()
                                        .on_click(move |_, window, cx| on_pick(index, window, cx))
                                        .into_any_element(),
                                )
                            })
                            .collect()
                    },
                )
                .with_sizing_behavior(ListSizingBehavior::Infer)
                .w_full()
                .max_h(px(LIST_MAX_HEIGHT))
                .track_scroll(&open.scroll),
            ),
        )
}

/// How a row of the list looks, shared by its rows and its sizer.
#[derive(Clone)]
struct RowStyle {
    foreground: u32,
    muted: u32,
    active: u32,
    detail_font: Option<SharedString>,
}

impl RowStyle {
    /// A row spanning the list: its label at the leading edge and its
    /// detail at the trailing one, as on the button.
    /// `selector` names the row's label and detail for tests.
    fn row(&self, choice: &Choice, selected: bool, selector: Option<String>) -> Div {
        let label_selector = selector.as_ref().map(|row| format!("{row}-label"));
        let detail_selector = selector.map(|row| format!("{row}-detail"));
        div()
            .w_full()
            .row()
            .items_center()
            .gap(px(16.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(corners::SMALL))
            .whitespace_nowrap()
            .text_color(rgb(self.foreground))
            .when(selected, |item| item.bg(rgb(self.active)))
            .child(
                div()
                    .when_some(label_selector, |text, selector| {
                        text.debug_selector(move || selector)
                    })
                    .flex_1()
                    .child(choice.label.clone()),
            )
            .children(choice.detail.clone().map(|detail| {
                div()
                    .when_some(detail_selector, |text, selector| {
                        text.debug_selector(move || selector)
                    })
                    .flex_none()
                    .text_color(rgb(self.muted))
                    .when_some(self.detail_font.clone(), |text, family| {
                        text.font_family(family)
                    })
                    .child(detail)
            }))
    }
}

#[cfg(test)]
mod tests;

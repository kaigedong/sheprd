//! The Spaces search field and the Devices tree's searchable heading.

use crate::{
    SheprdWindow,
    config::corners,
    i18n::fl,
    search_input::SearchInput,
    sidebar::{layout::SidebarLook, line_height, scaled, search::style::SearchStyle},
};
use gpui::{prelude::*, *};

/// Which list a heading searches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::sidebar) enum Heading {
    /// The spaces list, which results replace while there is a query.
    Spaces,
    /// The Devices layout's tree, which a query narrows in place.
    DeviceTree,
}

impl Heading {
    /// The heading's debug selectors, the same in every language.
    fn key(self) -> &'static str {
        match self {
            Self::Spaces => "spaces",
            Self::DeviceTree => "devices",
        }
    }

    /// The field's accessible name, which stays put while the visible
    /// label swaps between the heading and the placeholder.
    fn name(self) -> String {
        match self {
            Self::Spaces => fl!("sidebar-search-spaces-label"),
            Self::DeviceTree => fl!("sidebar-search-devices-label"),
        }
    }

    fn placeholder(self) -> String {
        match self {
            Self::Spaces => fl!("sidebar-search-spaces-placeholder"),
            Self::DeviceTree => fl!("sidebar-search-devices-placeholder"),
        }
    }

    fn selector(self) -> &'static str {
        match self {
            Self::Spaces => "sidebar-search",
            Self::DeviceTree => "device-tree-search",
        }
    }
}

impl SheprdWindow {
    fn heading_input(&self, heading: Heading) -> Option<&Entity<SearchInput>> {
        match heading {
            Heading::Spaces => Some(&self.sidebar_search.input),
            Heading::DeviceTree => self
                .devices_overview
                .tree_search
                .as_ref()
                .map(|search| &search.input),
        }
    }

    /// The heading for `heading`'s list, or `None` while the Devices layout's
    /// field has yet to be made.
    pub(in crate::sidebar) fn search_heading(
        &self,
        heading: Heading,
        look: SidebarLook,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let input = self.heading_input(heading)?.clone();
        let theme = &self.theme;
        let font = &self.config.sidebar;
        let (focus, typed) = {
            let input = input.read(cx);
            (input.focus.clone(), !input.text().is_empty())
        };
        let focused = focus.is_focused(window);
        let open = typed || focused;
        let style = (heading == Heading::Spaces).then(|| SearchStyle::current(cx));
        let name = heading.name();
        let placeholder = if open {
            heading.placeholder()
        } else if style.is_some() {
            name.clone()
        } else {
            look.header_label(&fl!("sidebar-header-devices"))
        };
        let appearance = style.map(|style| style.appearance(theme, focused));
        let height = input.update(cx, |input, cx| {
            input.set_label(&name, cx);
            input.set_placeholder(&placeholder, cx);
            if let (Some(style), Some(appearance)) = (style, &appearance) {
                let mut face = self.config.ui.clone();
                face.size = face.size.max(font.size);
                let height = style.height().max((face.line_height() + 6.).ceil());
                input.set_appearance(face, appearance.clone(), cx);
                height
            } else {
                line_height(font) + 2. * look.density.header_padding()
            }
        });
        let ink = appearance.as_ref().unwrap_or(theme).muted;
        let icon = scaled(font, if style.is_some() { 15. } else { 12. });
        let clear = scaled(font, 20.).min(height - 2.);
        let leading = match style {
            Some(SearchStyle::Windows) => false,
            Some(_) => true,
            None => open,
        };
        let round_clear = matches!(style, Some(SearchStyle::Mac | SearchStyle::Adwaita));
        let magnifier = || {
            svg()
                .path("icons/search.svg")
                .debug_selector(|| "sidebar-search-icon".into())
                .size(px(icon))
                .flex_none()
                .text_color(rgb(ink))
        };
        let padding = if style.is_some() {
            8.
        } else {
            (look.density.padding() - 1.).max(0.)
        };
        let field = div()
            .id(heading.selector())
            .debug_selector(|| heading.selector().into())
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(px(look.density.gap()))
            .px(px(padding))
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx);
            })
            .on_key_down(cx.listener(move |this, event, window, cx| match heading {
                Heading::Spaces => this.sidebar_search_key(event, window, cx),
                Heading::DeviceTree => this.device_tree_key(event, window, cx),
            }))
            .when(leading, |field| field.child(magnifier()))
            .child(
                div()
                    .debug_selector(move || format!("header-label-{}", heading.key()))
                    .flex_1()
                    .min_w_0()
                    .child(input),
            )
            .when(typed, |field| {
                field.child(
                    div()
                        .id("sidebar-search-clear")
                        .debug_selector(|| "sidebar-search-clear".into())
                        .role(Role::Button)
                        .aria_label(fl!("sidebar-search-clear"))
                        .flex_none()
                        .size(px(clear))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(corners::SMALL))
                        .cursor_pointer()
                        .hover(|style| style.bg(rgb(theme.active)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.clear_heading_search(heading, window, cx);
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(round_clear, |d| {
                                    d.size(px(icon)).rounded_full().bg(rgb(ink))
                                })
                                .child(
                                    svg()
                                        .path("icons/close.svg")
                                        .size(px(if round_clear { icon * 0.72 } else { icon }))
                                        .text_color(rgb(if round_clear {
                                            theme.text_on(ink)
                                        } else {
                                            ink
                                        })),
                                ),
                        ),
                )
            })
            .when(!leading, |field| field.child(magnifier()));
        let (field, inset, gap) = match (style, appearance) {
            (Some(style), Some(appearance)) => (
                style.frame(field, &appearance, focused, look.mark),
                look.inset().max(8.),
                // Keep the same row budget across desktops. Taller native
                // fields use the space reserved for the Mac focus ring.
                (36. - style.height()) / 2.,
            ),
            _ => (look.field_frame(field, open, theme), look.inset(), 0.),
        };
        Some(
            div()
                .debug_selector(move || format!("header-{}", heading.key()))
                .flex_none()
                .h(px(height + 2. * gap))
                .py(px(gap))
                .px(px(inset))
                .flex()
                .items_center()
                .child(field),
        )
    }

    /// Empties `heading`'s field and gives the keyboard back to the terminal.
    pub(in crate::sidebar) fn clear_heading_search(
        &mut self,
        heading: Heading,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(input) = self.heading_input(heading) {
            input.update(cx, |input, cx| input.clear(cx));
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The tree narrows as the field changes, so only Escape needs handling:
    /// it clears the field and returns to the heading.
    fn device_tree_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let composing = self
            .heading_input(Heading::DeviceTree)
            .is_some_and(|input| input.read(cx).is_composing());
        if composing || event.keystroke.key != "escape" {
            return;
        }
        self.clear_heading_search(Heading::DeviceTree, window, cx);
        cx.stop_propagation();
    }
}

//! Platform conventions for the Spaces field. The editor, hit targets and
//! search behavior stay shared across desktops.
use crate::{
    config::{Theme, mix},
    contrast,
};
use gpui::{prelude::*, *};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SearchStyle {
    Mac,
    Windows,
    Adwaita,
    Breeze,
}

impl SearchStyle {
    pub(super) fn current(cx: &App) -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(windows) {
            Self::Windows
        } else {
            let desktop = cx
                .graphical_environment()
                .and_then(|env| env.desktop_environment());
            Self::linux(desktop.as_deref().unwrap_or_default())
        }
    }

    fn linux(desktop: &str) -> Self {
        if desktop
            .split(':')
            .any(|name| name.eq_ignore_ascii_case("kde") || name.eq_ignore_ascii_case("plasma"))
        {
            Self::Breeze
        } else {
            Self::Adwaita
        }
    }

    pub(super) fn height(self) -> f32 {
        match self {
            Self::Mac => 28.,
            Self::Windows => 32.,
            Self::Adwaita => 34.,
            Self::Breeze => 30.,
        }
    }

    fn colors(self, theme: &Theme, focused: bool) -> (u32, u32) {
        let panel = theme.sidebar_background();
        let dark = contrast::luminance(panel) < 0.4;
        let fill = match self {
            Self::Adwaita if !focused => mix(panel, theme.foreground, 9),
            Self::Windows if focused && dark => mix(panel, 0, 24),
            _ if dark => mix(panel, 0xffffff, 10),
            _ => mix(panel, 0xffffff, if focused { 95 } else { 78 }),
        };
        let accent = theme.system_accent.unwrap_or(match self {
            Self::Mac => 0x007aff,
            Self::Windows if dark => 0x60cdff,
            Self::Windows => 0x0067c0,
            Self::Adwaita => 0x3584e4,
            Self::Breeze => 0x3daee9,
        });
        (
            fill,
            contrast::ink_on_chrome(accent, [fill, panel, panel], theme.contrast.mark_ratio()),
        )
    }

    pub(super) fn appearance(self, theme: &Theme, focused: bool) -> Theme {
        let (fill, accent) = self.colors(theme, focused);
        let mut input = theme.clone();
        input.background = fill;
        input.foreground = contrast::ink_on_chrome(theme.foreground, [fill; 3], 4.5);
        input.muted = contrast::ink_on_chrome(theme.muted, [fill; 3], 4.5);
        input.cursor = accent;
        input
    }

    pub(super) fn frame(
        self,
        field: Stateful<Div>,
        input: &Theme,
        focused: bool,
        mark: f32,
    ) -> Stateful<Div> {
        let radius = match self {
            Self::Mac => 8.,
            Self::Adwaita => 9.,
            Self::Windows | Self::Breeze => 4.,
        };
        let stroke = mix(
            input.background,
            input.foreground,
            if self == Self::Breeze { 40 } else { 21 },
        );
        let field = field
            .relative()
            .rounded(px(radius))
            .border_1()
            .bg(rgb(input.background).opacity(mark))
            .border_color(rgb(stroke));
        if self == Self::Windows {
            // An overlay keeps the baseline fixed as the focus line thickens.
            return field.child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(if focused { 2. } else { 1. }))
                    .bg(rgb(if focused { input.cursor } else { input.muted })),
            );
        }
        if !focused {
            let hover = rgb(input.muted);
            return field.hover(move |s| s.border_color(hover));
        }
        let mac = self == Self::Mac;
        field
            .border_color(rgb(input.cursor))
            .shadow(vec![BoxShadow {
                color: rgb(input.cursor)
                    .opacity(if mac { 0.45 } else { 0.85 })
                    .into(),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(if mac { 3. } else { 1. }),
                inset: false,
            }])
    }
}

#[cfg(test)]
mod tests {
    use crate::{config::Theme, contrast, sidebar::search::style::SearchStyle};

    #[test]
    fn linux_desktops_match_whole_session_names() {
        assert_eq!(SearchStyle::linux("KDE"), SearchStyle::Breeze);
        assert_eq!(SearchStyle::linux("ubuntu:plasma"), SearchStyle::Breeze);
        assert_eq!(SearchStyle::linux("GNOME"), SearchStyle::Adwaita);
        assert_eq!(SearchStyle::linux(""), SearchStyle::Adwaita);
    }

    #[test]
    fn search_stays_visible_in_light_and_dark_sidebars() {
        for style in [
            SearchStyle::Mac,
            SearchStyle::Windows,
            SearchStyle::Adwaita,
            SearchStyle::Breeze,
        ] {
            for (panel, foreground) in [
                (0x302e2d, 0xeee9e4),
                (0xe8e3de, 0x39312b),
                // The original foreground passes on the sidebar but fails on a lighter field.
                (0x3c3c3c, 0xaaaaaa),
            ] {
                let theme = Theme {
                    sidebar: Some(panel),
                    foreground,
                    ..Theme::default()
                };
                for focused in [false, true] {
                    let input = style.appearance(&theme, focused);
                    assert_ne!(input.background, panel);
                    assert!(contrast::ratio(input.foreground, input.background) >= 4.5);
                    assert!(contrast::ratio(input.muted, input.background) >= 4.5);
                    assert!(contrast::ratio(input.cursor, input.background) >= 2.99);
                }
            }
        }
    }
}

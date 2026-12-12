//! The About box: build identity and where to learn more, as link tiles. It
//! reads embedded build constants, never the daemon or the network; links
//! open in the browser.
// i18n: migrated
use crate::i18n::fl;
use crate::{SheprdWindow, menu::Page};
use gpui::{prelude::*, *};
use std::sync::{Arc, LazyLock};

const HOMEPAGE: &str = "https://sheprd.org/";
// i18n: data
const HOMEPAGE_LABEL: &str = "sheprd.org";
pub(super) const REPOSITORY: &str = "https://github.com/sheprd-labs/sheprd";
// i18n: data
const REPOSITORY_LABEL: &str = "github.com/sheprd-labs/sheprd";
const COPYRIGHT_YEAR: &str = "© 2026";
// i18n: data
const AUTHOR: &str = "Fabien Penso";
const AUTHOR_URL: &str = "https://pen.so";
const TWITTER_URL: &str = "https://x.com/fabienpenso";
// i18n: data
const LICENSE: &str = "· Apache-2.0";

static ICON: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        crate::app_icon::png().to_vec(),
    ))
});

/// This version's release notes; a source build has no release of its own,
/// so it gets the list of every release.
fn release_notes() -> String {
    if crate::RELEASE_BUILD {
        format!("{REPOSITORY}/releases/tag/v{}", crate::APP_VERSION)
    } else {
        format!("{REPOSITORY}/releases")
    }
}

impl SheprdWindow {
    pub(super) fn open_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open_menu(window, cx) {
            return;
        }
        self.menu.page = Some(Page::About);
    }

    pub(super) fn render_about(&self, cx: &mut Context<Self>) -> Div {
        let font = &self.config.ui;
        let theme = &self.theme;
        let small = px(font.size * 0.85);
        let beta = self.config.updates.channel == crate::config::UpdateChannel::Beta;
        let version = fl!("about-version", version = crate::APP_VERSION);
        let notes = if crate::RELEASE_BUILD {
            fl!("about-whats-new-detail")
        } else {
            fl!("about-all-releases")
        };
        div()
            .debug_selector(|| "about".into())
            .flex()
            .flex_col()
            .gap(px(6.))
            .px(px(20.))
            .py(px(20.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    .pb(px(10.))
                    .text_center()
                    .child(
                        div()
                            .debug_selector(|| "about-icon".into())
                            .size(px(72.))
                            .child(img(ICON.clone()).size_full()),
                    )
                    .child(
                        div()
                            .debug_selector(|| "about-name".into())
                            .text_size(px(font.size * 1.6))
                            .line_height(px(font.size * 2.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Sheprd"), // i18n: data
                    )
                    .child(
                        div()
                            .debug_selector(|| "about-version".into())
                            .text_size(small)
                            .text_color(rgb(theme.muted))
                            .child(if beta {
                                // i18n: data
                                format!("{version} · {}", fl!("about-beta"))
                            } else {
                                version
                            }),
                    )
                    .children(self.render_about_build(theme)),
            )
            .child(self.about_tile(
                "about-homepage",
                "icons/globe.svg",
                fl!("about-website"),
                HOMEPAGE_LABEL,
                HOMEPAGE,
            ))
            .child(self.about_tile(
                "about-repository",
                "icons/github.svg",
                fl!("about-source"),
                REPOSITORY_LABEL,
                REPOSITORY,
            ))
            .child(self.about_tile(
                "about-releases",
                "icons/sparkles.svg",
                fl!("about-whats-new"),
                notes,
                release_notes(),
            ))
            // Both rows wrap so a large UI font never pushes the credit into OK
            // or past the box; OK then takes a row of its own, on the right.
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .pt(px(10.))
                    .child(
                        div()
                            .debug_selector(|| "about-copyright".into())
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(4.))
                            .min_w_0()
                            .text_color(rgb(theme.muted))
                            .child(div().flex_none().text_size(small).child(COPYRIGHT_YEAR))
                            .child(
                                self.about_link("about-author", AUTHOR, AUTHOR_URL)
                                    .font_weight(FontWeight::MEDIUM),
                            )
                            .child(
                                self.about_link(
                                    "about-twitter",
                                    svg()
                                        .path("icons/x-logo.svg")
                                        .size(px(font.size * 0.9))
                                        .text_color(crate::menu::accent(theme)),
                                    TWITTER_URL,
                                ),
                            )
                            .child(div().flex_none().text_size(small).child(LICENSE)),
                    )
                    .child(
                        div()
                            .id("about-close")
                            .debug_selector(|| "about-close".into())
                            .flex_none()
                            .ml_auto()
                            .px(px(18.))
                            .py(px(6.))
                            .rounded(px(crate::config::corners::CONTROL))
                            .bg(rgb(theme.primary()))
                            .text_color(rgb(theme.text_on(theme.primary())))
                            .cursor_pointer()
                            .child(fl!("about-ok"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.dismiss_menu(window, cx);
                            })),
                    ),
            )
    }

    /// One destination: an icon, a title, and the address or what it holds.
    fn about_tile(
        &self,
        id: &'static str,
        icon: &'static str,
        title: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        url: impl Into<String>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let url = url.into();
        let hover = crate::config::mix(theme.active, theme.foreground, 8);
        div()
            .id(id)
            .debug_selector(move || id.into())
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(crate::config::corners::CONTROL))
            .bg(rgb(theme.active))
            .hover(move |style| style.bg(rgb(hover)))
            .cursor_pointer()
            .child(
                svg()
                    .flex_none()
                    .path(icon)
                    .size(px(16.))
                    .text_color(crate::menu::accent(theme)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::MEDIUM).child(title.into()))
                    .child(
                        div()
                            .text_size(px(self.config.ui.size * 0.85))
                            .text_color(rgb(theme.muted))
                            .truncate()
                            .child(detail.into()),
                    ),
            )
            .child(
                svg()
                    .flex_none()
                    .path("icons/external.svg")
                    .size(px(12.))
                    .text_color(rgb(theme.muted)),
            )
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                cx.open_url(&url);
            })
    }

    /// Worktree builds are throwaway; name the branch that produced this one.
    fn render_about_build(&self, theme: &crate::config::Theme) -> Option<Div> {
        (env!("HERDR_BUILD_WORKTREE") == "1").then(|| {
            let pr = env!("HERDR_BUILD_PR");
            div()
                .debug_selector(|| "about-build".into())
                .flex()
                .items_center()
                .gap(px(8.))
                .pt(px(2.))
                .max_w_full()
                .text_size(px(self.config.ui.size * 0.85))
                .text_color(rgb(theme.muted))
                .child(
                    div()
                        .debug_selector(|| "about-branch".into())
                        .min_w_0()
                        .truncate()
                        .child(env!("HERDR_BUILD_BRANCH")),
                )
                .when(!pr.is_empty(), |row| {
                    row.child(self.about_link(
                        "about-pr",
                        fl!("about-pull-request", number = pr),
                        crate::worktree_banner::pull_request_url(pr),
                    ))
                })
        })
    }

    fn about_link(
        &self,
        id: &'static str,
        label: impl IntoElement,
        url: impl Into<String>,
    ) -> Stateful<Div> {
        let url = url.into();
        div()
            .id(id)
            .debug_selector(move || id.into())
            .flex_none()
            .flex()
            .items_center()
            .cursor_pointer()
            .text_color(crate::menu::accent(&self.theme))
            .border_b_1()
            .border_color(transparent_black())
            .hover(|style| style.border_color(crate::menu::accent(&self.theme)))
            .child(label)
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                cx.open_url(&url);
            })
    }
}

#[cfg(test)]
mod tests;

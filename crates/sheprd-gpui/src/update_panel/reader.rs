//! App Updates with Recent and the latest stable release on the left and the
//! selected changes on the right. A window too small for two columns, or a list
//! that cannot be read, keeps the single column of `update_panel.rs`.
// i18n: migrated

use super::{THUMB_WIDTH, scroll_bar};
use crate::{
    SheprdWindow, ago,
    changelog::Changelog,
    config::{Theme, corners},
    i18n::{Localize, fl},
    menu::tint,
    progress::spinner,
    updater::{ChangeKind, RELEASES_PAGE, ReleaseChanges, State, release_page},
};
use gpui::{prelude::*, *};

/// The dialog's width at the default font size.
pub(crate) const WIDTH: f32 = 680.;
/// The least window that fits both columns, at the default font size.
const LEAST: Size<f32> = Size {
    width: 600.,
    height: 420.,
};
/// The columns' height, until a short window takes some of it.
const HEIGHT: f32 = 360.;
const VERSIONS_WIDTH: f32 = 210.;

/// What the dialog's reader has chosen and where it is scrolled.
#[derive(Default)]
pub(crate) struct Reader {
    /// The version picked by hand; until then [`first_shown`] decides.
    pub(crate) selected: Option<String>,
    versions: ScrollHandle,
    changes: ScrollHandle,
    /// The release last scrolled into view, so the first one shown is brought
    /// into view once, also when the list arrives, and a scroll by hand stays.
    revealed: std::cell::RefCell<Option<String>>,
}

/// The newest release that brought something new to this app since the dialog
/// was last opened, or just the newest if neither section did.
fn first_shown(store: &Changelog) -> Option<&ReleaseChanges> {
    let releases = store.releases();
    releases
        .iter()
        .find(|release| store.is_new(&release.version) && !release.changes.is_empty())
        .or_else(|| releases.first())
}

fn kind_label(kind: ChangeKind) -> String {
    match kind {
        ChangeKind::Added => fl!("changelog-added"),
        ChangeKind::Changed => fl!("changelog-changed"),
        ChangeKind::Fixed => fl!("changelog-fixed"),
        ChangeKind::Security => fl!("changelog-security"),
    }
}

fn kind_color(theme: &Theme, kind: ChangeKind) -> Rgba {
    tint(
        theme,
        match kind {
            ChangeKind::Added => 2,
            ChangeKind::Changed => 3,
            ChangeKind::Fixed => 4,
            ChangeKind::Security => 1,
        },
    )
}

/// When a release came out, or nothing when GitHub did not say.
fn published(release: &ReleaseChanges) -> String {
    release.published.map_or_else(String::new, |at| {
        ago::text(ago::since(at, chrono::Utc::now().timestamp()))
    })
}

/// A quiet link to a page in the browser.
fn link(id: &'static str, label: String, url: String, theme: &Theme) -> Stateful<Div> {
    let accent = rgb(theme.primary());
    div()
        .id(id)
        .debug_selector(move || id.into())
        .role(Role::Link)
        .aria_label(label.clone())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .text_color(accent)
        .cursor_pointer()
        .hover(|link| link.underline())
        .child(
            svg()
                .flex_none()
                .size(px(14.))
                .path("icons/external.svg")
                .text_color(accent),
        )
        .child(div().min_w_0().truncate().child(label))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            cx.open_url(&url);
        })
}

impl SheprdWindow {
    fn update_state(&self) -> &State {
        self.update_preview.as_ref().unwrap_or(self.updater.state())
    }

    fn offered_version(&self) -> Option<&str> {
        match self.update_state() {
            State::Available { version, .. }
            | State::Homebrew { version, .. }
            | State::Ready { version }
            | State::Restart { version } => Some(version),
            _ => None,
        }
    }

    /// Opens the reader at its start and reads the list when it is due.
    pub(super) fn open_changelog(&mut self, cx: &mut Context<Self>) {
        self.update_reader = Reader::default();
        self.refresh_changelog(cx);
        Changelog::mark_seen(cx);
    }

    /// Reads the list again when it is old or lacks the release on offer.
    pub(crate) fn refresh_changelog(&self, cx: &mut Context<Self>) {
        Changelog::refresh(self.config.updates.channel, self.offered_version(), cx);
    }

    /// Whether App Updates shows two columns now. An offered release missing
    /// from the list keeps the single column, which has that release's notes.
    pub(crate) fn update_reader_shows(&self, viewport: Size<Pixels>, cx: &App) -> bool {
        let scale = self.config.ui.size / 12.;
        let Some(store) = Changelog::get(cx) else {
            return false;
        };
        viewport.width >= px(LEAST.width * scale)
            && viewport.height >= px(LEAST.height * scale)
            && (store.loading()
                || (!store.releases().is_empty()
                    && self
                        .offered_version()
                        .is_none_or(|version| store.lists(version))))
    }

    fn shown_release<'a>(&self, store: &'a Changelog) -> Option<&'a ReleaseChanges> {
        self.update_reader
            .selected
            .as_deref()
            .and_then(|version| {
                store
                    .releases()
                    .iter()
                    .find(|release| release.version == version)
            })
            .or_else(|| first_shown(store))
    }

    fn select_release(&mut self, version: String, cx: &mut Context<Self>) {
        self.update_reader.selected = Some(version);
        self.update_reader.changes.set_offset(Point::default());
        cx.notify();
    }

    /// Shows the next release down the list, or up it, stopping at its ends.
    pub(crate) fn step_changelog(&mut self, down: bool, cx: &mut Context<Self>) {
        let Some(store) = Changelog::get(cx) else {
            return;
        };
        let releases = store.releases().clone();
        let Some(shown) = self.shown_release(store).and_then(|shown| {
            releases
                .iter()
                .position(|release| release.version == shown.version)
        }) else {
            return;
        };
        let next = if down {
            (shown + 1).min(releases.len() - 1)
        } else {
            shown.saturating_sub(1)
        };
        self.update_reader.versions.scroll_to_item(next);
        self.select_release(releases[next].version.clone(), cx);
    }

    /// Why the list is missing, with a way to ask again.
    pub(super) fn render_changelog_failure(&self, cx: &Context<Self>) -> Option<Div> {
        let theme = &self.theme;
        let error = Changelog::get(cx)?.failed()?.localize();
        let hover = theme.active;
        Some(
            div()
                .debug_selector(|| "changelog-failed".into())
                .flex()
                .items_center()
                .gap(px(12.))
                .text_color(rgb(theme.subtext()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(fl!("changelog-failed", error = error)),
                )
                .child(
                    div()
                        .id("changelog-retry")
                        .debug_selector(|| "changelog-retry".into())
                        .role(Role::Button)
                        .aria_label(fl!("changelog-retry"))
                        .flex_none()
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(corners::CONTROL))
                        .cursor_pointer()
                        .text_color(rgb(theme.foreground))
                        .hover(move |button| button.bg(rgb(hover)))
                        .child(fl!("changelog-retry"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            Changelog::read(this.config.updates.channel, cx);
                        })),
                ),
        )
    }

    /// Brings the release shown into the list's view once. Rows have no
    /// place until the list has been laid out, so until then another frame
    /// is asked for.
    fn reveal_shown(&self, cx: &mut Context<Self>) {
        let Some(store) = Changelog::get(cx) else {
            return;
        };
        let Some((index, version)) = self.shown_release(store).and_then(|shown| {
            store
                .releases()
                .iter()
                .position(|release| release.version == shown.version)
                .map(|index| (index, shown.version.clone()))
        }) else {
            return;
        };
        let reader = &self.update_reader;
        if reader.revealed.borrow().as_ref() == Some(&version) {
            return;
        }
        if reader.versions.bounds_for_item(index).is_some() {
            reader.versions.scroll_to_item(index);
            reader.revealed.replace(Some(version));
        }
        cx.notify();
    }

    pub(super) fn render_update_reader(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        self.reveal_shown(cx);
        let font = &self.config.ui;
        let theme = &self.theme;
        let scale = font.size / 12.;
        let state = self.update_state();
        let (message, action) = self.update_message_action(state);
        let rule = rgb(theme.active);
        let everywhere = self.update_preview.is_none() && self.has_updatable_remote_hosts();
        div()
            .debug_selector(|| "app-update-panel".into())
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .max_h((window.viewport_size().height - px(34.)).max(px(0.)))
            .overflow_hidden()
            .child(
                div()
                    .debug_selector(|| "app-update-header".into())
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(12.))
                    .p(px(16.))
                    .border_b_1()
                    .border_color(rule)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(font.size * 1.35))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(fl!("update-panel-title")),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .text_color(rgb(theme.subtext()))
                                            .when(matches!(state, State::Current), |line| {
                                                line.child(
                                                    svg()
                                                        .flex_none()
                                                        .size(px(14.))
                                                        .path("icons/check.svg")
                                                        .text_color(tint(theme, 2)),
                                                )
                                            })
                                            .child(div().min_w_0().child(message)),
                                    ),
                            )
                            .when(everywhere, |row| {
                                row.child(self.app_update_all(cx).flex_none())
                            })
                            .children(action.map(|action| {
                                self.app_update_button(action, state, cx).flex_none()
                            }))
                            .child(self.app_update_close(cx)),
                    )
                    .children(self.app_update_progress(state))
                    // A list kept from before still shows when reading it again
                    // failed, so the failure and a way to retry show with it.
                    .children(self.render_changelog_failure(cx))
                    // A preview never reaches the updater; say so.
                    .when(self.update_preview.is_some(), |header| {
                        header.child(
                            div()
                                .debug_selector(|| "app-update-preview".into())
                                .text_color(rgb(theme.subtext()))
                                .child(fl!("update-panel-preview-note")),
                        )
                    }),
            )
            .child(match Changelog::get(cx) {
                Some(store) if !store.releases().is_empty() => div()
                    .debug_selector(|| "changelog".into())
                    .flex()
                    .h(px(HEIGHT * scale))
                    .min_h_0()
                    .child(self.render_versions(store, cx))
                    .children(
                        self.shown_release(store)
                            .map(|release| self.render_changes(release)),
                    ),
                _ => div()
                    .debug_selector(|| "changelog-loading".into())
                    .flex()
                    .h(px(HEIGHT * scale))
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .text_color(rgb(theme.subtext()))
                    .child(spinner("changelog-spinner", 14., rgb(theme.muted)))
                    .child(fl!("changelog-loading")),
            })
    }

    fn render_versions(&self, store: &Changelog, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let font = &self.config.ui;
        let shown = self
            .shown_release(store)
            .map(|release| release.version.clone());
        let rows = store.releases().iter().enumerate().map(|(index, release)| {
            let on = shown.as_deref() == Some(&release.version);
            let new = store.is_new(&release.version);
            let count = release.changes.len() + release.omitted;
            let when = if release.version == store.running() {
                fl!("changelog-running")
            } else if store.seen() == Some(&release.version) {
                fl!("changelog-had")
            } else {
                published(release)
            };
            // The first release already had starts below a rule.
            let boundary = index > 0 && !new && store.is_new(&store.releases()[index - 1].version);
            let hover = theme.active;
            let version = release.version.clone();
            let label = if release.beta {
                fl!("changelog-recent")
            } else {
                version.clone()
            };
            div()
                .flex_none()
                .when(boundary, |row| {
                    row.mt(px(4.))
                        .pt(px(6.))
                        .border_t_1()
                        .border_color(rgb(theme.active))
                })
                .child(
                    div()
                        .id(("changelog-version", index))
                        .debug_selector(move || format!("changelog-version-{index}"))
                        .role(Role::Tab)
                        .aria_label(label.clone())
                        .aria_selected(on)
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(corners::CONTROL))
                        .cursor_pointer()
                        .map(|row| {
                            if on {
                                row.bg(rgb(theme.primary_wash()))
                            } else {
                                row.hover(move |row| row.bg(rgb(hover)))
                            }
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.select_release(version.clone(), cx);
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(div().flex_1().min_w_0().truncate().child(label))
                                .when(new && count > 0, |row| {
                                    row.child(
                                        div()
                                            .debug_selector(move || {
                                                format!("changelog-new-{index}")
                                            })
                                            .flex_none()
                                            .size(px(7.))
                                            .rounded_full()
                                            .bg(rgb(theme.primary())),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(font.size - 1.))
                                .text_color(rgb(if on { theme.subtext() } else { theme.muted }))
                                .child(fl!("changelog-summary", when = when, count = count)),
                        ),
                )
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(VERSIONS_WIDTH * font.size / 12.))
            .min_h_0()
            .border_r_1()
            .border_color(rgb(theme.active))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("changelog-versions")
                            .debug_selector(|| "changelog-versions".into())
                            .role(Role::TabList)
                            .aria_label(fl!("changelog-releases"))
                            .track_scroll(&self.update_reader.versions)
                            .flex()
                            .flex_col()
                            .min_h_0()
                            .gap(px(2.))
                            .p(px(8.))
                            .overflow_y_scroll()
                            .children(rows),
                    )
                    .child(scroll_bar(&self.update_reader.versions, theme)),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(18.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(rgb(theme.active))
                    .child(link(
                        "app-update-releases",
                        fl!("changelog-all"),
                        RELEASES_PAGE.into(),
                        theme,
                    )),
            )
    }

    fn render_changes(&self, release: &ReleaseChanges) -> Div {
        let theme = &self.theme;
        let font = &self.config.ui;
        let when = published(release);
        let rows = release.changes.iter().enumerate().map(|(index, change)| {
            div()
                .debug_selector(move || format!("changelog-change-{index}"))
                .flex()
                .flex_none()
                .items_start()
                .gap(px(8.))
                .child(
                    div()
                        .flex_none()
                        .min_w(px(font.size * 4.5))
                        .text_color(kind_color(theme, change.kind))
                        .child(kind_label(change.kind)),
                )
                .child(div().flex_1().min_w_0().child(change.text.clone()))
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_baseline()
                    .gap(px(8.))
                    .px(px(16.))
                    .pt(px(14.))
                    .pb(px(10.))
                    .child(
                        div()
                            .debug_selector(|| "changelog-shown".into())
                            .flex_none()
                            .text_size(px(font.size * 1.2))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(release.version.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(theme.muted))
                            .child(if release.beta {
                                fl!("changelog-beta", when = when)
                            } else {
                                fl!("changelog-stable", when = when)
                            }),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("changelog-changes")
                            .debug_selector(|| "changelog-changes".into())
                            .track_scroll(&self.update_reader.changes)
                            .flex()
                            .flex_col()
                            .min_h_0()
                            .gap(px(8.))
                            .pl(px(16.))
                            .pr(px(16. + THUMB_WIDTH))
                            .pb(px(12.))
                            .overflow_y_scroll()
                            .when(release.changes.is_empty(), |list| {
                                list.child(
                                    div()
                                        .debug_selector(|| "changelog-nothing".into())
                                        .text_color(rgb(theme.subtext()))
                                        .child(fl!("changelog-nothing")),
                                )
                            })
                            .children(rows)
                            .when(release.omitted > 0, |list| {
                                list.child(
                                    div()
                                        .flex_none()
                                        .text_color(rgb(theme.subtext()))
                                        .child(fl!("changelog-omitted", count = release.omitted)),
                                )
                            }),
                    )
                    .child(scroll_bar(&self.update_reader.changes, theme)),
            )
            .child(div().flex().flex_none().px(px(16.)).py(px(10.)).child(link(
                "app-update-notes-page",
                fl!("changelog-github"),
                release_page(&release.version),
                theme,
            )))
    }
}

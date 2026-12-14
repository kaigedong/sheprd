//! Variant D ("Dense Severity Feed"): the unified Review issues section in
//! the Classic ACP chat right pane. Severity-sorted across every enabled
//! review service's security and code review findings, with P0 danger wash,
//! shield mark for security items, a source tag per row when several
//! services report, monospace `file:line`, right-aligned rule/CWE, and a
//! compact footer with confidence scores, PR number, Review, and Refresh.
//! Only the chat's own pull requests' findings show: open ones lead, and
//! those already resolved fold under them.
// i18n: migrated

use super::{
    Heading, Hues, LINE, ROWS, chat_rail_badge, chat_rail_divider, chat_section_rows, short_path,
};
use crate::{
    SheprdWindow,
    chat::{
        chats::ChatPane,
        rail_folds::{RailFolds, RailSection},
    },
    config::corners,
    fonts::StyledFont,
    i18n::fl,
    motion,
    notifications::safe_text,
    reviews::MergedFinding,
};
use std::time::Instant;

/// Which list a review row belongs to, naming its element ids.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    /// Open on the chat's own pull requests.
    Open,
    /// Resolved: dimmed, and a click opens its conversation.
    Resolved,
}

impl Group {
    const fn id(self) -> &'static str {
        match self {
            Self::Open => "chat-rail-review-issue",
            Self::Resolved => "chat-rail-review-resolved",
        }
    }
}
use gpui::{prelude::*, *};
use sheprd_review::Severity;

fn severity_color(severity: Severity, theme: &crate::config::Theme) -> u32 {
    let hues = Hues::of(theme);
    match severity {
        Severity::P0 => hues.red,
        Severity::P1 => hues.yellow,
        Severity::P2 => theme.ink(theme.palette[4]),
        Severity::Info => theme.muted,
    }
}

impl SheprdWindow {
    pub(super) fn render_chat_rail_reviews(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let (reviews, targets, key) = self.chat_reviews(chat)?;
        let has_content = reviews.has_content();
        // The pull request Review queues, never another one's cached review.
        let primary_pr = targets.first().map(|t| t.pr_number);
        if !has_content && !(reviews.signed_in() && primary_pr.is_some()) {
            return None;
        }
        let triggering = self.review_services.is_triggering(&key);
        let can_review = reviews.can_review();
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let small = self.chat_small_text();
        let meta_size = px((f32::from(small) - 1.).max(9.5));
        let pane_id = chat.target.pane_id.clone();
        let findings = &reviews.findings;
        let several = reviews.several();

        let has_p0_or_sec = findings
            .iter()
            .any(|m| m.finding.severity == Severity::P0 || m.finding.is_security());
        let has_p1 = findings.iter().any(|m| m.finding.severity == Severity::P1);
        // Failed reads must not pass for a clean review.
        let incomplete = reviews.incomplete();
        let badge_color = if has_p0_or_sec {
            rgb(hues.red)
        } else if has_p1 {
            rgb(hues.yellow)
        } else if findings.is_empty() && has_content && !incomplete {
            rgb(hues.green)
        } else {
            rgb(theme.muted)
        };
        // Leave room for the action and badge as the rail narrows or text grows.
        let compact = !incomplete
            && !findings.is_empty()
            && self.chat_rail_width.width(self.viewport_width) < 48. + 15. * f32::from(small);
        let (title, summary) = if compact {
            (fl!("reviews-rail-compact"), findings.len().to_string())
        } else {
            (fl!("reviews-rail-issues"), reviews.summary_label())
        };

        let rows = findings
            .iter()
            .take(ROWS)
            .enumerate()
            .map(|(index, merged)| {
                let row = Row {
                    group: Group::Open,
                    index,
                    several,
                    small,
                    meta_size,
                };
                self.render_dense_review_row(row, &pane_id, merged, cx)
            })
            .collect::<Vec<_>>();
        let now = motion::now();
        let resolved = self.render_review_fold(
            chat,
            Fold {
                group: Group::Resolved,
                label: fl!("reviews-rail-resolved", count = reviews.resolved.len()),
                open: chat.rail_folds.ended_is_open(RailSection::Reviews),
                shown: chat.rail_folds.ended_shown(RailSection::Reviews, now),
                toggle: |folds, now| folds.toggle_ended(RailSection::Reviews, now),
            },
            &reviews.resolved,
            (several, small, meta_size),
            cx,
        );
        // The open rows, the resolved fold's own row, and its rows while open,
        // so folding the section never clips them.
        let resolved_rows = if chat.rail_folds.ended_is_open(RailSection::Reviews) {
            chat_section_rows(reviews.resolved.len())
        } else {
            0.
        };
        let folds = usize::from(!reviews.resolved.is_empty()) as f32 + resolved_rows;
        let fix_all = (!incomplete && !findings.is_empty()).then(|| {
            let pane = pane_id.clone();
            let label = fl!("reviews-rail-fix-all");
            div()
                .id("chat-rail-review-fix-all")
                .debug_selector(|| "chat-rail-review-fix-all".into())
                .role(Role::Button)
                .aria_label(label.clone())
                .flex_none()
                .px(px(3.))
                .text_color(rgb(theme.primary()))
                .cursor_pointer()
                .hover(|el| el.underline())
                .child(label)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.draft_all_review_fixes(&pane, window, cx);
                }))
        });
        let full = (chat_section_rows(findings.len().max(1)) + folds) * (LINE + 14.) + 32.;

        let footer_text = reviews.footer_label(primary_pr);
        let refresh_pane = pane_id.clone();
        let trigger_pane = pane_id.clone();
        let trigger_label = if triggering {
            fl!("reviews-rail-triggering")
        } else {
            fl!("reviews-rail-trigger")
        };

        let footer = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .pt(px(4.))
            .child(chat_rail_divider(theme.active))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .child(div().flex_1().min_w_0().truncate().child(footer_text))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(8.))
                            .when(
                                primary_pr.is_some() && (can_review || triggering),
                                |actions| {
                                    actions.child(
                                        div()
                                            .id("chat-rail-review-trigger")
                                            .debug_selector(|| "chat-rail-review-trigger".into())
                                            .flex_none()
                                            .when(!triggering, |el| {
                                                el.cursor_pointer()
                                                    .text_color(rgb(theme.primary()))
                                                    .hover(|el| el.underline())
                                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                        cx.stop_propagation()
                                                    })
                                                    .on_click(cx.listener(
                                                        move |this, _: &ClickEvent, _, cx| {
                                                            cx.stop_propagation();
                                                            this.trigger_chat_review(
                                                                &trigger_pane,
                                                                cx,
                                                            );
                                                        },
                                                    ))
                                            })
                                            .when(triggering, |el| el.text_color(rgb(theme.muted)))
                                            .child(trigger_label),
                                    )
                                },
                            )
                            .child(
                                div()
                                    .id("chat-rail-review-refresh")
                                    .debug_selector(|| "chat-rail-review-refresh".into())
                                    .flex_none()
                                    .cursor_pointer()
                                    .text_color(rgb(theme.primary()))
                                    .hover(|el| el.underline())
                                    .child(fl!("reviews-rail-refresh"))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.refresh_chat_reviews(&refresh_pane, cx);
                                    })),
                            ),
                    ),
            );

        let body = div()
            .debug_selector(|| "chat-review-issues".into())
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(rows)
            .children((findings.len() > ROWS).then(|| {
                div()
                    .text_size(small)
                    .text_color(rgb(theme.muted))
                    .child(fl!("reviews-rail-more", count = findings.len() - ROWS))
            }))
            .children(resolved)
            .child(footer);

        Some(self.render_chat_rail_section(
            chat,
            RailSection::Reviews,
            Heading {
                badge_color,
                action: fix_all,
                below_header: None,
                full,
                step: None,
                summary,
                title,
            },
            body,
            cx,
        ))
    }

    /// The fold row naming the resolved `items`, with their rows under it
    /// while open, or nothing when there are none.
    fn render_review_fold(
        &self,
        chat: &ChatPane,
        fold: Fold,
        items: &[MergedFinding<'_>],
        (several, small, meta_size): (bool, Pixels, Pixels),
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if items.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let active = theme.active;
        let pane = chat.target.pane_id.clone();
        let Fold {
            group,
            label,
            open,
            shown,
            toggle,
        } = fold;
        let flip = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            if let Some(chat) = this.chats.pane_mut(&pane) {
                toggle(&mut chat.rail_folds, motion::now());
            }
            cx.notify();
        };
        let view = cx.entity().downgrade();
        let id = format!("{}-fold", group.id());
        let header = div()
            .id(SharedString::from(id.clone()))
            .debug_selector(move || id.clone());
        let header = crate::accessibility::expandable(header, open, view, flip.clone())
            .role(Role::Button)
            .px(px(6.))
            .py(px(2.))
            .rounded(px(corners::SMALL))
            .cursor_pointer()
            .hover(move |row| row.bg(rgb(active)))
            .flex()
            .items_center()
            .gap(px(5.))
            .text_size(small)
            .text_color(rgb(theme.muted))
            .child(super::super::disclosure::chevron(open, theme))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                flip(this, window, cx);
            }));
        let mut list = div().flex().flex_col().gap(px(4.)).child(header);
        if shown > 0. {
            let pane_id = chat.target.pane_id.clone();
            let rows = items.iter().take(ROWS).enumerate().map(|(index, merged)| {
                let row = Row {
                    group,
                    index,
                    several,
                    small,
                    meta_size,
                };
                self.render_dense_review_row(row, &pane_id, merged, cx)
            });
            let full = chat_section_rows(items.len()) * (LINE + 14.);
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .overflow_hidden()
                    .when(shown < 1., |fold| fold.max_h(px(full * shown)))
                    .opacity(shown)
                    .children(rows)
                    .children((items.len() > ROWS).then(|| {
                        div()
                            .px(px(6.))
                            .text_size(small)
                            .text_color(rgb(theme.muted))
                            .child(fl!("reviews-rail-more", count = items.len() - ROWS))
                    })),
            );
        }
        Some(list)
    }

    fn render_dense_review_row(
        &self,
        row: Row,
        pane_id: &str,
        merged: &MergedFinding<'_>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Row {
            group,
            index,
            several,
            small,
            meta_size,
        } = row;
        let resolved = group == Group::Resolved;
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let finding = merged.finding;
        let sev_color = severity_color(finding.severity, theme);
        let tags = several.then(|| merged.tags.join("+"));
        let sources = fl!("reviews-rail-sources", services = merged.names.join(", "));
        let (foreground, surface) = (theme.foreground, theme.surface);
        let p0_wash = finding.severity == Severity::P0 && !resolved;
        let location = finding.location().map(|loc| {
            let short = short_path(&loc);
            safe_text(short, 120)
        });
        let rule = finding.rule.as_deref().map(|r| safe_text(r, 48));
        let fix_pane = pane_id.to_owned();
        let fix_id = merged.qualified_id();
        let url = finding.url.clone();
        let source_id = SharedString::from(format!("{}-source-{index}", group.id()));

        div()
            .id(SharedString::from(format!("{}-{index}", group.id())))
            .debug_selector(move || format!("{}-{index}", group.id()))
            .when(resolved, |row| row.opacity(0.55))
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(6.))
            .py(px(5.))
            .rounded(px(corners::SMALL))
            .when(!resolved || url.is_some(), |row| row.cursor_pointer())
            .when(p0_wash, |row| row.bg(rgb(hues.red).opacity(0.10)))
            .hover(|row| row.bg(rgb(theme.active)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_size(small)
                    .child(chat_rail_badge(
                        finding.severity.badge(),
                        rgb(sev_color),
                        meta_size,
                    ))
                    .when(finding.is_security(), |row| {
                        row.child(
                            svg()
                                .flex_none()
                                .path("icons/shield.svg")
                                .size(px(10.))
                                .text_color(rgb(hues.red)),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(theme.foreground))
                            .child(safe_text(&finding.title, 200)),
                    )
                    .children(tags.map(|tags| {
                        div()
                            .id(source_id)
                            .flex_none()
                            .text_size(meta_size)
                            .text_color(rgb(theme.muted))
                            .child(tags)
                            .tooltip(move |_, cx| {
                                cx.new(|_| crate::menu::SettingsHint {
                                    text: sources.clone().into(),
                                    foreground,
                                    surface,
                                })
                                .into()
                            })
                    })),
            )
            .when(location.is_some() || rule.is_some(), |row| {
                row.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .text_size(meta_size)
                        .text_color(rgb(theme.muted))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_font(&self.config.terminal)
                                .children(location),
                        )
                        .children(rule.map(|r| div().flex_none().child(r))),
                )
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                // A resolved finding needs no fix: its conversation opens.
                if resolved {
                    if let Some(url) = &url {
                        cx.open_url(url);
                    }
                } else {
                    this.draft_review_fix_by_id(&fix_pane, &fix_id, cx);
                }
                cx.notify();
            }))
    }
}

/// Where a review row sits and how it is sized.
#[derive(Clone, Copy)]
struct Row {
    group: Group,
    index: usize,
    several: bool,
    small: Pixels,
    meta_size: Pixels,
}

/// The folded list under the open findings.
struct Fold {
    group: Group,
    label: String,
    open: bool,
    shown: f32,
    toggle: fn(&mut RailFolds, Instant),
}

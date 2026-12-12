//! The repositories automations run on, chosen once in the section's header:
//! a "Runs on" button naming them, and a checklist of every repository the
//! hosts know or have open. A ticked repository is registered with the host's
//! `herdr-automate`, which loads its scripts and sends personal scripts,
//! such as installed samples, through it; an unticked one is left alone.

mod targets;

use super::{Action, HostState, Machine};
use crate::{SheprdWindow, config::corners, i18n::fl, toggles};
use gpui::{prelude::*, *};
use targets::{RepoTarget, Targets};

/// The button's id and debug selector.
const BUTTON: &str = "automations-repos";
/// How many chosen repositories the button names before counting the rest.
const NAMED: usize = 2;
/// The tallest the checklist grows before it scrolls.
const LIST_MAX_HEIGHT: f32 = 420.;

/// One row of the checklist: a repository and whether automations run on it.
pub(super) struct Row {
    target: RepoTarget,
    /// The registered paths it stands for, which unticking removes: its own
    /// and any of its worktrees'. Ticked when there is one.
    registered: Vec<String>,
}

impl Row {
    /// What clicking it asks the host: to stop running on it when ticked,
    /// else to start.
    pub(super) fn action(&self) -> Action {
        if self.registered.is_empty() {
            Action::RepoAdd {
                path: self.target.repo.clone(),
            }
        } else {
            Action::RepoRemove {
                paths: self.registered.clone(),
            }
        }
    }

    #[cfg(test)]
    pub(super) fn name(&self) -> &str {
        self.target.name()
    }
}

impl SheprdWindow {
    /// The header's "Runs on" button, with its checklist while open.
    pub(super) fn automations_repos(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = &self.theme;
        let small = self.automation_small();
        let rows = self.automation_repo_rows();
        let chosen: Vec<&str> = rows
            .iter()
            .filter(|row| !row.registered.is_empty())
            .map(|row| row.target.name())
            .collect();
        let summary = match chosen.len() {
            0 => fl!("automations-repos-none"),
            count if count <= NAMED => chosen.join(", "),
            count => fl!(
                "automations-repos-more",
                names = chosen[..NAMED].join(", "),
                more = count - NAMED
            ),
        };
        let open = self.automations.repos_open;
        div()
            .id(BUTTON)
            .debug_selector(|| BUTTON.into())
            .relative()
            .flex_none()
            .max_w(px(360.))
            .px(px(10.))
            .h(px(24.))
            .flex()
            .items_center()
            .gap_1()
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .when(open, |button| button.bg(rgb(theme.active)))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(theme.active)))
            .text_size(small)
            .child(
                svg()
                    .path("icons/git-branch.svg")
                    .size(px(12.))
                    .flex_none()
                    .text_color(rgb(theme.subtext())),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("automations-repos-runs-on")),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(chosen.is_empty(), |text| {
                        text.text_color(rgb(theme.ink(theme.palette[3])))
                    })
                    .child(summary),
            )
            .child(
                svg()
                    .path("icons/chevron-down.svg")
                    .size(px(12.))
                    .flex_none()
                    .text_color(rgb(theme.subtext())),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| {
                    // The list's press-outside closes it before the click.
                    this.automations.repos_closing = open;
                }),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                let closing = std::mem::take(&mut this.automations.repos_closing);
                this.automations.repos_open = !closing && !this.automations.repos_open;
                cx.notify();
            }))
            .when(open, |button| {
                button.child(
                    div()
                        .absolute()
                        .right_0()
                        .top_full()
                        .mt(px(4.))
                        .size(px(1.))
                        .child(
                            deferred(
                                anchored()
                                    .anchor(Anchor::TopRight)
                                    .snap_to_window_with_margin(px(8.))
                                    .child(self.automation_repo_list(rows, cx)),
                            )
                            .with_priority(1),
                        ),
                )
            })
    }

    fn automation_repo_list(&self, rows: Vec<Row>, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = &self.theme;
        let small = self.automation_small();
        let many_hosts = rows
            .iter()
            .any(|row| row.target.machine != rows[0].target.machine);
        let mut list = div().flex().flex_col();
        if rows.is_empty() {
            list = list.child(
                div()
                    .px(px(8.))
                    .py(px(6.))
                    .text_color(rgb(theme.muted))
                    .child(fl!("automations-repos-empty")),
            );
        }
        let mut host: Option<&Machine> = None;
        for (index, row) in rows.iter().enumerate() {
            if many_hosts && host != Some(&row.target.machine) {
                host = Some(&row.target.machine);
                list = list.child(
                    div()
                        .px(px(8.))
                        .pt(px(if index == 0 { 2. } else { 8. }))
                        .pb(px(2.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(theme.subtext()))
                        .child(row.target.host_label.clone()),
                );
            }
            list = list.child(self.automation_repo_row(index, row, cx));
        }
        div()
            .id("automations-repos-list")
            .debug_selector(|| "automations-repos-list".into())
            .w(px(380.))
            .p(px(4.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .shadow_md()
            .occlude()
            .text_size(small)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.automations.repos_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .px(px(8.))
                    .pt(px(4.))
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("automations-repos-hint")),
            )
            .child(
                div()
                    .id("automations-repos-rows")
                    .max_h(px(LIST_MAX_HEIGHT))
                    .overflow_y_scroll()
                    .child(list),
            )
    }

    fn automation_repo_row(
        &self,
        index: usize,
        row: &Row,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let action = row.action();
        let host = self.automations.host(&row.target.machine);
        let doing = host.is_some_and(|host| host.doing(&action));
        let waiting = host.is_some_and(|host| host.busy.is_some() && !doing);
        // Shown as it will be at once, while the host writes it down.
        let checked = row.registered.is_empty() == doing;
        let machine = row.target.machine.clone();
        div()
            .id(("automations-repo", index))
            .debug_selector(move || format!("automations-repo-{index}"))
            .flex()
            .items_center()
            .gap_2()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(corners::SMALL))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(theme.active)))
            .when(waiting || doing, |row| row.opacity(0.6))
            .child(toggles::checkbox(theme, 14., checked))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(row.target.name().to_owned()),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_color(rgb(theme.muted))
                    .child(row.target.repo.clone()),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.automation_action(&machine, action.clone(), cx);
            }))
    }

    /// Every repository the hosts have registered or open, folded by
    /// repository, with what makes each one ticked.
    pub(super) fn automation_repo_rows(&self) -> Vec<Row> {
        self.automation_repo_targets()
            .into_iter()
            .map(|target| {
                let registered = self
                    .automations
                    .host(&target.machine)
                    .and_then(HostState::status)
                    .map(|status| {
                        status
                            .repos
                            .iter()
                            .filter(|repo| target.holds(repo))
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                Row { target, registered }
            })
            .collect()
    }

    fn automation_repo_targets(&self) -> Vec<RepoTarget> {
        let mut targets = Targets::default();
        for (index, endpoint) in self.endpoints.iter().enumerate() {
            let Some(machine) = Machine::of(&endpoint.connection.target) else {
                continue;
            };
            let Some(host) = self
                .automations
                .host(&machine)
                .filter(|host| host.status().is_some())
            else {
                continue;
            };
            let Some(snapshot) = self.endpoint_snapshot(index) else {
                continue;
            };
            for workspace in &snapshot.workspaces {
                if let Some((path, root)) = targets::workspace_checkout(workspace) {
                    targets.checkout(&machine, &host.label, path, root);
                }
            }
        }
        for host in &self.automations.hosts {
            let Some(status) = host.status() else {
                continue;
            };
            for repo in &status.repos {
                targets.repo(&host.machine, &host.label, repo);
            }
            for script in &status.scripts {
                if let Some(repo) = &script.repo {
                    targets.repo(&host.machine, &host.label, repo);
                }
            }
        }
        targets.finish()
    }

    /// How many repositories automations run on, across hosts.
    pub(super) fn automation_repo_count(&self) -> usize {
        self.automations
            .hosts
            .iter()
            .filter_map(HostState::status)
            .map(|status| status.repos.len())
            .sum()
    }
}

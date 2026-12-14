//! The Samples view in the Automations section: ready-to-use Luau scripts
//! showing what Sheprd automations can do, with inline script previews and
//! one-click installation as a personal script, which runs on every
//! repository chosen in the header once the user reviews and approves it.

use super::{Action, HostState, Machine};
use crate::{SheprdWindow, config::corners, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_automation::{
    report::{ScriptState, ScriptStatus},
    samples::{self, Sample},
};

struct LocalizedSample {
    name: String,
    category: String,
    schedule: String,
    description: String,
}

fn localized(sample: &Sample) -> LocalizedSample {
    match sample.id {
        "pr-gate" => LocalizedSample {
            name: fl!("automations-sample-pr-gate-name"),
            category: fl!("automations-sample-pr-gate-category"),
            schedule: fl!("automations-sample-pr-gate-schedule"),
            description: fl!("automations-sample-pr-gate-description"),
        },
        "approve-and-merge" => LocalizedSample {
            name: fl!("automations-sample-approve-and-merge-name"),
            category: fl!("automations-sample-approve-and-merge-category"),
            schedule: fl!("automations-sample-approve-and-merge-schedule"),
            description: fl!("automations-sample-approve-and-merge-description"),
        },
        "review-spaces" => LocalizedSample {
            name: fl!("automations-sample-review-spaces-name"),
            category: fl!("automations-sample-review-spaces-category"),
            schedule: fl!("automations-sample-review-spaces-schedule"),
            description: fl!("automations-sample-review-spaces-description"),
        },
        "pr-greptile-five" => LocalizedSample {
            name: fl!("automations-sample-pr-greptile-five-name"),
            category: fl!("automations-sample-pr-greptile-five-category"),
            schedule: fl!("automations-sample-pr-greptile-five-schedule"),
            description: fl!("automations-sample-pr-greptile-five-description"),
        },
        "pr-fix-ci" => LocalizedSample {
            name: fl!("automations-sample-pr-fix-ci-name"),
            category: fl!("automations-sample-pr-fix-ci-category"),
            schedule: fl!("automations-sample-pr-fix-ci-schedule"),
            description: fl!("automations-sample-pr-fix-ci-description"),
        },
        "triage-issues" => LocalizedSample {
            name: fl!("automations-sample-triage-issues-name"),
            category: fl!("automations-sample-triage-issues-category"),
            schedule: fl!("automations-sample-triage-issues-schedule"),
            description: fl!("automations-sample-triage-issues-description"),
        },
        "spare-quota-issues" => LocalizedSample {
            name: fl!("automations-sample-spare-quota-issues-name"),
            category: fl!("automations-sample-spare-quota-issues-category"),
            schedule: fl!("automations-sample-spare-quota-issues-schedule"),
            description: fl!("automations-sample-spare-quota-issues-description"),
        },
        "nightly-ci" => LocalizedSample {
            name: fl!("automations-sample-nightly-ci-name"),
            category: fl!("automations-sample-nightly-ci-category"),
            schedule: fl!("automations-sample-nightly-ci-schedule"),
            description: fl!("automations-sample-nightly-ci-description"),
        },
        "security-check" => LocalizedSample {
            name: fl!("automations-sample-security-check-name"),
            category: fl!("automations-sample-security-check-category"),
            schedule: fl!("automations-sample-security-check-schedule"),
            description: fl!("automations-sample-security-check-description"),
        },
        "local-review" => LocalizedSample {
            name: fl!("automations-sample-local-review-name"),
            category: fl!("automations-sample-local-review-category"),
            schedule: fl!("automations-sample-local-review-schedule"),
            description: fl!("automations-sample-local-review-description"),
        },
        _ => LocalizedSample {
            name: sample.name.to_owned(),
            category: sample.category.to_owned(),
            schedule: sample.schedule.to_owned(),
            description: sample.description.to_owned(),
        },
    }
}

impl SheprdWindow {
    pub(super) fn automations_samples(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let small = self.automation_small();
        let hosts = self.sample_hosts();
        let mut body = div()
            .debug_selector(|| "automations-samples".into())
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("automations-samples-intro")),
            );
        if self.automation_repo_count() == 0 {
            body = body.child(
                div()
                    .debug_selector(|| "automations-samples-no-repo".into())
                    .px_3()
                    .py_2()
                    .rounded(px(corners::PANEL))
                    .bg(rgb(theme.surface))
                    .text_size(small)
                    .text_color(rgb(theme.muted))
                    .child(fl!("automations-samples-no-repo")),
            );
        }
        for (index, sample) in samples::ALL.iter().enumerate() {
            body = body.child(self.sample_card(index, sample, &hosts, cx));
        }
        body
    }

    /// The hosts samples are added to: every one that runs automations on
    /// a chosen repository, so each gets its own copy; with none chosen, this
    /// computer, or else the first host that answered. With personal scripts
    /// synced, only this computer: sync copies it to the others, and a copy
    /// added there as well would load, and run, twice.
    pub(super) fn sample_hosts(&self) -> Vec<&HostState> {
        let ready = || {
            self.automations
                .hosts
                .iter()
                .filter(|host| host.status().is_some())
        };
        if self.config.automations.sync_personal
            && let Some(local) = ready().find(|host| host.machine.is_local())
        {
            return vec![local];
        }
        let chosen: Vec<&HostState> = ready()
            .filter(|host| host.status().is_some_and(|status| !status.repos.is_empty()))
            .collect();
        if !chosen.is_empty() {
            return chosen;
        }
        ready()
            .find(|host| host.machine.is_local())
            .or_else(|| ready().next())
            .into_iter()
            .collect()
    }

    fn sample_card(
        &self,
        index: usize,
        sample: &'static Sample,
        hosts: &[&HostState],
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.automation_small();
        let copy = localized(sample);
        let expanded = self.automations.sample_expanded == Some(sample.id);
        let installed: Vec<(&HostState, &ScriptStatus)> = hosts
            .iter()
            .filter_map(|host| Some((*host, installed_sample_script(host, sample.filename)?)))
            .collect();
        let missing: Vec<Machine> = hosts
            .iter()
            .filter(|host| installed_sample_script(host, sample.filename).is_none())
            .map(|host| host.machine.clone())
            .collect();
        let action = Action::InstallSample {
            id: sample.id.to_owned(),
            repo: None,
        };

        let mut header = div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(copy.name))
            .child(self.automation_chip(copy.category, theme.subtext()))
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.muted))
                    .child(copy.schedule),
            )
            .child(div().flex_1())
            .child(
                self.automation_button(
                    format!("automations-sample-toggle-{index}"),
                    "icons/terminal.svg",
                    if expanded {
                        fl!("automations-sample-hide-script")
                    } else {
                        fl!("automations-sample-show-script")
                    },
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.automations.sample_expanded == Some(sample.id) {
                        this.automations.sample_expanded = None;
                    } else {
                        this.automations.sample_expanded = Some(sample.id);
                    }
                    cx.notify();
                })),
            );

        let waiting = installed
            .iter()
            .find(|(_, script)| script.state == ScriptState::AwaitingApproval);
        if !missing.is_empty() {
            header = header.child(self.sample_add_button(index, &missing, action, cx));
        } else if let Some((host, script)) = waiting {
            let machine = host.machine.clone();
            let path = script.path.clone();
            header = header.child(
                self.automation_button(
                    format!("automations-sample-review-{index}"),
                    "icons/check.svg",
                    fl!("automations-review-approve"),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.review_automation(&machine, &path, window, cx);
                })),
            );
        } else if !installed.is_empty() {
            header = header.child(
                self.automation_chip(fl!("automations-sample-added"), theme.ink(theme.palette[2]))
                    .debug_selector(move || format!("automations-sample-added-{index}")),
            );
        }

        let sample_id = sample.id;
        let mut card = div()
            .debug_selector(move || sample_id.to_owned())
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(px(corners::PANEL))
            .bg(rgb(theme.surface))
            .child(header)
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .child(copy.description),
            );

        if expanded {
            card = card.child(
                div()
                    .border_t_1()
                    .border_color(rgb(theme.active))
                    .pt_2()
                    .child(self.automation_plan(sample.source, "automations-sample-source")),
            );
        }
        card
    }

    /// Adds the sample on every host in `missing`, saying so while any does.
    fn sample_add_button(
        &self,
        index: usize,
        missing: &[Machine],
        action: Action,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let hosts: Vec<&HostState> = missing
            .iter()
            .filter_map(|machine| self.automations.host(machine))
            .collect();
        let doing = hosts.iter().any(|host| host.doing(&action));
        let busy = hosts.iter().any(|host| host.busy.is_some());
        let label = if doing {
            action.doing()
        } else {
            fl!("automations-sample-add")
        };
        let machines = missing.to_vec();
        self.automation_button(
            format!("automations-sample-add-{index}"),
            "icons/plus.svg",
            label,
        )
        .when(busy && !doing, |button| button.opacity(0.5))
        .on_click(cx.listener(move |this, _, _, cx| {
            for machine in &machines {
                this.automation_action(machine, action.clone(), cx);
            }
        }))
    }
}

/// The sample's script on `host`: a personal script of that file name,
/// written by hand or synced. A copy added to one repository before samples
/// became personal runs only there, and sync does not copy it, so it does
/// not count: Add still offers the copy that runs on every chosen one.
fn installed_sample_script<'a>(host: &'a HostState, filename: &str) -> Option<&'a ScriptStatus> {
    host.status()?.scripts.iter().find(|script| {
        script.repo.is_none()
            && std::path::Path::new(&script.path)
                .file_name()
                .and_then(|name| name.to_str())
                == Some(filename)
    })
}

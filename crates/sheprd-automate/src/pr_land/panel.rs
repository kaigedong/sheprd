//! The panel `pr_land` keeps in the right sidebar of the pull request's
//! chats: what passed, what it waits for, and how it ended.

use super::decide::{Mark, Row};
use crate::{
    rail_progress::{AUTO_PROGRESS_PREFIX, clean_label},
    steps::StepContext,
};
use sheprd_chat_protocol::{
    RailBadge, RailCheckItem, RailComponent, RailPanel, RailSource, RailTone, WorktreeRailPanel,
    worktree_rail::{remove_in, resolve_worktree_root, upsert_in},
};
use std::path::{Path, PathBuf};

/// The panel that says how the last one ended, replaced by the next.
const ENDED: &str = "pr-land";

pub struct Panel<'a> {
    context: &'a StepContext<'a>,
    /// Where panels are kept, and the worktree whose chats show this one.
    place: Option<(&'a Path, PathBuf)>,
    number: u64,
    rows: Vec<Row>,
}

impl<'a> Panel<'a> {
    /// In the chats of `checkout`, the agent's, or else of the run's worktree.
    pub fn new(context: &'a StepContext<'a>, checkout: Option<&Path>, number: u64) -> Self {
        // Best effort, as every panel: a run goes on without one.
        let place = context.paths.worktree_rail.as_deref().and_then(|base| {
            let dir = checkout.or(context.worktree_cwd)?;
            Some((base, resolve_worktree_root(dir)))
        });
        let panel = Self {
            context,
            place,
            number,
            rows: Vec::new(),
        };
        panel.remove(ENDED);
        panel
    }

    pub fn show(&mut self, rows: &[Row], rounds: u32, line: &str) {
        self.rows = rows.to_vec();
        let badge = match rounds {
            0 => "watching".to_owned(),
            1 => "1 fix".to_owned(),
            rounds => format!("{rounds} fixes"),
        };
        // Named as the runner names its own, so one a killed daemon left
        // behind is cleaned up with them.
        let id = format!("{AUTO_PROGRESS_PREFIX}{}", self.context.run);
        self.publish(&id, true, badge, RailTone::Accent, line);
    }

    pub fn finish(&mut self, merged: bool, line: &str) {
        self.remove(&format!("{AUTO_PROGRESS_PREFIX}{}", self.context.run));
        let (badge, tone) = if merged {
            for row in &mut self.rows {
                row.mark = Mark::Done;
                row.detail = None;
            }
            ("merged", RailTone::Success)
        } else {
            ("needs you", RailTone::Warning)
        };
        self.publish(ENDED, false, badge.to_owned(), tone, line);
    }

    fn publish(&self, id: &str, pinned: bool, badge: String, tone: RailTone, line: &str) {
        let Some((base, root)) = &self.place else {
            return;
        };
        let mut body = vec![RailComponent::Callout {
            tone,
            title: None,
            text: clean_label(line, "-"),
        }];
        if !self.rows.is_empty() {
            body.push(RailComponent::Checklist {
                id: Some("checks".to_owned()),
                items: self.rows.iter().enumerate().map(item).collect(),
            });
        }
        let entry = WorktreeRailPanel {
            panel: RailPanel {
                id: id.to_owned(),
                title: format!("Approve & merge #{}", self.number),
                icon: None,
                badge: Some(RailBadge { text: badge, tone }),
                pinned,
                below_header: None,
                body,
            },
            source: RailSource::Automation,
            owner: Some(clean_label(self.context.script_name, "automation")),
            run_id: Some(self.context.run),
            updated_at: Some((self.context.now)()),
        };
        let _ = upsert_in(base, root, &entry);
    }

    fn remove(&self, id: &str) {
        if let Some((base, root)) = &self.place {
            let _ = remove_in(base, root, id);
        }
    }
}

fn item((index, row): (usize, &Row)) -> RailCheckItem {
    let badge = |text: &str, tone| {
        Some(RailBadge {
            text: text.to_owned(),
            tone,
        })
    };
    RailCheckItem {
        id: format!("check-{index}"),
        label: row.label.to_owned(),
        detail: row.detail.as_deref().map(|detail| clean_label(detail, "-")),
        checked: row.mark == Mark::Done,
        interactive: false,
        badge: match row.mark {
            Mark::Done => None,
            Mark::Waiting => badge("waiting", RailTone::Accent),
            Mark::Failed => badge("to fix", RailTone::Danger),
        },
    }
}

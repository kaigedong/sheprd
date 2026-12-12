//! The daemon's side of `sheprd.on_commit`: every few seconds, the head of
//! each open space for each active commit trigger, and a run when one settles.

use super::Daemon;
use crate::{
    commits::{self, POLL_SECONDS, Verdict},
    spaces,
};
use sheprd_automation::{
    CommitEvent, Schedule,
    report::{CommitRange, InputKind, ItemRef, Reason, RunInput},
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

/// One active commit trigger.
struct Wanted {
    path: String,
    index: usize,
    on: CommitEvent,
    debounce: u64,
    repo: Option<PathBuf>,
}

impl Daemon<'_> {
    /// Starts the commit triggers whose space settled on a new commit.
    pub(super) fn watch_commits(&mut self, paused_all: bool, now: i64) {
        if now < self.next_commit_poll {
            return;
        }
        self.next_commit_poll = now + POLL_SECONDS;
        let wanted = self.commit_triggers(paused_all);
        if wanted.is_empty() {
            self.commit_watch = commits::Watch::default();
            return;
        }
        // Listing spaces asks Herdr; once per repository and poll.
        let mut open: HashMap<Option<PathBuf>, Vec<String>> = HashMap::new();
        let registered = crate::runner::candidate_repos(&self.store, None);
        let mut watched = HashSet::new();
        for trigger in &wanted {
            let dirs =
                open.entry(trigger.repo.clone()).or_insert_with(|| {
                    match spaces::open_spaces(&self.drive, trigger.repo.as_deref(), &registered) {
                        Ok(found) => found
                            .into_iter()
                            .map(|space| space.path)
                            .filter(|path| !path.is_empty())
                            .collect(),
                        Err(error) => {
                            self.log
                                .warn(format!("on_commit: could not list the spaces: {error}"));
                            Vec::new()
                        }
                    }
                });
            let mut checkouts = HashSet::new();
            for dir in dirs.iter() {
                let Some((checkout, sha)) = commits::tip(Path::new(dir), trigger.on) else {
                    continue;
                };
                if !checkouts.insert(checkout.clone()) {
                    continue;
                }
                watched.insert((trigger.path.clone(), trigger.index, checkout.clone()));
                let fired = self
                    .store
                    .fired_commit(&trigger.path, trigger.index, &checkout)
                    .ok()
                    .flatten();
                let verdict = self.commit_watch.observe(
                    &trigger.path,
                    trigger.index,
                    &checkout,
                    &sha,
                    fired.as_deref(),
                    trigger.debounce,
                    now,
                );
                // A run of the script still going keeps the commit waiting:
                // it stays settled and fires on a later poll.
                if verdict != Verdict::Fire || self.live.contains_key(&trigger.path) {
                    continue;
                }
                let since = self
                    .store
                    .reviewed_commit(&trigger.path, trigger.index, &checkout)
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                let mut input = RunInput::new(
                    InputKind::Space,
                    vec![ItemRef::Space {
                        id: None,
                        path: Some(checkout.clone()),
                        name: None,
                    }],
                );
                input.commit = Some(Box::new(CommitRange {
                    head: sha.clone(),
                    since,
                }));
                self.start(
                    &trigger.path,
                    trigger.index,
                    Reason::Commit,
                    None,
                    Some(input),
                );
                if self.live.contains_key(&trigger.path)
                    && let Err(error) = self.store.record_fired_commit(
                        &trigger.path,
                        trigger.index,
                        &checkout,
                        &sha,
                        now,
                    )
                {
                    self.log
                        .warn(format!("on_commit: could not record {sha}: {error}"));
                }
            }
        }
        self.commit_watch.retain(|path, index, space| {
            watched.contains(&(path.to_owned(), index, space.to_owned()))
        });
    }

    /// The commit triggers of approved, active scripts.
    fn commit_triggers(&self, paused_all: bool) -> Vec<Wanted> {
        if paused_all {
            return Vec::new();
        }
        let mut wanted = Vec::new();
        for (path, script) in &self.loaded {
            let has_commit = script
                .plan
                .triggers
                .iter()
                .any(|trigger| matches!(trigger.schedule, Schedule::Commit { .. }));
            if !has_commit {
                continue;
            }
            let approved = self.store.approved_hash(path).ok().flatten().as_deref()
                == Some(script.fingerprint.hash.as_str());
            let active = self
                .store
                .switch(path)
                .is_ok_and(|switch| !switch.paused && !switch.disabled);
            if !approved || !active {
                continue;
            }
            for (index, trigger) in script.plan.triggers.iter().enumerate() {
                if let Schedule::Commit { on, debounce } = trigger.schedule {
                    wanted.push(Wanted {
                        path: path.clone(),
                        index,
                        on,
                        debounce,
                        repo: script.repo.clone(),
                    });
                }
            }
        }
        wanted
    }
}

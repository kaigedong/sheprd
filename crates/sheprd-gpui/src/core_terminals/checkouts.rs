//! Host-local Git identities for kept workspaces and missing or stale
//! Herdr 1 metadata. A worker refreshes one batch at a time as branches
//! change and checkouts move under running shells.

mod cache;
mod lookup;
mod renamed;

pub(crate) use cache::CachedCheckouts;

use crate::session_model::FolderCheckout;
use cache::{CachedCheckout, PersistedCheckout};
use lookup::Lookup;
use sheprd_client::protocol::ClientShellSnapshot;
use sheprd_vcs::git::Identity;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// How often the folders are asked again.
const REFRESH: Duration = Duration::from_secs(10);
/// How long one folder's answer may take.
const DEADLINE: Duration = Duration::from_secs(5);
/// Bounded worker threads for parallel checkout probes across many worktrees.
const MAX_PROBE_WORKERS: usize = 4;

struct Answer {
    cwd: String,
    identity: Lookup,
    upstream: Option<(usize, usize)>,
}

struct Answers {
    recovered: HashMap<String, FolderCheckout>,
    folders: Vec<Answer>,
    home: Option<String>,
}

struct SaveOutcome {
    updates: Vec<(String, CachedCheckout)>,
    removed: Vec<String>,
    saved_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// What the folders last answered, and the batch being asked.
#[derive(Default)]
pub(super) struct Checkouts {
    recovered: HashMap<String, FolderCheckout>,
    known: HashMap<String, Option<Identity>>,
    home: Option<String>,
    upstream: HashMap<String, (usize, usize)>,
    /// Entries confirmed on disk in `cache.sqlite3`, tracked independently from
    /// `known` so failed writes are retried and closed worktrees are pruned.
    persisted: HashMap<String, PersistedCheckout>,
    asking: Option<mpsc::Receiver<Answers>>,
    saving: Option<mpsc::Receiver<SaveOutcome>>,
    asked: Option<Instant>,
    cache: Option<PathBuf>,
}

impl Checkouts {
    /// Seeds `known` and `upstream` from the SQLite cache so the first frame
    /// shows every worktree's branch and repository group immediately while
    /// `asked: None` ensures a background refresh still runs on the first poll.
    pub(super) fn from_cached(
        cached: &CachedCheckouts,
        target: &sheprd_client::ConnectTarget,
    ) -> Self {
        let seeded = cached.entries_for(target);
        Self {
            known: seeded.known,
            upstream: seeded.upstream,
            persisted: seeded.persisted,
            cache: cached.path(),
            ..Self::default()
        }
    }

    fn drain_saving(&mut self) {
        let Some(saving) = &self.saving else {
            return;
        };
        match saving.try_recv() {
            Ok(outcome) => {
                if let Some(saved_at) = outcome.saved_at {
                    for (cwd, checkout) in outcome.updates {
                        self.persisted
                            .insert(cwd, PersistedCheckout { checkout, saved_at });
                    }
                    for cwd in outcome.removed {
                        self.persisted.remove(&cwd);
                    }
                }
                self.saving = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.saving = None,
        }
    }

    /// What `cwd` last answered: `None` while it has not, or when it is no
    /// Git checkout.
    pub(super) fn get(&self, cwd: &str) -> Option<&Identity> {
        self.known.get(cwd)?.as_ref()
    }

    /// Recovery is for grouping only. Never persist it as a successful Git
    /// probe or use it to launch commands in a broken checkout.
    pub(super) fn group(&self, cwd: &str) -> Option<FolderCheckout> {
        if let Some(answer) = self.recovered.get(cwd) {
            return Some(answer.clone());
        }
        let tree = self.get(cwd)?;
        Some(FolderCheckout {
            replaces: None,
            tree: sheprd_session::Worktree {
                key: tree.key.clone(),
                label: tree.label.clone(),
                linked: tree.linked,
            },
        })
    }

    /// Whether Git answered for `cwd`, a checkout or none: until then a
    /// name read from the folder alone may not be the one it ends with.
    pub(super) fn answered(&self, cwd: &str) -> bool {
        self.known.contains_key(cwd)
    }

    pub(super) fn home(&self) -> Option<&str> {
        self.home.as_deref()
    }

    pub(super) fn upstream(&self, cwd: &str) -> Option<(usize, usize)> {
        self.upstream.get(cwd).copied()
    }

    #[cfg(test)]
    pub(super) fn poll(&mut self, folders: Vec<String>, now: Instant) -> bool {
        self.poll_on(folders, now, sheprd_client::ConnectTarget::Local, None)
    }

    /// Takes a finished batch and starts the next one when `folders` holds
    /// one never asked or the last answers are old. Whether answers changed.
    pub(super) fn poll_on(
        &mut self,
        folders: Vec<String>,
        now: Instant,
        target: sheprd_client::ConnectTarget,
        snapshot: Option<std::sync::Arc<ClientShellSnapshot>>,
    ) -> bool {
        self.drain_saving();
        let mut changed = false;
        if let Some(asking) = &self.asking {
            match asking.try_recv() {
                Ok(answers) => {
                    changed |= self.recovered != answers.recovered;
                    self.recovered = answers.recovered;
                    if let Some(home) = answers.home {
                        changed |= self.home.as_ref() != Some(&home);
                        self.home = Some(home);
                    }
                    for Answer {
                        cwd,
                        identity,
                        upstream,
                    } in answers.folders
                    {
                        let identity = match identity {
                            Lookup::Ready(identity) => identity,
                            Lookup::Unavailable => {
                                // Remember the attempt to retain the normal retry interval,
                                // but never replace a previous successful answer.
                                self.known.entry(cwd).or_insert(None);
                                continue;
                            }
                        };
                        changed |= self.upstream.get(&cwd).copied() != upstream;
                        if let Some(counts) = upstream {
                            self.upstream.insert(cwd.clone(), counts);
                        } else {
                            self.upstream.remove(&cwd);
                        }
                        changed |= self.known.get(&cwd) != Some(&identity);
                        self.known.insert(cwd, identity);
                    }
                    self.asking = None;
                }
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => self.asking = None,
            }
        }
        let before = self.known.len();
        self.recovered.retain(|cwd, _| folders.contains(cwd));
        self.known.retain(|cwd, _| folders.contains(cwd));
        self.upstream.retain(|cwd, _| folders.contains(cwd));
        changed |= self.known.len() != before;
        let unasked = folders.iter().any(|cwd| !self.known.contains_key(cwd));
        let stale = self.asked.is_none_or(|asked| now >= asked + REFRESH);
        if folders.is_empty() || !(unasked || stale) {
            return changed;
        }
        let home = self.home.clone();
        // Avoid piling up concurrent SQLite writers if an earlier save is still running;
        // `self.persisted` only advances on confirmed saves, so the next refresh retries.
        let save_plan = if let Some(path) = self.cache.clone().filter(|_| self.saving.is_none()) {
            let removed: Vec<String> = self
                .persisted
                .keys()
                .filter(|cwd| !folders.contains(*cwd))
                .cloned()
                .collect();
            let (save_send, save_recv) = mpsc::sync_channel(1);
            Some((path, self.persisted.clone(), removed, save_send, save_recv))
        } else {
            None
        };
        let (save_job, save_recv) = match save_plan {
            Some((path, persisted, removed, save_send, save_recv)) => {
                (Some((path, persisted, removed, save_send)), Some(save_recv))
            }
            None => (None, None),
        };
        let (send, receive) = mpsc::sync_channel(1);
        let started = std::thread::Builder::new()
            .name("herdr-core-checkouts".into())
            .spawn(move || {
                let home = home.or_else(|| home_on(&target));
                let folders = probe_folders(&target, folders);
                let recovered = renamed::resolve(&target, &folders, snapshot.as_deref());
                let now_utc = chrono::Utc::now();
                let updates: Vec<(String, CachedCheckout)> =
                    if let Some((_, persisted, _, _)) = &save_job {
                        folders
                            .iter()
                            .filter_map(|answer| {
                                let Lookup::Ready(identity) = &answer.identity else {
                                    return None;
                                };
                                let current =
                                    CachedCheckout::from_parts(identity.as_ref(), answer.upstream);
                                let unchanged = persisted.get(&answer.cwd).is_some_and(|saved| {
                                    saved.is_fresh_at(now_utc) && saved.checkout == current
                                });
                                (!unchanged).then(|| (answer.cwd.clone(), current))
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                // Deliver live branch and upstream updates to the UI before touching SQLite
                // so cache lock contention never delays branch updates.
                let _ = send.send(Answers {
                    folders,
                    home,
                    recovered,
                });
                if let Some((path, _, removed, save_send)) = save_job
                    && (!updates.is_empty() || !removed.is_empty())
                {
                    let saved_at = cache::sync_batch(&path, &target, &updates, &removed);
                    let _ = save_send.send(SaveOutcome {
                        updates,
                        removed,
                        saved_at,
                    });
                }
            });
        match started {
            Ok(_) => {
                self.asking = Some(receive);
                if let Some(save_recv) = save_recv {
                    self.saving = Some(save_recv);
                }
            }
            Err(error) => tracing::warn!(%error, "Could not start a checkout worker"),
        }
        self.asked = Some(now);
        changed
    }

    #[cfg(test)]
    pub(crate) fn seed(&mut self, cwd: &str, identity: Option<Identity>) {
        // An older real worker must not overwrite the fixture's answer.
        self.asking = None;
        self.known.insert(cwd.to_owned(), identity);
        self.asked = Some(Instant::now());
    }
}

fn probe_one(target: &sheprd_client::ConnectTarget, cwd: String) -> Answer {
    let deadline = Instant::now() + DEADLINE;
    let identity = lookup::read(target, &cwd, deadline);
    let upstream = if matches!(&identity, Lookup::Ready(Some(_))) && !target.is_remote() {
        sheprd_vcs::git::upstream::read(&cwd, deadline, &|| false)
            .ok()
            .flatten()
    } else {
        None
    };
    Answer {
        cwd,
        identity,
        upstream,
    }
}

fn probe_folders(target: &sheprd_client::ConnectTarget, folders: Vec<String>) -> Vec<Answer> {
    if folders.len() <= 1 {
        return folders
            .into_iter()
            .map(|cwd| probe_one(target, cwd))
            .collect();
    }
    let workers = folders.len().min(MAX_PROBE_WORKERS);
    let next = AtomicUsize::new(0);
    let mut results = Vec::with_capacity(folders.len());
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            let folders = &folders;
            let next = &next;
            handles.push(scope.spawn(move || {
                let mut local = Vec::new();
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(cwd) = folders.get(index) else {
                        break;
                    };
                    local.push((index, probe_one(target, cwd.clone())));
                }
                local
            }));
        }
        let mut indexed = Vec::with_capacity(folders.len());
        for handle in handles {
            if let Ok(part) = handle.join() {
                indexed.extend(part);
            }
        }
        indexed.sort_unstable_by_key(|(index, _)| *index);
        results.extend(indexed.into_iter().map(|(_, answer)| answer));
    });
    results
}

/// Runs only on the checkout worker. A remote home is read on that host,
/// never inferred from a path or borrowed from the desktop environment.
fn home_on(target: &sheprd_client::ConnectTarget) -> Option<String> {
    if !target.is_remote() {
        return sheprd_client::local_path::home_dir()
            .map(|home| home.to_string_lossy().into_owned());
    }
    let host = sheprd_remote::teleport::Host::new(target).ok()?;
    let output = host
        .exec(
            "sh",
            &["-c", "printf '%s' \"$HOME\""],
            DEADLINE,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .ok()?;
    String::from_utf8(output)
        .ok()
        .filter(|home| home.starts_with('/') && !home.chars().any(char::is_control))
}

impl super::CoreTerminals {
    /// Whether `cwd` on `scope`'s host is known to be a linked Git worktree.
    pub(crate) fn is_linked_worktree(&self, scope: &crate::browser::Scope, cwd: &str) -> bool {
        let checkouts = if scope.is_local() {
            Some(&self.checkouts)
        } else {
            self.remote.get(scope).map(|remote| &remote.checkouts)
        };
        checkouts
            .and_then(|checkouts| checkouts.get(cwd))
            .is_some_and(|checkout| checkout.linked)
    }
}

#[cfg(test)]
impl super::CoreTerminals {
    pub(crate) fn seed_remote_checkout_for_test(
        &mut self,
        scope: &crate::browser::Scope,
        cwd: &str,
        identity: Option<Identity>,
    ) {
        if let Some(remote) = self.remote.get_mut(scope) {
            remote.checkouts.seed(cwd, identity);
        }
    }

    /// Answers for `cwd` as Git would, for tests outside this module.
    pub(crate) fn seed_checkout(&mut self, cwd: &str, identity: Option<Identity>) {
        self.checkouts.seed(cwd, identity);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

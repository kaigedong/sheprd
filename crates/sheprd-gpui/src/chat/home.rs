//! Empty local chats share recent sessions across worktrees. Branch and
//! handoff belong to a particular checkout, even within the same project.

use super::{
    chats::{ChatInput, ChatPane},
    resume::{self, Resumable},
};
use crate::SheprdWindow;
use gpui::Context;
use sheprd_chat_protocol::Status;
use sheprd_memory::{Checkout, Kind, Memory, Scope};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

mod launch;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Place {
    pub(super) host: Option<(String, sheprd_client::ConnectTarget)>,
    pub(super) worktree: bool,
}

impl ChatPane {
    pub(super) fn shows_home(&self) -> bool {
        let transcript = self.session.transcript();
        self.target.is_local()
            && self.session.synced()
            && self.input() == ChatInput::Composer
            && transcript.status == Status::Idle
            && transcript.entries.is_empty()
            && transcript.queued.is_empty()
            && transcript.turn.is_none()
            && !transcript.truncated
    }
}

pub(super) struct Project {
    pub(super) common: PathBuf,
    pub(super) label: String,
    pub(super) branch: Option<String>,
    pub(super) handoff: Option<(i64, String)>,
}

fn project(dir: &Path) -> Option<Project> {
    let checkout = Checkout::find(dir).ok()?;
    let branch = checkout.branch();
    let common = checkout.common_dir;
    let label = crate::memory::io::repo_label(&common, dir);
    let handoff = sheprd_memory::path(&common).and_then(|path| handoff(&path, branch.as_deref()));
    Some(Project {
        common,
        label,
        branch,
        handoff,
    })
}

fn handoff(path: &Path, branch: Option<&str>) -> Option<(i64, String)> {
    let memory = Memory::open_read_only(path).ok()??;
    memory
        .list(Scope::Here { branch }, sheprd_memory::MAX_LIMIT)
        .ok()?
        .into_iter()
        .filter(|entry| entry.kind == Kind::Handoff)
        .max_by_key(|entry| (entry.branch.is_some(), entry.updated, entry.id))
        .map(|entry| (entry.id, entry.text))
}

#[derive(Default)]
pub(super) struct Cache {
    jobs: Vec<launch::Job>,
    checkouts: HashMap<PathBuf, Read<Option<Project>>>,
    recent: HashMap<PathBuf, Read<Vec<Resumable>>>,
}

struct Read<T> {
    updated: Option<Instant>,
    value: T,
}

impl<T> Read<T> {
    fn fresh_or_pending(&self) -> bool {
        self.updated
            .is_none_or(|at| at.elapsed() < Duration::from_secs(60))
    }
}

// Keep the previous answer while refreshing. In-flight keys cannot be
// evicted, so a late answer never replaces a newer one.
fn begin<T: Default>(cache: &mut HashMap<PathBuf, Read<T>>, key: &Path) -> bool {
    if let Some(read) = cache.get_mut(key) {
        if read.fresh_or_pending() {
            return false;
        }
        read.updated = None;
    } else {
        if cache.len() >= 16 {
            let oldest = cache
                .iter()
                .filter_map(|(path, read)| Some((read.updated?, path)))
                .min();
            let Some((_, path)) = oldest else {
                return false;
            };
            cache.remove(&path.clone());
        }
        cache.insert(
            key.to_owned(),
            Read {
                updated: None,
                value: T::default(),
            },
        );
    }
    true
}

impl SheprdWindow {
    pub(in crate::chat) fn home_project(&self, chat: &ChatPane) -> Option<&Project> {
        let dir = self.pane_folder(&chat.target.pane_id)?;
        self.chats.home.checkouts.get(&dir)?.value.as_ref()
    }

    pub(in crate::chat) fn home_recent(&self, project: &Project) -> &[Resumable] {
        self.chats
            .home
            .recent
            .get(&project.common)
            .map_or(&[], |read| &read.value)
    }

    pub(crate) fn poll_chat_home(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if !self.chats.pane(pane_id).is_some_and(ChatPane::shows_home) {
            return;
        }
        let Some(dir) = self.pane_folder(pane_id) else {
            return;
        };
        if begin(&mut self.chats.home.checkouts, &dir) {
            let folder = dir.clone();
            let load = cx
                .background_executor()
                .spawn(async move { project(&folder) });
            cx.spawn(async move |this, cx| {
                let value = load.await;
                let _ = this.update(cx, |this, cx| {
                    this.chats.home.checkouts.insert(
                        dir,
                        Read {
                            updated: Some(Instant::now()),
                            value,
                        },
                    );
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        let Some(repo) = self
            .chats
            .home
            .checkouts
            .get(&dir)
            .and_then(|read| read.value.as_ref())
        else {
            return;
        };
        if self
            .chats
            .home
            .recent
            .get(&repo.common)
            .is_some_and(Read::fresh_or_pending)
            || !self.can_resume_chat()
        {
            return;
        }
        let common = repo.common.clone();
        let Some(pool) = resume::traces_pool(cx) else {
            return;
        };
        if !begin(&mut self.chats.home.recent, &common) {
            return;
        }
        let load = cx.background_executor().spawn(async move {
            let mut rows = resume::lookup(&pool, &resume::Scope::Project(dir)).unwrap_or_default();
            rows.retain(|row| row.messages > 0);
            rows.truncate(4); // Three rows and room to skip this chat.
            rows
        });
        cx.spawn(async move |this, cx| {
            let value = load.await;
            let _ = this.update(cx, |this, cx| {
                this.chats.home.recent.insert(
                    common,
                    Read {
                        updated: Some(Instant::now()),
                        value,
                    },
                );
                cx.notify();
            });
        })
        .detach();
    }
}

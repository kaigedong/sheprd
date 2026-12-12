//! One repository a view lists: its worker, what the worker last read, and
//! the rows of it the list shows. A view lists every distinct repository the
//! window's workspaces hold on every connected host, so each keeps its own
//! worker and database, and an item's page and actions go to its own.

use super::rows::ItemRow;
use crate::orchestrator::{
    Error, Item, Notice, RemoteRequest, RemoteScope, Request, Run, Service, Snapshot, Stores,
    Timing,
};
use std::{collections::VecDeque, sync::Arc};

/// Most recent dispatched branch names kept per repository so an immediate
/// retry does not reuse a branch a failed attempt left behind before the
/// worker refreshes `snapshot.branches`.
const MAX_ATTEMPTED_BRANCHES: usize = 64;

/// A repository the window asks a view to list.
#[derive(Clone)]
pub(crate) struct RepoSpec {
    /// The host and repository it is, as the window tells repositories
    /// apart: the endpoint and the Git common directory.
    pub(crate) key: String,
    /// The host's name, as rows and pills show it.
    pub(crate) host: String,
    pub(crate) request: Request,
}

pub(crate) struct Repo {
    pub(super) key: String,
    pub(super) host: String,
    pub(super) service: Option<Service>,
    pub(crate) request: Request,
    pub(crate) snapshot: Snapshot,
    /// The runs the database records; the snapshot's runs add those found
    /// from branches.
    pub(crate) recorded_runs: Arc<Vec<Run>>,
    /// Items runs work on that are no longer listed, so those runs still
    /// open a page with their controls.
    pub(super) stand_ins: Vec<Item>,
    pub(super) issue_rows: Vec<ItemRow>,
    pub(super) pull_request_rows: Vec<ItemRow>,
    /// First open review requested of the reader, independent of list filters.
    pub(super) review_request: Option<usize>,
    /// Filled only while the Tasks list shows.
    pub(super) task_rows: Vec<ItemRow>,
    /// Every matching issue on its own line, which the Issues scopes
    /// narrow; filled only while the Issues list shows.
    pub(super) issue_matches: Vec<ItemRow>,
    /// The signed-in GitHub login on its host, for "Mine".
    pub(super) login: Option<String>,
    /// What it reads from Azure DevOps when no checkout is behind it: an
    /// organization's own pull requests, or a repository browsed to.
    pub(super) remote: Option<RemoteScope>,
    /// Dispatches started for this repository whose own result has not arrived.
    pub(super) pending_dispatches: usize,
    /// Branches recently dispatched for this repository, so retries avoid them
    /// even if a failed dispatch cleaned up its worktree without deleting the
    /// Git branch and before the worker refreshes `snapshot.branches`.
    pub(super) attempted_branches: VecDeque<String>,
}

impl Repo {
    pub(super) fn start(spec: RepoSpec) -> Self {
        let (service, error) = match Service::start(spec.request.clone()) {
            Ok(service) => (Some(service), None),
            Err(error) => (None, Some(Arc::new(Error::Worker(error)))),
        };
        Self {
            key: spec.key,
            host: spec.host,
            service,
            request: spec.request,
            snapshot: Snapshot {
                error,
                ..Snapshot::default()
            },
            recorded_runs: Arc::default(),
            stand_ins: Vec::new(),
            issue_rows: Vec::new(),
            pull_request_rows: Vec::new(),
            review_request: None,
            task_rows: Vec::new(),
            issue_matches: Vec::new(),
            login: None,
            remote: None,
            pending_dispatches: 0,
            attempted_branches: VecDeque::new(),
        }
    }

    /// A repository read from Azure DevOps alone, by a worker that needs
    /// no checkout. Its request names no host or workspace: nothing it
    /// lists can be dispatched or acted on here.
    pub(super) fn start_remote(scope: RemoteScope, stores: Stores) -> Self {
        let mut request = RemoteRequest::new(scope.clone());
        request.azure_store = stores.azure;
        // Tests never run `az` or reach Azure DevOps.
        request.look_up_token = !cfg!(test);
        let (service, error) = match Service::start_remote(request) {
            Ok(service) => (Some(service), None),
            Err(error) => (None, Some(Arc::new(Error::Worker(error)))),
        };
        Self {
            key: remote_key(&scope),
            host: super::inbox::provider_name(crate::orchestrator::Provider::Azure).into(),
            service,
            request: Request {
                target: sheprd_client::ConnectTarget::Local,
                checkout: scope.source().repository,
                workspace_id: String::new(),
                token: None,
                azure_store: stores.azure,
                gitlab_store: stores.gitlab,
                data_root: None,
                timing: Timing::default(),
            },
            snapshot: Snapshot {
                error,
                ..scope.snapshot()
            },
            recorded_runs: Arc::default(),
            stand_ins: Vec::new(),
            issue_rows: Vec::new(),
            pull_request_rows: Vec::new(),
            review_request: None,
            task_rows: Vec::new(),
            issue_matches: Vec::new(),
            login: None,
            remote: Some(scope),
            pending_dispatches: 0,
            attempted_branches: VecDeque::new(),
        }
    }

    /// What its pill and rows call it: the remote's repository name, else
    /// its main checkout's folder, else the folder it was found from.
    pub(super) fn name(&self) -> String {
        let info = self.snapshot.repo.as_ref();
        let named = info
            .and_then(|info| info.remote.as_ref())
            .map(|remote| remote.source.repository.as_str())
            .or_else(|| info.map(|info| info.main_root.as_str()))
            .unwrap_or(self.request.checkout.as_str());
        last_part(named).to_owned()
    }

    /// The login GitHub is read as for this repository: the account that
    /// reads its owner, or the host's own before the remote is known. For
    /// GitLab, the username its token signs in as. For Azure DevOps, the
    /// reader's display name, which offers Mine; Mine itself matches Azure
    /// DevOps by identity (`reads_azure`).
    pub(super) fn reading_login(&self) -> Option<&str> {
        let remote = self
            .snapshot
            .repo
            .as_ref()
            .and_then(|info| info.remote.as_ref());
        if remote.is_some_and(|remote| {
            matches!(
                remote.source.provider,
                crate::orchestrator::Provider::Azure | crate::orchestrator::Provider::Gitlab
            )
        }) {
            return self.snapshot.viewer.as_deref();
        }
        if remote
            .is_some_and(|remote| remote.source.provider != crate::orchestrator::Provider::Github)
        {
            return None;
        }
        let owner = remote.map(|remote| {
            let repository = remote.source.repository.as_str();
            repository
                .split_once('/')
                .map_or(repository, |(owner, _)| owner)
        });
        match (&self.request.token, owner) {
            (Some(tokens), Some(owner)) => crate::github::Server::of_host(&remote?.source.host)
                .and_then(|server| tokens.login_for(&server, owner)),
            _ => self.login.as_deref(),
        }
    }

    /// Whether its pull requests come from Azure DevOps, whose Mine matches
    /// the reader by identity (`Snapshot::authored`).
    pub(super) fn reads_azure(&self) -> bool {
        self.snapshot
            .repo
            .as_ref()
            .and_then(|info| info.remote.as_ref())
            .is_some_and(|remote| remote.source.provider == crate::orchestrator::Provider::Azure)
    }

    /// Whether the reader opened `item`, where that is known by identity:
    /// an Azure DevOps item. Others, such as beads beside it, go by name.
    pub(super) fn opened_by_identity(&self, item: &Item) -> Option<bool> {
        self.by_identity(item)
            .then(|| self.snapshot.authored.contains(&item.key.canonical()))
    }

    /// Whether the reader is assigned `item`, where that is known by
    /// identity, as [`Self::opened_by_identity`].
    pub(super) fn assigned_by_identity(&self, item: &Item) -> Option<bool> {
        self.by_identity(item)
            .then(|| self.snapshot.assigned.contains(&item.key.canonical()))
    }

    /// Whether `item` is matched to the reader by identity: Azure DevOps's
    /// own, which only its listing matched.
    fn by_identity(&self, item: &Item) -> bool {
        self.reads_azure() && item.key.source.provider == crate::orchestrator::Provider::Azure
    }

    /// Whether it has a Beads database.
    pub(crate) fn has_beads(&self) -> bool {
        self.snapshot.repo.as_ref().is_some_and(|info| info.beads)
    }

    /// Whether its folder turned out not to be in a Git repository: a
    /// workspace opened on any folder is no project, so it is left out
    /// rather than reported.
    pub(super) fn outside_git(&self) -> bool {
        matches!(self.snapshot.error.as_deref(), Some(Error::NotARepository))
    }

    /// The item `key` names here, listed or a stand-in.
    pub(super) fn item(&self, key: &str) -> Option<&Item> {
        self.snapshot
            .items
            .iter()
            .chain(&self.stand_ins)
            .find(|item| item.key.canonical() == key)
    }

    /// Remembers `branch` as attempted for this repository, bounded to
    /// [`MAX_ATTEMPTED_BRANCHES`].
    pub(super) fn record_attempted_branch(&mut self, branch: String) {
        if self.attempted_branches.iter().any(|seen| seen == &branch) {
            return;
        }
        if self.attempted_branches.len() >= MAX_ATTEMPTED_BRANCHES {
            self.attempted_branches.pop_front();
        }
        self.attempted_branches.push_back(branch);
    }

    /// Applies every notice drained from this repository's worker in one poll,
    /// settling each dispatch notice and returning the newest notice to show.
    pub(super) fn take_notices(&mut self, notices: Vec<Notice>) -> Option<Notice> {
        let mut latest = None;
        for notice in notices {
            if notice.dispatch {
                self.pending_dispatches = self.pending_dispatches.saturating_sub(1);
            }
            latest = Some(notice);
        }
        latest
    }
}

/// The key a remote repository is listed under, apart from every checkout's.
pub(super) fn remote_key(scope: &RemoteScope) -> String {
    match scope {
        RemoteScope::Mine { organization } => format!("azure\u{1f}mine\u{1f}{organization}"),
        RemoteScope::Repository(source) => format!("azure\u{1f}{}", source.repository),
    }
}

/// The last part of a repository's name or path. A checkout on Windows
/// separates its folders with `\`, as `C:\code\app` does; a remote's
/// repository and a Unix path with `/`.
pub(super) fn last_part(named: &str) -> &str {
    let trimmed = named.trim_end_matches(['/', '\\']);
    trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed)
}

impl crate::SheprdWindow {
    /// A review already requested of this repository's reader. Opening a
    /// chat never starts an orchestrator or asks a provider for new data.
    pub(crate) fn chat_review_request<'a>(
        &self,
        common: &std::path::Path,
        cx: &'a gpui::App,
    ) -> Option<&'a Item> {
        self.orchestrators.values().find_map(|handle| {
            let view = handle.view.read(cx);
            let repo = view.repos.iter().find(|repo| {
                matches!(repo.snapshot.repo.as_ref().map(|info| &info.repository),
                    Some(crate::orchestrator::Repository::Local(path)) if path == common)
            })?;
            repo.snapshot.items.get(repo.review_request?)
        })
    }
}

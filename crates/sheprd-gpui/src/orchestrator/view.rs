//! The orchestrator view: the issues, pull requests, and agent runs of every
//! repository the window's workspaces hold, as one list the activity bar's
//! Pull requests and Issues sections draw. Each repository keeps its own
//! worker and database (`repo`); an item's page and actions go to its own.
//! The view talks to its host only through [`Event`]s and setters.
//!
//! It never blocks: the [`Service`] worker does the I/O, and the host pushes
//! the theme, live agent statuses, and the GitHub account from its tick.

mod adoption;
mod banners;
mod browse;
mod by_url;
mod conversation;
mod core_removal;
mod detail;
mod dispatch;
mod hosts;
mod inbox;
mod keys;
mod list;
mod listing;
mod look;
mod markdown;
mod origin;
pub(crate) mod pane;
mod pills;
mod pr_cells;
mod problems;
mod projects;
mod pull;
mod remote;
mod repo;
mod rows;
mod scope;
mod stack;
mod status;
mod tasks;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

pub(crate) use dispatch::Chats;
pub(crate) use look::Look;
pub(crate) use markdown::without_html;
pub(crate) use origin::{PaneQuery, WorkspaceQuery};
use pane::{PANE_DEFAULT, PaneDrag, Resize};
pub(crate) use repo::RepoSpec;
pub(crate) use rows::{LiveAgent, Tab as List, key_label};

use super::{Notice, Provider, Request, Service, Snapshot, SyncState};
use crate::{
    i18n::fl,
    search_input::{self, SearchInput},
};
use gpui::{prelude::*, *};
use repo::Repo;
pub(crate) use rows::Tab;
use rows::{Filters, Runs, Sort};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// What the view asks its host to do.
#[derive(Clone, Debug)]
pub(crate) enum Event {
    LoadAgents {
        endpoint: Option<String>,
    },
    /// Show the pane a run's agent is in, on the endpoint the host listed it
    /// from.
    OpenRun {
        endpoint: usize,
        pane_id: String,
    },
    /// Show a Herdr 2 run's agent: the workspace the app keeps at its
    /// checkout on its recorded host, kept with `terminal` as its tab when none is.
    OpenCoreRun {
        target: sheprd_client::ConnectTarget,
        path: std::path::PathBuf,
        terminal: String,
        label: String,
    },
    /// Close the workspace the app keeps at `path` on its recorded host: a
    /// removed Herdr 2 run's checkout.
    CloseCoreRun {
        target: sheprd_client::ConnectTarget,
        path: std::path::PathBuf,
    },
    /// Show a run's Herdr workspace on the host it is on: `None` for this
    /// machine, else an SSH destination.
    OpenWorkspace {
        host: Option<String>,
        session: Option<String>,
        workspace_id: String,
    },
    /// Show the workspace holding the project with repository key `repo`.
    OpenProject {
        repo: String,
    },
    /// Open a web address, such as an issue's page, in a browser tab.
    OpenUrl(String),
    /// Sign in to the provider the view needs to list a repository: the
    /// account menu's GitHub or GitLab page.
    SignIn(Provider),
    /// Open Settings at the Text Shortcuts page.
    OpenTextShortcuts,
    /// Start `request` on the host `endpoint`, which the window sets it up
    /// for, then hands back through [`OrchestratorView::dispatch_elsewhere`].
    Dispatch {
        repo_key: String,
        request: Box<super::DispatchRequest>,
        endpoint: String,
    },
}

impl EventEmitter<Event> for OrchestratorView {}

/// How long Refresh spins before the workers' own sync states take over.
const REFRESH_GRACE: Duration = Duration::from_millis(1500);

/// A dropdown under the search row; one is open at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Menu {
    Sort,
    State,
    /// Browsing Azure DevOps organizations.
    Projects,
    /// Which listed projects the list shows.
    Repos,
    /// What keeps listed projects from syncing.
    Problems,
}

/// The detail page of one item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Detail {
    /// The item's canonical key.
    pub(crate) key: String,
    pub(crate) tab: DetailTab,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DetailTab {
    Conversation,
    Checks,
    #[default]
    Description,
    Agent,
    Details,
}

impl DetailTab {
    /// The pages an item has: a pull request also has its conversation and
    /// checks, first.
    pub(crate) fn tabs(pull_request: bool) -> &'static [Self] {
        if pull_request {
            &[
                Self::Conversation,
                Self::Checks,
                Self::Description,
                Self::Agent,
                Self::Details,
            ]
        } else {
            &[Self::Description, Self::Agent, Self::Details]
        }
    }

    pub(crate) fn label(self) -> String {
        match self {
            Self::Conversation => fl!("orchestrator-tab-conversation"),
            Self::Checks => fl!("orchestrator-tab-checks"),
            Self::Description => fl!("orchestrator-tab-description"),
            Self::Agent => fl!("orchestrator-tab-agent"),
            Self::Details => fl!("orchestrator-tab-details"),
        }
    }
}

/// A GitLab project a view reads: the host its remote names, the scheme
/// that remote reads it over, and the checkout when it is on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GitLabRead {
    pub(crate) host: String,
    pub(crate) scheme: sheprd_orchestrator::gitlab::Scheme,
    pub(crate) checkout: Option<std::path::PathBuf>,
}

pub(crate) struct OrchestratorView {
    /// Every repository listed, and the one the open item, the selection,
    /// and the dialogs belong to.
    repos: Vec<Repo>,
    /// Non-project folders already checked; retried on Refresh or after removal.
    skipped_repos: HashSet<String>,
    active: usize,
    /// What a view without a repository reads.
    blank: Snapshot,
    /// Only these backends and projects (by repository key); none picked
    /// lists them all.
    backends: HashSet<Provider>,
    projects: HashSet<String>,
    /// Counts changes to what is listed, so the window redraws the bar's
    /// counts only when they may have moved.
    revision: u64,
    /// When Refresh was last pressed: the button spins from then until the
    /// workers report their syncs, which they start a moment later.
    refresh_asked: Option<Instant>,
    look: Look,
    live: Arc<Vec<LiveAgent>>,
    /// Herdr workspaces' branches on connected hosts, for finding work.
    live_branches: Arc<Vec<super::LiveBranch>>,
    tab: Tab,
    sort: Sort,
    /// The dropdown open under the search row, if any.
    menu: Option<Menu>,
    /// The room under each dropdown's control, which its menu fits in.
    menu_room: browse::MenuRoom,
    /// How many repositories the Browse menu draws: its pages so far.
    browse_rows: usize,
    filters: Filters,
    /// The Pull requests tab's Mine and Review requested toggles.
    yours: rows::Yours,
    /// The Issues tab's scope tab once picked, and what each holds.
    scope: Option<scope::Scope>,
    scope_counts: scope::ScopeCounts,
    /// Whether the Issues filters' column is unfolded.
    filters_open: bool,
    /// The sync problems seen, dismissed, and what synced before them.
    problem_state: problems::ProblemState,
    /// Only issues with this label.
    label: Option<String>,
    /// What only the Tasks list narrows by.
    task_filters: tasks::TaskFilters,
    collapsed: HashSet<String>,
    search: Entity<SearchInput>,
    query: String,
    /// The selected row's item key, or run id on the Runs tab.
    selected: Option<String>,
    detail: Option<Detail>,
    /// The open pull request's key when it was opened from elsewhere, such
    /// as a chat's rail: the list shows its row whatever the search and
    /// filters hide, so the selection marks where the page is. It lapses
    /// once another item, or none, is open.
    revealed: Option<String>,
    pane_width: f32,
    /// The list's width as last laid out, which decides the columns its rows
    /// keep beside an open item.
    list_width: Rc<Cell<f32>>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    /// The shown list's lines: headings and rows.
    lines: Vec<rows::Line>,
    /// Every repository listing each shown item, by its key: one item, such
    /// as a GitHub issue two checkouts read, is one row.
    holders: HashMap<String, Vec<usize>>,
    /// Whether the shown list mixes backends, so rows mark their source.
    mixed_sources: bool,
    /// The most characters of a shown row's number, which the pull request
    /// number column grows to fit.
    number_chars: usize,
    /// The open item's description, parsed once per change of its text.
    description: markdown::Markdown,
    dialog: Option<dispatch::Dialog>,
    confirm: Option<dispatch::Confirm>,
    /// The newest action's outcome, until dismissed or replaced.
    notice: Option<Notice>,
    /// What to type to the open item's newest run.
    message: Entity<SearchInput>,
    /// The open pull request's conversation, comment, and merge.
    pr: crate::pr_actions::Actions,
    merge_revision: u64,
    comment: Entity<SearchInput>,
    /// Conversation rows, the list drawing them, and the threads unfolded.
    conversation: conversation::Rows,
    /// Conversation authors' avatars by URL.
    avatars: conversation::Avatars,
    merge_open: bool,
    /// The stack popover, while open.
    stack: stack::Popover,
    /// Hosts a dispatch could go to, while the dialog is open.
    hosts: Arc<Vec<crate::dispatch::Candidate>>,
    /// Which Herdr starts a dispatch on this machine.
    terminals: Vec<(sheprd_client::ConnectTarget, super::Terminals)>,
    /// How a dispatch starts a chat on this machine, where one can.
    chats: Option<Chats>,
    /// Whether the dispatch dialog last started its agent in a chat.
    chat_dispatch: bool,
    /// Herdr 2 runs being removed here, by ID, with their checkouts, whose
    /// kept workspaces close once the worker forgot the run.
    core_removals: Vec<(String, core_removal::Checkout)>,
    pending_core_open: Option<String>,
    adoption_pending: bool,
    _subscriptions: Vec<Subscription>,
}

impl OrchestratorView {
    pub(crate) fn new(look: Look, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            let mut input = SearchInput::new(cx);
            input.set_placeholder_with(|| fl!("orchestrator-filter-placeholder"), cx);
            input.set_frameless(cx);
            input.set_appearance(look.ui.clone(), look.theme.clone(), cx);
            input
        });
        let subscription = cx.subscribe(&search, |this, search, _: &search_input::Changed, cx| {
            this.query = search.read(cx).text().to_owned();
            this.refresh_rows();
            cx.notify();
        });
        let shortcuts = cx.observe_global::<crate::text_shortcuts::Store>(|_, cx| cx.notify());
        let message = cx.new(|cx| {
            let mut input = SearchInput::new(cx);
            input.set_placeholder_with(|| fl!("orchestrator-message-placeholder"), cx);
            input.set_appearance(look.ui.clone(), look.theme.clone(), cx);
            input
        });
        let comment = cx.new(|cx| {
            let mut input = SearchInput::new(cx);
            input.set_placeholder_with(|| fl!("orchestrator-comment-placeholder"), cx);
            input.set_appearance(look.ui.clone(), look.theme.clone(), cx);
            input
        });
        Self {
            repos: Vec::new(),
            skipped_repos: HashSet::new(),
            active: 0,
            blank: Snapshot::default(),
            backends: HashSet::new(),
            projects: HashSet::new(),
            revision: 0,
            refresh_asked: None,
            look,
            live: Arc::default(),
            live_branches: Arc::default(),
            tab: Tab::default(),
            sort: Sort::default(),
            menu: None,
            menu_room: browse::MenuRoom::default(),
            browse_rows: browse::MAX_ROWS,
            filters: Filters::default(),
            yours: rows::Yours::default(),
            scope: None,
            scope_counts: scope::ScopeCounts::default(),
            filters_open: false,
            problem_state: problems::ProblemState::default(),
            label: None,
            task_filters: tasks::TaskFilters::default(),
            collapsed: HashSet::new(),
            search,
            query: String::new(),
            selected: None,
            detail: None,
            revealed: None,
            pane_width: PANE_DEFAULT,
            list_width: Rc::default(),
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            lines: Vec::new(),
            mixed_sources: false,
            number_chars: 0,
            holders: HashMap::new(),
            description: markdown::Markdown::default(),
            dialog: None,
            confirm: None,
            notice: None,
            message,
            pr: crate::pr_actions::Actions::default(),
            merge_revision: 0,
            comment,
            conversation: conversation::Rows::default(),
            avatars: conversation::Avatars::default(),
            merge_open: false,
            stack: stack::Popover::default(),
            hosts: Arc::default(),
            terminals: Vec::new(),
            chats: None,
            chat_dispatch: false,
            core_removals: Vec::new(),
            pending_core_open: None,
            adoption_pending: false,
            _subscriptions: vec![subscription, shortcuts],
        }
    }

    /// A view of one repository, for tests that drive its state directly.
    #[cfg(test)]
    pub(crate) fn with_repo(request: Request, look: Look, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new(look, cx);
        view.repos.push(Repo::start(RepoSpec {
            key: "test".into(),
            host: "local".into(),
            request,
        }));
        view
    }

    /// The repositories listed, by key, for tests.
    #[cfg(test)]
    pub(crate) fn repo_keys(&self) -> Vec<String> {
        self.repos.iter().map(|repo| repo.key.clone()).collect()
    }

    /// The projects picked, for tests.
    #[cfg(test)]
    pub(crate) fn picked_projects(&self) -> Vec<String> {
        self.projects.iter().cloned().collect()
    }

    /// Whether detection found the checkout `key` names outside Git, for
    /// tests.
    #[cfg(test)]
    pub(crate) fn outside_git(&self, key: &str) -> bool {
        self.repos
            .iter()
            .any(|repo| repo.key == key && repo.outside_git())
    }

    /// The shown repository's last worker snapshot, for tests.
    #[cfg(test)]
    pub(crate) fn repo_snapshot_for_tests(&self) -> Snapshot {
        self.repos[self.active].snapshot.clone()
    }

    #[cfg(test)]
    pub(crate) fn repo_mut(&mut self) -> &mut Repo {
        &mut self.repos[self.active]
    }

    pub(crate) fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// Takes the worker's newest snapshot; called from the host's tick.
    pub(crate) fn poll(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        let mut read = false;
        for repo in &mut self.repos {
            let (notices, snapshot) = {
                let Some(service) = &repo.service else {
                    continue;
                };
                (service.notices(), service.poll())
            };
            if let Some(notice) = repo.take_notices(notices) {
                self.notice = Some(notice);
                changed = true;
            }
            if let Some(snapshot) = snapshot {
                repo.recorded_runs = snapshot.runs.clone();
                repo.snapshot = snapshot;
                read = true;
            }
        }
        changed |= self.poll_pr_actions(cx);
        let merged = self.apply_confirmed_merges(read, cx);
        if read {
            self.discard_non_projects();
            self.note_healthy();
            self.sync_remotes();
            self.reconcile_agents();
            self.close_removed_core_runs(cx);
        }
        if read || merged {
            self.refresh_rows();
            self.follow_pull_request();
            changed = true;
        }

        if changed {
            cx.notify();
        }
    }

    /// Asks the worker for the open pull request's status.
    fn reload_pull_request(&self) {
        let number = self
            .detail
            .as_ref()
            .and_then(|detail| self.item(&detail.key))
            .and_then(|item| item.github_pull_request())
            .map(|pr| pr.number);
        if let (Some(number), Some(service)) = (number, self.service()) {
            service.load_pull_request(number);
        }
    }

    /// Whether the dispatch dialog is open, so hosts are sampled and pushed.
    pub(crate) fn wants_hosts(&self) -> bool {
        self.dialog.is_some()
    }

    /// The host the active repository is on.
    pub(crate) fn target(&self) -> Option<&sheprd_client::ConnectTarget> {
        Some(&self.request()?.target)
    }

    /// The Herdr workspace the active repository was found in.
    pub(crate) fn workspace_id(&self) -> Option<&str> {
        Some(&self.request()?.workspace_id)
    }

    /// The hosts the listed repositories are on, once each.
    pub(crate) fn targets(&self) -> Vec<sheprd_client::ConnectTarget> {
        let mut targets: Vec<sheprd_client::ConnectTarget> = Vec::new();
        // A repository read without a checkout is on no host.
        for repo in self.repos.iter().filter(|repo| repo.remote.is_none()) {
            if !targets.contains(&repo.request.target) {
                targets.push(repo.request.target.clone());
            }
        }
        targets
    }

    fn repo(&self) -> Option<&Repo> {
        self.repos.get(self.active)
    }

    /// The active repository's snapshot, or an empty one.
    fn snapshot(&self) -> &Snapshot {
        self.repo().map_or(&self.blank, |repo| &repo.snapshot)
    }

    fn service(&self) -> Option<&Service> {
        self.repo()?.service.as_ref()
    }

    fn request(&self) -> Option<&Request> {
        self.repo().map(|repo| &repo.request)
    }

    /// Changes whenever what the views list may have.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn set_hosts(
        &mut self,
        hosts: Vec<crate::dispatch::Candidate>,
        cx: &mut Context<Self>,
    ) {
        if *self.hosts == hosts {
            return;
        }
        self.hosts = Arc::new(hosts);
        cx.notify();
    }

    /// Which Herdr starts a dispatch on this machine: Herdr 2 when the
    /// window's workspaces here use herdr-core.
    pub(crate) fn set_terminals(
        &mut self,
        terminals: Vec<(sheprd_client::ConnectTarget, super::Terminals)>,
    ) {
        self.terminals = terminals;
    }

    /// The banner's text, for tests outside the view.
    #[cfg(test)]
    pub(crate) fn notice_text(&self) -> Option<String> {
        let notice = self.notice.as_ref()?;
        use crate::i18n::Localize;
        Some(match &notice.outcome {
            Ok(done) => dispatch::done(*done),
            Err(error) => error.localize(),
        })
    }

    /// Whether any repository currently has a dispatch waiting on its result.
    pub(super) fn dispatching(&self) -> bool {
        self.repos.iter().any(|repo| repo.pending_dispatches > 0)
    }

    /// Shows `error` in the banner, for a request the host could not carry out.
    pub(crate) fn report(&mut self, error: super::Error, cx: &mut Context<Self>) {
        self.notice = Some(Notice {
            outcome: Err(Arc::new(error)),
            dispatch: false,
        });
        cx.notify();
    }

    /// Settles a pending remote dispatch that the host could not set up,
    /// showing `error` in the banner.
    pub(crate) fn report_dispatch_error(
        &mut self,
        repo_key: &str,
        error: super::Error,
        cx: &mut Context<Self>,
    ) {
        if let Some(repo) = self.repos.iter_mut().find(|repo| repo.key == repo_key) {
            repo.pending_dispatches = repo.pending_dispatches.saturating_sub(1);
        }
        self.notice = Some(Notice {
            outcome: Err(Arc::new(error)),
            dispatch: true,
        });
        cx.notify();
    }

    /// Starts a dispatch the window set up for another host.
    pub(crate) fn dispatch_elsewhere(
        &mut self,
        repo_key: &str,
        request: super::DispatchRequest,
        cx: &mut Context<Self>,
    ) {
        let branch = request.branch.clone();
        let Some(repo) = self.repos.iter_mut().find(|repo| repo.key == repo_key) else {
            return;
        };
        let taken = repo
            .service
            .as_ref()
            .is_some_and(|service| service.act(super::Action::Dispatch(Box::new(request))));
        if taken {
            repo.record_attempted_branch(branch);
        } else {
            repo.pending_dispatches = repo.pending_dispatches.saturating_sub(1);
            self.notice = Some(Notice {
                outcome: Err(Arc::new(super::Error::Busy)),
                dispatch: true,
            });
            cx.notify();
        }
    }

    pub(crate) fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        if look.theme == self.look.theme
            && look.ui.family == self.look.ui.family
            && look.ui.size == self.look.ui.size
            && look.mono.family == self.look.mono.family
            && look.mono.size == self.look.mono.size
        {
            return;
        }
        for input in [&self.search, &self.message, &self.comment] {
            input.update(cx, |input, cx| {
                input.set_appearance(look.ui.clone(), look.theme.clone(), cx);
            });
        }
        self.look = look;
        self.conversation.remeasure();
        cx.notify();
    }

    pub(crate) fn set_live(
        &mut self,
        live: Arc<Vec<LiveAgent>>,
        branches: Arc<Vec<super::LiveBranch>>,
        cx: &mut Context<Self>,
    ) {
        if live == self.live && branches == self.live_branches {
            return;
        }
        self.live = live;
        self.live_branches = branches;
        self.refresh_rows();
        cx.notify();
    }

    /// The account GitHub is read as on `target`; a change syncs that host's
    /// repositories again at once and reads the open pull request again.
    pub(crate) fn set_github(
        &mut self,
        target: &sheprd_client::ConnectTarget,
        token: Option<crate::github::Tokens>,
        login: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        for repo in self
            .repos
            .iter_mut()
            .filter(|repo| repo.remote.is_none() && repo.request.target == *target)
        {
            repo.login = login.clone();
            let same = match (&token, &repo.request.token) {
                (Some(new), Some(old)) => new.same(old),
                (None, None) => true,
                _ => false,
            };
            if same {
                continue;
            }
            repo.request.token = token.clone();
            if let Some(service) = &repo.service {
                service.refresh(token.clone());
            }
            changed = true;
        }
        if !changed {
            return;
        }
        // What the old account read goes, and the open pull request is read
        // again as the new one: a lookup made signed out was dropped.
        self.pr.track(None);
        self.reload_pull_request();
        self.follow_pull_request();
        cx.notify();
    }

    /// Syncs again, and reads the open pull request's status and
    /// conversation again, which a sync alone leaves as they were.
    /// Refresh as the user asks for it, which waits for a sync under way.
    fn ask_refresh(&mut self) {
        if self.refreshing() {
            return;
        }
        self.refresh_asked = Some(Instant::now());
        self.refresh();
    }

    fn refresh(&mut self) {
        self.skipped_repos.clear();
        for repo in &self.repos {
            if let Some(service) = &repo.service {
                service.refresh(repo.request.token.clone());
            }
        }
        self.reload_pull_request();
        self.reload_conversation();
    }

    /// The GitLab hosts this view's repositories are read from.
    pub(crate) fn gitlab_hosts(&self) -> impl Iterator<Item = GitLabRead> + '_ {
        self.repos.iter().flat_map(|repo| {
            let info = repo.snapshot.repo.as_ref();
            // A remote checkout's .envrc is that machine's, not run here.
            let checkout = (!repo.request.target.is_remote())
                .then(|| std::path::PathBuf::from(&repo.request.checkout));
            repo.snapshot
                .sources
                .iter()
                .filter(|status| status.key.provider == Provider::Gitlab)
                .map(move |status| GitLabRead {
                    host: status.key.host.clone(),
                    scheme: sheprd_orchestrator::gitlab::Scheme::of_source(info, &status.key),
                    checkout: checkout.clone(),
                })
        })
    }

    /// A `provider` source waits for a token that works.
    pub(crate) fn needs_sign_in(&self, provider: Provider) -> bool {
        self.repos
            .iter()
            .flat_map(|repo| &repo.snapshot.sources)
            .any(|status| {
                status.key.provider == provider && matches!(status.state, SyncState::SignIn)
            })
    }

    /// The Azure DevOps organizations this view's repositories are read
    /// from, lowercase, as tokens are saved for them.
    pub(crate) fn azure_organizations(&self) -> impl Iterator<Item = String> + '_ {
        self.repos
            .iter()
            .flat_map(|repo| &repo.snapshot.sources)
            .filter(|status| status.key.provider == Provider::Azure)
            .filter_map(|status| {
                sheprd_orchestrator::azure::Repository::organization(&status.key)
                    .map(str::to_ascii_lowercase)
            })
    }

    /// A saved credential changed: sync again, as Refresh does.
    pub(crate) fn credentials_changed(&mut self, cx: &mut Context<Self>) {
        self.refresh();
        cx.notify();
    }

    /// Whether a sync is under way, or Refresh was pressed so recently that
    /// the workers may not have reported starting one yet.
    pub(crate) fn refreshing(&self) -> bool {
        self.refresh_asked
            .is_some_and(|asked| asked.elapsed() < REFRESH_GRACE)
            || self.repos.iter().any(|repo| {
                repo.snapshot
                    .sources
                    .iter()
                    .any(|source| matches!(source.state, SyncState::Syncing { .. }))
            })
    }

    /// The live agents last handed in, which change run statuses.
    pub(crate) fn live(&self) -> &Arc<Vec<LiveAgent>> {
        &self.live
    }

    /// The list shown.
    #[cfg(test)]
    pub(crate) fn list(&self) -> Tab {
        self.tab
    }

    /// Lists `tab`'s items, as clicking its header would; the activity
    /// bar's sections pick the list they show.
    pub(crate) fn show_list(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.tab != tab {
            self.select_tab(tab, cx);
        }
    }

    fn select_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.selected = None;
        // The open item belongs to the list left behind.
        self.detail = None;
        self.merge_open = false;
        self.menu = None;
        self.refresh_rows();
        self.follow_pull_request();
        cx.notify();
    }

    fn move_selection(&mut self, by: isize, cx: &mut Context<Self>) {
        let keys = self.keys();
        if keys.is_empty() {
            return;
        }
        let at = self
            .selected
            .as_ref()
            .and_then(|selected| keys.iter().position(|key| key == selected))
            .unwrap_or(0);
        let next = at.saturating_add_signed(by).min(keys.len() - 1);
        self.selected = Some(keys[next].clone());
        self.activate(&keys[next]);
        let line = self.line_of(&keys[next]);
        self.scroll.scroll_to_item(line, ScrollStrategy::Center);
        cx.notify();
    }

    fn open_detail(&mut self, key: String, cx: &mut Context<Self>) {
        self.activate(&key);
        let Some(item) = self.item(&key) else {
            return;
        };
        let pull_request = item.github_pull_request().is_some();
        self.detail = Some(Detail {
            key,
            tab: if pull_request {
                DetailTab::Conversation
            } else {
                DetailTab::Description
            },
        });
        self.merge_open = false;
        if pull_request {
            self.reload_pull_request();
        }
        self.follow_pull_request();
        cx.notify();
    }

    fn toggle_children(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&key) {
            self.collapsed.insert(key);
        }
        self.refresh_rows();
        cx.notify();
    }

    /// Shows run `run`: its agent's pane while Herdr shows the agent, else
    /// the workspace it worked in, else says why there is nothing to show.
    fn open_run(&mut self, run: usize, cx: &mut Context<Self>) {
        let runs = Runs::new(&self.snapshot().runs, &self.snapshot().sessions, &self.live);
        if runs
            .session(run)
            .is_some_and(|session| matches!(session.pane, super::Pane::Pending))
        {
            if let Some(run) = runs.runs.get(run) {
                let id = run.id.clone();
                self.pending_core_open = Some(id.clone());
                self.act(super::Action::Recover { run: id });
            }
            return;
        }
        if runs
            .session(run)
            .is_some_and(|session| matches!(session.pane, super::Pane::Herdr2 { .. }))
        {
            if let Some(event) = core_run(&runs, run) {
                cx.emit(event);
            } else {
                self.report(super::Error::NothingToOpen, cx);
            }
            return;
        }
        if let Some(agent) = runs.live(run) {
            cx.emit(Event::OpenRun {
                endpoint: agent.endpoint,
                pane_id: agent.pane_id.clone(),
            });
            return;
        }
        let workspace = self.snapshot().runs.get(run).and_then(|run| {
            run.workspace.as_ref().filter(|workspace| {
                workspace.backend == super::Backend::Herdr && !workspace.id.is_empty()
            })
        });
        match workspace {
            Some(workspace) => cx.emit(Event::OpenWorkspace {
                host: workspace.host.clone(),
                session: runs
                    .session(run)
                    .and_then(|session| session.session.clone())
                    .or_else(|| {
                        let run = self.snapshot().runs.get(run)?;
                        self.live_branches
                            .iter()
                            .find(|branch| {
                                super::naming::workspace_run_id(
                                    &branch.host,
                                    &branch.session,
                                    &branch.workspace_id,
                                ) == run.id
                            })
                            .and_then(|branch| branch.session.clone())
                    }),
                workspace_id: workspace.id.clone(),
            }),
            None => {
                self.notice = Some(Notice {
                    outcome: Err(Arc::new(super::Error::NothingToOpen)),
                    dispatch: false,
                });
                cx.notify();
            }
        }
    }
}

impl Focusable for OrchestratorView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for OrchestratorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self.render_inbox(window, cx);
        let notice = self.render_notice(cx);
        let overlay = self.render_overlay(cx);
        let look = &self.look;
        div()
            .id("orchestrator")
            .role(Role::Group)
            .aria_label(fl!("orchestrator-label"))
            .relative()
            .key_context("Orchestrator")
            .track_focus(&self.focus)
            .size_full()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(rgb(look.theme.background))
            .text_color(rgb(look.theme.foreground))
            .text_size(look.size())
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.search.read(cx).focus.is_focused(window) {
                        window.focus(&this.focus, cx);
                    }
                }),
            )
            .children(notice)
            .child(body)
            .children(overlay)
    }
}

/// The event showing run `run` when Herdr 2 runs its agent:
/// its checkout and the herdr-core terminal its session records.
fn core_run(runs: &Runs<'_>, run: usize) -> Option<Event> {
    let session = runs.session(run)?;
    let super::Pane::Herdr2 { terminal } = &session.pane else {
        return None;
    };
    let workspace = runs.runs.get(run)?.workspace.as_ref()?;
    Some(Event::OpenCoreRun {
        target: super::actions::target_of(session),
        path: workspace.path.clone()?,
        terminal: terminal.clone(),
        label: workspace.branch.clone(),
    })
}

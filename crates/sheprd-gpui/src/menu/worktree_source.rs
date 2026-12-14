//! Where a new worktree comes from: a branch typed by hand, a checkout Herdr
//! has not opened yet, a branch without a checkout, an open pull request, or
//! an open issue. One search filters every listing. Moonframe shows a
//! picked row in the form before submission. Classic submits it directly.

// i18n: migrated
use crate::i18n::fl;
use crate::menu::{Page, WorkspaceAction, worktree_open::Entry, worktree_review::Review};
use crate::{
    SheprdWindow,
    dialog_input::DialogInput,
    repo_items::{self, Branch, Item, Kind},
    search_input::SearchInput,
};
use gpui::{Entity, Subscription, Task, UniformListScrollHandle, prelude::*};
use sheprd_client::Method;

mod note;

pub(crate) use note::Note;

/// Which part of the new worktree dialog is showing. A closed set: the tab
/// strip, the key routing, and the panel geometry all match on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tab {
    /// The branch field and the checkout it previews.
    New,
    /// Checkouts of this repository that no Herdr workspace has open.
    Existing,
    /// Local branches no checkout has.
    Branches,
    /// A listing of the repository's open pull requests or issues.
    Items(Kind),
}

impl Tab {
    pub(super) const ALL: [Self; 5] = [
        Self::New,
        Self::Existing,
        Self::Branches,
        Self::Items(Kind::PullRequest),
        Self::Items(Kind::Issue),
    ];

    /// Names the tab's elements, the same in every language.
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Existing => "existing",
            Self::Branches => "branch",
            Self::Items(Kind::PullRequest) => "PR", // i18n: data
            Self::Items(Kind::Issue) => "issues",
        }
    }

    pub(super) fn label(self) -> String {
        match self {
            Self::New => fl!("worktree-source-tab-new"),
            Self::Existing => fl!("worktree-source-tab-existing"),
            Self::Branches => fl!("worktree-source-tab-branch"),
            Self::Items(Kind::PullRequest) => fl!("worktree-source-tab-pull-requests"),
            Self::Items(Kind::Issue) => fl!("worktree-source-tab-issues"),
        }
    }

    pub(super) fn kind(self) -> Option<Kind> {
        match self {
            Self::Items(kind) => Some(kind),
            Self::New | Self::Existing | Self::Branches => None,
        }
    }

    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|tab| *tab == self)
            .unwrap_or_default()
    }
}

/// Why a pull request or issue tab is faded. On GitHub, no account: Herdr
/// keeps its own GitHub sign-in, so being signed in to `gh` or a browser is
/// not enough. On GitLab, only issues are listed.
pub(super) fn faded_hint(kind: Kind, gitlab: bool) -> String {
    match kind {
        Kind::PullRequest if gitlab => fl!("worktree-source-gitlab-merge-requests"),
        Kind::PullRequest => fl!("worktree-source-sign-in-pull-requests"),
        Kind::Issue => fl!("worktree-source-sign-in-issues"),
    }
}

/// What a picked row is opening or creating, held from the pick until the
/// daemon answers so the status line, the note and a refusal can name it.
#[derive(Clone, Debug)]
pub(super) enum Pending {
    /// A pull request or issue; its checkout gets a note naming it.
    Item(Item),
    Branch(Branch),
    /// The path of an existing checkout the daemon is asked to open.
    Checkout(String),
}

impl Pending {
    pub(super) fn label(&self) -> String {
        match self {
            Self::Item(item) => item.label(),
            Self::Branch(branch) => branch.name.clone(),
            Self::Checkout(path) => path.clone(),
        }
    }

    /// Opening answers with `worktree_opened` rather than `worktree_created`.
    pub(super) fn opens(&self) -> bool {
        matches!(self, Self::Checkout(_))
    }
}

/// One visible row of a listing tab.
pub(super) enum Row<'a> {
    Checkout(&'a Entry),
    Branch(&'a Branch),
    Item(&'a Item),
}

/// The daemon's worktree list, kept to the checkouts no workspace has open.
#[derive(Default)]
pub(super) struct Checkouts {
    /// The correlated `worktree.list`, until the daemon answers.
    pub(super) request: Option<String>,
    pub(super) entries: Vec<Entry>,
    pub(super) listed: bool,
    pub(super) message: Option<String>,
}

/// The repository's branches without a checkout, read on a background task.
/// Dropping the dialog drops the task, so a late answer has nowhere to land.
#[derive(Default)]
pub(super) struct Branches {
    pub(super) entries: Vec<Branch>,
    pub(super) loading: bool,
    pub(super) listed: bool,
    pub(super) message: Option<String>,
    task: Option<Task<()>>,
}

/// The dialog's tab state and the listings behind its tabs.
pub(crate) struct WorktreeSource {
    pub(super) tab: Tab,
    /// Explicit requests to bring the existing window forward.
    pub(super) raise: u32,
    pub(crate) backend: Option<super::worktree_backend::Backend>,
    pub(super) backend_probe: Option<super::worktree_backend::installed::Probe>,
    /// The backend the last worktree was created on from this dialog, read
    /// as it opened: offered first where the host can run it.
    pub(super) last_backend: Option<super::worktree_backend::Backend>,
    pub(super) search: Entity<SearchInput>,
    /// The workspace name for a typed branch. Left empty, the daemon keeps its
    /// own default label.
    pub(super) name: Entity<SearchInput>,
    /// What the new checkout's agent is asked first.
    pub(crate) prompt: Entity<crate::multiline_input::MultilineInput>,
    /// The branch the dialog opened with, proposed again once the name has
    /// nothing to derive a branch from.
    proposal: String,
    /// The branch the dialog itself last put in the draft. The draft follows
    /// the name only while it still reads this, so a branch the user typed
    /// is never replaced.
    written: String,
    /// Indices into the open tab's listing, in listed order.
    pub(super) filtered: Vec<usize>,
    /// How many rows the search keeps in each tab, in `Tab::ALL` order.
    hits: [usize; Tab::ALL.len()],
    pub(super) selected: usize,
    pub(super) scroll: UniformListScrollHandle,
    /// The search, trimmed and lowercased once for every listing.
    query: String,
    pub(super) lookup: repo_items::Lookup,
    pub(super) checkouts: Checkouts,
    pub(super) branches: Branches,
    /// The branch form's base: the commit a typed branch starts from.
    pub(crate) base: super::worktree_base::BasePicker,
    /// The submitted row, kept until the checkout request finishes.
    pub(super) pending: Option<Pending>,
    /// The picked row and its draft, including while a request is pending.
    pub(super) review: Option<Review>,
    _subscriptions: [Subscription; 2],
}

impl WorktreeSource {
    /// Search every listing for `query` and rebuild the open tab's rows.
    /// Checkouts match on path, label and branch; GitHub rows on number, title
    /// and author, as the theme picker matches names.
    pub(super) fn filter(&mut self, query: &str) {
        self.query = query.trim().to_lowercase();
        self.refresh();
    }

    /// Rerun the current search after a listing arrived or the tab changed.
    pub(super) fn refresh(&mut self) {
        for tab in Tab::ALL {
            self.hits[tab.index()] = self.matching(tab).len();
        }
        self.filtered = self.matching(self.tab);
        self.selected = 0;
        self.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
    }

    fn matching(&self, tab: Tab) -> Vec<usize> {
        let query = self.query.as_str();
        let keep = |(index, matched): (usize, bool)| matched.then_some(index);
        match tab {
            Tab::New => Vec::new(),
            Tab::Existing => self
                .checkouts
                .entries
                .iter()
                .map(|entry| entry.matches(query))
                .enumerate()
                .filter_map(keep)
                .collect(),
            Tab::Branches => self
                .branches
                .entries
                .iter()
                .map(|branch| branch.matches(query))
                .enumerate()
                .filter_map(keep)
                .collect(),
            Tab::Items(kind) => self
                .lookup
                .items
                .iter()
                .map(|item| {
                    item.kind == kind && (query.is_empty() || item.search_key().contains(query))
                })
                .enumerate()
                .filter_map(keep)
                .collect(),
        }
    }

    pub(super) fn row(&self, row: usize) -> Option<Row<'_>> {
        let index = *self.filtered.get(row)?;
        match self.tab {
            Tab::New => None,
            Tab::Existing => self.checkouts.entries.get(index).map(Row::Checkout),
            Tab::Branches => self.branches.entries.get(index).map(Row::Branch),
            Tab::Items(_) => self.lookup.items.get(index).map(Row::Item),
        }
    }

    #[cfg(test)]
    pub(super) fn item(&self, row: usize) -> Option<&Item> {
        match self.row(row)? {
            Row::Item(item) => Some(item),
            Row::Checkout(_) | Row::Branch(_) => None,
        }
    }

    /// How many of `tab`'s rows the search kept, once its listing has arrived.
    pub(super) fn hits(&self, tab: Tab) -> Option<usize> {
        let listed = match tab {
            Tab::New => false,
            Tab::Existing => self.checkouts.listed,
            Tab::Branches => self.branches.listed,
            Tab::Items(_) => self.lookup.listed(),
        };
        listed.then(|| self.hits[tab.index()])
    }

    /// How many of the open tab's listed rows the search kept, and how many
    /// there were, for the count line above the list.
    pub(super) fn counts(&self) -> (usize, usize) {
        let total = match self.tab {
            Tab::New => 0,
            Tab::Existing => self.checkouts.entries.len(),
            Tab::Branches => self.branches.entries.len(),
            Tab::Items(kind) => self
                .lookup
                .items
                .iter()
                .filter(|item| item.kind == kind)
                .count(),
        };
        (self.filtered.len(), total)
    }

    /// A creation is under way, so the list must not start another.
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// Keep what the daemon listed that no workspace has open yet.
    fn apply_checkouts(&mut self, result: crate::state::DialogResponse) {
        self.checkouts.request = None;
        match result {
            Err(error) => self.checkouts.message = Some(error.to_string()),
            Ok(response) => {
                if let Some(error) = response.get("error") {
                    let (code, message) = super::endpoint_error(error);
                    self.checkouts.message = Some(format!("{code}: {message}"));
                } else {
                    match super::worktree_open::listing(&response) {
                        Ok((_, entries)) => {
                            self.checkouts.entries = entries
                                .into_iter()
                                .filter(|entry| entry.open_workspace_id.is_none())
                                .collect();
                            self.checkouts.listed = true;
                            self.checkouts.message = None;
                        }
                        Err(error) => self.checkouts.message = Some(error.to_string()),
                    }
                }
            }
        }
        self.refresh();
    }

    /// A correlated request replaces the window's one dialog answer slot, so a
    /// listing still in flight can no longer be answered and is asked again.
    pub(super) fn superseded(&mut self) {
        self.checkouts.request = None;
    }
}

impl SheprdWindow {
    /// Whether the worktree comes from a listing on the current host,
    /// including while Moonframe shows its selection for review.
    pub(crate) fn worktree_listing(&self) -> bool {
        self.workspace_dialog_page() == Some(Page::Dialog(WorkspaceAction::NewWorktree))
            && self
                .menu
                .worktree
                .as_ref()
                .is_some_and(|source| source.tab != Tab::New)
    }

    /// Whether the shared search field has focus, so typing belongs to it even
    /// while the branch form is showing.
    pub(crate) fn worktree_search_focused(&self, window: &gpui::Window, cx: &gpui::App) -> bool {
        self.workspace_dialog_page() == Some(Page::Dialog(WorkspaceAction::NewWorktree))
            && self
                .menu
                .worktree
                .as_ref()
                .is_some_and(|source| source.search.read(cx).focus.is_focused(window))
    }

    /// Whether the branch form's name field has focus, so its typing, Enter
    /// aside, never reaches the branch draft.
    pub(crate) fn worktree_name_focused(&self, window: &gpui::Window, cx: &gpui::App) -> bool {
        self.workspace_dialog_page() == Some(Page::Dialog(WorkspaceAction::NewWorktree))
            && self
                .menu
                .worktree
                .as_ref()
                .is_some_and(|source| source.name.read(cx).focus.is_focused(window))
    }

    /// The trimmed name typed for the new workspace, when there is one.
    pub(super) fn worktree_name(&self, cx: &gpui::App) -> Option<String> {
        let source = self.menu.worktree.as_ref()?;
        let name = source
            .review
            .as_ref()
            .map_or_else(
                || source.name.read(cx).text(),
                |review| review.name.as_str(),
            )
            .trim();
        (!name.is_empty()).then(|| name.to_owned())
    }

    pub(super) fn open_worktree_source(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let search = cx.new(SearchInput::new);
        search.update(cx, |input, cx| {
            input.set_placeholder_with(|| fl!("worktree-source-search"), cx);
            input.set_appearance(self.config.ui.clone(), self.theme.clone(), cx);
        });
        let subscription = cx.subscribe_in(
            &search,
            window,
            |this, search, _: &crate::search_input::Changed, window, cx| {
                let text = search.read(cx).text().to_owned();
                this.with_worktree(|this| this.search_worktree_sources(&text, window, cx));
            },
        );
        let name = cx.new(SearchInput::new);
        name.update(cx, |input, cx| {
            input.set_placeholder_with(|| fl!("worktree-source-default-name"), cx);
            input.set_appearance(self.config.ui.clone(), self.theme.clone(), cx);
        });
        let naming = cx.subscribe_in(
            &name,
            window,
            |this, _, _: &crate::search_input::Changed, _, cx| {
                this.with_worktree(|this| this.follow_worktree_name(cx))
            },
        );
        // The branch is what most people type; the name is optional, since an
        // empty one lets the daemon name the workspace. The proposal starts
        // selected, so typing replaces it.
        window.focus(&self.menu.focus, cx);
        let proposal = self
            .menu
            .input
            .as_ref()
            .map(|input| input.text.clone())
            .unwrap_or_default();
        let linked = self
            .menu
            .target
            .as_ref()
            .and_then(|target| target.base.clone());
        let base = super::worktree_base::BasePicker::new(linked, cx);
        let prompt = self.new_worktree_prompt(cx);
        self.menu.worktree = Some(WorktreeSource {
            tab: Tab::New,
            raise: 0,
            backend: None,
            backend_probe: None,
            last_backend: crate::worktree_landing::Remembered::backend(cx),
            search,
            name,
            prompt,
            written: proposal.clone(),
            proposal,
            filtered: Vec::new(),
            hits: Default::default(),
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            query: String::new(),
            lookup: Default::default(),
            checkouts: Default::default(),
            branches: Default::default(),
            base,
            pending: None,
            review: None,
            _subscriptions: [subscription, naming],
        });
        // Both are cheap and local, so their counts are ready before a tab is
        // opened; GitHub waits for its tab or the first search. Without a
        // GitHub account the listing starts now: a GitLab project lists its
        // issues without one, and its tab can only open once that is known.
        self.probe_worktree_backends(cx);
        self.list_checkouts(cx);
        self.list_branches(cx);
        self.list_worktree_bases(cx);
        if !self.pr_signed_in() {
            self.list_repo_items();
        }
    }

    /// The listed repository is a GitLab project.
    pub(super) fn worktree_on_gitlab(&self) -> bool {
        self.menu.worktree_source().is_some_and(|source| {
            matches!(
                source.lookup.forge(),
                Some(repo_items::Forge::GitLab { .. })
            )
        })
    }

    /// Whether `tab` can be opened: the pull request and issue tabs need a
    /// GitHub account, except a GitLab project's issues, which do not; a
    /// GitLab project lists no pull requests.
    pub(super) fn worktree_tab_enabled(&self, tab: Tab) -> bool {
        let gitlab = self.worktree_on_gitlab();
        match tab.kind() {
            None => true,
            Some(Kind::Issue) => gitlab || self.pr_signed_in(),
            Some(Kind::PullRequest) => !gitlab && self.pr_signed_in(),
        }
    }

    /// Propose the branch for the name just typed, in place of the proposal
    /// the dialog made before. Once the user has edited the branch draft it
    /// is theirs, and the name no longer reaches it.
    fn follow_worktree_name(&mut self, cx: &mut Context<Self>) {
        let (Some(source), Some(input)) = (&mut self.menu.worktree, &mut self.menu.input) else {
            return;
        };
        if input.text != source.written {
            return;
        }
        let branch = crate::worktree::branch_for_name(source.name.read(cx).text())
            .unwrap_or_else(|| source.proposal.clone());
        if branch == source.written {
            return;
        }
        // A fresh draft, so it is selected like the first proposal and painted
        // from its start rather than at the scroll a longer one needed.
        *input = DialogInput::branch(branch.clone());
        source.written = branch;
        cx.notify();
    }

    /// Apply a change to the shared search. It searches every listing, so the
    /// GitHub one is started by the first search rather than waiting for its
    /// tab, and typing into it from the branch form moves to the first tab
    /// that matched.
    fn search_worktree_sources(
        &mut self,
        text: &str,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = &mut self.menu.worktree else {
            return;
        };
        source.filter(text);
        let searching = !source.query.is_empty();
        let jump = (source.tab == Tab::New && searching)
            .then(|| {
                Tab::ALL
                    .into_iter()
                    .find(|tab| source.hits(*tab).is_some_and(|hits| hits > 0))
            })
            .flatten();
        if searching {
            if !source.checkouts.listed {
                self.list_checkouts(cx);
            }
            if self.pr_signed_in() || self.worktree_on_gitlab() {
                self.list_repo_items();
            }
        }
        if let Some(tab) = jump {
            self.select_worktree_tab(tab, window, cx);
        }
        cx.notify();
    }

    /// Move to `tab`, focusing whichever field that tab types into and starting
    /// its listing if it has none yet.
    pub(crate) fn show_existing_worktrees(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.with_worktree(|this| this.select_worktree_tab(Tab::Existing, window, cx));
    }

    pub(super) fn select_worktree_tab(
        &mut self,
        tab: Tab,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if !self.worktree_tab_enabled(tab) {
            return;
        }
        let Some(source) = &mut self.menu.worktree else {
            return;
        };
        if source.busy() {
            return;
        }
        if source.review.take().is_some() {
            self.menu.error = None;
        }
        if source.tab != tab {
            source.tab = tab;
            source.refresh();
        }
        let search = source.search.clone();
        let retry_branches = !source.branches.listed && !source.branches.loading;
        let list_checkouts = !source.checkouts.listed && source.checkouts.request.is_none();
        match tab {
            Tab::Existing if list_checkouts => self.list_checkouts(cx),
            Tab::Branches if retry_branches => self.list_branches(cx),
            Tab::Items(_) => self.list_repo_items(),
            _ => {}
        }
        if self.menu.page.is_some() {
            let focus = if tab == Tab::New {
                self.menu.focus.clone()
            } else {
                search.read(cx).focus.clone()
            };
            window.focus(&focus, cx);
        }
        self.refresh_worktree_landing_host(cx);
        cx.notify();
    }

    /// List through the same slot the form uses to open a checkout.
    /// The standalone window has its own slot alongside the main menu.
    fn list_checkouts(&mut self, cx: &mut Context<Self>) {
        // Git keeps a kept workspace's checkouts; the app lists them itself.
        if self.kept_checkout().is_some() {
            self.list_kept_checkouts(cx);
            return;
        }
        if self.menu.creation.is_some()
            || self
                .removal
                .as_ref()
                .is_some_and(|removal| removal.pending.is_some())
        {
            return;
        }
        let result = (|| {
            if !self.menu_target_current() {
                return Err(crate::Error::StaleConnection);
            }
            if !self.live.status.is_connected() {
                return Err(crate::Error::NotConnected);
            }
            let target = self
                .menu
                .target
                .as_ref()
                .ok_or(crate::Error::StaleWorkspace)?;
            self.request_checkout_direct(
                &target.boot_id,
                Method::WorktreeList,
                target.list_params(),
            )
        })();
        let Some(source) = &mut self.menu.worktree else {
            return;
        };
        match result {
            Ok(id) => {
                source.checkouts.request = Some(id);
                source.checkouts.message = None;
            }
            Err(error) => source.checkouts.message = Some(error.to_string()),
        }
    }

    /// Apply the daemon's worktree list when it is the answer the dialog is
    /// waiting for.
    pub(super) fn apply_checkout_list(&mut self, cx: &mut Context<Self>) {
        let slot = self.checkout_slot();
        let Some(source) = &mut self.menu.worktree else {
            return;
        };
        let Some(request) = source.checkouts.request.as_deref() else {
            return;
        };
        let Some((id, Some(result))) = slot.reply(&self.live) else {
            return;
        };
        if id != request {
            return;
        }
        source.apply_checkouts(result.clone());
        cx.notify();
    }

    /// Read branches on the selected host off the UI thread.
    fn list_branches(&mut self, cx: &mut Context<Self>) {
        let input = self.branch_repository_input();
        let target = self.endpoints[self.selected_endpoint]
            .connection
            .target
            .clone();
        let endpoint = self.menu.endpoint_target;
        let Some(source) = &mut self.menu.worktree else {
            return;
        };
        let input = match input {
            Ok(input) => input,
            Err(error) => {
                source.branches.message = Some(error.to_string());
                return;
            }
        };
        let work = cx.background_executor().spawn(async move {
            repo_items::list_branches_on(
                &target,
                &input,
                &std::sync::atomic::AtomicBool::new(false),
            )
        });
        let request = source.search.entity_id();
        source.branches.loading = true;
        source.branches.message = None;
        source.branches.task = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.with_worktree(|this| {
                    if this.menu.endpoint_target != endpoint {
                        return;
                    }
                    let Some(source) = this
                        .menu
                        .worktree
                        .as_mut()
                        .filter(|source| source.search.entity_id() == request)
                    else {
                        return;
                    };
                    let branches = &mut source.branches;
                    branches.loading = false;
                    match result {
                        Ok(entries) => {
                            branches.entries = entries;
                            branches.listed = true;
                        }
                        Err(error) => branches.message = Some(error.to_string()),
                    }
                    source.refresh();
                    cx.notify();
                })
            });
        }));
    }

    /// Ask for the repository's open pull requests and issues. One listing
    /// serves both tabs, and it is only requested once per opened dialog.
    fn list_repo_items(&mut self) {
        let Some(source) = &self.menu.worktree else {
            return;
        };
        if source.lookup.listed() || source.lookup.loading {
            return;
        }
        match self.repo_items_request() {
            Ok((input, token)) => {
                if let Some(source) = &mut self.menu.worktree {
                    source.lookup.list(input, token);
                }
            }
            Err(error) => {
                if let Some(source) = &mut self.menu.worktree {
                    source.lookup.message = Some(error.to_string());
                }
            }
        }
    }

    /// The repository for the host-scoped branch reader. Herdr 1 retains its
    /// verified local route; app-kept folders can be on any supported host.
    pub(in crate::menu) fn branch_repository_input(
        &self,
    ) -> crate::Result<crate::pull_request::Input> {
        if self.menu.target.is_none() || !self.menu_target_current() {
            return Err(crate::Error::StaleWorkspace);
        }
        if let Some(checkout) = self.kept_checkout() {
            let target = self
                .menu
                .target
                .as_ref()
                .ok_or(crate::Error::StaleWorkspace)?;
            let sessions = self.sessions(self.selected_endpoint);
            let workspace = sessions
                .core
                .as_ref()
                .and_then(|session| session.workspace(&target.id))
                .ok_or(crate::Error::StaleWorkspace)?;
            let mut input = crate::pull_request::kept_input(workspace, self.selected_is_remote())
                .ok_or(crate::Error::StaleWorkspace)?;
            input.checkout = Some(checkout);
            return Ok(input);
        }
        if self.selected_endpoint != 0 || !self.live.local_daemon_peer {
            return Err(sheprd_github::pull_request::Error::UntrustedEndpoint.into());
        }
        self.menu_target_input(&crate::pull_request::Origin::Local)
    }

    /// The checkout to read and the accounts to read it with: GitHub's, when
    /// one is connected, and where this window keeps GitLab tokens (none in
    /// a headless window).
    pub(super) fn repo_items_request(
        &self,
    ) -> crate::Result<(repo_items::Target, repo_items::Accounts)> {
        if !self.menu_target_current() {
            return Err(crate::Error::StaleWorkspace);
        }
        // A kept workspace needs no daemon: its repository is read here.
        if self.kept_checkout().is_none() && !self.live.status.is_connected() {
            return Err(crate::Error::NotConnected);
        }
        let host = self
            .pr_origin()
            .ok_or(sheprd_github::pull_request::Error::UntrustedEndpoint)?;
        let input = self.menu_target_input(&host)?;
        let accounts = repo_items::Accounts {
            github: self.pr_tokens(),
            gitlab: self.gitlab_store().unwrap_or_default(),
        };
        Ok((repo_items::Target { host, input }, accounts))
    }

    /// The layout lets the user review a pick before opening or creating it.
    pub(super) fn pick_worktree_row(&mut self, row: usize, cx: &mut Context<Self>) {
        let hosted = self.luau_new_worktree_open();
        let Some(source) = &mut self.menu.worktree else {
            return;
        };
        if source.busy() || source.review.is_some() || self.menu.creation.is_some() {
            return;
        }
        let Some(picked) = source.row(row) else {
            return;
        };
        if hosted {
            source.review = Some(Review::new(picked));
            source.selected = row;
            self.menu.error = None;
            cx.notify();
            return;
        }
        let pending = match picked {
            Row::Item(item) => Pending::Item(item.clone()),
            Row::Branch(branch) => Pending::Branch(branch.clone()),
            Row::Checkout(entry) => Pending::Checkout(entry.path.clone()),
        };
        self.begin_worktree_pick(pending, cx);
    }

    pub(super) fn begin_worktree_pick(&mut self, pending: Pending, cx: &mut Context<Self>) {
        self.menu.error = None;
        if let Pending::Item(item) = &pending
            && item.head.is_some()
        {
            // A PR branch may exist only on the remote. Refresh it on submit.
            match self.repo_items_request() {
                Ok((input, token)) => {
                    if let Some(source) = &mut self.menu.worktree {
                        source.lookup.fetch_branch(input, token, item);
                        source.pending = Some(pending);
                    }
                }
                Err(error) => self.menu.error = Some(error.to_string()),
            }
            cx.notify();
        } else {
            if let Some(source) = &mut self.menu.worktree {
                source.pending = Some(pending.clone());
            }
            self.submit_pick(&pending, cx);
        }
    }

    /// Drain the listing worker: report what it found, and queue the creation a
    /// finished branch fetch was preparing for.
    pub(crate) fn poll_worktree_source(&mut self, cx: &mut Context<Self>) {
        self.with_worktree(|this| this.poll_worktree_lookup(cx));
    }

    fn poll_worktree_lookup(&mut self, cx: &mut Context<Self>) {
        self.probe_worktree_backends(cx);
        let Some(source) = &mut self.menu.worktree else {
            return;
        };
        if !source.lookup.poll() {
            return;
        }
        // The listing can show that the open tab is one this repository does
        // not have, as a GitLab project's pull request tab: its issues open
        // instead, typed into by the same search field.
        let current = source.tab;
        let issues = Tab::Items(Kind::Issue);
        let moved = (!self.worktree_tab_enabled(current) && self.worktree_tab_enabled(issues))
            .then_some(issues);
        let Some(source) = &mut self.menu.worktree else {
            return;
        };
        if let Some(tab) = moved {
            source.tab = tab;
        }
        let ready = source.lookup.ready.take();
        source.refresh();
        let pending = match (ready, &source.pending) {
            // The fetch succeeded for the branch that is still being created.
            (Some(branch), Some(Pending::Item(item))) if item.branch() == branch => {
                source.pending.clone()
            }
            (Some(_), _) => None,
            (None, _) => {
                // A failed fetch leaves nothing to create; its message is shown.
                if source.lookup.message.is_some()
                    && matches!(source.pending, Some(Pending::Item(_)))
                {
                    source.pending = None;
                    if source.review.is_some() {
                        self.menu.error.clone_from(&source.lookup.message);
                    }
                }
                None
            }
        };
        match pending {
            Some(pending) => self.submit_pick(&pending, cx),
            None => cx.notify(),
        }
    }
}

/// The request a picked row makes: an existing checkout is opened, anything
/// else goes through the same `worktree.create` validation a typed branch does.
pub(super) fn pick_request(
    target: &super::WorkspaceTarget,
    snapshot: &sheprd_client::protocol::ClientShellSnapshot,
    pending: &Pending,
) -> crate::Result<(Method, serde_json::Value)> {
    match pending {
        Pending::Item(item) => item_request(target, snapshot, item),
        Pending::Branch(branch) => {
            target.request(snapshot, WorkspaceAction::NewWorktree, &branch.name)
        }
        Pending::Checkout(path) => target.request(snapshot, WorkspaceAction::OpenWorktree, path),
    }
}

/// The `worktree.create` a picked row asks for. It goes through the same
/// validation a typed branch does; only the base and the label differ, and
/// neither widens what may be created.
///
/// A pull request's head may exist only on its remote, so its base names the
/// ref the fetch just updated (a dedicated PR ref for forks). The daemon checks out a branch
/// that already exists locally and ignores the base in that case. An issue's
/// branch is new, so it keeps the dialog's default base of `HEAD`.
pub(super) fn item_request(
    target: &super::WorkspaceTarget,
    snapshot: &sheprd_client::protocol::ClientShellSnapshot,
    item: &Item,
) -> crate::Result<(Method, serde_json::Value)> {
    let branch = item.branch();
    let (method, mut params) = target.request(snapshot, WorkspaceAction::NewWorktree, &branch)?;
    if item.head.is_some() {
        params["base"] = item.base_ref().into();
    }
    // The checkout is named for what it is for, so the sidebar shows it too.
    params["label"] = item.label().into();
    Ok((method, params))
}

/// Finished listings, for tests that drive the tabs without a network, a
/// daemon or a repository.
#[cfg(test)]
impl WorktreeSource {
    pub(crate) fn install(&mut self, origin: repo_items::Origin, items: Vec<Item>) {
        self.lookup.install_forge(origin.forge.clone());
        self.lookup.origin = Some(origin);
        self.lookup.items = items;
        self.lookup.loading = false;
        self.refresh();
    }

    pub(crate) fn install_branches(&mut self, branches: Vec<Branch>) {
        self.branches = Branches {
            entries: branches,
            listed: true,
            ..Default::default()
        };
        self.refresh();
    }

    pub(super) fn install_checkouts(&mut self, response: serde_json::Value) {
        self.apply_checkouts(Ok(response));
    }
}

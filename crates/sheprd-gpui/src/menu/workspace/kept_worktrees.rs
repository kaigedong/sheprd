//! Worktrees of a workspace the app keeps for Herdr 2. herdr-core keeps no
//! worktrees, so the app makes, lists, and removes checkouts itself through
//! `sheprd_remote::work`, as fan-out and dispatch do on Herdr 2, and keeps a
//! workspace for each new checkout, whose first tab lands where the dialog
//! said: its shell, or an agent started in one, on the originating host.

use crate::{
    SheprdWindow,
    i18n::{Localize, fl},
    menu::{worktree_open::Entry, worktree_source::Pending},
};
use gpui::*;
use sheprd_client::ConnectTarget;
use sheprd_remote::work;
use std::{path::Path, sync::atomic::AtomicBool};

/// What a kept workspace's new worktree dialog asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    /// A new checkout of `branch`, from `base` unless the branch exists.
    Create {
        branch: String,
        base: String,
        label: Option<String>,
    },
    /// A checkout Git already has, opened as it is.
    Open { path: String },
}

impl Ask {
    /// What a picked row of the dialog asks for, as `pick_request` says for
    /// Herdr 1: an existing checkout opens; a branch, pull request, or
    /// issue gets a new checkout.
    pub(in crate::menu) fn of(pending: &Pending, base: String) -> crate::Result<Self> {
        Ok(match pending {
            Pending::Checkout(path) => Self::Open { path: path.clone() },
            Pending::Branch(branch) => {
                crate::worktree::validate_branch(&branch.name)?;
                Self::Create {
                    branch: branch.name.clone(),
                    base,
                    label: None,
                }
            }
            Pending::Item(item) => {
                let branch = item.branch();
                crate::worktree::validate_branch(&branch)?;
                Self::Create {
                    branch,
                    // A pull request's head may exist only on its remote, so
                    // it starts from the ref the fetch just updated.
                    base: if item.head.is_some() {
                        item.base_ref()
                    } else {
                        base
                    },
                    label: Some(item.label()),
                }
            }
        })
    }
}

/// Git work for a kept workspace that finished off the UI thread.
#[derive(Debug)]
pub(crate) enum KeptDone {
    /// A checkout made or opened for `request`, and where it lands.
    Checkout {
        request: String,
        landing: Box<Landing>,
        result: crate::Result<(Ask, String)>,
    },
    /// A linked checkout removed for `request`, whose kept `workspace`
    /// closes with it.
    Removed {
        request: String,
        /// The host the workspace is kept for, whichever is shown when the
        /// removal finishes.
        scope: crate::browser::Scope,
        target: ConnectTarget,
        workspace: String,
        result: crate::Result<()>,
    },
}

/// Where a new checkout lands, read from the dialog when it was asked for.
#[derive(Debug)]
pub(crate) struct Landing {
    /// The name the dialog gave the workspace, else its folder's.
    pub(super) label: Option<String>,
    /// The landing chosen; `None` lands in a shell.
    pub(super) chosen: Option<crate::worktree_landing::Landing>,
    /// What the chosen agent is asked first.
    pub(super) prompt: Option<String>,
    pub(super) backend: Option<crate::menu::worktree_backend::Backend>,
    /// The repository group the sidebar unfolds to show the checkout.
    pub(super) group: Option<String>,
    /// The repository, whose dispatch ranking learns this computer's pick.
    pub(super) repo: Option<String>,
    /// The device the checkout was asked on, which that ranking names.
    pub(super) endpoint: String,
    pub(super) target: ConnectTarget,
    /// The pull request or issue note the new checkout gets.
    pub(super) note: Option<crate::menu::worktree_source::Note>,
    /// A reused checkout's pull result, shown once its workspace opens.
    pub(super) notice: Option<String>,
    /// The setup script a new checkout runs once its workspace is kept, as
    /// Herdr 1 runs one in a new worktree's tab; its folder is set once Git
    /// made it.
    pub(super) setup: Option<Box<crate::worktree_scripts::Launch>>,
    /// Whether its workspace comes to the front once kept. A creation from
    /// the command line leaves the person's workspace in front.
    pub(super) focus: bool,
    /// Told how a creation from the command line ended.
    pub(super) answer: Option<super::kept_request::Asked>,
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
impl Landing {
    /// A landing in a shell, named `label`, for tests that finish Git work
    /// without running Git.
    pub(crate) fn shell(label: Option<&str>, target: ConnectTarget) -> Self {
        Self {
            label: label.map(str::to_owned),
            chosen: None,
            prompt: None,
            backend: None,
            group: None,
            repo: None,
            endpoint: crate::endpoint::LOCAL.into(),
            target,
            note: None,
            notice: None,
            setup: None,
            focus: true,
            answer: None,
        }
    }

    /// A command-line creation's landing in a herdr-core shell, kept in the
    /// background, telling `answer` how it ended.
    pub(crate) fn in_background(
        target: ConnectTarget,
        answer: super::kept_request::Answer,
        branch: &str,
    ) -> Self {
        Self {
            backend: Some(crate::menu::worktree_backend::Backend::CORE),
            focus: false,
            answer: Some(super::kept_request::Asked::new(answer, branch)),
            ..Self::shell(None, target)
        }
    }

    pub(crate) fn reused(endpoint: &str, target: ConnectTarget, pulled: crate::Result<()>) -> Self {
        Self {
            endpoint: endpoint.to_owned(),
            notice: Some(super::reuse::pull_notice(pulled)),
            ..Self::shell(None, target)
        }
    }
}

/// A checkout to make or open in a kept workspace's repository, and where
/// it lands once Git is done.
pub(in crate::menu) struct CheckoutRequest {
    /// The folder Git reads and branches the repository through.
    pub(in crate::menu) checkout: String,
    pub(in crate::menu) ask: Ask,
    /// The remote and ref an existing checkout of the branch pulls from.
    pub(in crate::menu) remote: Option<(String, String)>,
    pub(in crate::menu) landing: Landing,
}

struct CarriedOut {
    ask: Ask,
    path: String,
    pulled: Option<crate::Result<()>>,
}

/// `checkout`, made or opened as `ask` says. Blocking.
fn carry_out(
    target: &ConnectTarget,
    checkout: &str,
    ask: Ask,
    remote: Option<(String, String)>,
) -> crate::Result<CarriedOut> {
    let host = work::host_for_kept(target)?;
    let cancelled = AtomicBool::new(false);
    let mut pulled = None;
    let path = match &ask {
        Ask::Open { path } => work::open(&host, checkout, path, &cancelled)?,
        Ask::Create {
            branch,
            base,
            label,
        } => {
            let repository = work::Repository::Herdr2 {
                checkout: checkout.to_owned(),
            };
            let new = work::NewWorktree {
                branch,
                base,
                label: label.as_deref(),
            };
            match work::create(&host, &repository, &new, &cancelled) {
                Ok(created) => created.path,
                Err(error) => {
                    let existing =
                        work::list(&host, checkout, &cancelled)
                            .ok()
                            .and_then(|entries| {
                                entries.into_iter().find(|entry| {
                                    !entry.bare
                                        && !entry.prunable
                                        && !entry.detached
                                        && entry.branch.as_deref() == Some(branch.as_str())
                                })
                            });
                    let Some(existing) = existing else {
                        return Err(error.into());
                    };
                    pulled = Some(
                        work::pull_existing(
                            &host,
                            checkout,
                            &existing.path,
                            branch,
                            remote
                                .as_ref()
                                .map(|(remote, reference)| (remote.as_str(), reference.as_str())),
                            &cancelled,
                        )
                        .map_err(crate::Error::from),
                    );
                    existing.path
                }
            }
        }
    };
    let ask = if pulled.is_some() {
        Ask::Open { path: path.clone() }
    } else {
        ask
    };
    Ok(CarriedOut { ask, path, pulled })
}

impl SheprdWindow {
    /// The folder of the kept workspace the menu is for, which its
    /// repository is read and branched through.
    pub(in crate::menu) fn kept_checkout(&self) -> Option<String> {
        let target = self
            .menu
            .target
            .as_ref()
            .filter(|target| target.keeper == sheprd_session::Keeper::App)?;
        // Git runs on the shown host, so a menu left on a workspace another
        // host keeps must not reach its folder through this one.
        if !self.is_kept_workspace(&target.id) {
            return None;
        }
        match &target.source {
            super::Source::Directory(cwd) if !cwd.is_empty() => Some(cwd.clone()),
            _ => None,
        }
    }

    /// Lists the repository's checkouts for the dialog's Existing tab: those
    /// no kept workspace has open, as Herdr 1 lists the ones none of its
    /// workspaces has.
    pub(in crate::menu) fn list_kept_checkouts(&mut self, cx: &mut Context<Self>) {
        let Some(checkout) = self.kept_checkout() else {
            return;
        };
        let endpoint = &self.endpoints[self.selected_endpoint];
        let scope = crate::browser::scope(endpoint);
        let target = endpoint.connection.target.clone();
        // Marked as asked, so a search or tab switch meanwhile does not ask
        // again; no daemon answer can carry this name.
        let Some(source) = self
            .menu
            .worktree
            .as_mut()
            .filter(|s| s.checkouts.request.is_none())
        else {
            return;
        };
        let request = format!("kept-{}", uuid::Uuid::new_v4().simple());
        source.checkouts.request = Some(request.clone());
        let listed = cx.background_executor().spawn(async move {
            let host = work::host_for_kept(&target)?;
            Ok::<_, crate::Error>(work::list(&host, &checkout, &AtomicBool::new(false))?)
        });
        cx.spawn(async move |this, cx| {
            let result = listed.await;
            let _ = this.update(cx, |this, cx| {
                this.with_worktree(|this| {
                    let open: Vec<_> = match &result {
                        Ok(checkouts) => checkouts
                            .iter()
                            .map(|checkout| {
                                this.kept_workspace_in(&scope, Path::new(&checkout.path), cx)
                            })
                            .collect(),
                        Err(_) => Vec::new(),
                    };
                    // Only the dialog that asked: a newer one has its own listing.
                    let Some(source) = this.menu.worktree.as_mut().filter(|source| {
                        source.checkouts.request.as_deref() == Some(request.as_str())
                    }) else {
                        return;
                    };
                    source.checkouts.request = None;
                    match result {
                        Ok(checkouts) => {
                            source.checkouts.entries = checkouts
                                .into_iter()
                                .zip(open)
                                .filter(|(checkout, open)| {
                                    open.is_none() && !checkout.bare && !checkout.prunable
                                })
                                .map(|(checkout, _)| Entry::from(checkout))
                                .collect();
                            source.checkouts.listed = true;
                            source.checkouts.message = None;
                        }
                        Err(error) => source.checkouts.message = Some(error.localize()),
                    }
                    source.refresh();
                    cx.notify();
                })
            });
        })
        .detach();
    }

    /// Makes or opens the checkout `ask` names off the UI thread; the next
    /// tick keeps a workspace for it and lands its first tab as the dialog
    /// chose, even once the dialog has closed. A refusal leaves the dialog
    /// open with Git's own words.
    pub(in crate::menu) fn submit_kept_checkout(&mut self, ask: Ask, cx: &mut Context<Self>) {
        if self.menu.creation.is_some() {
            return;
        }
        let checkout = match self.creation_checkout() {
            Ok(path) => path,
            Err(error) => {
                if let Some(source) = &mut self.menu.worktree {
                    source.pending = None;
                }
                self.menu.error = Some(error.localize());
                cx.notify();
                return;
            }
        };
        let request = format!("kept-{}", uuid::Uuid::new_v4().simple());
        self.menu.creation = Some(request.clone());
        self.menu.error = None;
        let checkout = self.dialog_checkout_request(checkout, ask, cx);
        if let Some(backend) = checkout.landing.backend {
            self.remember_worktree_backend(backend, cx);
        }
        self.start_kept_checkout(request, checkout, cx);
        cx.notify();
    }

    /// What the dialog asks of `checkout`, and where it lands. Read now: the
    /// dialog may close before Git is done.
    fn dialog_checkout_request(&self, checkout: String, ask: Ask, cx: &App) -> CheckoutRequest {
        // An explicit Open can start a fresh tab. A checkout found while
        // recovering a failed Create must never receive the drafted prompt.
        let launch = matches!(ask, Ask::Create { .. })
            || (self
                .menu
                .worktree
                .as_ref()
                .is_some_and(|source| source.review.is_some())
                && self.worktree_backend() != crate::menu::worktree_backend::Backend::HERDR);
        let picker = self.menu.landing.as_ref().filter(|_| launch);
        let landing = Landing {
            backend: launch.then(|| self.worktree_backend()),
            label: match &ask {
                Ask::Create { label, .. } => label.clone().or_else(|| self.worktree_name(cx)),
                Ask::Open { .. } if launch => self.worktree_name(cx),
                Ask::Open { .. } => None,
            },
            chosen: picker.map(|picker| picker.chosen),
            prompt: picker.and_then(|picker| picker.prompt.clone()),
            group: self
                .menu
                .target
                .as_ref()
                .and_then(|target| target.worktree.as_ref())
                .map(|tree| tree.key.clone()),
            repo: self.menu.dispatch_repo(),
            endpoint: self.endpoints[self.selected_endpoint].id.clone(),
            target: self.endpoints[self.selected_endpoint]
                .connection
                .target
                .clone(),
            note: matches!(ask, Ask::Create { .. })
                .then(|| self.worktree_note())
                .flatten(),
            notice: None,
            setup: matches!(ask, Ask::Create { .. })
                .then(|| self.kept_setup_launch())
                .flatten()
                .map(Box::new),
            focus: true,
            answer: None,
        };
        let remote = super::reuse::pull_remote(
            self.menu
                .worktree
                .as_ref()
                .and_then(|source| source.pending.as_ref()),
        );
        CheckoutRequest {
            checkout,
            ask,
            remote,
            landing,
        }
    }

    /// Runs Git for `checkout` off the UI thread, then queues the result
    /// under `request` for [`Self::poll_kept_worktree`] to land.
    pub(in crate::menu) fn start_kept_checkout(
        &mut self,
        request: String,
        checkout: CheckoutRequest,
        cx: &mut Context<Self>,
    ) {
        let CheckoutRequest {
            checkout,
            ask,
            remote,
            mut landing,
        } = checkout;
        let target = landing.target.clone();
        let work = cx
            .background_executor()
            .spawn(async move { carry_out(&target, &checkout, ask, remote) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                let result = result.map(|done| {
                    if let Some(pulled) = done.pulled {
                        landing.notice = Some(super::reuse::pull_notice(pulled));
                    }
                    (done.ask, done.path)
                });
                this.kept_worktree_done.push(KeptDone::Checkout {
                    request,
                    landing: Box::new(landing),
                    result,
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Lands Git work a kept workspace's dialog finished off the UI thread.
    pub(crate) fn poll_kept_worktree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for done in std::mem::take(&mut self.kept_worktree_done) {
            if matches!(&done, KeptDone::Checkout { request, .. } if self.menu.worktree_request() == Some(request.as_str()))
            {
                self.with_worktree(|this| this.land_kept_done(done, window, cx));
            } else {
                self.land_kept_done(done, window, cx);
            }
        }
    }

    fn land_kept_done(&mut self, done: KeptDone, window: &mut Window, cx: &mut Context<Self>) {
        match done {
            KeptDone::Checkout {
                request,
                landing,
                result,
            } => {
                let current = self.menu.creation.as_deref() == Some(request.as_str());
                if current {
                    self.menu.creation = None;
                }
                // A command-line creation hears how it ended, and only it does.
                if let Some(asked) = landing.answer.clone() {
                    let endpoint = landing.endpoint.clone();
                    let made = result.map(|(ask, path)| {
                        self.land_kept_checkout(&ask, *landing, path.clone(), false, window, cx);
                        path
                    });
                    self.tell_cli_creation(asked, &endpoint, made, cx);
                    return;
                }
                match result {
                    Ok((ask, path)) => {
                        self.land_kept_checkout(&ask, *landing, path, current, window, cx)
                    }
                    Err(error) if current => {
                        if let Some(source) = &mut self.menu.worktree {
                            source.pending = None;
                        }
                        self.menu.error = Some(error.localize());
                        cx.notify();
                    }
                    Err(error) => {
                        self.local_error = Some(error.localize());
                        cx.notify();
                    }
                }
            }
            KeptDone::Removed {
                request,
                scope,
                target,
                workspace,
                result,
            } => {
                self.finish_merged_kept_removal(&request, result.is_ok());
                if self.endpoints.iter().any(|endpoint| {
                    crate::browser::scope(endpoint) == scope && endpoint.connection.target == target
                }) {
                    self.finish_kept_removal(&request, &scope, &workspace, result, window, cx);
                }
            }
        }
    }

    /// The made or opened checkout at `path`: its note, its workspace, and
    /// its landing. The open dialog closes when it is the one that asked.
    fn land_kept_checkout(
        &mut self,
        ask: &Ask,
        landing: Landing,
        path: String,
        current: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Pulling an existing checkout may finish after its host was left.
        // Preserve its result as feedback without reopening it on another host.
        if matches!(ask, Ask::Open { .. })
            && landing.notice.is_some()
            && self.endpoints[self.selected_endpoint].id != landing.endpoint
        {
            if let Some(notice) = landing.notice {
                let host = self
                    .endpoints
                    .iter()
                    .find(|endpoint| endpoint.id == landing.endpoint)
                    .map_or(landing.endpoint.as_str(), |endpoint| {
                        endpoint.label.as_str()
                    });
                let body = fl!(
                    "worktree-source-background-result",
                    host = host,
                    result = notice
                );
                self.local_transfer_notice(&fl!("worktree-source-already-exists"), body, cx);
            }
            return;
        }
        // An endpoint ID can be edited to point elsewhere while Git runs.
        // Never land the old host's path or terminal on its replacement. A
        // landing in the background keeps whichever host is selected now.
        let background = if landing.focus {
            if !self.select_worktree_host(&landing.endpoint, &landing.target, cx) {
                self.local_error = Some(crate::Error::StaleWorkspace.localize());
                return;
            }
            None
        } else {
            let Some(scope) = self.worktree_host_scope(&landing.endpoint, &landing.target) else {
                self.local_error = Some(crate::Error::StaleWorkspace.localize());
                return;
            };
            Some(scope)
        };
        if matches!(ask, Ask::Create { .. }) {
            if let Some(note) = landing.note {
                self.write_note(Some(landing.endpoint.clone()), note, path.clone(), cx);
            }
            if let Some(mut setup) = landing.setup {
                setup.checkout = Some(crate::worktree_scripts::Checkout {
                    path: path.clone(),
                    root: None,
                });
                if let Some(chat) = landing.answer.as_ref().filter(|asked| asked.for_chat()) {
                    chat.hand_off_setup(*setup);
                } else {
                    self.queue_kept_setup(*setup);
                }
            }
            if let Some(repo) = &landing.repo {
                let endpoint = &landing.endpoint;
                crate::dispatch::History::update(cx, |history| history.record(repo, endpoint));
            }
        }
        if current {
            self.dismiss_menu(window, cx);
        }
        if let Some(group) = &landing.group {
            self.collapsed_repos_mut().remove(group);
        }
        if landing
            .answer
            .as_ref()
            .is_some_and(|asked| asked.for_chat())
            && let Some(scope) = background.as_ref()
        {
            self.keep_workspace_in(scope, None, Some(Path::new(&path)), cx);
            return;
        }
        let chosen = landing.chosen.filter(|_| landing.notice.is_none());
        let asked = chosen
            .filter(|chosen| *chosen != crate::worktree_landing::Landing::Terminal)
            .zip(landing.prompt);
        if let Some((chosen, prompt)) = asked {
            let kept = crate::worktree_landing::Kept {
                backend: landing.backend,
                label: landing.label,
                checkout: path.into(),
                background,
                endpoint: landing.endpoint,
                target: landing.target,
            };
            self.land_kept_prompted(chosen, prompt, kept, window, cx);
        } else if let Some(backend) = landing.backend {
            self.land_worktree_backend(
                backend,
                chosen,
                landing.label,
                path.into(),
                background,
                window,
                cx,
            );
        } else {
            self.land_kept(chosen, landing.label, path.into(), window, cx);
        }
        if let Some(notice) = landing.notice {
            self.local_transfer_notice(&fl!("worktree-source-already-exists"), notice, cx);
        }
    }

    /// A script of the kept workspace the menu is for, run in a tab of the
    /// kept workspace `workspace` names (empty until a new checkout's opens),
    /// in `checkout` when known. `None` outside a Git checkout.
    pub(in crate::menu) fn kept_script_launch(
        &self,
        kind: crate::worktree_scripts::ScriptKind,
        workspace: String,
        checkout: Option<String>,
    ) -> Option<crate::worktree_scripts::Launch> {
        let target = self.menu.target.as_ref()?;
        self.kept_script_launch_for(target, self.menu.endpoint_target, kind, workspace, checkout)
    }

    /// [`Self::kept_script_launch`] for `target`, fenced to the shown host's
    /// selection epoch and connection generation `endpoint`.
    pub(in crate::menu) fn kept_script_launch_for(
        &self,
        target: &super::WorkspaceTarget,
        endpoint: (u64, u64),
        kind: crate::worktree_scripts::ScriptKind,
        workspace: String,
        checkout: Option<String>,
    ) -> Option<crate::worktree_scripts::Launch> {
        let tree = target.worktree.as_ref()?;
        Some(crate::worktree_scripts::Launch {
            kind,
            endpoint,
            endpoint_id: self.endpoints[self.selected_endpoint].id.clone(),
            boot: String::new(),
            workspace,
            repo: tree.label.clone(),
            repo_key: tree.key.clone(),
            checkout: checkout.map(|path| crate::worktree_scripts::Checkout { path, root: None }),
            force: false,
            requested: true,
            focus: true,
        })
    }

    /// The setup a new checkout of the menu's kept repository runs: quiet
    /// when the repository has none, as after Herdr 1 makes one.
    fn kept_setup_launch(&self) -> Option<crate::worktree_scripts::Launch> {
        let target = self.menu.target.as_ref()?;
        self.kept_setup_launch_for(target, self.menu.endpoint_target)
    }

    /// [`Self::kept_setup_launch`] for `target`, fenced as
    /// [`Self::kept_script_launch_for`] is.
    pub(in crate::menu) fn kept_setup_launch_for(
        &self,
        target: &super::WorkspaceTarget,
        endpoint: (u64, u64),
    ) -> Option<crate::worktree_scripts::Launch> {
        let mut launch = self.kept_script_launch_for(
            target,
            endpoint,
            crate::worktree_scripts::ScriptKind::Setup,
            String::new(),
            None,
        )?;
        launch.requested = false;
        Some(launch)
    }

    /// Opens the delete dialog of a kept linked checkout: its folder is the
    /// checkout, so only its archive script is left to read.
    pub(in crate::menu) fn open_kept_deletion(&mut self, cx: &mut Context<Self>) {
        let path = self
            .menu
            .target
            .as_ref()
            .filter(|target| target.can_delete())
            .and(self.kept_checkout());
        let mut deletion = crate::menu::state::Deletion::new(None, false);
        deletion.path = path;
        if deletion.path.is_none() {
            self.menu.error = Some(fl!("menu-state-no-linked-checkout"));
        }
        self.menu.deletion = Some(deletion);
        self.read_archive_script(cx);
    }

    /// Removes the kept linked checkout the delete dialog names off the UI
    /// thread; the next tick closes its workspace, as Herdr 1 closes a
    /// removed worktree's. A checkout with changes stays, and the dialog
    /// offers to discard them.
    pub(in crate::menu) fn remove_kept_worktree(&mut self, cx: &mut Context<Self>) {
        let Some(deletion) = &mut self.menu.deletion else {
            return;
        };
        if deletion.pending.is_some() {
            return;
        }
        let (Some(path), Some(workspace)) = (
            deletion.path.clone(),
            self.menu.target.as_ref().map(|target| target.id.clone()),
        ) else {
            return;
        };
        let force = deletion.force;
        let request = format!("kept-{}", uuid::Uuid::new_v4().simple());
        deletion.pending = Some(request.clone());
        self.menu.error = None;
        self.remove_kept_checkout_for(request, workspace, path, force, None, cx);
    }

    /// Removes the kept linked checkout at `path` off the UI thread, as no
    /// dialog asked, such as once its archive script succeeded or its pull
    /// request merged; the next tick closes its kept `workspace`, or keeps
    /// it and says why.
    pub(crate) fn remove_kept_checkout(
        &mut self,
        workspace: String,
        path: String,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        let request = format!("kept-{}", uuid::Uuid::new_v4().simple());
        self.remove_kept_checkout_for(request, workspace, path, force, None, cx);
    }

    pub(crate) fn remove_archived_kept_checkout(
        &mut self,
        scope: &crate::browser::Scope,
        target: &ConnectTarget,
        workspace: String,
        path: String,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.endpoints.iter().position(|endpoint| {
            crate::browser::scope(endpoint) == *scope && endpoint.connection.target == *target
        }) else {
            return;
        };
        self.remove_kept_checkout_at(
            (index, format!("kept-{}", uuid::Uuid::new_v4().simple())),
            workspace,
            path,
            force,
            None,
            cx,
        );
    }

    /// Removes a merged cleanup's kept checkout in the background; answers
    /// the request ID its result comes back under.
    pub(crate) fn remove_merged_kept_checkout(
        &mut self,
        workspace: String,
        path: String,
        candidate: crate::merged_cleanup::Candidate,
        cx: &mut Context<Self>,
    ) -> String {
        let request = format!("kept-{}", uuid::Uuid::new_v4().simple());
        self.remove_kept_checkout_for(request.clone(), workspace, path, false, Some(candidate), cx);
        request
    }

    fn remove_kept_checkout_for(
        &mut self,
        request: String,
        workspace: String,
        path: String,
        force: bool,
        merged: Option<crate::merged_cleanup::Candidate>,
        cx: &mut Context<Self>,
    ) {
        self.remove_kept_checkout_at(
            (self.selected_endpoint, request),
            workspace,
            path,
            force,
            merged,
            cx,
        );
    }

    fn remove_kept_checkout_at(
        &mut self,
        request: (usize, String),
        workspace: String,
        path: String,
        force: bool,
        merged: Option<crate::merged_cleanup::Candidate>,
        cx: &mut Context<Self>,
    ) {
        let (index, request) = request;
        let scope = crate::browser::scope(&self.endpoints[index]);
        let target = self.endpoints[index].connection.target.clone();
        let expected = target.clone();
        let identity = self.kept_checkout_identity(index, &workspace);
        let removed = cx.background_executor().spawn(async move {
            let cancelled = AtomicBool::new(false);
            remove_kept_checkout_on(&target, identity, &path, force, merged.as_ref(), &cancelled)
        });
        cx.spawn(async move |this, cx| {
            let result = removed.await;
            let _ = this.update(cx, |this, cx| {
                this.kept_worktree_done.push(KeptDone::Removed {
                    request,
                    scope,
                    target: expected,
                    workspace,
                    result,
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The repository and branch of the linked checkout of the kept
    /// `workspace` on endpoint `index`, which a removal checks the folder
    /// still is; `None` when it is not a linked checkout.
    pub(crate) fn kept_checkout_identity(
        &self,
        index: usize,
        workspace: &str,
    ) -> Option<(String, Option<String>)> {
        self.sessions(index).core.as_ref().and_then(|session| {
            let workspace = session.workspace(workspace)?;
            let tree = workspace.worktree.as_ref().filter(|tree| tree.linked)?;
            Some((tree.key.clone(), workspace.branch.clone()))
        })
    }

    /// Closes a removed checkout's workspace, or reports why it stayed in
    /// the dialog that asked, offering force for one with changes.
    fn finish_kept_removal(
        &mut self,
        request: &str,
        scope: &crate::browser::Scope,
        workspace: &str,
        result: crate::Result<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = self
            .menu
            .deletion
            .as_mut()
            .filter(|deletion| deletion.pending.as_deref() == Some(request));
        if let Some(deletion) = asked {
            deletion.pending = None;
            if let Err(error) = &result {
                deletion.force |= matches!(
                    error,
                    crate::Error::Remote(sheprd_remote::Error::Work(work::Error::Dirty))
                );
                self.menu.error = Some(error.localize());
                cx.notify();
                return;
            }
            self.dismiss_menu(window, cx);
        }
        match result {
            Ok(()) => self.close_kept_workspace_in(scope, workspace, window, cx),
            Err(error) => {
                self.local_error = Some(error.localize());
                cx.notify();
            }
        }
    }
}

/// Removes the kept linked checkout at `path` on `target` when it is still
/// the repository and branch `identity` says. Blocking: call only on the
/// background executor.
pub(crate) fn remove_kept_checkout_on(
    target: &ConnectTarget,
    identity: Option<(String, Option<String>)>,
    path: &str,
    force: bool,
    merged: Option<&crate::merged_cleanup::Candidate>,
    cancelled: &AtomicBool,
) -> crate::Result<()> {
    let host = work::host_for_kept(target)?;
    // A directory can be replaced while a dialog or archive is open. Its
    // old workspace never authorizes the replacement.
    let (key, branch) = identity.ok_or(crate::Error::StaleWorkspace)?;
    let current = work::identity(&host, path, cancelled)?;
    if !current.linked || current.key != key || current.branch != branch {
        return Err(crate::Error::StaleWorkspace);
    }
    if let Some(candidate) = merged {
        crate::merged_cleanup::verify_kept_removal_on(target, candidate, path, cancelled)?;
    }
    work::remove(&host, path, force, cancelled).map_err(crate::Error::from)
}

impl From<work::Checkout> for Entry {
    fn from(checkout: work::Checkout) -> Self {
        let label = Path::new(&checkout.path).file_name().map_or_else(
            || checkout.path.clone(),
            |name| name.to_string_lossy().into_owned(),
        );
        Self {
            label,
            branch: checkout.branch,
            is_bare: checkout.bare,
            is_prunable: checkout.prunable,
            is_detached: checkout.detached,
            open_workspace_id: None,
            path: checkout.path,
        }
    }
}

#[cfg(test)]
mod tests;

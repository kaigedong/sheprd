//! Carrying a workspace dialog's request to the daemon, and applying the
//! answer to the dialog, or to a removal whose dialog has already closed.

use super::chosen_label;
use crate::{
    NavigationTarget, SheprdWindow,
    connection::DialogSlot,
    dialog_input::DialogInput,
    i18n::fl,
    menu::{Page, Removal, Submission, WorkspaceAction, endpoint_error},
};
use gpui::*;

impl SheprdWindow {
    /// Track the response even if the user dismisses the confirmation while
    /// waiting. Only the matching, still-open dialog may be changed by it.
    fn update_pending_removal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(removal) = &self.removal else {
            return;
        };
        let current = removal.endpoint
            == (
                self.selection_epoch,
                self.endpoints[self.selected_endpoint].generation,
            )
            && self.live.status.is_connected()
            && self
                .live
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.boot_id == removal.boot_id);
        if !current {
            self.removal = None;
            return;
        }
        let Some((id, Some(result))) = &self.live.dialog_response else {
            return;
        };
        if removal.pending.as_deref() != Some(id.as_str()) {
            return;
        }
        let result = result.clone();
        let Some(removal) = self.removal.take() else {
            return;
        };
        let dialog_open = self.menu.page == Some(Page::Dialog(WorkspaceAction::DeleteWorktree))
            && self.menu.endpoint_target == removal.endpoint
            && self.menu.target.as_ref().is_some_and(|target| {
                target.id == removal.workspace && target.boot_id == removal.boot_id
            });
        let (force, error) = match result {
            Err(error) => {
                tracing::warn!(category = "request_rejected", "Worktree removal failed");
                (removal.force, error.to_string())
            }
            Ok(response) => {
                let Some(error) = response.get("error").filter(|error| !error.is_null()) else {
                    tracing::debug!("Worktree removal completed");
                    if dialog_open {
                        self.dismiss_menu(window, cx);
                    }
                    return;
                };
                let (code, message) = endpoint_error(error);
                // Log the known refusal category, never checkout paths or Git's
                // potentially private diagnostic payload.
                let category = match code {
                    "dirty_worktree_requires_force" => "dirty_worktree_requires_force",
                    "worktree_remove_failed" => "worktree_remove_failed",
                    _ => "daemon_refusal",
                };
                tracing::warn!(category, force = removal.force, "Worktree removal failed");
                (
                    removal.force || code == "dirty_worktree_requires_force",
                    format!("{code}: {message}"),
                )
            }
        };
        let scope = crate::browser::scope(&self.endpoints[self.selected_endpoint]);
        crate::browser::Store::update(cx, |store| {
            store.unmark_closing_herdr_workspace(&scope, &removal.workspace)
        });
        if dialog_open {
            if let Some(deletion) = &mut self.menu.deletion {
                deletion.force = force;
            }
            self.menu.error = Some(error.clone());
        }
        if force {
            // Keep the record so reopening the dialog asks for the force removal
            // rather than repeating the refused one.
            self.removal = Some(Removal {
                pending: None,
                force,
                ..removal
            });
        }
        self.local_error = Some(fl!(
            "workspace-dialog-remove-failed",
            error = error.to_string()
        ));
        cx.notify();
    }

    /// Apply the daemon's answer to whichever worktree dialog is waiting for it,
    /// and to a removal whose dialog has already closed.
    pub(crate) fn update_workspace_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.update_pending_removal(window, cx);
        self.poll_creations(window, cx);
        if self.menu.draft.is_some() {
            self.with_worktree(|this| this.update_checkout_dialog(window, cx));
        }
        if self.dismiss_stale_suggestion(window, cx) {
            return;
        }
        if let Some(check) = &mut self.menu.close_check
            && check.poll()
        {
            if check.skippable(self.config.confirm_close_workspace) {
                // Submitting rechecks the connection and the group, so a
                // refusal still shows in the dialog.
                self.submit_workspace_dialog(window, cx);
            } else if check
                .report
                .as_ref()
                .is_some_and(|report| report.needs_consent())
            {
                self.menu.input = Some(DialogInput::new(String::new()));
            }
            cx.notify();
        }
        if self.menu.worktree_open.is_some() && !self.worktree_open_current() {
            self.dismiss_menu(window, cx);
            return;
        }
        if self
            .menu
            .worktree_open
            .as_ref()
            .is_some_and(|picker| picker.pending.is_some())
        {
            if let Some((id, Some(result))) = &self.live.dialog_response {
                self.menu.apply_worktree_list_response(id, result.clone());
                cx.notify();
            }
            return;
        }
        self.update_checkout_dialog(window, cx);
    }

    fn update_checkout_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_checkout_list(cx);
        if self.menu.deletion.is_none() && self.menu.creation.is_none() {
            return;
        }
        // A kept workspace's dialog waits on Git, not on Herdr 1's daemon or
        // its boot; only a change of shown host makes it stale.
        if self
            .menu
            .creation
            .as_deref()
            .is_some_and(|id| id.starts_with("kept-"))
            || self.menu.target.as_ref().is_some_and(|target| {
                target.keeper == sheprd_session::Keeper::App && target.boot_id.is_empty()
            })
        {
            if !self.menu_target_current() {
                self.menu.reset();
            }
            return;
        }
        if !self.menu_target_current()
            || !self.live.status.is_connected()
            || self.menu.target.as_ref().is_some_and(|target| {
                self.live
                    .snapshot
                    .as_ref()
                    .is_none_or(|snapshot| snapshot.boot_id != target.boot_id)
            })
        {
            self.menu.reset();
            return;
        }
        let Some((id, Some(result))) = self.checkout_slot().reply(&self.live) else {
            return;
        };
        if self.menu.deletion.is_some() {
            let (id, result) = (id.clone(), result.clone());
            self.menu.apply_deletion_response(&id, result);
            self.read_archive_script(cx);
            return;
        }
        if self.menu.creation.as_deref() != Some(id.as_str()) {
            return;
        }
        let result = result.clone();
        self.menu.creation = None;
        self.apply_creation_response(result, window, cx);
    }

    /// Send the dialog's `worktree.create` or `worktree.open`. A creation
    /// goes to the background and returns `None`: the dialog closes and the
    /// sidebar follows it. An opening returns the request the dialog awaits.
    pub(in crate::menu) fn request_checkout(
        &mut self,
        boot: &str,
        method: sheprd_client::Method,
        params: serde_json::Value,
        opens: bool,
    ) -> crate::Result<Option<String>> {
        if method == sheprd_client::Method::WorktreeCreate && !opens {
            self.create_in_background(boot, params)?;
            return Ok(None);
        }
        self.request_checkout_direct(boot, method, params).map(Some)
    }

    pub(in crate::menu) fn checkout_slot(&self) -> DialogSlot {
        if self.menu.worktree.is_some() && self.luau_new_worktree_open() {
            DialogSlot::Worktree
        } else {
            DialogSlot::Main
        }
    }

    pub(in crate::menu) fn request_checkout_direct(
        &self,
        boot: &str,
        method: sheprd_client::Method,
        params: serde_json::Value,
    ) -> crate::Result<String> {
        self.endpoints[self.selected_endpoint]
            .connection
            .request_in_dialog(self.checkout_slot(), boot, method, params)
    }

    /// Follow the checkout the daemon opened. The daemon switches its own
    /// session, but this client shell keeps its own location, so the
    /// workspace is only selected (and revealed in the sidebar) once this
    /// client focuses it.
    pub(in crate::menu) fn apply_creation_response(
        &mut self,
        result: crate::state::DialogResponse,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A refused opening leaves the dialog open, so the row it was for is
        // released and the listing can be used again.
        let release = |this: &mut Self, error: String, cx: &mut Context<Self>| {
            if let Some(source) = &mut this.menu.worktree {
                source.pending = None;
            }
            this.menu.error = Some(error);
            cx.notify();
        };
        let response = match result {
            Ok(response) => response,
            Err(error) => return release(self, error.to_string(), cx),
        };
        if let Some(error) = response.get("error") {
            let (code, message) = endpoint_error(error);
            return release(self, format!("{code}: {message}"), cx);
        }
        let result = &response["result"];
        let opened = (result["type"] == "worktree_opened")
            .then(|| result["workspace"]["workspace_id"].as_str())
            .flatten()
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
        let Some(opened) = opened else {
            return release(self, fl!("workspace-dialog-unexpected"), cx);
        };
        let endpoint = self.endpoints[self.selected_endpoint].id.clone();
        // A folded group would hide the checkout the sidebar is about to select.
        let group = self
            .menu
            .target
            .as_ref()
            .and_then(|target| target.worktree.as_ref())
            .map(|worktree| worktree.key.clone())
            .or_else(|| {
                self.menu
                    .worktree_open
                    .as_ref()?
                    .source
                    .as_ref()
                    .map(|source| source.repo_key.clone())
            });
        self.dismiss_menu(window, cx);
        if let Some(group) = group {
            self.collapsed_repos_mut().remove(&group);
        }
        self.navigate_endpoint(&endpoint, NavigationTarget::Workspace(&opened), cx);
    }

    pub(crate) fn submit_workspace_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Page::Dialog(action)) = self.workspace_dialog_page() else {
            return;
        };
        if action == WorkspaceAction::DeleteWorktree && self.dismiss_stale_suggestion(window, cx) {
            return;
        }
        if action == WorkspaceAction::Note {
            self.save_worktree_note(window, cx);
            return;
        }
        let new_form = action == WorkspaceAction::NewWorktree && !self.worktree_listing();
        if new_form && (self.menu.creation.is_some() || self.dispatch_job.is_some()) {
            return;
        }
        // A base a command asked for is chosen once it is listed; creating
        // before then would start from `HEAD` instead.
        if new_form && (self.worktree_base_pending() || !self.worktree_backend_available()) {
            return;
        }
        if action == WorkspaceAction::OpenWorktree
            && self
                .menu
                .worktree_open
                .as_ref()
                .is_some_and(|picker| picker.search.read(cx).is_composing())
        {
            return;
        }
        if self
            .menu
            .input
            .as_ref()
            .is_some_and(|input| input.marked.is_some())
            || self
                .menu
                .worktree
                .as_ref()
                .is_some_and(|source| source.name.read(cx).is_composing())
        {
            return;
        }
        let name = self.worktree_name(cx);
        // What the agent is asked first, read once, as the dialog may close
        // before the checkout exists.
        let prompt = new_form.then(|| self.worktree_prompt(cx)).flatten();
        if let Some(picker) = &mut self.menu.landing {
            picker.prompt = prompt;
        }
        if let Some(target) = self.dispatch_choice(action) {
            match self.submit_dispatch(action, &target, name) {
                Ok(()) => {
                    self.local_error = None;
                    if let Some(backend) = self
                        .dispatch_job
                        .as_ref()
                        .and_then(|job| job.worktree_backend)
                    {
                        self.remember_worktree_backend(backend, cx);
                    }
                }
                Err(error) => self.menu.error = Some(error.to_string()),
            }
            cx.notify();
            return;
        }
        let kept = if new_form {
            self.worktree_backend() != sheprd_backend::WorktreeBackend::HERDR
        } else {
            self.menu
                .target
                .as_ref()
                .is_some_and(|target| target.keeper == sheprd_session::Keeper::App)
        };
        if kept {
            self.submit_kept_workspace_dialog(action, window, cx);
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
            let snapshot = self
                .live
                .snapshot
                .as_ref()
                .ok_or(crate::Error::NoSnapshot)?;
            let text = if action == WorkspaceAction::OpenWorktree {
                self.menu
                    .worktree_open
                    .as_ref()
                    .filter(|picker| picker.pending.is_none())
                    .and_then(|picker| picker.entry(picker.selected))
                    .map(|entry| entry.path.as_str())
                    .ok_or(crate::Error::WorktreeSelection)?
            } else {
                self.menu
                    .input
                    .as_ref()
                    .map(|input| input.text.as_str())
                    .unwrap_or("")
            };
            let from_kept = new_form && target.keeper == sheprd_session::Keeper::App;
            let (method, mut params) = if from_kept {
                self.herdr_create_from_kept(text)?
            } else {
                target.request(snapshot, action, text)?
            };
            // The daemon names the workspace as it creates it, so no rename follows.
            if action == WorkspaceAction::NewWorktree
                && let Some(name) = name
            {
                params["label"] = name.into();
            }
            // The commit the form showed, so a branch that moved or went
            // since cannot change where the checkout starts.
            if new_form && let Some(base) = self.form_base() {
                params["base"] = base.into();
            }
            if matches!(
                action,
                WorkspaceAction::NewTab | WorkspaceAction::NewWorkspace
            ) && let Some(label) = chosen_label(text, self.menu.suggested_name.as_deref())
            {
                params["label"] = label.into();
            }
            if action == WorkspaceAction::Close {
                let Some(check) = &self.menu.close_check else {
                    return Ok(Submission::Awaiting {
                        focus_changed: false,
                    });
                };
                if !check.current(snapshot, target) {
                    return Err(crate::Error::WorkspaceGroupChanged);
                }
                if !check.allows(text, self.config.confirm_close_workspace) {
                    return Ok(Submission::Awaiting {
                        focus_changed: false,
                    });
                }
            }
            if action == WorkspaceAction::DeleteWorktree {
                if self.removal.as_ref().is_some_and(|removal| {
                    removal.pending_for(self.menu.endpoint_target, &target.boot_id, &target.id)
                }) {
                    return Ok(Submission::Awaiting {
                        focus_changed: false,
                    });
                }
                let deletion = self
                    .menu
                    .deletion
                    .as_ref()
                    .ok_or(crate::Error::MissingDeletion)?;
                if deletion.pending.is_some() {
                    return Ok(Submission::Awaiting {
                        focus_changed: false,
                    });
                }
                if !deletion.ready() {
                    return Err(crate::Error::DeletionLookup);
                }
                let force = deletion.force;
                let (boot, workspace) = (target.boot_id.clone(), target.id.clone());
                // With an archive script, the checkout is removed by that
                // script's tab once it succeeds, never before it runs.
                if let Some(config) = deletion.archive.script() {
                    let tree = target.worktree.as_ref();
                    let launch = crate::worktree_scripts::Launch {
                        kind: crate::worktree_scripts::ScriptKind::Archive,
                        endpoint: (
                            self.selection_epoch,
                            self.endpoints[self.selected_endpoint].generation,
                        ),
                        endpoint_id: self.endpoints[self.selected_endpoint].id.clone(),
                        boot,
                        workspace,
                        repo: tree.map_or_else(|| target.label.clone(), |tree| tree.label.clone()),
                        repo_key: tree.map(|tree| tree.key.clone()).unwrap_or_default(),
                        checkout: deletion.path.clone().map(|path| {
                            crate::worktree_scripts::Checkout {
                                path,
                                root: deletion.root.clone(),
                            }
                        }),
                        force,
                        requested: true,
                        focus: true,
                    };
                    let config = config.clone();
                    self.start_archive_script(launch, config, cx)?;
                    return Ok(Submission::Queued {
                        focus_changed: true,
                    });
                }
                self.queue_worktree_removal(&boot, &workspace, force, cx)?;
                self.menu.error = None;
                return Ok(Submission::Awaiting {
                    focus_changed: true,
                });
            }
            if matches!(
                action,
                WorkspaceAction::NewWorktree | WorkspaceAction::OpenWorktree
            ) {
                if self.menu.creation.is_some() {
                    return Ok(Submission::Awaiting {
                        focus_changed: false,
                    });
                }
                // Correlated, so the daemon's failure reaches the dialog and the
                // created checkout can be focused once it exists.
                let boot = snapshot.boot_id.clone();
                if from_kept && let Some(target) = &mut self.menu.target {
                    target.boot_id.clone_from(&boot);
                }
                let opens = action == WorkspaceAction::OpenWorktree;
                let id = self.request_checkout(&boot, method, params, opens)?;
                if !opens {
                    self.remember_worktree_backend(sheprd_backend::WorktreeBackend::HERDR, cx);
                }
                let Some(id) = id else {
                    // Created in the background: the sidebar follows it.
                    return Ok(Submission::Queued {
                        focus_changed: false,
                    });
                };
                self.menu.creation = Some(id);
                self.menu.error = None;
                if let Some(source) = &mut self.menu.worktree {
                    source.superseded();
                }
                return Ok(Submission::Awaiting {
                    focus_changed: true,
                });
            }
            let close_members =
                (action == WorkspaceAction::Close).then(|| target.close_members.clone());
            let rename_target = (action == WorkspaceAction::Rename).then(|| {
                (
                    self.endpoints[self.selected_endpoint].id.clone(),
                    target.boot_id.clone(),
                    target.id.clone(),
                )
            });
            let boot_id = target.boot_id.clone();
            let queued = {
                let handle = self.endpoints[self.selected_endpoint]
                    .connection
                    .handle
                    .as_ref()
                    .ok_or(crate::Error::NotConnected)?;
                handle.request(&boot_id, method, params)
            };
            queued.map_err(|source| crate::Error::Request { method, source })?;
            if let Some((endpoint_id, boot_id, workspace_id)) = rename_target {
                self.note_manual_herdr_rename(&endpoint_id, &boot_id, &workspace_id, cx);
            }
            if let Some(members) = close_members {
                let scope = crate::browser::scope(&self.endpoints[self.selected_endpoint]);
                crate::browser::Store::update(cx, |store| {
                    store.mark_closing_herdr_workspaces(&scope, &members)
                });
            }
            if action == WorkspaceAction::NewWorkspace {
                crate::worktree_landing::Remembered::record_space_backend(
                    crate::config::TerminalBackend::Herdr,
                    cx,
                );
            }
            Ok(Submission::Queued {
                focus_changed: action != WorkspaceAction::Rename,
            })
        })();
        match result {
            Ok(submission) => {
                self.local_error = None;
                if matches!(submission, Submission::Queued { .. })
                    && action == WorkspaceAction::Close
                {
                    self.drop_closed_rows(cx);
                }
                if submission.focus_changed() {
                    self.fence_focus_change(None);
                }
                match submission {
                    Submission::Queued { .. } => self.dismiss_menu(window, cx),
                    Submission::Awaiting { .. } => cx.notify(),
                }
            }
            Err(error) => {
                self.menu.error = Some(error.to_string());
                cx.notify();
            }
        }
    }
}

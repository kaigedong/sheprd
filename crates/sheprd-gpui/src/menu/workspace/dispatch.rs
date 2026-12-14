//! Submitting a new worktree or workspace dialog whose host picker chose
//! another host, or a new machine: the work runs as a dispatch job instead of
//! a daemon request. A kept workspace (Herdr 2) on this computer sends its
//! new worktree to another host the same way.

use crate::{
    SheprdWindow,
    dispatch::{Destination, Job, Target},
    menu::{WorkspaceAction, workspace::chosen_label, worktree_backend::Backend},
    teleport::{Host, Naming},
    worktree_landing::Launch,
};

impl SheprdWindow {
    /// Where the dialog's picker sends the new checkout when it is not this
    /// host. A GitHub listing creates its own checkouts on this host.
    pub(in crate::menu) fn dispatch_choice(&self, action: WorkspaceAction) -> Option<Target> {
        let creates = match action {
            WorkspaceAction::NewWorktree => !self.worktree_listing(),
            WorkspaceAction::NewWorkspace => true,
            _ => false,
        };
        if !creates {
            return None;
        }
        match self.menu.dispatch.as_ref()?.destination() {
            Destination::Here => None,
            Destination::Host(host) => Some(Target::Host(host.endpoint_id.clone())),
            Destination::Sandbox(sandbox) => Some(Target::Sandbox(sandbox)),
        }
    }

    /// Start creating on `target`. The dialog stays open on the job's
    /// progress, and the window follows the result once it lands.
    pub(in crate::menu) fn submit_dispatch(
        &mut self,
        action: WorkspaceAction,
        target: &Target,
        name: Option<String>,
    ) -> crate::Result<()> {
        let endpoint_id = match target {
            Target::Host(endpoint_id) => endpoint_id.as_str(),
            Target::Sandbox(sandbox) => return self.submit_sandboxed(action, *sandbox, name),
        };
        if self.dispatch_job.is_some() {
            return Err(crate::dispatch::Error::Busy.into());
        }
        let target = self
            .menu
            .target
            .as_ref()
            .ok_or(crate::Error::StaleWorkspace)?;
        let tree = target
            .worktree
            .as_ref()
            .ok_or(crate::Error::WorkspaceRepositoryChanged)?;
        let backend = (action == WorkspaceAction::NewWorktree).then(|| self.worktree_backend());
        let destination = match backend {
            Some(backend)
                if self
                    .endpoints
                    .iter()
                    .any(|e| e.id == endpoint_id && e.enabled) =>
            {
                self.destination_of(endpoint_id, backend != Backend::HERDR)
            }
            Some(_) => None,
            None => self.dispatch_destination(endpoint_id),
        };
        let origin = self.dispatch_origin(&target.id, &tree.key, &tree.label);
        let (Some(origin), Some(destination)) = (origin, destination) else {
            let label = self
                .endpoints
                .iter()
                .find(|endpoint| endpoint.id == endpoint_id)
                .map_or_else(|| endpoint_id.to_owned(), |e| e.label.clone());
            return Err(crate::dispatch::Error::HostUnavailable(label).into());
        };
        let then = self.dispatch_then(action, name)?;
        let launch = self.dispatch_launch(backend, &destination.place.host)?;
        let mut job = Job::on_host(origin, destination, then);
        job.worktree_backend = backend;
        job.launch = launch;
        self.dispatch_job = Some(job);
        self.menu.error = None;
        Ok(())
    }

    pub(in crate::menu) fn dispatch_launch(
        &self,
        backend: Option<Backend>,
        host: &Host,
    ) -> crate::Result<Option<Launch>> {
        if !matches!(backend, Some(Backend::Terminal(_))) {
            return Ok(None);
        }
        let launch = self.menu.worktree_agent().map(Launch::new);
        if launch.as_ref().is_some_and(|launch| &launch.host != host) {
            return Err(crate::Error::StaleWorkspace);
        }
        Ok(launch)
    }

    /// What the open dialog asks for, from its fields.
    fn dispatch_then(
        &self,
        action: WorkspaceAction,
        name: Option<String>,
    ) -> crate::Result<crate::dispatch::Then> {
        let target = self
            .menu
            .target
            .as_ref()
            .ok_or(crate::Error::StaleWorkspace)?;
        let text = self
            .menu
            .input
            .as_ref()
            .map_or("", |input| input.text.as_str())
            .trim();
        Ok(if action == WorkspaceAction::NewWorktree {
            if !text.is_empty() {
                crate::worktree::validate_branch(text)?;
            }
            crate::dispatch::Then::Worktree {
                base: self.form_base().map_or_else(|| target.base_ref(), Ok)?,
                naming: Naming {
                    branch: (!text.is_empty()).then(|| text.to_owned()),
                    label: name,
                },
            }
        } else {
            crate::dispatch::Then::Workspace {
                label: chosen_label(text, self.menu.suggested_name.as_deref()).map(str::to_owned),
            }
        })
    }

    /// Start making a new machine from `sandbox`, then creating there.
    fn submit_sandboxed(
        &mut self,
        action: WorkspaceAction,
        sandbox: crate::dispatch::Sandbox,
        name: Option<String>,
    ) -> crate::Result<()> {
        if self.dispatch_job.is_some() {
            return Err(crate::dispatch::Error::Busy.into());
        }
        let target = self
            .menu
            .target
            .as_ref()
            .ok_or(crate::Error::StaleWorkspace)?;
        let tree = target
            .worktree
            .as_ref()
            .ok_or(crate::Error::WorkspaceRepositoryChanged)?;
        let origin = self
            .dispatch_origin(&target.id, &tree.key, &tree.label)
            .ok_or_else(|| {
                crate::dispatch::Error::HostUnavailable(
                    self.endpoints[self.selected_endpoint].label.clone(),
                )
            })?;
        let then = self.dispatch_then(action, name)?;
        let backend = (action == WorkspaceAction::NewWorktree).then(|| self.worktree_backend());
        let then =
            if backend.map_or_else(|| self.new_workspaces_use_core(), |b| b != Backend::HERDR) {
                then.kept()
            } else {
                then
            };
        #[cfg(feature = "cloud")]
        {
            let mut job = Job::sandboxed(sandbox, origin, then)?;
            job.worktree_backend = backend;
            self.dispatch_job = Some(job);
            self.menu.error = None;
            Ok(())
        }
        #[cfg(not(feature = "cloud"))]
        {
            let _ = (origin, then);
            match sandbox {}
        }
    }
}

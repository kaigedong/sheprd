//! Per-repository setup, run, and archive scripts for worktrees.
//!
//! A repository commits its scripts in `.herdr/worktree.toml` (see
//! [`config`]); this client keeps which of those files the user trusts (see
//! [`trust`]). The setup script runs when a new worktree is created, the run
//! script from the workspace menu, and the archive script before a checkout is
//! removed. Every script runs in a new tab of its checkout (see [`launch`])
//! only once the user has reviewed
//! and trusted that exact file for that repository on that host.
//!
//! Before a setup reads its checkout's file, the ignored files the main
//! checkout's `.worktreeinclude` names are copied in (see [`include`]), so a
//! personal, ignored `.herdr/worktree.toml` reaches every new worktree.
//!
//! One script starts at a time. Its job is fenced by the selection epoch and
//! connection generation it began under, like a menu action, so a reply from
//! a replaced connection never opens a tab or types into one. For a chat
//! launch the captured host, connection target and workspace fence the job
//! while the originating chat stays in front (see [`chat`]).
//!
//! A workspace the app keeps for Herdr 2 runs the same scripts in tabs of
//! herdr-core terminals; see [`kept`].
// i18n: migrated

mod background_line;
mod chat;
mod config;
mod error;
mod include;
mod kept;
mod launch;
mod trust;

pub(crate) use chat::{ChatSetup, SETUP_LABEL};
pub(crate) use config::{Config, PATH as CONFIG_PATH, checkout_removed, read as read_config};
pub(crate) use error::Error;
pub(crate) use kept::{ARCHIVE_LABEL, Kept};
#[cfg(feature = "cloud")]
pub(crate) use launch::SCRIPT_ENV;
pub(crate) use launch::{Checkout, command_line, created_tab, created_tab_terminal, main_checkout};
pub(crate) use trust::{Grant, Trust};

use crate::{
    NavigationTarget, SheprdWindow,
    i18n::{Localize, fl},
    menu::Page,
    state::Answer,
    window::Flash,
};
use gpui::{prelude::*, *};
use sheprd_client::{Method, protocol::ClientPaneInputEvent};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// The scripts a repository can define.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScriptKind {
    /// Prepares a new worktree: installs dependencies, copies `.env`, links.
    Setup,
    /// Starts the project, on request.
    Run,
    /// Cleans up before the checkout is removed.
    Archive,
}

impl ScriptKind {
    pub(crate) const ALL: [Self; 3] = [Self::Setup, Self::Run, Self::Archive];

    /// The key in `[scripts]`, also the label of the tab it runs in.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Setup => "setup",
            Self::Run => "run",
            Self::Archive => "archive",
        }
    }
}

/// What a script job runs, and where.
#[derive(Debug, Clone)]
pub(crate) struct Launch {
    pub(crate) kind: ScriptKind,
    /// Selection epoch and connection generation, as menu actions are fenced.
    pub(crate) endpoint: (u64, u64),
    pub(crate) endpoint_id: String,
    pub(crate) boot: String,
    pub(crate) workspace: String,
    /// The repository's name, for the trust question.
    pub(crate) repo: String,
    pub(crate) repo_key: String,
    /// Asked of the daemon first when unknown.
    pub(crate) checkout: Option<Checkout>,
    /// An archive removes its checkout with `--force`.
    pub(crate) force: bool,
    /// Asked for by the user, so a repository without this script says so.
    /// A setup that follows a creation stays quiet instead.
    pub(crate) requested: bool,
    /// Whether its tab, and the workspace holding it, come to the front. A
    /// creation from the command line leaves the person's workspace there.
    pub(crate) focus: bool,
}

impl Launch {
    fn grant(&self, config: &Config) -> Grant {
        Grant {
            endpoint: self.endpoint_id.clone(),
            repo_key: self.repo_key.clone(),
            digest: config.digest.clone(),
        }
    }
}

enum Step {
    /// The `worktree.list` that names the checkout.
    Locating(String),
    /// The file is being read on a background executor.
    Reading,
    /// Waiting for the user to trust the file; `shown` when the page opened.
    Asking {
        config: Config,
        shown: Option<std::time::Instant>,
    },
    /// The `tab.create` the script will be typed into.
    Opening(String),
}

pub(crate) struct Job {
    launch: Launch,
    tracked: Option<chat::Tracked>,
    step: Step,
    /// Stops a remote read once nothing waits for it; also the job's identity.
    cancel: Arc<AtomicBool>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

/// Where the delete dialog's archive script lookup stands.
pub(crate) enum ArchiveCheck {
    Unread,
    Reading,
    Read(Option<Config>),
    Failed(crate::Error),
}

impl ArchiveCheck {
    pub(crate) fn settled(&self) -> bool {
        matches!(self, Self::Read(_) | Self::Failed(_))
    }

    /// The file, when it has an archive script to run.
    pub(crate) fn script(&self) -> Option<&Config> {
        match self {
            Self::Read(Some(config)) if config.scripts.get(ScriptKind::Archive).is_some() => {
                Some(config)
            }
            _ => None,
        }
    }
}

impl SheprdWindow {
    /// Begin `launch`: locate its checkout if need be, read its file, then run
    /// it if trusted or ask. Refused while another script is starting.
    pub(crate) fn start_worktree_script(
        &mut self,
        launch: Launch,
        cx: &mut Context<Self>,
    ) -> crate::Result<()> {
        if self.script_slot_busy() {
            return Err(Error::Busy.into());
        }
        let located = launch.checkout.is_some();
        let step = if located {
            Step::Reading
        } else {
            Step::Locating(self.endpoints[self.selected_endpoint].connection.request_script(
                &launch.boot,
                Method::WorktreeList,
                serde_json::json!({"workspace_id": launch.workspace, "trust_repository": false}),
            )?)
        };
        self.worktree_script = Some(Job {
            tracked: None,
            launch,
            step,
            cancel: Arc::new(AtomicBool::new(false)),
        });
        if located {
            self.read_worktree_scripts(cx);
        }
        cx.notify();
        Ok(())
    }

    /// Begin an archive whose file the delete dialog already read: run it if
    /// trusted, else ask, and remove the checkout only through the script.
    pub(crate) fn start_archive_script(
        &mut self,
        launch: Launch,
        config: Config,
        cx: &mut Context<Self>,
    ) -> crate::Result<()> {
        if self.script_slot_busy() {
            return Err(Error::Busy.into());
        }
        self.worktree_script = Some(Job {
            tracked: None,
            launch,
            step: Step::Reading,
            cancel: Arc::new(AtomicBool::new(false)),
        });
        let offered = self.offer_worktree_script(config, cx);
        if offered.is_err() {
            self.worktree_script = None;
        }
        offered
    }

    fn read_worktree_scripts(&mut self, cx: &mut Context<Self>) {
        let Some(job) = &self.worktree_script else {
            return;
        };
        let Some(checkout) = job.launch.checkout.clone() else {
            return;
        };
        let target = job.tracked.as_ref().map_or_else(
            || {
                self.endpoints[self.selected_endpoint]
                    .connection
                    .target
                    .clone()
            },
            |tracked| tracked.target.clone(),
        );
        // Herdr 1 names a kept checkout's main checkout for its scripts;
        // here Git does, as for the kept workspace's other worktree work.
        let resolve = job.launch.kept() && checkout.root.is_none();
        let token = job.cancel.clone();
        let cancel = job.cancel.clone();
        // The copy comes first, so a `.herdr/worktree.toml` it brings is read.
        let setup = job.launch.kind == ScriptKind::Setup;
        let read = cx.background_executor().spawn(async move {
            let checkout = if resolve {
                kept_script_checkout(&target, &checkout.path, &cancel)?
            } else {
                checkout
            };
            if setup {
                include::copy(&target, &checkout)?;
            }
            Ok::<_, crate::Error>((config::read(&target, &checkout.path, &cancel)?, checkout))
        });
        cx.spawn(async move |this, cx| {
            let result = read.await;
            this.update(cx, |this, cx| {
                let Some(job) = this
                    .worktree_script
                    .as_mut()
                    .filter(|job| Arc::ptr_eq(&job.cancel, &token))
                else {
                    return;
                };
                let result = result.map(|(config, checkout)| {
                    job.launch.checkout = Some(checkout);
                    config
                });
                this.worktree_scripts_read(result, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn worktree_scripts_read(
        &mut self,
        result: crate::Result<Option<Config>>,
        cx: &mut Context<Self>,
    ) {
        if !self.worktree_script_current(cx) {
            return self.fail_worktree_script(crate::Error::StaleConnection, cx);
        }
        let Some(job) = &self.worktree_script else {
            return;
        };
        let (kind, requested) = (job.launch.kind, job.launch.requested);
        let config = match result {
            Ok(config) => config.filter(|config| config.scripts.get(kind).is_some()),
            // A setup nobody asked for stays quiet where no file can be read,
            // or every worktree on that host would report it.
            Err(crate::Error::WorktreeScripts(Error::UnsupportedHost))
                if !requested && job.tracked.is_none() =>
            {
                self.worktree_script = None;
                return;
            }
            Err(error) => return self.fail_worktree_script(error, cx),
        };
        let Some(config) = config else {
            if let Some(tracked) = &job.tracked {
                tracked.tell(Ok(None));
            }
            self.worktree_script = None;
            if requested {
                self.show_flash(
                    Flash::warning(fl!(
                        "worktree-scripts-none",
                        kind = kind.name(),
                        path = config::PATH
                    )),
                    cx,
                );
            }
            return;
        };
        if let Err(error) = self.offer_worktree_script(config, cx) {
            self.fail_worktree_script(error, cx);
        }
    }

    /// Run a file the user already trusts, or ask about it.
    fn offer_worktree_script(
        &mut self,
        config: Config,
        cx: &mut Context<Self>,
    ) -> crate::Result<()> {
        let Some(job) = &mut self.worktree_script else {
            return Ok(());
        };
        let grant = job.launch.grant(&config);
        if cx.default_global::<Trust>().trusts(&grant) {
            return self.open_worktree_script_tab(&config, cx);
        }
        job.step = Step::Asking {
            config,
            shown: None,
        };
        cx.notify();
        Ok(())
    }

    fn open_worktree_script_tab(
        &mut self,
        config: &Config,
        cx: &mut Context<Self>,
    ) -> crate::Result<()> {
        if !self.worktree_script_current(cx) {
            return Err(crate::Error::StaleConnection);
        }
        let Some(job) = &mut self.worktree_script else {
            return Ok(());
        };
        let kind = job.launch.kind;
        let (Some(script), Some(checkout)) = (config.scripts.get(kind), &job.launch.checkout)
        else {
            return Err(Error::Checkout.into());
        };
        if job.launch.kept() {
            let (launch, script) = (job.launch.clone(), script.to_owned());
            if let Some(tracked) = job.tracked.take() {
                let result = tracked.run(self, &launch, &script, cx);
                if let Err(error) = &result {
                    tracked.tell(Err(error.localize()));
                }
                self.worktree_script = None;
                return result;
            }
            self.worktree_script = None;
            return self.open_kept_script_tab(&launch, &script, cx);
        }
        let request = self.endpoints[self.selected_endpoint]
            .connection
            .request_script(
                &job.launch.boot,
                Method::TabCreate,
                launch::tab_params(
                    &job.launch.workspace,
                    checkout,
                    kind,
                    script,
                    job.launch.focus,
                ),
            )?;
        job.step = Step::Opening(request);
        cx.notify();
        Ok(())
    }

    fn fail_worktree_script(&mut self, error: crate::Error, cx: &mut Context<Self>) {
        let Some(job) = self.worktree_script.take() else {
            return;
        };
        if let Some(tracked) = &job.tracked {
            tracked.tell(Err(error.localize()));
        }
        // Kept on screen rather than flashed: a broken file needs reading.
        self.local_error = Some(fl!(
            "worktree-scripts-not-started",
            kind = job.launch.kind.name(),
            error = error.localize()
        ));
        cx.notify();
    }

    fn worktree_script_current(&self, cx: &App) -> bool {
        self.worktree_script.as_ref().is_some_and(|job| {
            if let Some(tracked) = &job.tracked {
                return tracked.scope(self, &job.launch, cx).is_ok();
            }
            let endpoint = job.launch.endpoint
                == (
                    self.selection_epoch,
                    self.endpoints[self.selected_endpoint].generation,
                );
            // The app keeps the workspace: no daemon has to answer for it.
            if job.launch.kept() {
                return endpoint && self.is_kept_workspace(&job.launch.workspace);
            }
            endpoint
                && self.live.status.is_connected()
                && self
                    .live
                    .snapshot
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.boot_id == job.launch.boot)
        })
    }

    /// Advance the script job on every frame: apply the daemon's answers,
    /// open the trust question once no other page is up, and notice it closing.
    pub(crate) fn poll_worktree_script(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.worktree_script.is_none() {
            return;
        }
        if !self.worktree_script_current(cx) {
            if self.menu.page == Some(Page::WorktreeScript) {
                self.dismiss_menu(window, cx);
            }
            return self.fail_worktree_script(crate::Error::StaleConnection, cx);
        }
        let page = self.menu.page;
        let request = match self.worktree_script.as_mut().map(|job| &mut job.step) {
            Some(Step::Locating(request) | Step::Opening(request)) => request.clone(),
            Some(Step::Asking { shown, .. }) => {
                let open = shown.is_none() && page.is_none();
                let dismissed = shown.is_some() && page != Some(Page::WorktreeScript);
                if open {
                    *shown = Some(std::time::Instant::now());
                }
                if open && self.open_menu(window, cx) {
                    self.menu.page = Some(Page::WorktreeScript);
                }
                if dismissed {
                    // Nothing runs, and an archive removes nothing.
                    self.worktree_script = None;
                    cx.notify();
                }
                return;
            }
            Some(Step::Reading) | None => return,
        };
        let Some(result) = self.take_answer(Answer::Script, &request) else {
            return;
        };
        let response = match result {
            Ok(response) => response,
            Err(error) => {
                let error = crate::Error::from(Error::Request(error));
                return self.fail_worktree_script(error, cx);
            }
        };
        let Some(job) = &mut self.worktree_script else {
            return;
        };
        if matches!(job.step, Step::Locating(_)) {
            match launch::locate(&response, &job.launch.workspace) {
                Ok(checkout) => {
                    job.launch.checkout = Some(checkout);
                    job.step = Step::Reading;
                    self.read_worktree_scripts(cx);
                }
                Err(error) => self.fail_worktree_script(error, cx),
            }
            return;
        }
        let (tab, pane) = match created_tab(&response) {
            Ok(created) => created,
            Err(error) => return self.fail_worktree_script(error, cx),
        };
        let line = command_line(job.launch.kind, job.launch.force);
        // A tab opened behind the person's workspace is not viewed, so Herdr
        // drops shell input for it: the line goes through Herdr's API, and
        // nothing comes to the front.
        if !job.launch.focus {
            let (boot, kind) = (job.launch.boot.clone(), job.launch.kind);
            self.worktree_script = None;
            // A remote host proves the pane by its terminal, which a restarted
            // daemon would not have.
            let terminal = created_tab_terminal(&response);
            let send =
                self.send_background_script_line(&boot, &pane, terminal.as_deref(), line, cx);
            cx.spawn(async move |this, cx| {
                if let Err(error) = send.await {
                    let _ = this.update(cx, |this, cx| {
                        this.local_error = Some(fl!(
                            "worktree-scripts-not-started",
                            kind = kind.name(),
                            error = error.localize()
                        ));
                        cx.notify();
                    });
                }
            })
            .detach();
            return cx.notify();
        }
        let (boot, endpoint, workspace, kind, checkout) = (
            job.launch.boot.clone(),
            job.launch.endpoint_id.clone(),
            job.launch.workspace.clone(),
            job.launch.kind,
            job.launch
                .checkout
                .as_ref()
                .map(|checkout| checkout.path.clone())
                .unwrap_or_default(),
        );
        if let Err(error) = self.type_script_line(&boot, &pane, line) {
            return self.fail_worktree_script(error, cx);
        }
        if kind == ScriptKind::Archive {
            let scope = crate::browser::scope(&self.endpoints[self.selected_endpoint]);
            crate::browser::Store::update(cx, |store| {
                store.mark_archiving_herdr_workspace(&scope, &boot, &workspace, &tab, &checkout)
            });
        }
        self.worktree_script = None;
        self.navigate_endpoint(&endpoint, NavigationTarget::Tab(&tab), cx);
        cx.notify();
    }

    /// Type the fixed line that runs a script into the pane its tab made.
    ///
    /// Uses `ClientShellPaneInput`, which Herdr only accepts while this client
    /// is viewing `pane` with no popup open; for background panes, use
    /// [`Self::send_background_script_line`].
    pub(crate) fn type_script_line(&self, boot: &str, pane: &str, line: &str) -> crate::Result<()> {
        let handle = self.endpoints[self.selected_endpoint]
            .connection
            .handle
            .as_ref()
            .ok_or(crate::Error::NotConnected)?;
        Ok(handle.send_input(
            boot,
            pane,
            [
                ClientPaneInputEvent::TextCommit(line.into()),
                crate::menu::enter_key(),
            ],
        )?)
    }

    /// Whether a script, of a worktree or a new cloud device, a closed
    /// agent's tab, or a new chat's tab is starting. The connection keeps
    /// one script reply slot, so one starts at a time.
    pub(crate) fn script_slot_busy(&self) -> bool {
        self.overview_reopening() || self.script_job_busy()
    }

    /// What is holding the shared tab-start slot, shown in the status bar
    /// while the operation is pending.
    pub(crate) fn script_slot_status(&self) -> Option<String> {
        if let Some(job) = &self.worktree_script {
            return Some(match (&job.step, job.launch.kind) {
                (Step::Locating(_) | Step::Reading, ScriptKind::Setup) => {
                    fl!("status-bar-checking-worktree-setup")
                }
                (Step::Locating(_) | Step::Reading, _) => {
                    fl!("status-bar-preparing-worktree-script")
                }
                (Step::Asking { .. }, _) => fl!("status-bar-worktree-script-approval"),
                (Step::Opening(_), _) => fl!("status-bar-opening-worktree-script"),
            });
        }
        if self.chat_starting() {
            return Some(fl!("status-bar-opening-chat-tab"));
        }
        if self.overview_reopening() {
            return Some(fl!("status-bar-reopening-agent-tab"));
        }
        #[cfg(feature = "cloud")]
        if self.cloud_setup.is_some() {
            return Some(fl!("status-bar-preparing-cloud-setup"));
        }
        None
    }

    /// Whether a worktree or cloud device script, or a new chat, holds the
    /// script slot.
    pub(crate) fn script_job_busy(&self) -> bool {
        #[cfg(feature = "cloud")]
        if self.cloud_setup.is_some() {
            return true;
        }
        self.worktree_script.is_some() || self.chat_starting()
    }

    /// Whether the trust question has been up long enough for a click on it
    /// to be meant for it, not one aimed at what was there before it opened.
    fn worktree_script_armed(&self, now: std::time::Instant) -> bool {
        matches!(
            self.worktree_script.as_ref().map(|job| &job.step),
            Some(Step::Asking { shown: Some(shown), .. })
                if now.duration_since(*shown) >= ARMING_DELAY
        )
    }

    /// The main checkout the script job in hand runs with, if any, for the
    /// kept workspaces' tests, which need host scripts.
    #[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
    pub(crate) fn worktree_script_root(&self) -> Option<&str> {
        self.worktree_script
            .as_ref()?
            .launch
            .checkout
            .as_ref()?
            .root
            .as_deref()
    }

    /// Ages an open trust question past its arming delay.
    #[cfg(test)]
    pub(crate) fn arm_worktree_script(&mut self) {
        if let Some(Job {
            step: Step::Asking { shown, .. },
            ..
        }) = &mut self.worktree_script
        {
            *shown = std::time::Instant::now().checked_sub(ARMING_DELAY);
        }
    }

    /// The trust question's primary answer: remember this file and run it.
    pub(crate) fn trust_worktree_script(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.worktree_script_armed(std::time::Instant::now()) {
            return;
        }
        let Some(Job {
            launch,
            step: Step::Asking { config, .. },
            ..
        }) = &self.worktree_script
        else {
            return;
        };
        let (grant, config) = (launch.grant(config), config.clone());
        let opened = if self.worktree_script_current(cx) {
            cx.default_global::<Trust>().grant(grant);
            self.open_worktree_script_tab(&config, cx)
        } else {
            Err(crate::Error::StaleConnection)
        };
        self.dismiss_menu(window, cx);
        if let Err(error) = opened {
            self.fail_worktree_script(error, cx);
        }
    }

    /// The trust question's other answer: run nothing. An archive goes on to
    /// remove the checkout without its script, as the button says.
    pub(crate) fn skip_worktree_script(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Removing without the script is consequential too.
        if !self.worktree_script_armed(std::time::Instant::now()) {
            return;
        }
        let current = self.worktree_script_current(cx);
        let Some(job) = self.worktree_script.take() else {
            return;
        };
        self.dismiss_menu(window, cx);
        if current && let Some(tracked) = &job.tracked {
            tracked.tell(Ok(None));
        }
        if job.launch.kind != ScriptKind::Archive {
            return;
        }
        let removed = if current && job.launch.kept() {
            let launch = job.launch.clone();
            match launch.checkout {
                Some(checkout) => {
                    self.remove_kept_checkout(launch.workspace, checkout.path, launch.force, cx);
                    Ok(())
                }
                None => Err(Error::Checkout.into()),
            }
        } else if current {
            self.queue_worktree_removal(
                &job.launch.boot,
                &job.launch.workspace,
                job.launch.force,
                cx,
            )
        } else {
            Err(crate::Error::StaleConnection)
        };
        if let Err(error) = removed {
            self.local_error = Some(fl!(
                "worktree-scripts-remove-failed",
                error = error.localize()
            ));
            cx.notify();
        }
    }

    pub(crate) fn render_worktree_script(&self, cx: &mut Context<Self>) -> Div {
        use crate::fonts::StyledFont;
        let theme = &self.theme;
        let Some(Job {
            launch,
            step: Step::Asking { config, .. },
            ..
        }) = &self.worktree_script
        else {
            return div();
        };
        let kind = launch.kind;
        let button = |id: &'static str, label: String, primary: bool| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .p(px(8.))
                .rounded(px(crate::config::corners::CONTROL))
                .when(primary, |button| button.bg(rgb(theme.active)))
                .when(!primary, |button| button.hover(|s| s.bg(rgb(theme.active))))
                .cursor_pointer()
                .child(label)
        };
        let script_block = |kind: ScriptKind, script: &str| {
            div()
                .debug_selector(move || format!("worktree-script-{}", kind.name()))
                .flex()
                .flex_col()
                .rounded(px(crate::config::corners::CONTROL))
                .bg(rgb(theme.active))
                .px(px(10.))
                .py(px(6.))
                .text_font(&self.config.terminal)
                .children(script_lines(script).into_iter().map(|line| {
                    // An empty line still takes its height.
                    div().child(if line.is_empty() {
                        " ".to_owned()
                    } else {
                        line
                    })
                }))
        };
        let (title, skip) = match kind {
            ScriptKind::Setup => (
                fl!("worktree-scripts-ask-setup"),
                fl!("worktree-scripts-skip"),
            ),
            ScriptKind::Run => (
                fl!("worktree-scripts-ask-run"),
                fl!("worktree-scripts-skip"),
            ),
            ScriptKind::Archive => (
                fl!("worktree-scripts-ask-archive"),
                fl!("worktree-scripts-skip-archive"),
            ),
        };
        let others: Vec<_> = ScriptKind::ALL
            .into_iter()
            .filter(|other| *other != kind)
            .filter_map(|other| Some((other, config.scripts.get(other)?)))
            .collect();
        let host = self
            .endpoints
            .iter()
            .find(|endpoint| endpoint.id == launch.endpoint_id)
            .map_or(&launch.endpoint_id, |endpoint| &endpoint.label);
        div()
            .debug_selector(|| "worktree-script-trust".into())
            .child(
                div()
                    .p(px(8.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(div().p(px(8.)).child(fl!(
                "worktree-scripts-asks",
                repo = launch.repo.as_str(),
                path = config::PATH,
                tab = kind.name()
            )))
            .when_some(config.scripts.get(kind), |page, script| {
                page.child(div().px(px(8.)).child(script_block(kind, script)))
            })
            .when(!others.is_empty(), |page| {
                page.child(div().p(px(8.)).child(fl!("worktree-scripts-others")))
                    .children(others.into_iter().map(|(other, script)| {
                        div()
                            .px(px(8.))
                            .pb(px(8.))
                            .child(div().text_color(rgb(theme.muted)).child(other.name()))
                            .child(script_block(other, script))
                    }))
            })
            .child(div().p(px(8.)).text_color(rgb(theme.muted)).child(fl!(
                "worktree-scripts-trust-note",
                host = host.as_str(),
                repo = launch.repo.as_str()
            )))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .p(px(8.))
                    .child(
                        button(
                            "worktree-script-trust-run",
                            fl!("worktree-scripts-trust-run"),
                            true,
                        )
                        .map(|button| self.explicit_confirmation(button))
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.trust_worktree_script(window, cx);
                        })),
                    )
                    .child(
                        button("worktree-script-skip", skip, false).on_click(cx.listener(
                            |this, _, window, cx| {
                                cx.stop_propagation();
                                this.skip_worktree_script(window, cx);
                            },
                        )),
                    ),
            )
    }
}

/// How long the trust question ignores clicks after it opens by itself.
const ARMING_DELAY: std::time::Duration = std::time::Duration::from_millis(600);

/// A script as the trust question shows it: every line, since trusting
/// covers all of it (the file is bounded by `config::MAX_BYTES`), with
/// controls and invisible formatting characters made visible, so what is
/// reviewed is what runs (bidirectional overrides cannot reorder it on screen).
fn script_lines(script: &str) -> Vec<String> {
    let visible = |c: char| match c {
        '\t' => c,
        '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{2069}'
        | '\u{feff}' => '\u{fffd}',
        c if c.is_control() => '\u{fffd}',
        c => c,
    };
    script
        .trim_end_matches('\n')
        .split('\n')
        .map(|line| line.chars().map(visible).collect())
        .collect()
}

/// The repository's main checkout, as Git lists it first, for a kept
/// checkout's `HERDR_ROOT_PATH`. Blocking; `None` when Git cannot say.
#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
pub(crate) fn kept_root(checkout: &str, cancelled: &AtomicBool) -> Option<String> {
    kept_root_on(&sheprd_client::ConnectTarget::Local, checkout, cancelled)
        .ok()
        .flatten()
}

fn kept_root_on(
    target: &sheprd_client::ConnectTarget,
    checkout: &str,
    cancelled: &AtomicBool,
) -> crate::Result<Option<String>> {
    let host = sheprd_remote::work::host_for_kept(target)?;
    let listed = sheprd_remote::work::list(&host, checkout, cancelled)?;
    Ok(listed
        .into_iter()
        .next()
        .filter(|main| !main.bare)
        .map(|main| main.path))
}

/// The whole checkout a kept folder belongs to, and the main checkout
/// supplied to its scripts. Blocking, like reading the script itself.
pub(crate) fn kept_script_checkout(
    target: &sheprd_client::ConnectTarget,
    folder: &str,
    cancelled: &AtomicBool,
) -> crate::Result<Checkout> {
    let host = sheprd_remote::work::host_for_kept(target)?;
    let path =
        sheprd_remote::work::git(&host, folder, &["rev-parse", "--show-toplevel"], cancelled)?;
    let root = kept_root_on(target, &path, cancelled)?;
    Ok(Checkout { path, root })
}

#[cfg(test)]
pub(crate) mod tests;

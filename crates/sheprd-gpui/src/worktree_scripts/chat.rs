//! Setup for a chat launch. The caller owns the wait, so changing the
//! selected computer cannot redirect a read, a trust grant or a program.

use super::{Job, Launch, ScriptKind, Step, launch};
use crate::{
    SheprdWindow,
    browser::{Scope, Store},
    core_terminals::{Host, Purpose, StartReply},
    i18n::{Localize, fl},
};
use gpui::{App, Context};
use sheprd_backend::{Spawn, TerminalId};
use sheprd_client::ConnectTarget;
use std::{
    cell::Cell,
    rc::{Rc, Weak},
    sync::mpsc::{Receiver, TryRecvError},
};

pub(crate) const SETUP_LABEL: &str = "sheprd.chat_setup";

type Started = Receiver<StartReply>;
type Decision = Cell<Option<Result<Option<Started>, String>>>;

pub(super) struct Tracked {
    pub(super) target: ConnectTarget,
    // Dropping the chat launch also cancels any outstanding trust question.
    answer: Weak<Decision>,
}

pub(crate) struct ChatSetup(State);

enum State {
    Waiting(Box<Launch>),
    Reading(Rc<Decision>),
    Starting(Started),
    Running(TerminalId),
}

fn failed() -> String {
    fl!("chat-home-setup-failed")
}

impl ChatSetup {
    pub(crate) fn new(mut launch: Launch, workspace: &str) -> Self {
        launch.workspace = workspace.to_owned();
        Self(State::Waiting(Box::new(launch)))
    }

    pub(crate) fn ready(
        &mut self,
        view: &mut SheprdWindow,
        scope: &Scope,
        target: &ConnectTarget,
        cx: &mut Context<SheprdWindow>,
    ) -> Result<bool, String> {
        match &self.0 {
            State::Waiting(launch) => {
                if view.script_slot_busy() {
                    return Ok(false);
                }
                let answer = Rc::new(Cell::new(None));
                let tracked = Tracked {
                    target: target.clone(),
                    answer: Rc::downgrade(&answer),
                };
                tracked
                    .scope(view, launch, cx)
                    .map_err(|error| error.localize())?;
                view.worktree_script = Some(Job {
                    launch: launch.as_ref().clone(),
                    step: Step::Reading,
                    cancel: Default::default(),
                    tracked: Some(tracked),
                });
                view.read_worktree_scripts(cx);
                self.0 = State::Reading(answer);
                cx.notify();
            }
            State::Reading(answer) => match answer.take() {
                None if Rc::weak_count(answer) == 0 => return Err(failed()),
                None => return Ok(false),
                Some(Ok(None)) => return Ok(true),
                Some(Ok(Some(start))) => self.0 = State::Starting(start),
                Some(Err(error)) => return Err(error),
            },
            State::Starting(start) => match start.try_recv() {
                Err(TryRecvError::Empty) => return Ok(false),
                Err(TryRecvError::Disconnected) => return Err(failed()),
                Ok(reply) => {
                    let pane = reply?;
                    let host = Host::of(scope);
                    let terminal = view.setup_terminal(&host, &pane).ok_or_else(failed)?;
                    self.0 = State::Running(terminal);
                }
            },
            State::Running(terminal) => {
                let host = Host::of(scope);
                let Some(exit) = view.host_terminal_exit(&host, terminal, cx) else {
                    if !view.host_terminal_shown(&host, terminal) {
                        return Err(failed());
                    }
                    return Ok(false);
                };
                return if exit.code == Some(0) {
                    Ok(true)
                } else {
                    Err(failed())
                };
            }
        }
        Ok(false)
    }
}

impl Tracked {
    pub(super) fn scope(
        &self,
        view: &SheprdWindow,
        launch: &Launch,
        cx: &App,
    ) -> crate::Result<Scope> {
        let scope = view
            .worktree_host_scope(&launch.endpoint_id, &self.target)
            .ok_or(crate::Error::StaleConnection)?;
        let checkout = launch.checkout.as_ref().ok_or(super::Error::Checkout)?;
        if self.answer.strong_count() == 0
            || launch.kind != ScriptKind::Setup
            || cx
                .try_global::<Store>()
                .and_then(|store| store.kept_workspace(&scope, &launch.workspace))
                .is_none_or(|workspace| workspace.cwd != checkout.path)
            || view
                .core_terminals
                .remote_target(&scope)
                .is_some_and(|live| live != &self.target)
        {
            return Err(crate::Error::StaleWorkspace);
        }
        Ok(scope)
    }

    pub(super) fn tell(&self, result: Result<Option<Started>, String>) {
        if let Some(answer) = self.answer.upgrade() {
            answer.set(Some(result));
        }
    }

    pub(super) fn run(
        &self,
        view: &mut SheprdWindow,
        launch: &Launch,
        script: &str,
        cx: &App,
    ) -> crate::Result<()> {
        let scope = self.scope(view, launch, cx)?;
        let checkout = launch.checkout.as_ref().ok_or(super::Error::Checkout)?;
        let purpose = Purpose::Tab {
            focus: false,
            group: None,
            scope,
            workspace: launch.workspace.clone(),
        };
        let spawn = Spawn {
            argv: launch::script_argv(),
            cwd: Some(checkout.path.clone().into()),
            env: launch::env(checkout, script),
            labels: [(SETUP_LABEL.to_owned(), launch.workspace.clone())].into(),
            name: Some(launch.kind.name().to_owned()),
        };
        let start = view
            .start_space_program(purpose, spawn, crate::config::TerminalBackend::Herdr, cx)
            .ok_or(super::Error::Busy)?;
        self.tell(Ok(Some(start)));
        Ok(())
    }
}

//! Name a workspace or tab in a separate session using bounded excerpts.
//! Closing the dialog cancels the work. A manual edit wins over a late answer.

mod auto_rename;
mod error;
mod prompt;
mod render;
mod sources;
mod work;

pub(crate) use auto_rename::AutoRename;
pub(crate) use error::Error;

use crate::{
    SheprdWindow,
    i18n::errors::Localize,
    menu::{Page, WorkspaceAction},
};
use gpui::{Context, Window};
use sheprd_chat_protocol::Agent;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

/// The rename dialog whose field a name fills.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Field {
    /// A Herdr 1 tab's menu (`tab_menu`).
    Tab,
    /// A herdr-core tab's menu (`core_terminals::menu`).
    CoreTab,
    /// The workspace dialog, Herdr 1's or a kept workspace's.
    Workspace,
}

impl Field {
    /// The page whose field it is.
    fn page(self) -> Page {
        match self {
            Self::Tab => Page::RenameTab,
            Self::CoreTab => Page::RenameCore,
            Self::Workspace => Page::Dialog(WorkspaceAction::Rename),
        }
    }
}

/// The naming offered by an open rename dialog, and the request under way.
#[derive(Debug)]
pub(crate) struct Naming {
    field: Field,
    agent: Agent,
    running: Option<Running>,
    error: Option<String>,
}

/// A request on its way. Dropping it stops the work still reading for it.
#[derive(Debug)]
struct Running {
    request: u64,
    /// What the field held when it was asked.
    current: String,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

/// A late answer must never apply to a later dialog.
fn next_request() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Naming {
    pub(crate) fn agent(&self) -> Agent {
        self.agent
    }
    pub(crate) fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Why the last request gave no name.
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

impl SheprdWindow {
    /// Offers naming in the rename dialog for `field`, just opened.
    pub(crate) fn offer_naming(&mut self, field: Field, cx: &gpui::App) {
        let Some(agent) = self
            .naming_sources(field, cx)
            .and_then(|sources| sources.agent())
        else {
            self.menu.naming = None;
            return;
        };
        self.menu.naming = Some(Naming {
            field,
            agent,
            running: None,
            error: None,
        });
    }

    fn start_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((field, agent)) = self.menu.naming.as_ref().map(|n| (n.field, n.agent)) else {
            return;
        };
        let current = self.naming_current(field, cx);
        let request = next_request();
        let cancelled = Arc::new(AtomicBool::new(false));
        if let Some(naming) = &mut self.menu.naming {
            naming.error = None;
            // Replacing an earlier request stops it.
            naming.running = Some(Running {
                request,
                current,
                cancelled: cancelled.clone(),
            });
        }
        cx.notify();
        let Some(sources) = self.naming_sources(field, cx) else {
            self.finish_naming(request, Err(Error::Empty), window, cx);
            return;
        };
        if sources.agent() != Some(agent) {
            self.finish_naming(request, Err(Error::Gone), window, cx);
            return;
        }
        let reading = sources.reading;
        let work = cx.background_executor().spawn(async move {
            match field {
                Field::Workspace => work::ask_for_space(agent, reading, &cancelled),
                Field::Tab | Field::CoreTab => work::ask(agent, reading, &cancelled),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let answer = work.await;
            this.update_in(cx, |this, window, cx| {
                this.finish_naming(request, answer, window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Whether the open dialog still waits for `request`.
    fn naming_waits_for(&self, request: u64) -> bool {
        self.menu
            .naming
            .as_ref()
            .and_then(|naming| naming.running.as_ref())
            .is_some_and(|running| running.request == request)
    }

    /// Renames the dialog's subject to the name `request` found, or says why
    /// there is none; an answer the dialog no longer waits for is dropped,
    /// and so is one that comes after the person typed a name of their own.
    /// A rename refused leaves the dialog open on the name, with the reason.
    fn finish_naming(
        &mut self,
        request: u64,
        answer: Result<String, Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.naming_waits_for(request) {
            return;
        }
        let Some(naming) = &mut self.menu.naming else {
            return;
        };
        let field = naming.field;
        let asked_over = naming
            .running
            .take()
            .map(|mut running| std::mem::take(&mut running.current));
        match answer {
            Ok(name) => {
                if asked_over.is_some_and(|text| text == self.naming_current(field, cx)) {
                    self.fill_naming_field(field, &name, cx);
                    self.submit_naming(field, window, cx);
                }
            }
            Err(error) => naming.error = Some(error.localize()),
        }
        cx.notify();
    }

    /// What the dialog's field holds now: the name the agent is told.
    fn naming_current(&self, field: Field, cx: &gpui::App) -> String {
        match field {
            Field::Workspace => self
                .menu
                .input
                .as_ref()
                .map(|input| input.text.clone())
                .unwrap_or_default(),
            Field::Tab => self.tab_rename_text(cx).unwrap_or_default(),
            Field::CoreTab => self.core_rename_text(cx).unwrap_or_default(),
        }
    }

    /// Renames to what the dialog's field holds, as its Rename button does.
    fn submit_naming(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        // The workspace dialog's submit does what its page says, which must
        // be nothing but a rename.
        if self.menu.page != Some(field.page()) {
            return;
        }
        match field {
            Field::Workspace => self.submit_workspace_dialog(window, cx),
            Field::Tab => self.submit_tab_rename(window, cx),
            Field::CoreTab => self.submit_core_rename(window, cx),
        }
    }

    /// Puts `name` in the dialog's field, selected so typing replaces it.
    fn fill_naming_field(&mut self, field: Field, name: &str, cx: &mut Context<Self>) {
        match field {
            Field::Workspace => {
                self.menu.input = Some(crate::dialog_input::DialogInput::new(name.to_owned()));
                self.menu.error = None;
            }
            Field::Tab => self.fill_tab_rename(name, cx),
            Field::CoreTab => self.fill_core_rename(name, cx),
        }
    }
}

#[cfg(test)]
impl SheprdWindow {
    /// Marks a request under way, as [`SheprdWindow::start_naming`] does
    /// before its work starts.
    pub(crate) fn begin_naming_for_test(&mut self, cx: &gpui::App) -> u64 {
        let request = next_request();
        let field = self.menu.naming.as_ref().map(|naming| naming.field);
        let current = field.map(|field| self.naming_current(field, cx));
        if let Some(naming) = &mut self.menu.naming {
            naming.running = Some(Running {
                request,
                current: current.unwrap_or_default(),
                cancelled: Arc::default(),
            });
        }
        request
    }

    pub(crate) fn finish_naming_for_test(
        &mut self,
        request: u64,
        answer: Result<String, Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_naming(request, answer, window, cx);
    }
}

#[cfg(test)]
mod tests;

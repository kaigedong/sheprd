//! The "Continue a shared session" sheet a `sheprd://share` link opens: it
//! reads the session the link shares, shows whose it is and how it begins,
//! and lets the guest pick a folder and an agent. Start chat opens a new chat
//! there whose message box holds a draft pointing at the conversation, saved
//! as a private file in the app's state directory. Someone else wrote the
//! conversation and it may try to steer an agent, so nothing reaches one
//! until the guest sends that draft.
// i18n: migrated

pub(crate) mod context;
pub(crate) mod fetch;
mod render;
#[cfg(test)]
mod tests;

use crate::{
    SheprdWindow,
    chat::StartError,
    endpoint::LOCAL,
    i18n::{Localize, fl},
    link::ShareLink,
    menu::Page,
};
use gpui::{Context, KeyDownEvent, Modifiers, PathPromptOptions, Task, Window};
use sheprd_chat_protocol::{Agent, EndpointId, EntryKind, Transcript};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// Lines of the conversation the sheet shows.
const PREVIEW_LINES: usize = 4;
/// Characters of each such line.
const PREVIEW_CHARS: usize = 140;

/// Starts a chat with an agent in a folder, answering the endpoint its
/// program will advertise.
pub(crate) type Start = fn(
    &mut SheprdWindow,
    Agent,
    &Path,
    &mut Context<SheprdWindow>,
) -> Result<EndpointId, StartError>;

/// What the sheet does outside the window; tests put in their own.
#[derive(Clone, Copy)]
pub(crate) struct Seams {
    pub(crate) fetch: fetch::Fetch,
    pub(crate) write: fn(&str) -> Result<PathBuf, context::Error>,
    pub(crate) start: Start,
}

impl Default for Seams {
    fn default() -> Self {
        Self {
            fetch: fetch::helper,
            write: context::write,
            start: start_shared_chat,
        }
    }
}

/// Who said a preview line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    User,
    Agent,
}

/// A shared session, read.
#[derive(Debug)]
pub(crate) struct Shared {
    pub(crate) relay: String,
    pub(crate) transcript: Transcript,
    /// The session's agent, when it is one this app starts.
    pub(crate) agent: Option<Agent>,
    /// What the user and the agent said.
    pub(crate) messages: usize,
    pub(crate) preview: Vec<(Role, String)>,
}

impl From<fetch::Fetched> for Shared {
    fn from(fetched: fetch::Fetched) -> Self {
        let transcript = fetched.transcript;
        let name = transcript.agent.trim();
        let agent = Agent::ALL.iter().copied().find(|agent| {
            agent.display_name().eq_ignore_ascii_case(name)
                || agent.name().eq_ignore_ascii_case(name)
        });
        let said = || {
            transcript
                .entries
                .iter()
                .filter_map(|entry| match &entry.kind {
                    EntryKind::User { text, .. } => Some((Role::User, text)),
                    EntryKind::Agent { text } => Some((Role::Agent, text)),
                    _ => None,
                })
        };
        let messages = said().count();
        let preview = said()
            .filter_map(|(role, text)| {
                let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
                Some((role, crate::notifications::safe_text(line, PREVIEW_CHARS)))
            })
            .take(PREVIEW_LINES)
            .collect();
        Self {
            relay: fetched.relay,
            transcript,
            agent,
            messages,
            preview,
        }
    }
}

/// Where reading the session stands.
#[derive(Debug)]
pub(crate) enum Phase {
    Loading,
    Ready(Arc<Shared>),
    Failed(fetch::Error),
}

/// The control the keyboard is on: Tab moves between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    /// Choose…, which Space presses.
    Folder,
    /// The agents, which the arrow keys pick among.
    Agent,
}

/// The open sheet. Dropping it drops any read or start in flight.
pub(crate) struct ContinueShare {
    link: ShareLink,
    phase: Phase,
    folder: Option<PathBuf>,
    /// The agent picked; the shared one, else the first, until then.
    agent: Option<Agent>,
    /// Start chat was pressed and the context file is being written.
    starting: bool,
    /// Why the last start failed, shown in place.
    error: Option<String>,
    /// The control the keyboard is on, once Tab was pressed.
    keyed: Option<Control>,
    seams: Seams,
    task: Option<Task<()>>,
}

impl ContinueShare {
    #[cfg(test)]
    pub(crate) fn phase(&self) -> &Phase {
        &self.phase
    }

    pub(crate) fn starting(&self) -> bool {
        self.starting
    }

    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub(crate) fn keyed(&self) -> Option<Control> {
        self.keyed
    }

    /// The agent a start would use, among `agents`.
    fn agent_in(&self, agents: &[Agent]) -> Option<Agent> {
        let shared = match &self.phase {
            Phase::Ready(shared) => shared.agent,
            Phase::Loading | Phase::Failed(_) => None,
        };
        self.agent
            .filter(|agent| agents.contains(agent))
            .or(shared.filter(|agent| agents.contains(agent)))
            .or_else(|| agents.first().copied())
    }
}

impl SheprdWindow {
    /// Opens the sheet for `link` and starts reading its session, unless
    /// another page holds the window.
    pub(crate) fn open_continue_share(
        &mut self,
        link: ShareLink,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.open_continue_share_with(link, Seams::default(), window, cx)
    }

    pub(crate) fn open_continue_share_with(
        &mut self,
        link: ShareLink,
        seams: Seams,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.menu.page.is_some() || !self.open_menu(window, cx) {
            return false;
        }
        // A web page opened it: Start chat needs a deliberate press.
        self.menu.opened_without_user_gesture = true;
        self.menu.continue_share = Some(ContinueShare {
            link,
            phase: Phase::Loading,
            folder: self.share_default_folder(),
            agent: None,
            starting: false,
            error: None,
            keyed: None,
            seams,
            task: None,
        });
        self.menu.page = Some(Page::ContinueShare);
        self.probe_chat_agents_for(LOCAL, false, cx);
        self.read_continue_share(cx);
        cx.notify();
        true
    }

    /// Reads the shared session again, off the UI thread.
    pub(crate) fn read_continue_share(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = self.menu.continue_share.as_mut() else {
            return;
        };
        sheet.phase = Phase::Loading;
        sheet.error = None;
        let link = sheet.link.clone();
        let fetch = sheet.seams.fetch;
        let read = cx
            .background_executor()
            .spawn(async move { fetch(&link).map(Shared::from) });
        sheet.task = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |view, cx| {
                let Some(sheet) = view.menu.continue_share.as_mut() else {
                    return;
                };
                if let Err(error) = &read {
                    tracing::warn!(%error, "Could not read a shared session");
                }
                sheet.phase = match read {
                    Ok(shared) => Phase::Ready(Arc::new(shared)),
                    Err(error) => Phase::Failed(error),
                };
                sheet.task = None;
                cx.notify();
            });
        }));
    }

    /// Where the new chat works unless the guest picks another folder: the
    /// workspace in front on this computer, else the home folder.
    fn share_default_folder(&self) -> Option<PathBuf> {
        let local = self.endpoints.get(self.selected_endpoint)?.id == LOCAL;
        local
            .then(|| self.front_workspace_cwd())
            .flatten()
            .or_else(|| crate::config::home().ok())
    }

    /// The agents a chat on this computer may run, `None` until known.
    pub(crate) fn share_agents(&self) -> Option<Vec<Agent>> {
        if !self.config.features.acp_chats || self.chats.program == crate::chat::Program::Missing {
            return Some(Vec::new());
        }
        let agents = self.chats.agents.agents(LOCAL)?;
        Some(self.config.chat.agents_for_host(None).filter(agents))
    }

    pub(crate) fn pick_share_agent(&mut self, agent: Agent, cx: &mut Context<Self>) {
        if let Some(sheet) = self.menu.continue_share.as_mut() {
            sheet.agent = Some(agent);
            cx.notify();
        }
    }

    /// Asks the system for a folder.
    pub(crate) fn choose_share_folder(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(fl!("continue-share-folder-prompt").into()),
        });
        cx.spawn(async move |this, cx| {
            let folder = match chosen.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Err(error)) => {
                    tracing::warn!(%error, "Could not open the folder chooser");
                    None
                }
                Ok(Ok(None)) | Err(_) => None,
            };
            let Some(folder) = folder else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                if let Some(sheet) = view.menu.continue_share.as_mut() {
                    sheet.folder = Some(folder);
                    sheet.error = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Whether Start chat can be pressed now.
    pub(crate) fn can_start_continue_share(&self) -> bool {
        let Some(sheet) = &self.menu.continue_share else {
            return false;
        };
        let agents = self.share_agents().unwrap_or_default();
        matches!(sheet.phase, Phase::Ready(_))
            && !sheet.starting
            && sheet.folder.is_some()
            && sheet.agent_in(&agents).is_some()
    }

    /// Start chat: writes the context file off the UI thread, then starts
    /// the chat and holds its draft until it attaches.
    pub(crate) fn start_continue_share(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_start_continue_share() {
            return;
        }
        let agents = self.share_agents().unwrap_or_default();
        let Some(sheet) = self.menu.continue_share.as_mut() else {
            return;
        };
        let (Phase::Ready(shared), Some(folder), Some(agent)) =
            (&sheet.phase, sheet.folder.clone(), sheet.agent_in(&agents))
        else {
            return;
        };
        sheet.starting = true;
        sheet.error = None;
        let shared = shared.clone();
        let write = sheet.seams.write;
        let written = cx
            .background_executor()
            .spawn(async move { write(&context::markdown(&shared.transcript, &shared.relay)) });
        sheet.task = Some(cx.spawn_in(window, async move |this, cx| {
            let written = written.await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.finish_continue_share(written, agent, &folder, window, cx);
            });
        }));
        cx.notify();
    }

    fn finish_continue_share(
        &mut self,
        written: Result<PathBuf, context::Error>,
        agent: Agent,
        folder: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sheet) = self.menu.continue_share.as_mut() else {
            return;
        };
        sheet.task = None;
        let path = match written {
            Ok(path) => path,
            Err(error) => {
                tracing::warn!(%error, "Could not save a shared conversation");
                sheet.starting = false;
                sheet.error = Some(fl!("continue-share-save-failed"));
                cx.notify();
                return;
            }
        };
        let start = sheet.seams.start;
        // Starting switches the window to this computer, which closes any
        // dialog; the sheet comes back if the start fails.
        let kept = self.menu.continue_share.take();
        match start(self, agent, folder, cx) {
            Ok(endpoint) => {
                // Fluent's isolation marks would end up in the agent's prompt.
                let draft = fl!("continue-share-draft", path = path.display().to_string())
                    .replace(['\u{2068}', '\u{2069}'], "");
                crate::chat::pending_draft::hold(endpoint, draft, cx);
                self.dismiss_menu(window, cx);
            }
            Err(error) => {
                if let Some(mut sheet) = kept {
                    sheet.starting = false;
                    sheet.error =
                        Some(fl!("continue-share-start-failed", error = error.localize()));
                    self.restore_continue_share(sheet, window, cx);
                }
                // The file is no use without its chat.
                cx.background_executor()
                    .spawn(async move { std::fs::remove_file(path) })
                    .detach();
            }
        }
        cx.notify();
    }

    /// Puts `sheet` back in front, reopening the dialog a host switch closed.
    fn restore_continue_share(
        &mut self,
        sheet: ContinueShare,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menu.page != Some(Page::ContinueShare) {
            if self.menu.page.is_some() || !self.open_menu(window, cx) {
                return;
            }
            self.menu.page = Some(Page::ContinueShare);
            self.menu.opened_without_user_gesture = true;
        }
        self.menu.continue_share = Some(sheet);
    }

    /// Tab, Space, and the arrow keys: the folder and agent choices.
    fn continue_share_control_key(&mut self, key: &str, shift: bool, cx: &mut Context<Self>) {
        let agents = self.share_agents().unwrap_or_default();
        let Some(sheet) = self.menu.continue_share.as_mut() else {
            return;
        };
        if sheet.starting || !matches!(sheet.phase, Phase::Ready(_)) {
            return;
        }
        let step: isize = match key {
            "tab" => {
                sheet.keyed = match (sheet.keyed, shift) {
                    (Some(Control::Folder), false) | (None, true) if !agents.is_empty() => {
                        Some(Control::Agent)
                    }
                    _ => Some(Control::Folder),
                };
                cx.notify();
                return;
            }
            "space" if sheet.keyed == Some(Control::Folder) => {
                self.choose_share_folder(cx);
                return;
            }
            "left" | "up" => -1,
            "right" | "down" => 1,
            _ => return,
        };
        if sheet.keyed != Some(Control::Agent) {
            return;
        }
        let Some(index) = sheet
            .agent_in(&agents)
            .and_then(|agent| agents.iter().position(|a| *a == agent))
        else {
            return;
        };
        let next = (index as isize + step).rem_euclid(agents.len() as isize) as usize;
        sheet.agent = agents.get(next).copied();
        cx.notify();
    }

    pub(crate) fn continue_share_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.prevent_default();
        let modifiers = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if key == "tab"
            && modifiers
                == (Modifiers {
                    shift: true,
                    ..Modifiers::default()
                })
        {
            return self.continue_share_control_key(key, true, cx);
        }
        if modifiers != Modifiers::default() {
            return;
        }
        match key {
            "escape" => self.dismiss_menu(window, cx),
            // A failed read closes on Enter; a start needs F6 then Enter.
            "enter"
                if self
                    .menu
                    .continue_share
                    .as_ref()
                    .is_some_and(|sheet| matches!(sheet.phase, Phase::Failed(_))) =>
            {
                self.dismiss_menu(window, cx)
            }
            "enter" if !self.menu.opened_without_user_gesture => {
                self.start_continue_share(window, cx)
            }
            "tab" | "space" | "left" | "right" | "up" | "down" => {
                self.continue_share_control_key(key, false, cx)
            }
            _ => {}
        }
    }
}

/// Starts the chat on this computer: in the workspace already open on
/// `folder`, else in a new workspace for it, as opening a folder does.
fn start_shared_chat(
    view: &mut SheprdWindow,
    agent: Agent,
    folder: &Path,
    cx: &mut Context<SheprdWindow>,
) -> Result<EndpointId, StartError> {
    if !view.select_endpoint(LOCAL, cx) {
        return Err(StartError::NotConnected);
    }
    let index = view
        .endpoints
        .iter()
        .position(|endpoint| endpoint.id == LOCAL)
        .ok_or(StartError::NotConnected)?;
    let target = view.endpoints[index].connection.target.clone();
    let open = view
        .sessions(index)
        .workspaces()
        .find(|workspace| Path::new(&workspace.cwd) == folder)
        .map(|workspace| workspace.id.clone());
    let started = match open {
        Some(id) => view.start_chat_in_existing_workspace_with_settings(
            LOCAL, &target, &id, agent, None, true, cx,
        )?,
        None => {
            let label = folder
                .file_name()
                .map(|name| name.to_string_lossy().into_owned());
            view.new_kept_chat_workspace_with_settings(
                LOCAL,
                &target,
                agent,
                label.as_deref(),
                folder.to_owned(),
                None,
                true,
                cx,
            )?
        }
    };
    started
        .map(|(_, endpoint)| endpoint)
        .ok_or(StartError::NoWorkspace)
}

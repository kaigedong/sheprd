//! User-initiated actions for the Antigravity sidebar: opening/resuming
//! sessions (local or remote), adding/removing workspaces, pinning, archiving,
//! renaming, moving workspaces, and copying session IDs.

use std::{collections::HashSet, path::PathBuf};

use chrono::Utc;
use gpui::{ClipboardItem, Context, PathPromptOptions, Window};
use sheprd_chat_protocol::Agent;

use crate::{
    SheprdWindow,
    chat::resume::{Resume, Running},
    window::Flash,
};

use super::store::{
    AddedWorkspace, DEFAULT_WORKSPACE_KEY, DEFAULT_WORKSPACE_NAME, SessionFilter,
    WorkspaceOverride, home_dir, workspace_from_cwd_with_home,
};

impl SheprdWindow {
    /// Opens or resumes an Antigravity session in Sheprd's native chat view
    /// (works for both local and SSH/remote endpoints).
    pub(super) fn open_or_resume_antigravity_session(
        &mut self,
        session_idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.antigravity_sidebar.menu_session_id = None;
        self.antigravity_sidebar.renaming_session_id = None;

        let Some(session) = self.antigravity_sidebar.sessions.get(session_idx).cloned() else {
            return;
        };
        self.mark_antigravity_session_seen(&session.id);

        match self.chat_running_anywhere(&session.id, window, cx) {
            Some(Running {
                window: None,
                pane_id,
            }) => {
                self.focus_chat_pane_by_id(&pane_id, cx);
            }
            Some(Running {
                window: Some(other),
                pane_id,
            }) => {
                cx.defer(move |cx| {
                    let _ = other.update(cx, |view, window, cx| {
                        window.activate_window();
                        view.focus_chat_pane_by_id(&pane_id, cx);
                    });
                });
            }
            None => {
                let cwd = if self.antigravity_sidebar.is_remote() {
                    session
                        .workspace_path
                        .clone()
                        .or_else(|| self.antigravity_sidebar.remote_home.clone())
                        .unwrap_or_else(|| PathBuf::from("."))
                } else {
                    let valid_ws = session.workspace_path.clone().filter(|path| path.is_dir());
                    if session.workspace_path.is_some() && valid_ws.is_none() {
                        self.show_flash(
                            Flash::hint("原工作区目录已不存在，将在主目录恢复会话"),
                            cx,
                        );
                    }
                    valid_ws
                        .or_else(home_dir)
                        .unwrap_or_else(|| PathBuf::from("."))
                };
                let resume = Resume {
                    session: session.id,
                    cwd,
                };
                if let Err(error) =
                    self.start_resumed_chat(Agent::Antigravity, None, resume, true, cx)
                {
                    self.show_flash(Flash::hint(error.to_string()), cx);
                }
            }
        }
        cx.notify();
    }

    /// Adds a workspace folder: opens the native system folder picker when
    /// viewing local sessions, or toggles an inline remote path input when
    /// viewing a remote host.
    pub(super) fn prompt_add_antigravity_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.antigravity_sidebar.is_remote() {
            self.antigravity_sidebar.adding_remote_ws = !self.antigravity_sidebar.adding_remote_ws;
            if self.antigravity_sidebar.adding_remote_ws {
                let input = self.antigravity_sidebar.remote_ws_input.clone();
                input.update(cx, |field, cx| field.clear(cx));
                let focus = input.read(cx).focus.clone();
                window.focus(&focus, cx);
            }
            cx.notify();
            return;
        }

        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择工作区目录".into()),
        });
        cx.spawn(async move |this, cx| {
            let folder = match chosen.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = folder else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.add_antigravity_workspace(path, cx);
            });
        })
        .detach();
    }

    /// Commits the inline remote directory path input.
    pub(super) fn commit_add_remote_workspace(&mut self, cx: &mut Context<Self>) {
        let raw = self
            .antigravity_sidebar
            .remote_ws_input
            .read(cx)
            .text()
            .trim()
            .to_owned();
        self.antigravity_sidebar.adding_remote_ws = false;
        self.antigravity_sidebar
            .remote_ws_input
            .update(cx, |field, cx| field.clear(cx));
        if raw.is_empty() {
            cx.notify();
            return;
        }
        let expanded = if let Some(rest) = raw.strip_prefix("~/")
            && let Some(home) = self.antigravity_sidebar.remote_home.as_ref()
        {
            home.join(rest)
        } else if raw == "~"
            && let Some(home) = self.antigravity_sidebar.remote_home.as_ref()
        {
            home.clone()
        } else {
            PathBuf::from(raw)
        };
        self.add_antigravity_workspace(expanded, cx);
    }

    pub(super) fn cancel_add_remote_workspace(&mut self, cx: &mut Context<Self>) {
        self.antigravity_sidebar.adding_remote_ws = false;
        self.antigravity_sidebar
            .remote_ws_input
            .update(cx, |field, cx| field.clear(cx));
        cx.notify();
    }

    /// Registers a directory in `prefs.added_workspaces` so it appears in the
    /// workspace list even before any sessions exist inside it.
    pub(super) fn add_antigravity_workspace(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let active_home = self.antigravity_sidebar.active_home();
        let (ws_key, ws_name, normalized) =
            workspace_from_cwd_with_home(path.to_str(), active_home.as_deref());
        if ws_key == DEFAULT_WORKSPACE_KEY || normalized.is_none() {
            self.antigravity_sidebar
                .prefs
                .collapsed_workspaces
                .remove(DEFAULT_WORKSPACE_KEY);
            self.antigravity_sidebar.filter = SessionFilter::All;
            self.antigravity_sidebar.bump_prefs(cx);
            self.show_flash(Flash::hint("已展开默认工作区"), cx);
            cx.notify();
            return;
        }
        let Some(norm_path) = normalized else {
            return;
        };
        let now = Utc::now().timestamp();
        if let Some(existing) = self
            .antigravity_sidebar
            .prefs
            .added_workspaces
            .iter_mut()
            .find(|ws| ws.path == norm_path)
        {
            existing.name = ws_name.clone();
            existing.added_at = now;
        } else {
            self.antigravity_sidebar
                .prefs
                .added_workspaces
                .push(AddedWorkspace {
                    name: ws_name.clone(),
                    path: norm_path,
                    added_at: now,
                });
        }
        self.antigravity_sidebar
            .prefs
            .collapsed_workspaces
            .remove(&ws_key);
        self.antigravity_sidebar.filter = SessionFilter::All;
        self.antigravity_sidebar.bump_prefs(cx);
        self.show_flash(Flash::hint(format!("已添加工作区「{ws_name}」")), cx);
        cx.notify();
    }

    /// Removes a manually added empty workspace from `prefs.added_workspaces`.
    pub(super) fn remove_added_antigravity_workspace(&mut self, key: &str, cx: &mut Context<Self>) {
        let before = self.antigravity_sidebar.prefs.added_workspaces.len();
        self.antigravity_sidebar
            .prefs
            .added_workspaces
            .retain(|ws| ws.path.to_string_lossy() != key);
        if self.antigravity_sidebar.prefs.added_workspaces.len() != before {
            self.antigravity_sidebar
                .prefs
                .collapsed_workspaces
                .remove(key);
            self.antigravity_sidebar.bump_prefs(cx);
            self.show_flash(Flash::hint("已移除该空工作区"), cx);
            cx.notify();
        }
    }

    /// Starts a brand-new Antigravity ACP chat in the chosen workspace folder.
    /// Automatically uncollapses the target workspace so the new `未命名` session
    /// is visible as soon as the ACP pane connects.
    pub(super) fn start_new_antigravity_chat_in(
        &mut self,
        ws_key: Option<&str>,
        cwd: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if let Some(key) = ws_key
            && self
                .antigravity_sidebar
                .prefs
                .collapsed_workspaces
                .remove(key)
        {
            self.antigravity_sidebar.bump_prefs(cx);
        }
        let target_cwd = if self.antigravity_sidebar.is_remote() {
            cwd.or_else(|| self.antigravity_sidebar.remote_home.clone())
        } else {
            match cwd {
                Some(path) if path.is_dir() => Some(path),
                Some(_) => {
                    self.show_flash(Flash::hint("原工作区目录已不存在，将在主目录新建会话"), cx);
                    home_dir()
                }
                None => home_dir(),
            }
        };
        self.chats.start_cwd = target_cwd;
        self.start_chat_or_flash(Agent::Antigravity, cx);
        self.chats.start_cwd = None;
    }

    pub(super) fn toggle_pin_antigravity_session(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.antigravity_sidebar.prefs.pinned.remove(id) {
            self.antigravity_sidebar.prefs.pinned.insert(id.to_owned());
        }
        self.antigravity_sidebar.bump_prefs(cx);
        cx.notify();
    }

    pub(super) fn toggle_archive_antigravity_session(&mut self, id: &str, cx: &mut Context<Self>) {
        let archived = if self.antigravity_sidebar.prefs.archived.remove(id) {
            false
        } else {
            self.antigravity_sidebar
                .prefs
                .archived
                .insert(id.to_owned());
            true
        };
        if self.antigravity_sidebar.menu_session_id.as_deref() == Some(id) {
            self.antigravity_sidebar.menu_session_id = None;
        }
        self.antigravity_sidebar.bump_prefs(cx);
        let notice = if archived {
            "已归档会话（可在筛选 → 已归档中找回）"
        } else {
            "已恢复会话到工作区列表"
        };
        self.show_flash(Flash::hint(notice), cx);
        cx.notify();
    }

    pub(super) fn begin_rename_antigravity_session(
        &mut self,
        id: &str,
        current_title: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.antigravity_sidebar.menu_session_id = None;
        self.antigravity_sidebar.renaming_session_id = Some(id.to_owned());
        let input = self.antigravity_sidebar.rename_input.clone();
        input.update(cx, |field, cx| {
            field.set_text_quiet(current_title, cx);
            field.select_all(cx);
        });
        let focus = input.read(cx).focus.clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn commit_rename_antigravity_session(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.antigravity_sidebar.renaming_session_id.take() else {
            return;
        };
        let next = self
            .antigravity_sidebar
            .rename_input
            .read(cx)
            .text()
            .trim()
            .to_owned();
        if next.is_empty() {
            self.antigravity_sidebar.prefs.renamed.remove(&id);
        } else {
            self.antigravity_sidebar.prefs.renamed.insert(id, next);
        }
        self.antigravity_sidebar.bump_prefs(cx);
        cx.notify();
    }

    pub(super) fn cancel_rename_antigravity_session(&mut self, cx: &mut Context<Self>) {
        self.antigravity_sidebar.renaming_session_id = None;
        cx.notify();
    }

    pub(super) fn copy_antigravity_session_id(&mut self, id: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(id.to_owned()));
        self.antigravity_sidebar.menu_session_id = None;
        self.show_flash(Flash::hint(format!("已复制会话 ID: {id}")), cx);
        cx.notify();
    }

    pub(super) fn toggle_antigravity_workspace_fold(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self
            .antigravity_sidebar
            .prefs
            .collapsed_workspaces
            .remove(key)
        {
            self.antigravity_sidebar
                .prefs
                .collapsed_workspaces
                .insert(key.to_owned());
        }
        self.antigravity_sidebar.bump_prefs(cx);
        cx.notify();
    }

    /// Reassigns a session to another workspace group (or `None` to reset to original).
    pub(super) fn move_antigravity_session_workspace(
        &mut self,
        id: &str,
        target: Option<WorkspaceOverride>,
        cx: &mut Context<Self>,
    ) {
        let label = match target {
            Some(ov) => {
                let name = ov.name.clone();
                self.antigravity_sidebar
                    .prefs
                    .workspace_overrides
                    .insert(id.to_owned(), ov);
                format!("已移动到「{name}」")
            }
            None => {
                self.antigravity_sidebar
                    .prefs
                    .workspace_overrides
                    .remove(id);
                "已恢复原工作区归属".to_owned()
            }
        };
        self.antigravity_sidebar.menu_session_id = None;
        self.antigravity_sidebar.moving_session_id = None;
        self.antigravity_sidebar.bump_prefs(cx);
        self.show_flash(Flash::hint(label), cx);
        cx.notify();
    }

    /// Distinct workspace destinations available in the inline move picker.
    pub(super) fn antigravity_move_targets(&self) -> Vec<WorkspaceOverride> {
        let mut seen = HashSet::new();
        let mut targets = Vec::new();
        for ws in &self.antigravity_sidebar.prefs.added_workspaces {
            if ws.name != DEFAULT_WORKSPACE_NAME && seen.insert(ws.name.clone()) {
                targets.push(WorkspaceOverride {
                    name: ws.name.clone(),
                    path: Some(ws.path.clone()),
                });
            }
        }
        for ov in self.antigravity_sidebar.prefs.workspace_overrides.values() {
            if ov.name != DEFAULT_WORKSPACE_NAME && seen.insert(ov.name.clone()) {
                targets.push(ov.clone());
            }
        }
        for s in &self.antigravity_sidebar.sessions {
            if s.workspace_name != DEFAULT_WORKSPACE_NAME && seen.insert(s.workspace_name.clone()) {
                targets.push(WorkspaceOverride {
                    name: s.workspace_name.clone(),
                    path: s.workspace_path.clone(),
                });
            }
        }
        targets.sort_by(|a, b| a.name.cmp(&b.name));
        targets.push(WorkspaceOverride {
            name: DEFAULT_WORKSPACE_NAME.to_owned(),
            path: None,
        });
        targets
    }
}

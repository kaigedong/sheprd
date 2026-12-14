//! The new worktree dialog for a layout that draws it itself: Moonframe's
//! `mods/new_worktree`. The window keeps the dialog's state and creates as
//! from its own form; the layout gets that state as `app.sheprd_new_worktree`
//! and sends each edit back. Listings mount the window's search and results
//! inside the same dialog.

use crate::menu::{
    Page, WorkspaceAction,
    worktree_backend::Backend,
    worktree_source::{Tab, faded_hint},
};
use crate::{
    SheprdWindow,
    dispatch::{Candidate, Destination, Slot, cpu, cpu_level, sandbox_names, tag},
    i18n::fl,
    icons::hosted::app_name,
    sidebar::hosted::NewWorktreeEdit,
    worktree_landing::Landing,
};
use gpui::{Context, Window};
use serde_json::{Value, json};

impl SheprdWindow {
    /// The standalone window keeps its worktree source without taking the
    /// main window's menu page or intercepting terminal input.
    pub(crate) fn luau_new_worktree_open(&self) -> bool {
        self.hosted && self.luau_new_worktree && self.menu.worktree_source().is_some()
    }

    /// Worktree operations share the same submission and polling paths
    /// whether the form lives in a separate window or a classic menu.
    pub(crate) fn workspace_dialog_page(&self) -> Option<Page> {
        if self.menu.worktree.is_some() && self.luau_new_worktree_open() {
            Some(Page::Dialog(WorkspaceAction::NewWorktree))
        } else {
            self.menu.page
        }
    }

    /// The open dialog for a layout to draw, or `null` while it draws none.
    pub(crate) fn hosted_new_worktree(&self) -> Value {
        if !self.luau_new_worktree_open() {
            return Value::Null;
        }
        let (Some(target), Some(source)) =
            (self.menu.worktree_target(), self.menu.worktree_source())
        else {
            return Value::Null;
        };
        let destination = self.worktree_destination().unwrap_or(Destination::Here);
        let review = source.review.as_ref();
        let form = source.tab == Tab::New || review.is_some();
        let opens = review.is_some_and(|review| review.pick.opens());
        let editable = source.editable_branch();
        let creating = self.menu.worktree_request().is_some() || self.dispatch_job.is_some();
        let busy = creating || source.busy();
        let tabs: Vec<Value> = Tab::ALL
            .into_iter()
            .map(|tab| {
                let enabled = self.worktree_tab_enabled(tab);
                json!({
                    "key": tab.key(),
                    "label": tab.label(),
                    "count": source.hits(tab).filter(|_| enabled),
                    "enabled": enabled && !busy,
                    "hint": tab.kind().filter(|_| !enabled).map(|kind| faded_hint(kind, self.worktree_on_gitlab())),
                    "selected": tab == source.tab,
                })
            })
            .collect();
        // Filtering a listing should never serialize the base dropdown's
        // entire branch list on each keystroke.
        let (rows, chosen) = if editable {
            source.base.rows()
        } else {
            (Vec::new(), 0)
        };
        let base_note = self.worktree_base_note();
        let selected = self.worktree_backend();
        let backends: Vec<Value> = self
            .worktree_backend_choices()
            .map(|(choice, label)| {
                json!({
                    "key": choice.name(),
                    "label": label,
                    "on": choice == selected,
                    "enabled": !busy,
                })
            })
            .collect();
        let waiting = busy.then(|| match &self.dispatch_job {
            Some(job) => fl!("workspace-dialog-job-waiting", status = job.status()),
            None if !creating => fl!("worktree-source-loading"),
            None => fl!("workspace-dialog-daemon-waiting"),
        });
        let folder = match review.map(|review| &review.pick) {
            Some(crate::menu::worktree_source::Pending::Checkout(path)) => path.clone(),
            _ => self.new_worktree_folder(destination),
        };
        let shell_only = opens && selected == Backend::HERDR;
        json!({
            // A new dialog's fields start empty: each opening has its own.
            "session": source.search.entity_id().as_u64(),
            "raise": source.raise,
            "title": fl!("workspace-dialog-new-worktree-title"),
            "repo": target.label,
            "tabs": tabs,
            "listing": (!form).then_some(source.tab.key()),
            "review": review.map(|review| json!({
                "key": source.tab.key(),
                "label": review.pick.label(),
                "editable": editable,
                "shell_only": shell_only.then(|| fl!("worktree-source-existing-note")),
            })),
            "captions": {
                "name": fl!("workspace-dialog-name"),
                "prompt": fl!("worktree-prompt-label"),
                "where": fl!("worktree-prompt-where"),
                "branch": fl!("workspace-dialog-branch"),
                "base": fl!("workspace-dialog-base"),
                "backend": fl!("workspace-dialog-backend"),
                "cancel": fl!("workspace-dialog-cancel"),
                "search": fl!("worktree-source-search"),
                "source": fl!("worktree-source-tabs"),
                "back": fl!("menus-back"),
                "choose": fl!("worktree-prompt-choose"),
            },
            "name": { "placeholder": fl!("worktree-source-default-name"), "value": review.map(|review| &review.name) },
            "branch": {
                "value": self.draft_branch(),
            },
            "prompt": {
                "placeholder": fl!("worktree-prompt-placeholder"),
                "unasked": self.worktree_prompt_unasked(),
            },
            "hosts": (source.tab == Tab::New).then(|| self.hosted_new_worktree_hosts()),
            "base": {
                "label": source.base.label(),
                "commit": source.base.commit().map(|commit| commit.short().to_owned()),
                "enabled": !creating && base_note.is_none(),
                "note": base_note,
                "open": source.base.listing(),
                "rows": rows
                    .into_iter()
                    .enumerate()
                    .map(|(index, (label, commit))| json!({
                        "index": index,
                        "label": label,
                        "commit": commit,
                        "chosen": index == chosen,
                    }))
                    .collect::<Vec<_>>(),
            },
            "backends": backends,
            "backend_hint": self.worktree_backend_hint(),
            "t3_note": (selected == Backend::T3).then(|| fl!("workspace-dialog-t3-pair")),
            "landing": self.hosted_new_worktree_landing(destination),
            "folder": folder,
            "creates": if editable { self.new_worktree_creates(destination) } else { folder },
            "create": if opens { fl!("workspace-dialog-open") } else { crate::menu::workspace::create_label(destination).to_string() },
            "create_send": if opens { fl!("worktree-prompt-open") } else { fl!("worktree-prompt-create") },
            "armed": form && !busy && !self.worktree_base_pending() && self.worktree_backend_available(),
            "waiting": waiting,
            "error": self.menu.worktree_error(),
        })
    }

    /// The host picker's rows: the best hosts, then the rest while open.
    fn hosted_new_worktree_hosts(&self) -> Value {
        let Some(picker) = self.menu.worktree_hosts() else {
            // Even with a single host, say where the checkout will live.
            let Some(host) = self.endpoints.get(self.selected_endpoint) else {
                return Value::Null;
            };
            let label = if matches!(
                host.connection.target,
                sheprd_client::ConnectTarget::Local | sheprd_client::ConnectTarget::Session { .. }
            ) && (self.live.local_daemon_peer || self.dispatch_keeps(&host.id))
            {
                fl!("dispatch-local")
            } else {
                host.label.clone()
            };
            return json!({
                "rows": [{ "id": host.id, "label": label, "picked": true, "online": true, "fixed": true }],
                "open": false, "rest": [],
            });
        };
        let chosen = picker
            .picked()
            .map(|candidate| candidate.endpoint_id.as_str());
        let first = picker
            .ranked()
            .next()
            .map(|candidate| candidate.endpoint_id.as_str());
        let row = |candidate: &Candidate| {
            let load = cpu(candidate);
            json!({
                "id": candidate.endpoint_id,
                "label": candidate.worktree_label(),
                "cpu": load.map(|load| load.clamp(0., 100.) / 100.),
                "level": load.map(cpu_level),
                "spare": candidate
                    .load
                    .and_then(|load| load.spare_cores())
                    .map(|spare| format!("{spare:.0}")),
                "tag": tag(candidate, first == Some(candidate.endpoint_id.as_str())),
                "picked": chosen == Some(candidate.endpoint_id.as_str()),
                "online": candidate.online,
            })
        };
        // A new machine each listed provider makes, after the hosts.
        let sandboxes = picker
            .sandboxes()
            .iter()
            .enumerate()
            .map(|(index, &sandbox)| {
                let (provider, noun) = sandbox_names(sandbox);
                json!({
                    "sandbox": index,
                    "label": fl!("dispatch-new-sandbox", noun = noun),
                    "tag": provider,
                    "picked": picker.destination() == Destination::Sandbox(sandbox),
                    "online": true,
                })
            });
        let open = picker.open() == Some(Slot::Dialog);
        let more = picker.rest().count();
        json!({
            "rows": picker.best().map(row).chain(sandboxes).collect::<Vec<_>>(),
            "more": (more > 0).then(|| fl!("dispatch-more-hosts", count = more)),
            "open": open,
            "rest": if open {
                picker.rest().map(row).collect::<Vec<_>>()
            } else {
                Vec::new()
            },
        })
    }

    /// The landing tiles: the shell and each agent in a terminal, then each
    /// chat offered by the destination.
    fn hosted_new_worktree_landing(&self, destination: Destination<'_>) -> Value {
        let Some(picker) = self
            .menu
            .worktree_agent()
            .filter(|_| !matches!(destination, Destination::Sandbox(_)))
            .filter(|_| self.worktree_backend() != Backend::T3)
        else {
            return Value::Null;
        };
        let tiles = |offered: Vec<Landing>| -> Vec<Value> {
            offered
                .into_iter()
                .map(|landing| {
                    let (key, label, icon) = landing.face();
                    json!({
                        "key": key,
                        "label": label,
                        "icon": app_name(icon),
                        "on": picker.chosen == landing,
                    })
                })
                .collect()
        };
        let chats = tiles(picker.offered_chats());
        json!({
            "terminal": { "label": fl!("worktree-landing-terminal"), "tiles": tiles(picker.offered()) },
            "chat": (!chats.is_empty()).then(|| json!({
                "label": fl!("worktree-landing-chat"),
                "tiles": chats,
            })),
            "looking": picker.looking(),
        })
    }

    /// Applies what the layout's dialog changed or asked for. An edit that
    /// came after the dialog closed or left its form is ignored.
    pub(crate) fn hosted_new_worktree_edit(
        &mut self,
        edit: NewWorktreeEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.luau_new_worktree_open() {
            return;
        }
        self.with_worktree(|this| this.edit_worktree(edit, window, cx));
    }

    fn edit_worktree(
        &mut self,
        edit: NewWorktreeEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = &mut self.menu.worktree else {
            return;
        };
        let busy = self.menu.creation.is_some() || self.dispatch_job.is_some() || source.busy();
        let form = source.tab == Tab::New || source.review.is_some();
        // Ignore late form edits, especially Submit, while a listing is open.
        let allowed = match &edit {
            NewWorktreeEdit::Cancel => true,
            NewWorktreeEdit::Tab(_) => !busy,
            NewWorktreeEdit::Host(_) | NewWorktreeEdit::Sandbox(_) | NewWorktreeEdit::MoreHosts => {
                !busy && source.tab == Tab::New
            }
            NewWorktreeEdit::BaseList | NewWorktreeEdit::Base(_) | NewWorktreeEdit::Branch(_) => {
                !busy && source.editable_branch()
            }
            _ => !busy && form,
        };
        if !allowed {
            return;
        }
        match edit {
            NewWorktreeEdit::Name(text) => {
                if let Some(review) = &mut source.review {
                    review.name = text;
                } else {
                    // Its subscription proposes the branch for the name.
                    source.name.update(cx, |input, cx| {
                        input.set_text_at(&text, text.len(), cx);
                    });
                }
            }
            NewWorktreeEdit::Branch(text) => {
                // Formatted as typing into the window's own field formats it.
                let text = crate::worktree::format_edit("", &text, "").inserted;
                if let Some(review) = &mut source.review {
                    review.branch = text;
                } else {
                    self.menu.input = Some(crate::dialog_input::DialogInput::branch(text));
                }
                self.menu.error = None;
            }
            NewWorktreeEdit::Prompt(text) => {
                source
                    .prompt
                    .update(cx, |input, cx| input.set_text_quiet(&text, cx));
            }
            NewWorktreeEdit::Host(id) => self.pick_host(Slot::Dialog, &id, cx),
            NewWorktreeEdit::Sandbox(index) => {
                if let Some(picker) = &mut self.menu.dispatch
                    && let Some(&sandbox) = picker.sandboxes().get(index)
                    && picker.choose_sandbox(sandbox)
                {
                    self.menu.error = None;
                }
            }
            NewWorktreeEdit::MoreHosts => {
                if let Some(picker) = &mut self.menu.dispatch {
                    picker.toggle(Slot::Dialog);
                }
            }
            NewWorktreeEdit::BaseList | NewWorktreeEdit::Base(_) => {
                // The shared dropdown moves focus as it opens. The layout
                // draws its own controls, so preserve the main window's focus.
                let focus = window.focused(cx);
                if let NewWorktreeEdit::Base(row) = edit {
                    self.choose_worktree_base(row, window, cx);
                } else {
                    self.toggle_worktree_base(window, cx);
                }
                if let Some(focus) = focus {
                    window.focus(&focus, cx);
                }
            }
            NewWorktreeEdit::Backend(key) => {
                if let Some(choice) = Backend::parse(&key)
                    && self.dialog_backends().any(|offered| offered == choice)
                    && let Some(source) = &mut self.menu.worktree
                {
                    source.backend = Some(choice);
                    self.menu.error = None;
                }
            }
            NewWorktreeEdit::Landing(key) => {
                if let Some(picker) = &mut self.menu.landing {
                    let landing = picker
                        .offered()
                        .into_iter()
                        .chain(picker.offered_chats())
                        .find(|landing| landing.face().0 == key);
                    if let Some(landing) = landing {
                        picker.choose(landing);
                    }
                }
            }
            NewWorktreeEdit::Tab(key) => {
                if let Some(tab) = Tab::ALL.into_iter().find(|tab| tab.key() == key) {
                    self.select_worktree_tab(tab, window, cx);
                }
            }
            NewWorktreeEdit::Submit if source.review.is_some() => self.submit_worktree_review(cx),
            NewWorktreeEdit::Submit => {
                let session = source.search.entity_id();
                self.submit_workspace_dialog(window, cx);
                if let Some(job) = &mut self.dispatch_job {
                    job.session = Some(session);
                }
            }
            NewWorktreeEdit::Cancel => self.dismiss_menu(window, cx),
        }
        cx.notify();
    }
}

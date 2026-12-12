//! The Bots activity panel uses the same locked host store as the phone API.
//! Never execute shared turns in the workspace or show them in owner history.
use crate::{
    SheprdWindow, chat::brief::Brief, config::corners, i18n::fl, multiline_input::MultilineInput,
    sidebar::ActivityPanel,
};
use gpui::{prelude::*, *};
use sheprd_remote_control::{
    bots::{self, Chat, Owner, Profile, View as BotView},
    control,
};
use uuid::Uuid;

#[derive(Clone, PartialEq)]
struct Destination {
    scope: crate::browser::Scope,
    workspace: String,
    folder: std::path::PathBuf,
}

#[derive(Default)]
pub(crate) struct State {
    inputs: Vec<Entity<MultilineInput>>,
    data: BotView,
    selected: Option<Uuid>,
    thread: Option<Uuid>,
    busy: bool,
    error: Option<String>,
    confirm: Option<Action>,
    destination: Option<Destination>,
    inviting: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    List,
    Select(Uuid),
    Save,
    Delete,
    New,
    Open(Uuid),
    Send,
    Stop,
    Forget,
    Invite,
    Review,
    Revoke(Uuid),
    Copy(Uuid),
    Agent(&'static str),
    CurrentFolder,
    Cancel,
    Confirm,
}

const AGENT: usize = 9;
const FOLDER: usize = 10;
const NAME: usize = 0;
const MODEL: usize = 1;
const INSTRUCTIONS: usize = 2;
const SKILL: usize = 3;
const MEMORY: usize = 4;
const MESSAGE: usize = 5;
const PERSON: usize = 6;
const KEY: usize = 7;
const BRIEF: usize = 8;

impl SheprdWindow {
    pub(crate) fn ensure_bots(&mut self, cx: &mut Context<Self>) {
        if self.activity_section() != Some(ActivityPanel::Bots) || !self.bots.inputs.is_empty() {
            return;
        }
        for _ in 0..=FOLDER {
            self.bots.inputs.push(cx.new(|cx| {
                let mut input = MultilineInput::new(cx);
                input.set_appearance(self.config.ui.clone(), self.theme.clone(), cx);
                input
            }));
        }
        self.bot_action(Action::List, cx);
    }

    // Match start_chat_here, including kept workspaces and a terminal that
    // changed directory. A workspace root alone cannot identify a launch.
    fn bot_destination(&self, cx: &App) -> Option<Destination> {
        if self.chats.resume.is_some()
            || !matches!(self.chat_route(), Some(crate::chat::Route::Local))
        {
            return None;
        }
        let (scope, workspace) = self.browser_key()?;
        if !scope.is_local() {
            return None;
        }
        let folder = if let Some(tab) = self.core_chat_group_tab(None, cx) {
            let saved = cx.try_global::<crate::browser::Store>()?.get(tab)?;
            if saved.scope != scope || saved.workspace_id != workspace {
                return None;
            }
            let terminal = self.core_terminals.chat_split_at(tab)?;
            self.core_terminals.info(tab, &terminal)?.cwd.clone()?
        } else if self.kept_in_front().is_some() {
            self.front_workspace_cwd()?
        } else {
            let snapshot = self.live.snapshot.as_deref()?;
            let pane = snapshot
                .panes
                .iter()
                .find(|p| Some(&p.pane_id) == snapshot.focused_pane_id.as_ref())?;
            if pane.workspace_id != workspace {
                return None;
            }
            std::path::PathBuf::from(pane.foreground_cwd.as_ref().or(pane.cwd.as_ref())?)
        };
        folder.is_absolute().then_some(Destination {
            scope,
            workspace,
            folder,
        })
    }

    fn bot_action(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.bots.busy {
            return;
        }
        if matches!(action, Action::Agent(_)) {
            self.bots.destination = self.bot_destination(cx);
            if self.bots.destination.is_none() {
                self.bots.error =
                    Some("Choose a local workspace with a known folder first.".into());
                cx.notify();
                return;
            }
        }
        let page = &mut self.bots;
        page.error = None;
        let approved = action == Action::Confirm;
        let action = if approved {
            let Some(confirmed) = page.confirm.take() else {
                return;
            };
            confirmed
        } else {
            page.confirm = None;
            action
        };
        cx.notify();
        if matches!(
            action,
            Action::Delete | Action::Forget | Action::Revoke(_) | Action::Agent(_) | Action::Invite
        ) && !approved
        {
            page.confirm = Some(action);
            return;
        }
        let text = |n: usize| page.inputs[n].read(cx).text().trim().to_owned();
        let revision = page.data.revision;
        let selected = page.selected;
        let mut after = selected;
        let request = match action {
            Action::List => {
                after = None;
                Owner::List
            }
            Action::Select(bot) => {
                after = Some(bot);
                Owner::Read { bot }
            }
            Action::Save => {
                let profile = Profile {
                    name: text(NAME),
                    model: text(MODEL),
                    agent: text(AGENT),
                    folder: text(FOLDER),
                    instructions: text(INSTRUCTIONS),
                    skill: text(SKILL),
                    memory: text(MEMORY),
                };
                match selected {
                    Some(bot) => Owner::Edit {
                        bot,
                        profile,
                        revision,
                    },
                    None => Owner::Create { profile, revision },
                }
            }
            Action::Cancel => return,
            Action::CurrentFolder => {
                let Some(path) = self.bot_destination(cx).map(|d| d.folder) else {
                    self.bots.error = Some("Choose a local workspace first.".into());
                    return;
                };
                let folder = path.display().to_string();
                self.bots.inputs[FOLDER].update(cx, |input, cx| input.set_text_quiet(&folder, cx));
                return;
            }
            Action::Open(id) => {
                page.thread = Some(id);
                page.inputs[MESSAGE].update(cx, |v, cx| v.clear(cx));
                return;
            }
            Action::Review => {
                page.inviting = !page.inviting;
                return;
            }
            _ => {
                let Some(bot) = selected else { return };
                match action {
                    Action::Delete => {
                        after = None;
                        Owner::Delete { bot, revision }
                    }
                    Action::Invite => Owner::Invite {
                        bot,
                        revision,
                        label: text(PERSON),
                        key: text(KEY),
                        brief: text(BRIEF),
                    },
                    Action::Revoke(grant) => Owner::Revoke { bot, grant },
                    Action::Copy(grant) => {
                        if !page.data.address.is_empty() {
                            cx.write_to_clipboard(ClipboardItem::new_string(format!(
                                "{} {grant}",
                                page.data.address
                            )))
                        }
                        return;
                    }
                    Action::New => Owner::Chat {
                        bot,
                        request: Chat::New { revision },
                    },
                    Action::Stop => Owner::Chat {
                        bot,
                        request: Chat::Stop { revision },
                    },
                    Action::Forget | Action::Send => {
                        let Some(chat) = page.thread else { return };
                        let request = if action == Action::Forget {
                            Chat::Forget { chat, revision }
                        } else {
                            Chat::Send {
                                chat,
                                revision,
                                id: Uuid::new_v4(),
                                text: text(MESSAGE),
                            }
                        };
                        Owner::Chat { bot, request }
                    }
                    Action::Agent(name) => {
                        let Some(info) = page.data.bots.first() else {
                            return;
                        };
                        let p = &info.profile;
                        let name = if name.is_empty() {
                            p.agent.as_str()
                        } else {
                            name
                        };
                        let task = text(MESSAGE);
                        if task.is_empty() {
                            page.error = Some("Enter a task for the workspace agent.".into());
                            return;
                        }
                        let prompt = format!(
                            "You are {}. {}\n{}\n{}\n\n{}",
                            p.name, p.instructions, p.skill, p.memory, task
                        );
                        let name = name.to_owned();
                        let folder = p.folder.clone();
                        self.bot_agent(&name, &folder, prompt, cx);
                        return;
                    }
                    _ => return,
                }
            }
        };
        page.busy = true;
        let job = cx.background_executor().spawn(async move {
            let dir = crate::remote::state_dir().map_err(|e| e.to_string())?;
            let mut data = bots::owner(&dir, request).map_err(|e| e.to_string())?;
            if !data.invitations.is_empty()
                && let Ok(control::Response::Status(status)) =
                    control::request(&control::address(&dir), &control::Request::Status)
                && let Some(origin) = status.addresses.first()
            {
                data.address = format!("{origin} {}", status.fingerprint);
            }
            Ok::<_, String>(data)
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                let page = &mut this.bots;
                page.busy = false;
                match result {
                    Err(e) => page.error = Some(e),
                    Ok(data) => {
                        if action == Action::Save {
                            after = data.bots.first().map(|b| b.id)
                        }
                        let switching = after != page.selected;
                        page.selected = after;
                        if switching
                            || matches!(action, Action::List | Action::Save | Action::Select(_))
                        {
                            let p = after
                                .and_then(|_| data.bots.first())
                                .map(|b| b.profile.clone())
                                .unwrap_or_default();
                            for (i, value) in [(AGENT, &p.agent), (FOLDER, &p.folder)] {
                                page.inputs[i].update(cx, |v, cx| v.set_text_quiet(value, cx));
                            }
                            for (i, value) in [p.name, p.model, p.instructions, p.skill, p.memory]
                                .iter()
                                .enumerate()
                            {
                                page.inputs[i].update(cx, |v, cx| v.set_text_quiet(value, cx));
                            }
                            page.inviting = false;
                        }
                        if switching
                            || matches!(action, Action::New | Action::Forget | Action::Send)
                        {
                            page.inputs[MESSAGE].update(cx, |v, cx| v.clear(cx));
                        }
                        if switching || action == Action::Invite {
                            for input in &page.inputs[PERSON..=BRIEF] {
                                input.update(cx, |v, cx| v.clear(cx));
                            }
                            page.inviting = false;
                        }
                        if action == Action::New
                            || !data.chats.iter().any(|c| Some(c.id) == page.thread)
                        {
                            page.thread = data.chats.first().map(|c| c.id);
                        }
                        page.data = data;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn bot_agent(&mut self, name: &str, folder: &str, prompt: String, cx: &mut Context<Self>) {
        let Ok(agent) = name.parse::<sheprd_chat_protocol::Agent>() else {
            self.bots.error = Some("Choose an installed agent ID.".into());
            return;
        };
        let Some(target) = self.bots.destination.take() else {
            return;
        };
        if self.bot_destination(cx).as_ref() != Some(&target) {
            self.bots.error = Some("Workspace changed. Review the destination again.".into());
            return;
        }
        if !folder.is_empty() && target.folder != std::path::Path::new(folder) {
            self.bots.error = Some(format!("Select the saved workspace first: {folder}"));
            return;
        }
        self.bots.busy = true;
        let work = cx
            .background_executor()
            .spawn(async move { Brief::write(&prompt, None) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.bots.busy = false;
                match result {
                    Ok(brief)
                        if this.bot_destination(cx).as_ref() == Some(&target)
                            && this.activity_section() == Some(ActivityPanel::Bots) =>
                    {
                        this.start_chat_with_brief(agent, brief, cx);
                    }
                    Ok(brief) => {
                        cx.background_executor()
                            .spawn(async move { brief.discard() })
                            .detach();
                        this.bots.error = Some("Workspace changed. Nothing sent.".into());
                    }
                    Err(e) => this.bots.error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn render_bots(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = &self.theme;
        let page = &self.bots;
        if page.inputs.is_empty() {
            return div().child(fl!("sidebar-activity-bots")).into_any_element();
        }
        let button = |label: String, action: Action| {
            div()
                .id(SharedString::from(format!("bot-{label}")))
                .px_3()
                .py_2()
                .bg(rgb(t.active))
                .rounded(px(corners::CONTROL))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(t.surface)))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.bot_action(action, cx)))
        };
        let field = |n: usize, label: &'static str| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_color(rgb(t.subtext())).child(label))
                .child(
                    div()
                        .p_2()
                        .min_h(px(36.))
                        .bg(rgb(t.surface))
                        .rounded(px(corners::CONTROL))
                        .child(page.inputs[n].clone()),
                )
        };
        let column = || div().flex().flex_col().min_w_0().gap_3().p_4();
        let row = || div().flex().flex_wrap().items_center().gap_2();
        let v = &page.data;
        let mut nav = column()
            .w(px(265.))
            .flex_none()
            .child(
                div()
                    .text_size(px(self.config.ui.size + 6.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("sidebar-activity-bots")),
            )
            .child(button("This computer".into(), Action::List));
        if let Some(bot) = page.selected {
            nav = nav
                .child(button("Refresh".into(), Action::Select(bot)))
                .when(
                    v.bots.first().is_some_and(|b| !b.profile.model.is_empty()),
                    |n| n.child(button("+ New conversation".into(), Action::New)),
                );
            for (n, c) in v.chats.iter().enumerate() {
                let title = c
                    .turns
                    .first()
                    .map(|m| m.question.chars().take(28).collect::<String>())
                    .unwrap_or_else(|| "New chat".into());
                nav = nav.child(button(format!("{} · {title}", n + 1), Action::Open(c.id)));
            }
        } else {
            for (n, b) in v.bots.iter().enumerate() {
                nav = nav.child(button(
                    format!("{} · {}", n + 1, b.profile.name),
                    Action::Select(b.id),
                ));
            }
        }
        if page.busy {
            nav = column().child("Waiting for this computer…")
        }
        if let Some(error) = &page.error {
            nav = nav.child(error.clone())
        }
        if let Some(a) = page.confirm {
            let warning = match a {
                Action::Agent(name) => {
                    let name = if name.is_empty() {
                        v.bots
                            .first()
                            .map(|b| b.profile.agent.as_str())
                            .unwrap_or_default()
                    } else {
                        name
                    };
                    format!(
                        "Send the saved profile, private memory and task to {name} in {}? Standard workspace tool permissions apply.",
                        page.destination
                            .as_ref()
                            .map(|d| d.folder.display().to_string())
                            .unwrap_or_default()
                    )
                }
                Action::Invite => format!(
                    "Grant {} four requests per day for seven days? Verify their device key before confirming.\n{}\nShared instructions\n{}",
                    page.inputs[PERSON].read(cx).text(),
                    page.inputs[KEY].read(cx).text(),
                    page.inputs[BRIEF].read(cx).text()
                ),
                Action::Revoke(id) => format!(
                    "End access for {} and remove their chats?",
                    v.invitations
                        .iter()
                        .find(|g| g.id == id)
                        .map(|g| g.label.as_str())
                        .unwrap_or("this recipient")
                ),
                Action::Forget => "Delete this conversation?".into(),
                _ => "Delete this bot, chats and invitations?".into(),
            };
            nav = column().max_w(px(620.)).child(warning).child(
                row()
                    .child(button("Confirm".into(), Action::Confirm))
                    .child(button("Cancel".into(), Action::Cancel)),
            );
        }
        if page.confirm.is_some() || page.busy {
            // While reviewing or waiting, keep every field fixed. A second
            // click on the original action cannot authorize the request.
            return div()
                .id("bot-review")
                .size_full()
                .overflow_y_scroll()
                .bg(rgb(t.background))
                .text_color(rgb(t.foreground))
                .child(nav)
                .into_any_element();
        }
        let mut detail = column().max_w(px(820.)).w_full();
        if let Some(info) = v.bots.first().filter(|_| page.selected.is_some()) {
            detail = detail
                .child(
                    div()
                        .text_size(px(self.config.ui.size + 6.))
                        .child(info.profile.name.clone()),
                )
                .when(!info.profile.model.is_empty(), |ui| {
                    ui.child(format!(
                        "Only you · {} local requests left today · Text only",
                        v.remaining
                    ))
                });
            if let Some(c) = v.chats.iter().find(|c| Some(c.id) == page.thread) {
                for turn in &c.turns {
                    detail = detail
                        .child(
                            div()
                                .p_3()
                                .bg(rgb(t.surface))
                                .rounded(px(corners::CONTROL))
                                .child(turn.question.clone()),
                        )
                        .child(turn.answer.clone())
                }
                detail = detail.child(button("Delete conversation".into(), Action::Forget));
            }
            let mut actions = row()
                .when(page.thread.is_some(), |r| {
                    r.child(button("Send locally".into(), Action::Send))
                })
                .when(v.busy, |r| {
                    r.child(button("Discard pending reply".into(), Action::Stop))
                });
            if info.profile.agent.is_empty() {
                actions = actions
                    .child(button("New Codex chat…".into(), Action::Agent("codex")))
                    .child(button("New Claude chat…".into(), Action::Agent("claude")));
            } else {
                actions = actions.child(button(
                    format!("New {} chat…", info.profile.agent),
                    Action::Agent(""),
                ));
            }
            detail = detail
                .child(field(MESSAGE, "Message or workspace task"))
                .child(actions)
                .child("Workspace chats use the saved profile once and the agent’s normal permissions.");
        }
        detail = detail
            .child(div().text_size(px(self.config.ui.size + 3.)).child(
                if page.selected.is_some() {
                    "Private profile"
                } else {
                    "New bot"
                },
            ))
            .child(field(NAME, "Name"))
            .child(field(AGENT, "Workspace agent ID · optional, e.g. codex"))
            .child(field(
                FOLDER,
                "Workspace folder · leave blank to choose at launch",
            ))
            .child(button("Use selected folder".into(), Action::CurrentFolder))
            .child(field(MODEL, "Ollama model · optional for workspace agents"))
            .child(field(INSTRUCTIONS, "Instructions"))
            .child(field(SKILL, "Skill instructions"))
            .child(field(
                MEMORY,
                "Private memory · clear to forget for future prompts",
            ))
            .child(button(
                (if page.selected.is_some() {
                    "Save profile"
                } else {
                    "Create bot"
                })
                .into(),
                Action::Save,
            ));
        if page.selected.is_some() {
            detail = detail
                .child(div().text_size(px(self.config.ui.size + 3.)).child("People & access"))
                .child("Each device gets separate conversations. Only the name, model and approved brief are shared.");
            if v.bots.first().is_some_and(|b| !b.profile.model.is_empty()) {
                detail = detail.child(button("Invite a device".into(), Action::Review));
            } else {
                detail = detail.child("Choose a local Ollama model to enable text-only sharing.");
            }
            if page.inviting {
                detail = detail
                    .child(field(PERSON, "Recipient label"))
                    .child(field(KEY, "Verified public key from their phone"))
                    .child(field(BRIEF, "Exact shared instructions"))
                    .child(button("Grant access…".into(), Action::Invite));
            }
            for (i, g) in v.invitations.iter().enumerate() {
                detail = detail
                    .child(format!(
                        "{} · {} · {} requests left",
                        g.label,
                        if g.accepted { "Active" } else { "Invited" },
                        g.remaining
                    ))
                    .when_some(
                        i64::try_from(g.expires)
                            .ok()
                            .and_then(|s| chrono::DateTime::from_timestamp(s, 0)),
                        |ui, expiry| {
                            ui.child(format!(
                                "Expires {}",
                                expiry
                                    .with_timezone(&chrono::Local)
                                    .format("%b %e, %Y · %H:%M")
                            ))
                        },
                    )
                    .child(g.brief.clone())
                    .child(
                        row()
                            .when(!v.address.is_empty(), |r| {
                                r.child(button(
                                    format!("Copy invitation {}", i + 1),
                                    Action::Copy(g.id),
                                ))
                            })
                            .child(button(format!("Revoke {}…", i + 1), Action::Revoke(g.id))),
                    );
            }
            if !v.invitations.is_empty() && v.address.is_empty() {
                detail =
                    detail.child("Enable direct remote control and refresh to copy invitations.")
            }
            detail = detail.child(button("Delete bot…".into(), Action::Delete));
        }
        div()
            .id("bot-panel")
            .flex()
            .size_full()
            .bg(rgb(t.background))
            .text_color(rgb(t.foreground))
            .child(nav.id("bot-nav").overflow_y_scroll())
            .child(
                div()
                    .id("bot-detail")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .child(detail),
            )
            .into_any_element()
    }
}

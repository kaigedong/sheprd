//! GPUI rendering for the Bots activity panel.

use super::{
    ACP_COMMAND, AGENT, Action, BRIEF, ENDPOINT, FOLDER, INSTRUCTIONS, KEY, MEMORY, MESSAGE, MODEL,
    NAME, PERSON, PROVIDER_KEY, SKILL,
};
use crate::{SheprdWindow, config::corners, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_remote_control::bots::Backend;

impl SheprdWindow {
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
        let chip = |id: String, label: String, selected: bool, action: Action| {
            let fill = if selected { t.primary() } else { t.active };
            let ink = if selected {
                t.text_on(fill)
            } else {
                t.foreground
            };
            div()
                .id(SharedString::from(id))
                .px_3()
                .py_1()
                .bg(rgb(fill))
                .text_color(rgb(ink))
                .rounded(px(corners::CONTROL))
                .cursor_pointer()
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
                    v.bots.first().is_some_and(|b| b.profile.has_text_backend()),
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
                Action::Invite => {
                    let backend_note = v
                        .bots
                        .first()
                        .map(|b| b.profile.backend_summary())
                        .unwrap_or_else(|| "configured backend".into());
                    format!(
                        "Grant {} four requests per day for seven days using {backend_note}? Verify their device key and review provider data and billing policies before confirming.\n{}\nShared instructions\n{}",
                        page.inputs[PERSON].read(cx).text(),
                        page.inputs[KEY].read(cx).text(),
                        page.inputs[BRIEF].read(cx).text()
                    )
                }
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
                .when(info.profile.has_text_backend(), |ui| {
                    let mode_note = if info.profile.backend == Backend::Acp {
                        "Isolated text only"
                    } else {
                        "Text only"
                    };
                    ui.child(format!(
                        "{} · {} requests left today · {mode_note}",
                        info.profile.backend_summary(),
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
                    r.child(button("Send".into(), Action::Send))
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
                .child(
                    "Workspace chats use the saved profile once and the agent’s normal permissions.",
                );
        }

        let locked_runtime = page.selected.is_some() && !v.chats.is_empty();
        let mut backend_row = row();
        for backend in Backend::ALL {
            backend_row = backend_row.child(chip(
                format!("bot-backend-{}", backend.key()),
                backend.label().into(),
                page.backend == backend,
                Action::Backend(backend),
            ));
        }
        detail =
            detail
                .child(div().text_size(px(self.config.ui.size + 3.)).child(
                    if page.selected.is_some() {
                        "Private profile"
                    } else {
                        "New bot"
                    },
                ))
                .child(field(NAME, "Name"))
                .child(
                    div()
                        .text_color(rgb(t.subtext()))
                        .child("Text & shared bot backend"),
                )
                .child(backend_row)
                .when(locked_runtime, |ui| {
                    ui.child(div().text_color(rgb(t.subtext())).child(
                        "Delete existing text conversations before changing backend or model.",
                    ))
                });

        if page.backend == Backend::Acp {
            let current_agent = page.inputs[AGENT].read(cx).text().trim().to_owned();
            let mut agent_row = row();
            for &agent in sheprd_chat_protocol::Agent::ALL {
                let installed = v
                    .agents
                    .iter()
                    .find(|a| a.id == agent.name())
                    .is_some_and(|a| a.installed);
                let label = if installed {
                    agent.display_name().to_owned()
                } else {
                    format!("{} (not installed)", agent.display_name())
                };
                agent_row = agent_row.child(chip(
                    format!("bot-acp-agent-{}", agent.name()),
                    label,
                    current_agent == agent.name(),
                    Action::PickAcpAgent(agent),
                ));
            }
            detail = detail
                .child(
                    div()
                        .text_color(rgb(t.subtext()))
                        .child("Built-in ACP agent (or enter a custom ACP command below)"),
                )
                .child(agent_row)
                .child(field(
                    ACP_COMMAND,
                    "Custom ACP stdio command · optional, e.g. my-acp-agent --acp",
                ))
                .child(field(MODEL, page.backend.model_placeholder()))
                .child(
                    div()
                        .text_color(rgb(t.subtext()))
                        .child("Runs in an isolated empty directory with no MCP servers and all tool permissions denied."),
                );
        } else {
            detail = detail.child(field(MODEL, page.backend.model_placeholder()));
            if page.backend.uses_endpoint() {
                let label = if page.backend == Backend::Ollama {
                    "Ollama base URL · optional, defaults to http://127.0.0.1:11434"
                } else {
                    "OpenAI-compatible base URL · HTTPS or local HTTP, e.g. http://localhost:1234/v1"
                };
                detail = detail.child(field(ENDPOINT, label));
            }
            if page.backend.accepts_key() {
                let status = v.providers.iter().find(|p| p.backend == page.backend);
                let status_line = match status {
                    Some(s) if s.saved => format!(
                        "{} API key saved in ~/.config/sheprd (or platform keyring).",
                        page.backend.label()
                    ),
                    Some(s) if s.configured && page.backend.requires_key() => format!(
                        "{} API key detected from host environment.",
                        page.backend.label()
                    ),
                    _ if page.backend.requires_key() => format!(
                        "No {} API key configured yet. Save one below or set the host env var.",
                        page.backend.label()
                    ),
                    _ => format!(
                        "Optional {} API key (stored in ~/.config/sheprd, never in bot profiles).",
                        page.backend.label()
                    ),
                };
                let mut key_actions = row().child(button(
                    format!("Save {} key", page.backend.label()),
                    Action::SaveProviderKey,
                ));
                if status.is_some_and(|s| s.saved) {
                    key_actions = key_actions.child(button(
                        format!("Clear {} key", page.backend.label()),
                        Action::ClearProviderKey,
                    ));
                }
                detail = detail
                    .child(div().text_color(rgb(t.subtext())).child(status_line))
                    .child(field(
                        PROVIDER_KEY,
                        "Provider API key · stored in Sheprd credentials, never shared",
                    ))
                    .child(key_actions);
            }
        }

        detail = detail
            .child(field(AGENT, "Workspace agent ID · optional, e.g. codex"))
            .child(field(
                FOLDER,
                "Workspace folder · leave blank to choose at launch",
            ))
            .child(button("Use selected folder".into(), Action::CurrentFolder))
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
                .child("Each device gets separate conversations. Only the name, backend label and approved brief are shared.");
            if v.bots.first().is_some_and(|b| b.profile.has_text_backend()) {
                detail = detail.child(button("Invite a device".into(), Action::Review));
            } else {
                detail = detail
                    .child("Configure a provider model or ACP agent to enable text-only sharing.");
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

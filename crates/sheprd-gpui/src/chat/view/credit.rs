//! Plan credit in the composer: what a prompt costs at the chosen model and
//! thinking level, what this chat and the last hour used, how much more or
//! less each other choice in the model and thinking menus would use, and a
//! suggestion of a lighter or stronger model from the draft. The numbers are
//! `sheprd_traces::credit::chat`'s, which the phone API sends too; this draws
//! them in the desktop's words.
// i18n: migrated

use super::super::chats::ChatPane;
use crate::{SheprdWindow, i18n::fl, notifications::safe_text};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{
    Choice, Command, ConfigOption, OptionCategory, OptionKind, OptionValue, Status, Transcript,
};
use sheprd_traces::credit::{
    chat::{self, Basis, ChatCredit, Need, Pace, PaceWindow, Setting},
    estimate::Estimate,
};

/// The chat as `sheprd_traces::credit::chat` takes it.
pub(in crate::chat) fn inputs(transcript: &Transcript) -> chat::Chat {
    let setting = |category| {
        let option = transcript.option(category)?;
        let OptionKind::Select { choices, current } = &option.kind else {
            return None;
        };
        Some(Setting {
            id: option.id.clone(),
            current: current.clone(),
            choices: choices
                .iter()
                .map(|choice| (choice.id.clone(), choice.name.clone()))
                .collect(),
        })
    };
    chat::Chat {
        model: setting(OptionCategory::Model),
        effort: setting(OptionCategory::ThoughtLevel),
        session: transcript
            .session
            .as_ref()
            .map(|session| session.id.clone()),
        idle: transcript.status == Status::Idle,
    }
}

/// How urgently the credit line tints its pace readout.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::chat) enum PaceTone {
    Normal,
    Warning,
    Critical,
}

/// The composer's credit line and its hint.
pub(in crate::chat) struct Line {
    pub parts: Vec<String>,
    pub pace: Option<(String, PaceTone)>,
    pub hint: Vec<String>,
}

fn pace_window_key(window: PaceWindow) -> &'static str {
    match window {
        PaceWindow::Weekly => "weekly",
        PaceWindow::Monthly => "monthly",
        PaceWindow::Daily => "daily",
        PaceWindow::Session => "session",
    }
}

fn format_pace(pace: &Pace) -> (String, PaceTone, String) {
    let window = pace_window_key(pace.window);
    if pace.exhausted {
        let text = fl!(
            "chat-credit-pace-spent",
            window = window,
            resets_in = pace.resets_in.clone()
        );
        let hint = fl!(
            "chat-credit-hint-pace-spent",
            window = window,
            resets_in = pace.resets_in.clone()
        );
        (text, PaceTone::Critical, hint)
    } else if let Some(runs_out) = &pace.runs_out {
        let text = fl!(
            "chat-credit-pace-out",
            window = window,
            rate = pace.rate.clone(),
            runs_out = runs_out.clone()
        );
        let hint = fl!(
            "chat-credit-hint-pace-out",
            window = window,
            rate = pace.rate.clone(),
            runs_out = runs_out.clone(),
            resets_in = pace.resets_in.clone()
        );
        (text, PaceTone::Warning, hint)
    } else {
        let text = fl!(
            "chat-credit-pace",
            window = window,
            rate = pace.rate.clone()
        );
        let hint = fl!(
            "chat-credit-hint-pace",
            window = window,
            rate = pace.rate.clone(),
            resets_in = pace.resets_in.clone()
        );
        (text, PaceTone::Normal, hint)
    }
}

/// What the composer says about `credit`.
pub(in crate::chat) fn line(credit: &ChatCredit) -> Line {
    let mut parts = Vec::new();
    let mut hint = Vec::new();
    if let Some(prompt) = &credit.prompt {
        parts.push(fl!("chat-credit-per-prompt", amount = prompt.clone()));
        hint.push(fl!(
            "chat-credit-hint-prompt",
            amount = prompt.clone(),
            model = safe_text(&credit.family, 60)
        ));
    }
    if let Some(spent) = &credit.chat {
        parts.push(fl!("chat-credit-chat", amount = spent.amount.clone()));
        hint.push(fl!(
            "chat-credit-hint-chat",
            amount = spent.amount.clone(),
            dollars = spent.dollars.clone()
        ));
    }
    parts.push(fl!("chat-credit-hour", amount = credit.hour.clone()));
    hint.push(fl!("chat-credit-hint-hour", amount = credit.hour.clone()));
    let pace = credit.pace.as_ref().map(|pace| {
        let (text, tone, pace_hint) = format_pace(pace);
        hint.push(pace_hint);
        (text, tone)
    });
    hint.push(match credit.basis {
        Basis::Measured => fl!("chat-credit-hint-measured", spans = credit.spans),
        Basis::Partly => fl!("chat-credit-hint-partly", spans = credit.spans),
        Basis::Estimated => fl!("chat-credit-hint-estimated"),
    });
    Line { parts, pace, hint }
}

/// The chat's credit, with a suggestion for `draft`.
fn credit(transcript: &Transcript, estimate: &Estimate, draft: &str) -> Option<ChatCredit> {
    chat::credit(&inputs(transcript), estimate, draft)
}

impl SheprdWindow {
    /// The credit line under the composer card, in every layout: a row of
    /// its own, so it never crowds the model and thinking buttons. In a
    /// narrow chat the spend details truncate before the budget pace, and
    /// the tooltip says everything.
    pub(super) fn render_chat_credit(&self, chat: &ChatPane, cx: &App) -> Option<Stateful<Div>> {
        let estimate = crate::usage::credit::estimate(cx)?;
        let line = line(&credit(chat.session.transcript(), &estimate, "")?);
        let text = SharedString::from(line.hint.join("\n"));
        let (foreground, surface) = (self.theme.foreground, self.theme.surface);
        let subtext = self.theme.subtext();
        let hues = super::Hues::of(&self.theme);
        let row = div()
            .id("chat-credit")
            .debug_selector(|| "chat-credit".into())
            .px(px(4.))
            .min_w_0()
            .flex()
            .items_center()
            .text_size(self.chat_small_text())
            .text_color(rgb(subtext))
            .child(div().min_w_0().truncate().child(line.parts.join(" · ")))
            .children(line.pace.map(|(pace_text, tone)| {
                let color = match tone {
                    PaceTone::Normal => subtext,
                    PaceTone::Warning => hues.yellow,
                    PaceTone::Critical => hues.red,
                };
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .child(" · ")
                    .child(div().text_color(rgb(color)).child(pace_text))
            }));
        Some(row.tooltip(move |_, cx| {
            cx.new(|_| crate::menu::SettingsHint {
                text: text.clone(),
                foreground,
                surface,
            })
            .into()
        }))
    }

    /// A factor beside a model or thinking level choice in its menu.
    pub(super) fn render_chat_choice_factor(
        &self,
        transcript: &Transcript,
        option: &ConfigOption,
        choice: &Choice,
        cx: &App,
    ) -> Option<Div> {
        let estimate = crate::usage::credit::estimate(cx)?;
        let is_model = match option.category {
            OptionCategory::Model => true,
            OptionCategory::ThoughtLevel => false,
            _ => return None,
        };
        let factor = chat::factor(
            &inputs(transcript),
            &estimate,
            is_model,
            (&choice.id, &choice.name),
        )?;
        let hues = super::Hues::of(&self.theme);
        let color = if factor.ratio < 0.95 {
            hues.green
        } else if factor.ratio > 1.05 {
            hues.yellow
        } else {
            self.theme.subtext()
        };
        Some(
            div()
                .flex_none()
                .text_size(self.chat_small_text())
                .text_color(rgb(color))
                .child(factor.label()),
        )
    }

    /// Above the composer: a lighter model for a light draft, a stronger
    /// one for deep work. Never switches on its own.
    pub(super) fn render_chat_model_advice(
        &self,
        chat: &ChatPane,
        size: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let estimate = crate::usage::credit::estimate(cx)?;
        let draft = chat.composer.as_ref()?.read(cx).text().to_owned();
        let transcript = chat.session.transcript();
        let suggestion = chat::suggestion(&inputs(transcript), &estimate, &draft)?;
        let model = safe_text(&suggestion.name, 40);
        let text = match suggestion.need {
            Need::Light => fl!(
                "chat-credit-suggest-light",
                model = model.clone(),
                factor = suggestion.factor.clone()
            ),
            Need::Deep => fl!(
                "chat-credit-suggest-deep",
                model = model.clone(),
                factor = suggestion.factor.clone()
            ),
        };
        let command = Command::SetOption {
            id: suggestion.option.clone(),
            value: OptionValue::Choice {
                id: suggestion.choice.clone(),
            },
        };
        let pane = chat.target.pane_id.clone();
        Some(
            div()
                .id("chat-model-advice")
                .debug_selector(|| "chat-model-advice".into())
                .flex()
                .gap(px(6.))
                .text_size(size)
                .text_color(rgb(self.theme.subtext()))
                .child(text)
                .child(
                    div()
                        .id("chat-model-advice-use")
                        .debug_selector(|| "chat-model-advice-use".into())
                        .cursor_pointer()
                        .text_color(rgb(self.theme.foreground))
                        .hover(|use_it| use_it.underline())
                        .child(fl!("chat-credit-suggest-use", model = model))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.chat_send(&pane, command.clone(), cx);
                        })),
                ),
        )
    }
}

#[cfg(test)]
mod tests;

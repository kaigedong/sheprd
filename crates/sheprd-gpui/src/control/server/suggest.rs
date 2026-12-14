//! `suggest list|add|dismiss|show`: the app's suggestions, which scripts and
//! agents can add to.
use super::in_window;
use crate::{
    control::protocol::{
        Call, ErrorCode, Response,
        suggest::{NewSuggestion, Reply, SuggestAction, SuggestKind, SuggestOp, SuggestionInfo},
    },
    suggestions::{Store, Suggestion},
};
use gpui::App;
use std::time::SystemTime;

fn reply(reply: Reply) -> Response {
    Response::Suggest { reply }
}

pub(super) fn serve(call: Call<SuggestOp>, cx: &mut App) -> Response {
    let Call { caller, op } = call;
    match op {
        SuggestOp::List => {
            let now = SystemTime::now();
            let suggestions = Store::of(cx).map_or_else(Vec::new, |store| {
                store.all().iter().map(|item| info(item, now)).collect()
            });
            reply(Reply::Suggestions { suggestions })
        }
        SuggestOp::Add { suggestion } => {
            if let Some(why) = refusal(&suggestion) {
                return Response::error(ErrorCode::InvalidRequest, why);
            }
            in_window(&caller, cx, |view, _, cx| {
                let offered = view.config.suggestions.offers(SuggestKind::Command);
                let now = SystemTime::now();
                let NewSuggestion {
                    key,
                    title,
                    reason,
                    action,
                } = suggestion;
                let key = key.unwrap_or_else(|| Store::update(cx, |store| store.made_up_key(now)));
                let offered = offered
                    && Store::update(cx, |store| {
                        store.offer(Suggestion {
                            key: key.clone(),
                            kind: SuggestKind::Command,
                            title,
                            reason: reason.unwrap_or_default(),
                            action,
                            at: now,
                            hidden_until: None,
                        })
                    });
                cx.notify();
                reply(Reply::Added { key, offered })
            })
        }
        SuggestOp::Dismiss { key } => {
            let found = Store::update(cx, |store| store.dismiss(&key, SystemTime::now()));
            reply(Reply::Dismissed { key, found })
        }
        SuggestOp::Show => in_window(&caller, cx, |view, _, cx| {
            let count = view.suggestion_count(cx);
            if count > 0 {
                view.open_suggestions(cx);
            }
            reply(Reply::Shown { count })
        }),
    }
}

/// Why `suggestion` cannot be offered, beyond its own bounds.
fn refusal(suggestion: &NewSuggestion) -> Option<String> {
    if let Some(why) = suggestion.invalid() {
        return Some(why.to_owned());
    }
    match &suggestion.action {
        SuggestAction::Chat {
            agent: Some(agent), ..
        } if agent.parse::<sheprd_chat_protocol::Agent>().is_err() => Some(format!(
            "Unknown agent; known agents are {}",
            sheprd_chat_protocol::Agent::names()
        )),
        _ => None,
    }
}

fn info(item: &Suggestion, now: SystemTime) -> SuggestionInfo {
    SuggestionInfo {
        key: item.key.clone(),
        kind: item.kind,
        title: item.title.clone(),
        reason: item.reason.clone(),
        action: item.action.clone(),
        age_seconds: now.duration_since(item.at).map_or(0, |age| age.as_secs()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(agent: Option<&str>) -> NewSuggestion {
        NewSuggestion {
            key: None,
            title: "Check the deploy".into(),
            reason: None,
            action: SuggestAction::Chat {
                agent: agent.map(str::to_owned),
                prompt: "Check it".into(),
            },
        }
    }

    #[test]
    fn unknown_agents_and_empty_prompts_are_refused() {
        assert_eq!(refusal(&chat(None)), None);
        assert_eq!(refusal(&chat(Some("claude"))), None);
        assert!(refusal(&chat(Some("nobody"))).is_some_and(|why| why.starts_with("Unknown agent")));
        let empty = NewSuggestion {
            action: SuggestAction::Chat {
                agent: None,
                prompt: String::new(),
            },
            ..chat(None)
        };
        assert!(refusal(&empty).is_some());
    }
}

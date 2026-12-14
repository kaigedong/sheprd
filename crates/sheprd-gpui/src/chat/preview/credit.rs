//! The `credit` cases: a Claude chat on Opus at a high thinking level, with
//! a learned plan credit estimate, so the composer shows what a prompt, the
//! chat, and the last hour cost, and the menus show each choice's factor.
// i18n: data

use gpui::App;
use sheprd_chat_protocol::{
    Choice, ConfigOption, OptionCategory, OptionKind, SessionInfo, Transcript, Usage,
};
use sheprd_traces::{
    credit::{
        PlanRead,
        estimate::{Reply, estimate},
    },
    usage::{Speed, Tokens},
};

const SESSION: &str = "credit-preview";
const HOUR: i64 = 60 * 60 * 1000;

fn select(
    id: &str,
    name: &str,
    category: OptionCategory,
    choices: &[(&str, &str)],
    current: &str,
) -> ConfigOption {
    ConfigOption {
        category,
        description: None,
        id: id.into(),
        kind: OptionKind::Select {
            choices: choices
                .iter()
                .map(|(id, name)| Choice {
                    description: None,
                    group: None,
                    id: (*id).into(),
                    name: (*name).into(),
                })
                .collect(),
            current: current.into(),
        },
        name: name.into(),
    }
}

/// The chat's agent, settings, and session.
pub(super) fn apply(transcript: &mut Transcript) {
    transcript.agent = "Claude".into(); // i18n: data
    transcript.options = vec![
        select(
            "model",
            "Model", // i18n: data
            OptionCategory::Model,
            &[("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")], // i18n: data
            "opus",
        ),
        select(
            "effort",
            "Thinking", // i18n: data
            OptionCategory::ThoughtLevel,
            &[
                ("low", "Low"),       // i18n: data
                ("medium", "Medium"), // i18n: data
                ("high", "High"),     // i18n: data
                ("max", "Max"),       // i18n: data
            ],
            "high",
        ),
    ];
    transcript.session = Some(SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: None,
        cwd: Some("/Users/me/code/app".into()), // i18n: data
        id: SESSION.into(),
        title: None,
    });
    transcript.usage = Some(Usage {
        cost: None,
        size: 200_000,
        used: 61_000,
    });
}

/// An estimate learned from three hours of Opus and Sonnet work, where an
/// Opus dollar used 1.6% of the window and a Sonnet dollar 1.2%.
pub(super) fn seed(cx: &mut App) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .map_or(0, |since| i64::try_from(since.as_millis()).unwrap_or(0));
    let start = now - 3 * HOUR;
    let mut replies = Vec::new();
    let mut reads = Vec::new();
    let mut used = 4.;
    for span in 0..18_i64 {
        let from = start + span * 10 * 60_000;
        reads.push(read(from, used, now));
        for (model, count, weight) in [
            ("claude-opus-5-5", 3 + span % 4, 1.6),
            ("claude-sonnet-5", 2 + (span * 3) % 5, 1.2),
        ] {
            for n in 0..count {
                let reply = Reply {
                    at: from + (n + 1) * 30_000,
                    session: SESSION.into(),
                    model: model.into(),
                    speed: Speed::Standard,
                    tokens: Tokens {
                        input: 400,
                        cache_read: 60_000,
                        cache_write_5m: 3_000,
                        output: 1_800,
                        ..Tokens::default()
                    },
                };
                used += weight
                    * sheprd_traces::usage::price::price(model).map_or(0., |price| {
                        price.cost(&reply.tokens, Speed::Standard).total()
                    });
                replies.push(reply);
            }
        }
    }
    reads.push(read(start + 18 * 10 * 60_000, used, now));
    // Halfway through the 7-day week with 75% used: 1.5× weekly pace, runs out in 1d 4h.
    let week_s = 7 * 86_400;
    reads.push(PlanRead {
        at: now,
        host: "local".into(),
        provider: "claude".into(),
        account: None,
        window: "weekly".into(),
        used: 75.,
        resets_at: Some(now + week_s * 500),
        length_s: Some(week_s),
    });
    replies.sort_by_key(|reply| reply.at);
    crate::usage::credit::set(estimate(&reads, &[], &replies, now), cx);
}

fn read(at: i64, used: f64, now: i64) -> PlanRead {
    PlanRead {
        at,
        host: "local".into(),
        provider: "claude".into(),
        account: None,
        window: "session".into(),
        used,
        resets_at: Some(now + 2 * HOUR),
        length_s: Some(5 * 3600),
    }
}

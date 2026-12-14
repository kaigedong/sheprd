#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::{
    credit::{
        PlanRead,
        estimate::{Reply, estimate},
    },
    usage::{Speed, Tokens},
};

const HOUR: i64 = 60 * 60 * 1000;
const OPUS: &str = "claude-opus-5-5";
const SONNET: &str = "claude-sonnet-5";

fn setting(id: &str, choices: &[(&str, &str)], current: &str) -> Setting {
    Setting {
        id: id.into(),
        current: current.into(),
        choices: choices
            .iter()
            .map(|(id, name)| ((*id).into(), (*name).into()))
            .collect(),
    }
}

pub(crate) fn chat(model: &str, effort: &str) -> Chat {
    Chat {
        model: Some(setting(
            "model",
            &[("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")],
            model,
        )),
        effort: Some(setting(
            "effort",
            &[("low", "Low"), ("high", "High"), ("max", "Max")],
            effort,
        )),
        session: Some("s1".into()),
        idle: true,
    }
}

/// An hour of Opus work in session `s1`, and plan reads every ten minutes
/// where one API dollar used 2% of the window.
pub(crate) fn learned(now: i64) -> Estimate {
    let replies: Vec<Reply> = (0..20)
        .map(|n| Reply {
            at: now - HOUR + n * 3 * 60_000,
            session: "s1".into(),
            model: OPUS.into(),
            speed: Speed::Standard,
            tokens: Tokens {
                input: 1_000,
                output: 2_000,
                ..Tokens::default()
            },
        })
        .collect();
    let reads: Vec<PlanRead> = (0..=6)
        .map(|n| {
            let at = now - HOUR - 60_000 + n * 10 * 60_000;
            let dollars: f64 = replies
                .iter()
                .filter(|reply| reply.at <= at)
                .map(|_| 0.044)
                .sum();
            PlanRead {
                at,
                host: "local".into(),
                provider: "claude".into(),
                account: None,
                window: "session".into(),
                used: 2. * dollars,
                resets_at: Some(now + 3 * HOUR),
                length_s: None,
            }
        })
        .collect();
    estimate(&reads, &[], &replies, now)
}

#[test]
fn a_chat_gets_its_prompt_spend_hour_and_factors() {
    let now = 500 * HOUR;
    let estimate = learned(now);
    let chat = chat("opus", "high");
    assert_eq!(
        selection(&chat, &estimate),
        Some((OPUS.to_owned(), Some("high".to_owned())))
    );
    let credit = credit(&chat, &estimate, "").unwrap();
    assert_eq!(credit.family, OPUS);
    assert!(
        credit.prompt.as_deref().unwrap().ends_with('%'),
        "{credit:?}"
    );
    let spent = credit.chat.as_ref().unwrap();
    assert_eq!(spent.dollars, "$0.88");
    assert_eq!(spent.amount, "1.8%");
    assert!(credit.hour.ends_with('%'));
    assert_eq!(credit.basis, Basis::Partly, "Opus has under $2 measured");
    let models = &credit.factors["model"];
    assert!(!models.contains_key("opus"), "the current choice has none");
    assert_eq!(models["sonnet"], "~0.5×");
    let efforts = &credit.factors["effort"];
    assert!(efforts.contains_key("low") && efforts.contains_key("max"));
    assert!(!efforts.contains_key("high"));
    assert_eq!(credit.suggestion, None, "no draft");
    assert_eq!(estimate.family("sonnet", "Sonnet").as_deref(), Some(SONNET));
}

#[test]
fn a_light_draft_suggests_a_lighter_model_and_deep_work_a_stronger_one() {
    let estimate = learned(500 * HOUR);
    let light = suggestion(
        &chat("opus", "high"),
        &estimate,
        "fix the typo in the README",
    )
    .unwrap();
    assert_eq!(light.need, Need::Light);
    assert_eq!(
        (light.option.as_str(), light.choice.as_str()),
        ("model", "sonnet")
    );
    assert_eq!(light.name, "Sonnet");
    let deep = suggestion(
        &chat("haiku", "high"),
        &estimate,
        "Investigate why the sync deadlocks under load and design a fix",
    )
    .unwrap();
    assert_eq!(deep.need, Need::Deep);
    assert_eq!(deep.choice, "sonnet", "the smallest step up");
    assert!(suggestion(&chat("haiku", "high"), &estimate, "fix the typo").is_none());
    let mut busy = chat("opus", "high");
    busy.idle = false;
    assert!(suggestion(&busy, &estimate, "fix the typo").is_none());
}

#[test]
fn drafts_are_read_for_light_and_deep_work() {
    assert_eq!(need("rename foo to bar"), Some(Need::Light));
    assert_eq!(need("commit and push"), Some(Need::Light));
    assert_eq!(need("why does the build fail on CI?"), Some(Need::Deep));
    assert_eq!(need("refactor the session module"), Some(Need::Deep));
    assert_eq!(need(&"word ".repeat(400)), Some(Need::Deep));
    assert_eq!(need(""), None);
    assert_eq!(need("/compact"), None, "slash commands are the agent's");
    let middling = "Add a setting for the sidebar width and use it where the sidebar is drawn, \
                    keeping the current default.";
    assert_eq!(need(middling), None, "neither: no suggestion");
    assert_eq!(need("```\nlet x = 1;\n```"), None);
}

#[test]
fn amounts_read_as_shares_or_prices() {
    assert_eq!(amount(Some(0.04), 1.), "<0.1%");
    assert_eq!(amount(Some(0.84), 1.), "0.8%");
    assert_eq!(amount(Some(14.2), 1.), "14%");
    assert_eq!(amount(None, 0.004), "<$0.01");
    assert_eq!(amount(None, 0.42), "$0.42");
}

#[test]
fn a_chat_without_a_known_model_has_none() {
    let estimate = learned(500 * HOUR);
    let mut chat = chat("opus", "high");
    chat.model = None;
    assert_eq!(credit(&chat, &estimate, ""), None);
    let json = serde_json::to_value(
        credit(&self::chat("opus", "high"), &estimate, "fix the typo").unwrap(),
    )
    .unwrap();
    assert_eq!(json["suggestion"]["need"], "light");
    assert_eq!(json["basis"], "partly");
}

#[test]
fn pace_formats_over_under_and_exhausted_windows() {
    let now = 1_000 * HOUR;
    let week_s = 7 * 86_400;
    let make = |used: f64| {
        let reads = [PlanRead {
            at: now,
            host: "local".into(),
            provider: "claude".into(),
            account: None,
            window: "weekly".into(),
            used,
            resets_at: Some(now + week_s * 500),
            length_s: Some(week_s),
        }];
        let estimate = estimate(&reads, &[], &[], now);
        credit(&chat("opus", "high"), &estimate, "")
            .unwrap()
            .pace
            .unwrap()
    };

    let fast = make(75.);
    assert_eq!(fast.rate, "1.5×");
    assert_eq!(fast.window, PaceWindow::Weekly);
    assert_eq!(fast.runs_out.as_deref(), Some("1d 4h"));
    assert_eq!(fast.resets_in, "3d 12h");
    assert!(!fast.exhausted);

    let even = make(51.);
    assert_eq!(even.rate, "1.0×");
    assert_eq!(even.runs_out, None, "on-pace does not warn");
    assert!(!even.exhausted);

    let slow = make(30.);
    assert_eq!(slow.rate, "0.6×");
    assert_eq!(slow.runs_out, None);
    assert!(!slow.exhausted);

    let spent = make(100.);
    assert_eq!(spent.rate, "2.0×");
    assert_eq!(spent.runs_out, None);
    assert!(spent.exhausted);

    assert_eq!(pace_rate(0.04), "<0.1×");
    assert_eq!(pace_rate(1.54), "1.5×");
    assert_eq!(pace_rate(12.4), "12×");
    assert_eq!(countdown(47 * 60), "47m");
    assert_eq!(countdown(2 * 3600 + 53 * 60), "2h 53m");
    assert_eq!(countdown(28 * 3600), "1d 4h");
}

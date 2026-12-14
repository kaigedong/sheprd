#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{PaceTone, credit, inputs, line};
use sheprd_chat_protocol::{
    Choice, ConfigOption, OptionCategory, OptionKind, SessionInfo, Status, Transcript,
};
use sheprd_traces::{
    credit::{
        PlanRead,
        estimate::{Estimate, Reply, estimate},
    },
    usage::{Speed, Tokens},
};

const HOUR: i64 = 60 * 60 * 1000;

fn select(
    id: &str,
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
        name: id.into(),
    }
}

fn chat() -> Transcript {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.session = Some(SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: None,
        cwd: None,
        id: "s1".into(),
        title: None,
    });
    transcript.options = vec![
        select(
            "model",
            OptionCategory::Model,
            &[("opus", "Opus"), ("sonnet", "Sonnet")],
            "opus",
        ),
        select(
            "effort",
            OptionCategory::ThoughtLevel,
            &[("low", "Low"), ("high", "High")],
            "high",
        ),
    ];
    transcript
}

/// An hour of Opus work in `s1` with plan reads every ten minutes.
fn learned(now: i64) -> Estimate {
    let replies: Vec<Reply> = (0..20)
        .map(|n| Reply {
            at: now - HOUR + n * 3 * 60_000,
            session: "s1".into(),
            model: "claude-opus-5-5".into(),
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
            let used = replies.iter().filter(|reply| reply.at <= at).count() as f64 * 0.088;
            PlanRead {
                at,
                host: "local".into(),
                provider: "claude".into(),
                account: None,
                window: "session".into(),
                used,
                resets_at: Some(now + 3 * HOUR),
                length_s: None,
            }
        })
        .collect();
    estimate(&reads, &[], &replies, now)
}

#[test]
fn a_transcript_gives_its_settings_session_and_state() {
    let mut transcript = chat();
    let chat = inputs(&transcript);
    assert_eq!(chat.model.as_ref().unwrap().current, "opus");
    assert_eq!(chat.effort.as_ref().unwrap().choices.len(), 2);
    assert_eq!(chat.session.as_deref(), Some("s1"));
    assert!(chat.idle);
    transcript.status = Status::Working;
    assert!(!inputs(&transcript).idle);
}

#[test]
fn the_line_shows_a_prompt_this_chat_and_the_last_hour() {
    let now = 500 * HOUR;
    let credit = credit(&chat(), &learned(now), "").unwrap();
    let line = line(&credit);
    assert_eq!(line.parts.len(), 3, "{:?}", line.parts);
    assert!(line.parts[0].ends_with("/prompt"), "{:?}", line.parts);
    assert!(line.parts[1].contains('%'), "{:?}", line.parts);
    assert!(line.parts[2].contains("last hour"));
    assert!(
        line.hint.iter().any(|hint| hint.contains("$0.88")),
        "{:?}",
        line.hint
    );
}

#[test]
fn the_line_shows_weekly_pace_and_tones_overuse_and_exhaustion() {
    let now = 500 * HOUR;
    let week_s = 7 * 86_400;
    let with_weekly = |used: f64| {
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
        let credit = credit(&chat(), &estimate(&reads, &[], &[], now), "").unwrap();
        line(&credit)
    };

    let fast = with_weekly(75.);
    let (pace, tone) = fast.pace.unwrap();
    assert_eq!(tone, PaceTone::Warning);
    assert!(pace.contains("1.5×"), "{pace}");
    assert!(pace.contains("1d 4h"), "{pace}");
    assert!(
        fast.hint
            .iter()
            .any(|h| h.contains("1.5×") && h.contains("1d 4h")),
        "{:?}",
        fast.hint
    );

    let calm = with_weekly(30.);
    let (pace, tone) = calm.pace.unwrap();
    assert_eq!(tone, PaceTone::Normal);
    assert!(pace.contains("0.6×"), "{pace}");
    assert!(!pace.contains("out in"), "{pace}");

    let spent = with_weekly(100.);
    let (pace, tone) = spent.pace.unwrap();
    assert_eq!(tone, PaceTone::Critical);
    assert!(pace.contains("3d 12h"), "{pace}");
}

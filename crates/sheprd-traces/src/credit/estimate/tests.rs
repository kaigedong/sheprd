#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

const MINUTE: i64 = 60 * 1000;
const OPUS: &str = "claude-opus-5-5";
const HAIKU: &str = "claude-haiku-5-5";

fn reply(at: i64, session: &str, model: &str, output: i64) -> Reply {
    Reply {
        at,
        session: session.into(),
        model: model.into(),
        speed: Speed::Standard,
        tokens: Tokens {
            input: 1_000,
            output,
            ..Tokens::default()
        },
    }
}

fn read(at: i64, used: f64, resets_at: i64) -> PlanRead {
    PlanRead {
        at,
        host: "local".into(),
        provider: "claude".into(),
        account: Some("me".into()),
        window: WINDOW.into(),
        used,
        resets_at: Some(resets_at),
        length_s: Some(5 * 3600),
    }
}

/// Forty half-hour spans of mixed Opus and Haiku work, where an Opus dollar
/// costs 2% of the window and a Haiku dollar 1%.
fn history() -> (Vec<PlanRead>, Vec<Reply>, i64) {
    let start = 1_000 * HOUR_MS;
    let mut reads = vec![read(start, 0., start + 100 * HOUR_MS)];
    let mut replies = Vec::new();
    let mut used = 0.;
    for span in 0..40_i64 {
        let from = start + span * 30 * MINUTE;
        let mut moved = 0.;
        for (model, count, weight) in [
            (OPUS, (span * 7) % 11, 2.),
            (HAIKU, ((span * 5) % 13) * 12, 1.),
        ] {
            for n in 0..count {
                let reply = reply(from + (n + 1) * 10_000, "chat", model, 2_000);
                moved += weight * reply.dollars();
                replies.push(reply);
            }
        }
        replies.sort_by_key(|reply| reply.at);
        used += moved;
        reads.push(read(from + 30 * MINUTE, used, start + 100 * HOUR_MS));
    }
    replies.sort_by_key(|reply| reply.at);
    (reads, replies, start + 40 * 30 * MINUTE)
}

#[test]
fn the_fit_recovers_each_models_weight() {
    let (reads, replies, now) = history();
    let estimate = estimate(&reads, &[], &replies, now);
    let fit = estimate.provider("claude").unwrap();
    assert_eq!(fit.spans, 40);
    let weight = |family: &str| {
        fit.models
            .iter()
            .find(|model| model.family == family)
            .unwrap()
    };
    assert!(weight(OPUS).measured);
    assert!((weight(OPUS).per_dollar - 2.).abs() < 0.1, "{fit:?}");
    assert!(weight(HAIKU).measured, "{fit:?}");
    assert!((weight(HAIKU).per_dollar - 1.).abs() < 0.2, "{fit:?}");
    assert!(fit.idle_per_hour < 0.05);
}

#[test]
fn factors_compare_the_same_work_in_credit() {
    let (reads, replies, now) = history();
    let estimate = estimate(&reads, &[], &replies, now);
    let factor = estimate.factor((OPUS, None), (HAIKU, None)).unwrap();
    // Same tokens: Haiku costs 1/40 of Opus in dollars and half the
    // credit per dollar.
    assert!((factor.ratio - 1. / 80.).abs() < 0.003, "{factor:?}");
    assert!(factor.measured);
    let back = estimate.factor((HAIKU, None), (OPUS, None)).unwrap();
    assert!((back.ratio * factor.ratio - 1.).abs() < 1e-9);
    assert_eq!(estimate.factor((OPUS, None), ("gpt-5", None)), None);
}

#[test]
fn without_reads_factors_fall_back_to_prices() {
    let (_, replies, now) = history();
    let estimate = estimate(&[], &[], &replies, now);
    let fit = estimate.provider("claude").unwrap();
    assert_eq!(fit.per_dollar, None);
    let turn = estimate.turn(OPUS, None).unwrap();
    assert_eq!(turn.percent, None);
    assert!(!turn.measured);
    let factor = estimate.factor((OPUS, None), (HAIKU, None)).unwrap();
    assert!((factor.ratio - 1. / 40.).abs() < 1e-6, "{factor:?}");
    assert!(!factor.measured);
}

#[test]
fn thinking_levels_scale_output_once_measured() {
    let start = 10 * HOUR_MS;
    let turns = vec![
        TurnSetting {
            at: start,
            agent: "Claude".into(),
            session: "a".into(),
            model: Some("opus".into()),
            effort: Some("low".into()),
        },
        TurnSetting {
            at: start + HOUR_MS,
            agent: "Claude".into(),
            session: "a".into(),
            model: Some("opus".into()),
            effort: Some("max".into()),
        },
    ];
    let mut replies = Vec::new();
    for n in 0..40 {
        replies.push(reply(start + 1 + n, "a", OPUS, 1_000));
    }
    for n in 0..40 {
        replies.push(reply(start + HOUR_MS + 1 + n, "a", OPUS, 3_000));
    }
    let estimate = estimate(&[], &turns, &replies, start + 2 * HOUR_MS);
    let fit = estimate.provider("claude").unwrap();
    let scale = |effort: &str| {
        fit.efforts
            .iter()
            .find(|fit| fit.effort == effort)
            .unwrap()
            .clone()
    };
    assert!(scale("low").measured);
    assert!((scale("low").output_scale - 0.5).abs() < 1e-9);
    assert!((scale("max").output_scale - 1.5).abs() < 1e-9);
    assert!(!scale("high").measured, "unseen levels keep their default");
    assert_eq!(scale("high").output_scale, default_scale("high"));
    assert_eq!(fit.replies_per_turn, 40.);
    let factor = estimate
        .factor((OPUS, Some("low")), (OPUS, Some("max")))
        .unwrap();
    assert!(factor.ratio > 2. && factor.ratio < 3., "{factor:?}");
    assert_eq!(estimate.choices.get("opus").map(String::as_str), Some(OPUS));
    assert_eq!(estimate.family("opus", "Opus").as_deref(), Some(OPUS));
}

#[test]
fn a_choice_never_prompted_is_matched_by_name() {
    let estimate = Estimate::default();
    assert_eq!(
        estimate.family("sonnet", "Sonnet").as_deref(),
        Some("claude-sonnet-5")
    );
    assert_eq!(
        estimate.family("claude-haiku-5-5", "Haiku").as_deref(),
        Some(HAIKU)
    );
    assert_eq!(estimate.family("default", "Default"), None);
}

#[test]
fn the_last_hour_adds_rises_and_restarts_after_a_reset() {
    let now = 100 * HOUR_MS;
    let first = now + 2 * HOUR_MS;
    let second = now + 7 * HOUR_MS;
    let reads = [
        read(now - 70 * MINUTE, 40., first),
        read(now - 40 * MINUTE, 45., first),
        read(now - 20 * MINUTE, 3., second),
        read(now - 5 * MINUTE, 10., second),
    ];
    let refs: Vec<&PlanRead> = reads.iter().collect();
    assert_eq!(last_hour(&refs, now), Some(5. + 3. + 7.));
    assert_eq!(last_hour(&refs[1..], now), None, "nothing before the hour");
    assert_eq!(last_hour(&refs, now + HOUR_MS), None, "stale reads");
}

#[test]
fn spans_across_a_reset_or_too_long_are_left_out() {
    let start = 100 * HOUR_MS;
    let reads = [
        read(start, 10., start + HOUR_MS),
        read(start + 30 * MINUTE, 20., start + HOUR_MS),
        read(start + 90 * MINUTE, 2., start + 6 * HOUR_MS),
        read(start + 20 * HOUR_MS, 5., start + 6 * HOUR_MS),
    ];
    let refs: Vec<&PlanRead> = reads.iter().collect();
    let spans = spans(&refs, &[], &[]);
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].moved, 10.);
}

#[test]
fn sessions_add_up_their_replies() {
    let (reads, mut replies, now) = history();
    replies.push(reply(now - 1, "other", "gpt-5", 1_000));
    let estimate = estimate(&reads, &[], &replies, now);
    let chat = estimate.session("chat").unwrap();
    assert_eq!(chat.provider, "claude");
    assert!(chat.dollars > 0.);
    let percent = chat.percent.unwrap();
    // What the reads moved by, as the history made it.
    let moved = reads.last().unwrap().used;
    assert!(
        (percent - moved).abs() / moved < 0.05,
        "{percent} vs {moved}"
    );
    let other = estimate.session("other").unwrap();
    assert_eq!(other.provider, "codex");
    assert_eq!(other.percent, None, "codex has no reads");
    assert_eq!(estimate.sessions[0].session, "other", "newest first");
}

#[test]
fn providers_come_from_model_ids() {
    assert_eq!(provider("claude-opus-5-5"), Some("claude"));
    assert_eq!(provider("anthropic/claude-sonnet-5"), Some("claude"));
    assert_eq!(provider("gpt-5-codex"), Some("codex"));
    assert_eq!(provider("o3"), Some("codex"));
    assert_eq!(provider("gemini-2.5-pro"), Some("gemini"));
    assert_eq!(provider("opus"), None);
    assert_eq!(provider("qwen3-coder"), None);
}

#[test]
fn factors_read_as_the_app_shows_them() {
    let label = |ratio, measured| Factor { ratio, measured }.label();
    assert_eq!(label(0.3, true), "0.3×");
    assert_eq!(label(2.14, false), "~2.1×");
    assert_eq!(label(0.0125, true), "0.01×");
    assert_eq!(label(40., false), "~40×");
}

fn prompt(at: i64, session: &str, model: &str) -> TurnSetting {
    TurnSetting {
        at,
        agent: "Claude".into(),
        session: session.into(),
        model: Some(model.into()),
        effort: None,
    }
}

#[test]
fn replies_before_the_first_recorded_prompt_do_not_count() {
    let start = 10 * HOUR_MS;
    // A chat resumed after upgrading: 100 replies the ledger never saw a
    // prompt for, then one prompt answered by 8.
    let mut replies: Vec<Reply> = (0..100).map(|n| reply(start + n, "a", OPUS, 100)).collect();
    replies.extend((0..8).map(|n| reply(start + HOUR_MS + 1 + n, "a", OPUS, 100)));
    let turns = [prompt(start + HOUR_MS, "a", "opus")];
    let estimate = estimate(&[], &turns, &replies, start + 2 * HOUR_MS);
    assert_eq!(estimate.provider("claude").unwrap().replies_per_turn, 8.);
}

#[test]
fn a_choice_learns_its_model_from_the_first_reply_not_sub_agents() {
    let start = 10 * HOUR_MS;
    let mut replies = vec![reply(start + 1, "a", OPUS, 100)];
    // The prompt delegated: many more replies from a sub-agent on Haiku.
    replies.extend((0..20).map(|n| reply(start + 2 + n, "a", HAIKU, 100)));
    let turns = [prompt(start, "a", "opus")];
    let estimate = estimate(&[], &turns, &replies, start + HOUR_MS);
    assert_eq!(estimate.choices.get("opus").map(String::as_str), Some(OPUS));
    let spend = estimate.session("a").unwrap();
    assert_eq!(spend.replies, 21, "the sub-agent's spending still counts");
}

#[test]
fn an_unpriced_version_is_not_priced_as_its_neighbour() {
    let estimate = Estimate::default();
    assert_eq!(estimate.family("gpt-6.1-sol", "GPT-6.1 Sol"), None);
    assert_eq!(
        estimate.family("gpt", "GPT"),
        None,
        "a vendor alone names nothing"
    );
    assert_eq!(
        estimate.family("gpt-6.2-sol", "GPT-6.2 Sol").as_deref(),
        Some("gpt-6.2-sol")
    );
    assert_eq!(
        estimate.family("opus", "Opus 5.5 (recommended)").as_deref(),
        Some(OPUS)
    );
    assert_eq!(
        estimate
            .family("default", "Opus 5.5 (recommended)")
            .as_deref(),
        Some(OPUS),
        "the name decides when the id is generic"
    );
    assert_eq!(
        estimate.family("sonnet", "Sonnet 9"),
        Some("claude-sonnet-5".into()),
        "the id decides first"
    );
}

#[test]
fn a_chat_that_switched_providers_counts_each_providers_own_prompts() {
    let start = 10 * HOUR_MS;
    // One Claude prompt and one GPT prompt in the same chat, eight replies
    // each.
    let mut replies: Vec<Reply> = (0..8)
        .map(|n| reply(start + 1 + n, "a", OPUS, 100))
        .collect();
    replies.extend((0..8).map(|n| reply(start + HOUR_MS + 1 + n, "a", "gpt-5", 100)));
    let turns = [
        prompt(start, "a", "opus"),
        prompt(start + HOUR_MS, "a", "gpt-5"),
    ];
    let estimate = estimate(&[], &turns, &replies, start + 2 * HOUR_MS);
    assert_eq!(estimate.provider("claude").unwrap().replies_per_turn, 8.);
    assert_eq!(estimate.provider("codex").unwrap().replies_per_turn, 8.);
}

#[test]
fn a_chat_across_plans_shows_dollars_not_an_added_share() {
    let (reads, mut replies, now) = history();
    let session_start = replies
        .iter()
        .filter(|reply| reply.session == "chat")
        .count();
    replies.push(reply(now - 1, "chat", "gpt-5", 1_000));
    let estimate = estimate(&reads, &[], &replies, now);
    let chat = estimate.session("chat").unwrap();
    assert_eq!(chat.percent, None, "two plans' shares cannot be added");
    assert_eq!(chat.provider, "codex", "the provider used last");
    assert_eq!(chat.replies, session_start + 1);
    assert!(chat.dollars > 0.);
}

#[test]
fn pace_prefers_weekly_and_projects_exhaustion() {
    let now = 1_000 * HOUR_MS;
    let week_s = 7 * 86_400;
    let half_week_ms = week_s * 500;
    let reads = [
        // 5-hour session window with a different pace should yield to weekly.
        PlanRead {
            at: now - 5 * MINUTE,
            host: "local".into(),
            provider: "claude".into(),
            account: Some("me".into()),
            window: "session".into(),
            used: 10.,
            resets_at: Some(now + 2 * HOUR_MS),
            length_s: Some(5 * 3600),
        },
        // Halfway through the 7-day week with 75% used => 1.5x pace, runs out in 1d 4h.
        PlanRead {
            at: now,
            host: "local".into(),
            provider: "claude".into(),
            account: Some("me".into()),
            window: "weekly".into(),
            used: 75.,
            resets_at: Some(now + half_week_ms),
            length_s: Some(week_s),
        },
    ];
    let fit = estimate(&reads, &[], &[], now);
    let pace = fit.provider("claude").unwrap().pace.unwrap();
    assert_eq!(pace.window, PaceWindow::Weekly);
    assert!((pace.ratio - 1.5).abs() < 1e-6, "{pace:?}");
    assert_eq!(pace.runs_out_s, Some(28 * 3600));
    assert_eq!(pace.resets_in_s, 84 * 3600);
}

#[test]
fn pace_waits_for_one_percent_and_skips_stale_or_expired_reads() {
    let now = 1_000 * HOUR_MS;
    let week_s = 7 * 86_400;
    // Brand-new weekly window (30 minutes elapsed < 1% of 7 days) with a
    // session read alongside it: weekly owns the provider, so pace waits
    // instead of transiently flipping to the 5-hour window.
    let early = [
        read(now - 5 * MINUTE, 40., now + 2 * HOUR_MS),
        PlanRead {
            at: now,
            host: "local".into(),
            provider: "claude".into(),
            account: Some("me".into()),
            window: "weekly".into(),
            used: 2.,
            resets_at: Some(now + week_s * 1000 - 30 * MINUTE),
            length_s: Some(week_s),
        },
    ];
    assert_eq!(
        estimate(&early, &[], &[], now)
            .provider("claude")
            .unwrap()
            .pace,
        None
    );

    // Expired weekly reset leaves no weekly pace; stale read also yields None.
    let expired = [PlanRead {
        at: now - 5 * MINUTE,
        host: "local".into(),
        provider: "claude".into(),
        account: Some("me".into()),
        window: "weekly".into(),
        used: 60.,
        resets_at: Some(now - MINUTE),
        length_s: Some(week_s),
    }];
    assert_eq!(
        estimate(&expired, &[], &[], now)
            .provider("claude")
            .unwrap()
            .pace,
        None
    );

    let stale = [PlanRead {
        at: now - 4 * HOUR_MS,
        host: "local".into(),
        provider: "claude".into(),
        account: Some("me".into()),
        window: "weekly".into(),
        used: 60.,
        resets_at: Some(now + 3 * 24 * HOUR_MS),
        length_s: Some(week_s),
    }];
    assert_eq!(
        estimate(&stale, &[], &[], now)
            .provider("claude")
            .unwrap()
            .pace,
        None
    );
}

#[test]
fn pace_falls_back_to_named_daily_windows_for_gemini() {
    let now = 1_000 * HOUR_MS;
    let day_s = 86_400;
    let reads = [
        PlanRead {
            at: now,
            host: "local".into(),
            provider: "gemini".into(),
            account: None,
            window: "Flash".into(),
            used: 20.,
            resets_at: Some(now + 12 * HOUR_MS),
            length_s: Some(day_s),
        },
        PlanRead {
            at: now,
            host: "local".into(),
            provider: "gemini".into(),
            account: None,
            window: "Pro".into(),
            used: 75.,
            resets_at: Some(now + 12 * HOUR_MS),
            length_s: Some(day_s),
        },
    ];
    let pace = estimate(&reads, &[], &[], now)
        .provider("gemini")
        .unwrap()
        .pace
        .unwrap();
    assert_eq!(pace.window, PaceWindow::Daily);
    assert!((pace.ratio - 1.5).abs() < 1e-6);
    assert_eq!(pace.runs_out_s, Some(4 * 3600));
}

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{Design, png, svg};
use crate::usage::{
    Tokens,
    price::Cost,
    share,
    summary::{AgentPoint, Query, Range, Share, Summary},
};

/// 2026-12-11T12:00:00Z.
const NOW: i64 = 1_796_990_400_000;

fn share(key: &str, agent: Option<&str>, tokens: i64, cost: f64) -> Share {
    Share {
        key: key.into(),
        label: key.into(),
        agent: agent.map(Into::into),
        tokens,
        cost,
        priced: true,
    }
}

/// A month of three agents on two machines, about $1,234 in all.
pub(crate) fn sample() -> Summary {
    let mut summary = Summary::empty(&Query::ending(Range::Month, NOW, 3_600_000, None));
    let models = vec![
        share(
            "claude-opus-4-5-20251101",
            Some("claude"),
            128_400_000,
            921.38,
        ),
        share("gpt-5-codex", Some("codex"), 38_200_000, 214.12),
        share(
            "claude-sonnet-4-5-20250929",
            Some("claude"),
            11_900_000,
            71.40,
        ),
        share("gemini-2.5-pro", Some("pi"), 2_900_000, 19.85),
        share("claude-haiku-4-5", Some("claude"), 1_100_000, 7.51),
    ];
    let cost: f64 = models.iter().map(|model| model.cost).sum();
    let tokens: i64 = models.iter().map(|model| model.tokens).sum();
    summary.totals.processed = tokens;
    summary.totals.sessions = 412;
    summary.totals.tokens = Tokens {
        input: 4_100_000,
        cache_write_5m: 9_800_000,
        cache_write_1h: 2_300_000,
        cache_read: 161_900_000,
        output: 4_400_000,
        reasoning: 1_200_000,
    };
    summary.totals.cost = Cost {
        input: 61.20,
        cache_write: 214.87,
        cache_read: 512.66,
        output: cost - 61.20 - 214.87 - 512.66,
    };
    summary.agents = vec![
        share("claude", None, 141_400_000, 1000.29),
        share("codex", None, 38_200_000, 214.12),
        share("pi", None, 2_900_000, 19.85),
    ];
    summary.models = models;
    summary.hosts = vec![
        share("a", None, 150_000_000, 1010.),
        share("b", None, 32_500_000, 224.26),
    ];
    let mut weights = Vec::new();
    for (index, point) in summary.series.iter_mut().enumerate() {
        let weekday = (index + 3) % 7;
        let quiet = weekday >= 5 || index % 11 == 4;
        let swell = 0.55 + ((index * 37 % 17) as f64) / 17. + index as f64 / 60.;
        let weight = if quiet { swell * 0.2 } else { swell };
        weights.push((weight, index % 3 == 0, index % 5 == 1));
        point.agents = vec![AgentPoint {
            agent: "claude".into(),
            tokens: 0,
            cost: weight,
        }];
    }
    let sum: f64 = weights.iter().map(|(weight, _, _)| weight).sum();
    for (point, (weight, codex, pi)) in summary.series.iter_mut().zip(weights) {
        let day = weight / sum * cost;
        let mut agents = vec![AgentPoint {
            agent: "claude".into(),
            tokens: (day * 140_000.) as i64,
            cost: day * if codex { 0.7 } else { 0.95 },
        }];
        if codex {
            agents.push(AgentPoint {
                agent: "codex".into(),
                tokens: (day * 60_000.) as i64,
                cost: day * 0.3,
            });
        }
        if pi {
            agents.push(AgentPoint {
                agent: "pi".into(),
                tokens: (day * 20_000.) as i64,
                cost: day * 0.05,
            });
        }
        point.agents = agents;
    }
    summary
}

/// Everything at its largest: six figures, billions of tokens, names past
/// any column, and markup in a name.
fn extreme() -> Summary {
    let mut summary = sample();
    summary.totals.cost.output += 123_456. - summary.totals.cost.total();
    summary.totals.processed = 9_900_000_000;
    summary.totals.sessions = 123_456;
    let long = "anthropic/claude-opus-4-5-thinking-extended-context-<b>&preview</b>-20251101";
    summary
        .models
        .insert(0, share(long, Some("claude"), 9_000_000_000, 99_999.));
    for index in 0..30 {
        summary
            .models
            .push(share(&format!("model-{index}"), Some("pi"), 1, 1.));
    }
    summary.agents.insert(
        0,
        share("an-agent-with-a-very-long-name-<i>", None, 1, 100_000.),
    );
    summary
}

#[test]
fn designs_round_trip_their_names() {
    for design in Design::ALL {
        assert_eq!(Design::parse(design.as_str()), Some(design));
    }
    assert_eq!(Design::parse("story"), None);
    assert_eq!(Design::default(), Design::Classic);
}

#[test]
fn cards_escape_names_and_fit_the_largest_numbers() {
    for design in Design::ALL {
        let drawn = svg(&extreme(), design);
        assert!(!drawn.contains("<b>"), "{design:?}");
        assert!(!drawn.contains("<i>"), "{design:?}");
        assert!(drawn.contains("$123,456"), "{design:?}");
        let png = png(&extreme(), design).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
    }
    // The hero shrinks to fit beside the tiles rather than run under them.
    let hero = svg(&extreme(), Design::Classic);
    assert!(!hero.contains(r#"font-size="150" font-weight="800" fill="url(#hero)">$123,456"#));
}

#[test]
fn an_empty_or_partial_summary_still_draws() {
    let empty = Summary::empty(&Query::ending(Range::Day, NOW, 0, None));
    let partial: Summary = serde_json::from_str(r#"{"totals":{"processed":5}}"#).unwrap();
    for summary in [empty, partial, Summary::default()] {
        for design in Design::ALL {
            assert!(png(&summary, design).is_ok(), "{design:?}");
        }
    }
}

#[test]
fn the_post_names_the_spend_and_the_top_model() {
    let text = share::text(&sample());
    assert_eq!(
        text,
        "My last 30 days with Sheprd: $1,234 of tokens (182M) across 412 sessions, \
         mostly Claude Opus 4.5. https://sheprd.org"
    );
    assert!(share::intent(&sample()).starts_with("https://x.com/intent/post?text=My%20last"));
}

#[test]
fn numbers_and_names_read_as_people_say_them() {
    assert_eq!(share::dollars(4.271), "$4.27");
    assert_eq!(share::dollars(1234.4), "$1,234");
    assert_eq!(share::dollars(12_345_678.), "$12.3M");
    assert_eq!(share::dollars(f64::NAN), "$0.00");
    assert_eq!(share::compact(950), "950");
    assert_eq!(share::compact(12_400), "12.4K");
    assert_eq!(share::compact(182_345_678), "182M");
    assert_eq!(share::compact(9_999_999_999), "9.9B");
    assert_eq!(share::compact(20_000_000), "20M");
    assert_eq!(
        share::model_name("claude-opus-4-5-20251101"),
        "Claude Opus 4.5"
    );
    assert_eq!(
        share::model_name("claude-3-5-sonnet-20241022"),
        "Claude 3.5 Sonnet"
    );
    assert_eq!(share::model_name("gpt-5-codex"), "GPT-5 Codex");
    assert_eq!(share::model_name("gpt-5.1-codex-max"), "GPT-5.1 Codex Max");
    assert_eq!(share::model_name("gemini-2.5-pro"), "Gemini 2.5 Pro");
    assert_eq!(share::model_name("o3"), "o3");
    assert_eq!(share::short_model("claude-opus-4-5@20251101"), "Opus 4.5");
}

/// Writes the demo cards the phones bundle, from [`sample`], to the
/// directory `SHEPRD_COST_CARD_DEMO` names:
/// `SHEPRD_COST_CARD_DEMO=/tmp/cards cargo test -p sheprd-traces --features card -- --ignored cost_card_demos`.
#[test]
#[ignore = "writes files; run by hand to refresh the phones' demo cards"]
fn cost_card_demos() {
    let dir = std::env::var_os("SHEPRD_COST_CARD_DEMO").expect("SHEPRD_COST_CARD_DEMO");
    let dir = std::path::PathBuf::from(dir);
    for design in Design::ALL {
        for (name, summary) in [("demo", sample()), ("extreme", extreme())] {
            let path = dir.join(format!("cost-card-{name}-{}.png", design.as_str()));
            std::fs::write(path, png(&summary, design).unwrap()).unwrap();
        }
    }
}

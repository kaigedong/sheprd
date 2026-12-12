//! Native captures of the You page with a made-up year; never reads a
//! person's sessions or counts. The Cost and Tokens captures run these
//! after their own.

use crate::{SheprdWindow, capacity::Page, sidebar::ActivityPanel};
use anyhow::Result;
use gpui::{AsyncApp, WindowHandle, px, size};
use sheprd_traces::habits::{
    Daily, Day, Query, Range, Share, Streak, Summary, Totals,
    counts::{Command, Totals as App},
};
use std::sync::Arc;

pub(crate) async fn run(
    handle: WindowHandle<SheprdWindow>,
    cx: &mut AsyncApp,
    capture: impl AsyncFn(WindowHandle<SheprdWindow>, &str, &mut AsyncApp) -> Result<()>,
) -> Result<()> {
    let summary = Arc::new(summary());
    for (theme, label, width) in [
        ("Catppuccin Mocha", "dark", 1400.),  // i18n: data
        ("Catppuccin Latte", "light", 1400.), // i18n: data
        ("Catppuccin Mocha", "dark", 900.),   // i18n: data
    ] {
        let summary = summary.clone();
        handle.update(cx, |view, window, cx| -> Result<()> {
            view.config.theme = theme.into();
            view.theme = view.config.theme(label == "light")?;
            view.config.sidebar_style.activity_bar = true;
            view.activity.panel = ActivityPanel::Usage;
            view.machines.view.page = Page::You;
            view.machines.view.you_span = Range::Year;
            view.usage_you.fixture(summary, Range::Year);
            view.usage_you.hovered = Some(340);
            window.resize(size(px(width), px(1900.)));
            cx.notify();
            Ok(())
        })??;
        capture(handle, &format!("you-{label}-{width}"), cx).await?;
    }
    // Share on X in another page's header, then its picker of designs.
    handle.update(cx, |view, window, cx| {
        view.machines.view.page = Page::Cost;
        window.resize(size(px(1400.), px(900.)));
        cx.notify();
    })?;
    capture(handle, "you-share-button", cx).await?;
    handle.update(cx, |view, _, cx| {
        view.open_usage_share_picker_drawn(cx);
    })?;
    capture(handle, "you-share-picker", cx).await?;
    Ok(())
}

fn share(label: &str, count: i64) -> Share {
    Share {
        label: label.into(),
        count,
    }
}

/// A made-up year that grows busier toward its end.
fn summary() -> Summary {
    const HOUR: i64 = 3_600_000;
    let now = chrono::Utc::now().timestamp_millis();
    let offset = i64::from(chrono::Local::now().offset().local_minus_utc()) * 1000;
    let query = Query::ending(Range::Year, now, offset, None);
    let mut seed = 11u64;
    let mut random = move || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as f64 / f64::from(u32::MAX >> 1)
    };
    let days: Vec<Day> = (0..365)
        .map(|index| {
            let at = query.since + index * 24 * HOUR;
            let growth = index as f64 / 365.;
            let resting = index % 7 == 5 || random() < 0.12 * (1. - growth);
            if index < 150 || resting {
                return Day {
                    at,
                    ..Day::default()
                };
            }
            let you = (1. + random() * 5.) * HOUR as f64;
            Day {
                at,
                prompts: (20. + random() * 120. * growth) as i64,
                active_ms: you as i64,
                agent_ms: (you * (1.5 + random() * 2.5 * growth)) as i64,
            }
        })
        .collect();
    let sum = |field: fn(&Day) -> i64| days.iter().map(field).sum::<i64>();
    let totals = Totals {
        prompts: sum(|day| day.prompts),
        phone_prompts: 432,
        image_prompts: 149,
        words: 189_402,
        active_ms: sum(|day| day.active_ms),
        agent_ms: sum(|day| day.agent_ms),
        sessions: 942,
        active_days: days.iter().filter(|day| day.prompts > 0).count() as i64,
        worktrees: 318,
    };
    let previous = Totals {
        prompts: totals.prompts * 3 / 5,
        active_ms: totals.active_ms * 4 / 5,
        agent_ms: totals.agent_ms / 2,
        worktrees: 140,
        ..Totals::default()
    };
    Summary {
        range: Range::Year,
        since: query.since,
        until: query.until,
        offset: query.offset,
        history_since: days.iter().find(|day| day.prompts > 0).map(|day| day.at),
        daily: Daily {
            days: 215,
            active_ms: totals.active_ms / 215,
            agent_ms: totals.agent_ms / 215,
        },
        totals,
        previous,
        days,
        hours: vec![
            30, 22, 12, 5, 2, 1, 1, 2, 6, 14, 20, 24, 18, 22, 26, 28, 24, 20, 26, 34, 46, 58, 66,
            52,
        ],
        median_words: 18,
        streak: Streak {
            current: 41,
            longest: 63,
        },
        devices: vec![
            share("other", 2929),
            share("desktop", 1028),
            share("phone_app", 432),
            share("terminal", 206),
        ],
        agents: vec![share("claude", 4175), share("codex", 396), share("pi", 24)],
        models: vec![
            share("claude-opus-5-5", 4097),
            share("gpt-6.2-astra", 329),
            share("claude-haiku-5-5", 34),
        ],
        projects: vec![
            share("web-app", 306 * HOUR),
            share("api", 147 * HOUR),
            share("mobile", 41 * HOUR),
        ],
        app: App {
            since: Some("2026-12-09".into()), // i18n: data
            clicks: 48_920,
            keys: 212_000,
            shortcuts: 184_000,
            pointer_meters: 3_200.,
            commands: [
                ("NewWorktree", 318), // i18n: data
                ("Tab", 2410),        // i18n: data
                ("SplitRight", 640),  // i18n: data
            ]
            .into_iter()
            .map(|(name, count)| Command {
                name: name.into(),
                count,
            })
            .collect(),
        },
        host: None,
        hosts: Vec::new(),
    }
}

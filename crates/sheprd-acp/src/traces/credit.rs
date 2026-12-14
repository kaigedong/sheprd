//! `sheprd-acp traces credit`: the credit ledger's rows, or with `--factors`
//! what Sheprd learned from them about each model's and thinking level's
//! plan credit.

use super::{DAY_MS, time};
use anyhow::{Context, Result};
use sheprd_traces::{
    Store,
    credit::{
        Ledger, MAX_ROWS,
        chat::{countdown, pace_rate},
        estimate::{Estimate, Factor, PaceWindow},
        learn, path,
    },
};

pub(super) fn run(store: &Store, days: u32, factors: bool, now: i64, json: bool) -> Result<()> {
    let path = path().context("no state directory for the credit ledger")?;
    let ledger = Ledger::open(&path, now)?;
    if factors {
        let estimate = learn(store, &ledger, now)?;
        if json {
            println!("{}", serde_json::to_string(&estimate)?);
        } else {
            factors_text(&estimate);
        }
        return Ok(());
    }
    let since = now.saturating_sub(i64::from(days.clamp(1, 60)) * DAY_MS);
    let reads = ledger.reads(since, MAX_ROWS)?;
    let turns = ledger.turns(since, MAX_ROWS)?;
    if json {
        println!("{}", serde_json::json!({ "reads": reads, "turns": turns }));
        return Ok(());
    }
    println!("{} plan reads, {} prompts", reads.len(), turns.len());
    for read in reads.iter().rev().take(10) {
        println!(
            "{}  {}  {} {}  {:.1}%",
            time(read.at),
            read.host,
            read.provider,
            read.window,
            read.used
        );
    }
    for turn in turns.iter().rev().take(10) {
        println!(
            "{}  {}  {}  {}",
            time(turn.at),
            turn.agent,
            turn.model.as_deref().unwrap_or("-"),
            turn.effort.as_deref().unwrap_or("-")
        );
    }
    Ok(())
}

/// Each provider's fit, its models' cost per prompt, and its thinking
/// levels, for a person.
fn factors_text(estimate: &Estimate) {
    if estimate.providers.is_empty() {
        println!("Nothing learned yet: no replies or plan reads in the last 14 days.");
        return;
    }
    for fit in &estimate.providers {
        let per_dollar = fit.per_dollar.map_or_else(
            || "not fitted yet (API prices only)".to_owned(),
            |weight| format!("{weight:.2}% of the 5h window per API dollar"),
        );
        println!("{}: {per_dollar}, {} spans", fit.provider, fit.spans);
        if let Some(hour) = fit.last_hour {
            println!("  last hour: {hour:.1}% (${:.2})", fit.last_hour_dollars);
        } else {
            println!("  last hour: ${:.2}", fit.last_hour_dollars);
        }
        if let Some(pace) = fit.pace {
            let window = match pace.window {
                PaceWindow::Weekly => "weekly",
                PaceWindow::Monthly => "monthly",
                PaceWindow::Daily => "daily",
                PaceWindow::Session => "5h",
            };
            let resets_in = countdown(pace.resets_in_s);
            if pace.used >= 100. {
                println!("  pace: {window} credit spent (resets in {resets_in})");
            } else if let Some(out) = pace
                .runs_out_s
                .map(countdown)
                .filter(|out| out != &resets_in)
            {
                println!(
                    "  pace: {} {window} (runs out in {out}, resets in {resets_in})",
                    pace_rate(pace.ratio)
                );
            } else {
                println!(
                    "  pace: {} {window} (lasts until reset in {resets_in})",
                    pace_rate(pace.ratio)
                );
            }
        }
        let reference = fit
            .models
            .iter()
            .max_by(|a, b| a.dollars.total_cmp(&b.dollars));
        for model in &fit.models {
            let turn = estimate.turn(&model.family, None);
            let factor = reference
                .and_then(|reference| {
                    estimate.factor((&reference.family, None), (&model.family, None))
                })
                .map_or_else(String::new, |factor| format!("  {}", factor.label()));
            println!(
                "  {:<22} {}{}  ${:.2} over {} spans{}",
                model.family,
                turn.and_then(|turn| turn.percent)
                    .map_or_else(|| "-".to_owned(), |percent| format!("{percent:.2}%/prompt")),
                if model.measured { "" } else { " (average)" },
                model.dollars.max(0.),
                model.spans,
                factor,
            );
        }
        for effort in &fit.efforts {
            println!(
                "  thinking {:<8} {}  {} replies",
                effort.effort,
                Factor {
                    ratio: effort.output_scale,
                    measured: effort.measured
                }
                .label(),
                effort.replies
            );
        }
    }
}

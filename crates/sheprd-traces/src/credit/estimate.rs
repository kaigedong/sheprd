//! What each model and thinking level costs in plan credit, learned from the
//! ledger and the index's per-reply token usage.
//!
//! A plan's limit window moves by some percentage between two reads; the
//! replies in between cost some dollars at API prices. Across many such
//! spans, `Δ% ≈ Σ weight(model) × dollars(model) + idle × hours`, where a
//! weight is the percent of the window one API dollar of that model uses
//! and `idle` takes in use the index cannot see (the web app, another
//! computer). The fit keeps every weight non-negative and pulls a model with
//! little data toward its provider's average, so a new model starts at the
//! average and moves as spans arrive.
//!
//! A thinking level changes how much a model writes, not its price, so it
//! scales a turn's output tokens by what prompts at that level wrote,
//! measured from the ledger's prompt settings, with defaults until enough
//! were sent. Factors compare the same work priced for each model and level.

mod pace;

use super::{PlanRead, TurnSetting};
use crate::usage::{Speed, Tokens, price};
pub use pace::{PaceWindow, WindowPace};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// The window credit is counted in: the five-hour one, where plans run out.
pub const WINDOW: &str = "session";
/// A span longer than this is not trusted to belong to one window.
const LONGEST_SPAN_MS: i64 = 6 * HOUR_MS;
/// Reads whose reset times differ by more than this are different windows.
const RESET_SLACK_MS: i64 = 2 * 60 * 1000;
const HOUR_MS: i64 = 60 * 60 * 1000;
/// A model is measured once this many dollars across this many spans fit it.
const MEASURED_DOLLARS: f64 = 2.;
const MEASURED_SPANS: usize = 4;
/// A provider's average needs this many spans with work in them.
const POOLED_SPANS: usize = 5;
/// A thinking level is measured once this many replies ran at it.
const MEASURED_REPLIES: usize = 30;
/// Replies per prompt when no prompt was sent from a chat yet.
const REPLIES_PER_TURN: f64 = 8.;
/// The average counts as one span holding this many dollars of each
/// model: it decides a model with no data and yields to any real spans.
const PRIOR_DOLLARS: f64 = 0.1;
const SWEEPS: usize = 400;

/// One model reply, as the index keeps it, with its agent session's id.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub at: i64,
    /// The agent's session id (the index's `native_id`).
    pub session: String,
    pub model: String,
    pub speed: Speed,
    pub tokens: Tokens,
}

impl Reply {
    fn dollars(&self) -> f64 {
        price::price(&self.model).map_or(0., |price| price.cost(&self.tokens, self.speed).total())
    }
}

/// The plan whose credit a model spends, from the model's id.
pub fn provider(model: &str) -> Option<&'static str> {
    let model = model.to_ascii_lowercase();
    let model = model.rsplit('/').next().unwrap_or_default();
    if model.contains("claude") {
        Some("claude")
    } else if model.starts_with("gpt-")
        || model.contains("codex")
        || (model.starts_with('o') && model[1..].starts_with(|c: char| c.is_ascii_digit()))
    {
        Some("codex")
    } else if model.starts_with("gemini") {
        Some("gemini")
    } else {
        None
    }
}

/// What one model costs in its provider's credit.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ModelFit {
    /// The priced family, such as `claude-opus-5-5`.
    pub family: String,
    /// Percent of the window one API dollar uses.
    pub per_dollar: f64,
    /// Whether spans measured it, rather than the provider's average.
    pub measured: bool,
    /// API dollars the fit saw, and the spans they fell in.
    pub dollars: f64,
    pub spans: usize,
}

/// How much a thinking level writes, against the provider's average.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct EffortFit {
    pub effort: String,
    /// Output tokens per reply over the provider's average.
    pub output_scale: f64,
    pub replies: usize,
    pub measured: bool,
}

/// One provider's plan credit.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ProviderFit {
    pub provider: String,
    /// The account the window reads came from, when the service names it.
    pub account: Option<String>,
    /// Percent of the window one API dollar uses, over every model; `None`
    /// until enough spans had work in them.
    pub per_dollar: Option<f64>,
    /// Percent of the window an hour of use the index cannot see takes.
    pub idle_per_hour: f64,
    /// Spans between reads that the fit used.
    pub spans: usize,
    pub models: Vec<ModelFit>,
    pub efforts: Vec<EffortFit>,
    /// The average reply, and replies per prompt.
    pub reply: Tokens,
    pub replies_per_turn: f64,
    /// The window's use over the last hour, from its reads, when they
    /// cover it.
    pub last_hour: Option<f64>,
    /// API dollars of this computer's replies in the last hour.
    pub last_hour_dollars: f64,
    /// The window's latest read.
    pub used: Option<f64>,
    /// How fast the provider's budget window (weekly when available) is being
    /// used compared to an even pace across it.
    #[serde(default)]
    pub pace: Option<WindowPace>,
}

/// What a chat session has spent.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SessionSpend {
    pub session: String,
    pub provider: String,
    pub dollars: f64,
    /// Percent of the window, when the provider is fitted and the chat
    /// used only its plan.
    pub percent: Option<f64>,
    pub replies: usize,
}

/// A prompt's estimated cost.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct TurnCost {
    pub dollars: f64,
    pub percent: Option<f64>,
    /// Whether the model's weight and the level's scale were both measured.
    pub measured: bool,
}

/// How much more or less credit one choice uses than another, for the same
/// work.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Factor {
    pub ratio: f64,
    pub measured: bool,
}

/// Everything learned, for the app and `sheprd-acp traces credit --factors`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Estimate {
    pub at: i64,
    pub providers: Vec<ProviderFit>,
    /// Recent chat sessions' spend, newest first.
    pub sessions: Vec<SessionSpend>,
    /// The family each chat model choice ran as, learned from prompts.
    pub choices: BTreeMap<String, String>,
}

/// Learns the estimate from the ledger's `reads` and `turns` and this
/// computer's `replies`, all oldest first.
pub fn estimate(
    reads: &[PlanRead],
    turns: &[TurnSetting],
    replies: &[Reply],
    now: i64,
) -> Estimate {
    let efforts = efforts_of(turns, replies);
    let mut providers: Vec<&'static str> = replies
        .iter()
        .filter_map(|reply| provider(&reply.model))
        .chain(
            reads
                .iter()
                .filter_map(|read| known_provider(&read.provider)),
        )
        .collect();
    providers.sort_unstable();
    providers.dedup();
    let fits: Vec<ProviderFit> = providers
        .into_iter()
        .map(|name| fit(name, reads, replies, &efforts, turns, now))
        .collect();
    Estimate {
        at: now,
        sessions: sessions(replies, &fits, now),
        choices: choices(turns, replies),
        providers: fits,
    }
}

fn known_provider(name: &str) -> Option<&'static str> {
    ["claude", "codex", "gemini"]
        .into_iter()
        .find(|known| *known == name)
}

/// The thinking level each reply ran at, from the chat prompt before it in
/// its session; `None` for replies outside a chat.
fn efforts_of<'a>(turns: &'a [TurnSetting], replies: &[Reply]) -> Vec<Option<&'a str>> {
    let mut by_session: HashMap<&str, Vec<&TurnSetting>> = HashMap::new();
    for turn in turns {
        by_session.entry(&turn.session).or_default().push(turn);
    }
    replies
        .iter()
        .map(|reply| {
            let prompts = by_session.get(reply.session.as_str())?;
            let index = prompts.partition_point(|turn| turn.at <= reply.at);
            prompts.get(index.checked_sub(1)?)?.effort.as_deref()
        })
        .collect()
}

fn fit(
    name: &'static str,
    reads: &[PlanRead],
    replies: &[Reply],
    efforts: &[Option<&str>],
    turns: &[TurnSetting],
    now: i64,
) -> ProviderFit {
    let mine: Vec<usize> = (0..replies.len())
        .filter(|&index| provider(&replies[index].model) == Some(name))
        .collect();
    let account = reads
        .iter()
        .rev()
        .find(|read| read.provider == name && read.window == WINDOW && read.host == "local")
        .or_else(|| {
            reads
                .iter()
                .rev()
                .find(|read| read.provider == name && read.host == "local")
        })
        .map(|read| read.account.clone());
    let window: Vec<&PlanRead> = reads
        .iter()
        .filter(|read| {
            read.provider == name
                && read.window == WINDOW
                && read.host == "local"
                && account
                    .as_ref()
                    .is_none_or(|account| &read.account == account)
        })
        .collect();
    let spans = spans(&window, replies, &mine);
    let families: Vec<&'static str> = {
        let mut families: Vec<_> = mine
            .iter()
            .filter_map(|&index| price::family(&replies[index].model))
            .collect();
        families.sort_unstable();
        families.dedup();
        families
    };
    let (per_dollar, idle, weights) = solve(&spans, &families);
    let models = families
        .iter()
        .enumerate()
        .map(|(column, family)| {
            let dollars: f64 = spans.iter().map(|span| span.dollars(family)).sum();
            let count = spans
                .iter()
                .filter(|span| span.dollars(family) > 0.)
                .count();
            let measured =
                per_dollar.is_some() && dollars >= MEASURED_DOLLARS && count >= MEASURED_SPANS;
            ModelFit {
                family: (*family).to_owned(),
                per_dollar: if measured {
                    weights[column]
                } else {
                    per_dollar.unwrap_or_default()
                },
                measured,
                dollars,
                spans: count,
            }
        })
        .collect();
    let (reply, effort_fits) = replies_of(replies, efforts, &mine);
    let hour = now - HOUR_MS;
    let pace = pace::window_pace(name, account.as_ref(), reads, now);
    ProviderFit {
        provider: name.to_owned(),
        account: account.flatten(),
        per_dollar,
        idle_per_hour: idle,
        spans: spans.len(),
        models,
        efforts: effort_fits,
        reply,
        replies_per_turn: replies_per_turn(name, turns, replies, &mine),
        last_hour: last_hour(&window, now),
        last_hour_dollars: mine
            .iter()
            .map(|&index| &replies[index])
            .filter(|reply| reply.at > hour && reply.at <= now)
            .map(Reply::dollars)
            .sum(),
        used: window.last().map(|read| read.used),
        pace,
    }
}

/// One span between two reads of the same window.
struct Span {
    moved: f64,
    hours: f64,
    /// API dollars by model family.
    by_family: Vec<(&'static str, f64)>,
}

impl Span {
    fn dollars(&self, family: &str) -> f64 {
        self.by_family
            .iter()
            .find(|(name, _)| *name == family)
            .map_or(0., |(_, dollars)| *dollars)
    }
}

fn spans(window: &[&PlanRead], replies: &[Reply], mine: &[usize]) -> Vec<Span> {
    let mut spans = Vec::new();
    for pair in window.windows(2) {
        let (before, after) = (pair[0], pair[1]);
        let length = after.at - before.at;
        let same_window = match (before.resets_at, after.resets_at) {
            (Some(a), Some(b)) => (a - b).abs() <= RESET_SLACK_MS,
            (None, None) => true,
            _ => false,
        };
        if length <= 0 || length > LONGEST_SPAN_MS || !same_window || after.used < before.used {
            continue;
        }
        let mut by_family: Vec<(&'static str, f64)> = Vec::new();
        let start = mine.partition_point(|&index| replies[index].at <= before.at);
        for &index in &mine[start..] {
            let reply = &replies[index];
            if reply.at > after.at {
                break;
            }
            let Some(family) = price::family(&reply.model) else {
                continue;
            };
            match by_family.iter_mut().find(|(name, _)| *name == family) {
                Some((_, dollars)) => *dollars += reply.dollars(),
                None => by_family.push((family, reply.dollars())),
            }
        }
        spans.push(Span {
            moved: after.used - before.used,
            hours: length as f64 / HOUR_MS as f64,
            by_family,
        });
    }
    spans
}

/// Fits the provider's average weight and idle rate, then each family's
/// weight pulled toward the average.
fn solve(spans: &[Span], families: &[&'static str]) -> (Option<f64>, f64, Vec<f64>) {
    // Columns: total dollars and hours for the average; per family after.
    let worked = spans
        .iter()
        .filter(|span| span.by_family.iter().any(|(_, dollars)| *dollars > 0.))
        .count();
    let rows: Vec<(f64, Vec<f64>)> = spans
        .iter()
        .map(|span| {
            let total = span.by_family.iter().map(|(_, dollars)| dollars).sum();
            (span.moved, vec![total, span.hours])
        })
        .collect();
    let pooled = nnls(&rows, &[None, None], 0.);
    let per_dollar = (worked >= POOLED_SPANS && pooled[0] > 0.).then_some(pooled[0]);
    let columns: Vec<Vec<f64>> = spans
        .iter()
        .map(|span| families.iter().map(|family| span.dollars(family)).collect())
        .collect();
    let Some(average) = per_dollar else {
        return (None, pooled[1], vec![0.; families.len()]);
    };
    let rows: Vec<(f64, Vec<f64>)> = spans
        .iter()
        .zip(&columns)
        .map(|(span, cost)| {
            let mut row = cost.clone();
            row.push(span.hours);
            (span.moved, row)
        })
        .collect();
    let mut priors: Vec<Option<f64>> = vec![Some(average); families.len()];
    priors.push(None);
    let weights = nnls(&rows, &priors, PRIOR_DOLLARS * PRIOR_DOLLARS);
    let idle = weights.last().copied().unwrap_or_default();
    (Some(average), idle, weights[..families.len()].to_vec())
}

/// Non-negative least squares by coordinate descent on the normal
/// equations, each column with a prior it is pulled toward by `strength`.
fn nnls(rows: &[(f64, Vec<f64>)], priors: &[Option<f64>], strength: f64) -> Vec<f64> {
    let n = priors.len();
    let mut gram = vec![vec![0.; n]; n];
    let mut target = vec![0.; n];
    for (y, x) in rows {
        for i in 0..n {
            target[i] += x[i] * y;
            for j in 0..n {
                gram[i][j] += x[i] * x[j];
            }
        }
    }
    for (i, prior) in priors.iter().enumerate() {
        if let Some(prior) = prior {
            gram[i][i] += strength;
            target[i] += strength * prior;
        }
    }
    let mut weights: Vec<f64> = priors.iter().map(|prior| prior.unwrap_or(0.)).collect();
    for _ in 0..SWEEPS {
        for i in 0..n {
            if gram[i][i] <= f64::EPSILON {
                weights[i] = priors[i].unwrap_or(0.);
                continue;
            }
            let others: f64 = (0..n)
                .filter(|&j| j != i)
                .map(|j| gram[i][j] * weights[j])
                .sum();
            weights[i] = ((target[i] - others) / gram[i][i]).max(0.);
        }
    }
    weights
}

/// The average reply and each thinking level's output scale.
fn replies_of(
    replies: &[Reply],
    efforts: &[Option<&str>],
    mine: &[usize],
) -> (Tokens, Vec<EffortFit>) {
    let mut total = Tokens::default();
    for &index in mine {
        total.add(&replies[index].tokens);
    }
    let count = mine.len().max(1) as i64;
    let average = Tokens {
        input: total.input / count,
        cache_write_5m: total.cache_write_5m / count,
        cache_write_1h: total.cache_write_1h / count,
        cache_read: total.cache_read / count,
        output: total.output / count,
        reasoning: total.reasoning / count,
    };
    let mut by_effort: BTreeMap<&str, (i64, usize)> = BTreeMap::new();
    for &index in mine {
        if let Some(effort) = efforts[index] {
            let entry = by_effort.entry(effort).or_default();
            entry.0 += replies[index].tokens.output;
            entry.1 += 1;
        }
    }
    let mut fits: Vec<EffortFit> = by_effort
        .into_iter()
        .map(|(effort, (output, count))| {
            let measured = count >= MEASURED_REPLIES && average.output > 0;
            EffortFit {
                effort: effort.to_owned(),
                output_scale: if measured {
                    output as f64 / count as f64 / average.output as f64
                } else {
                    default_scale(effort)
                },
                replies: count,
                measured,
            }
        })
        .collect();
    for effort in ["low", "medium", "high", "xhigh", "max"] {
        if !fits.iter().any(|fit| fit.effort == effort) {
            fits.push(EffortFit {
                effort: effort.to_owned(),
                output_scale: default_scale(effort),
                replies: 0,
                measured: false,
            });
        }
    }
    (average, fits)
}

/// How much a thinking level writes before any was measured: more thinking
/// writes more output, roughly doubling from one level to the next.
pub fn default_scale(effort: &str) -> f64 {
    match effort.to_ascii_lowercase().as_str() {
        "minimal" | "none" | "off" => 0.4,
        "low" => 0.6,
        "high" => 1.6,
        "xhigh" => 2.4,
        "max" => 3.2,
        _ => 1.,
    }
}

/// `name`'s replies per prompt, from chat sessions only, counting a
/// session's replies from its first recorded prompt on: replies from before
/// the ledger started had no recorded prompt. A prompt counts for the
/// provider of its first reply, so a chat that switched providers mid-way
/// (Pi can) divides each provider's replies by its own prompts.
fn replies_per_turn(name: &str, turns: &[TurnSetting], replies: &[Reply], mine: &[usize]) -> f64 {
    let mut first: HashMap<&str, i64> = HashMap::new();
    for turn in turns {
        let at = first.entry(turn.session.as_str()).or_insert(turn.at);
        *at = (*at).min(turn.at);
    }
    let in_chats = mine
        .iter()
        .map(|&index| &replies[index])
        .filter(|reply| {
            first
                .get(reply.session.as_str())
                .is_some_and(|first| reply.at > *first)
        })
        .count();
    let mut by_session: HashMap<&str, Vec<&Reply>> = HashMap::new();
    for reply in replies {
        by_session.entry(&reply.session).or_default().push(reply);
    }
    let prompts = turns
        .iter()
        .filter(|turn| {
            by_session
                .get(turn.session.as_str())
                .is_some_and(|answers| {
                    let from = answers.partition_point(|reply| reply.at <= turn.at);
                    answers
                        .get(from)
                        .is_some_and(|reply| provider(&reply.model) == Some(name))
                })
        })
        .count();
    if prompts == 0 || in_chats == 0 {
        REPLIES_PER_TURN
    } else {
        in_chats as f64 / prompts as f64
    }
}

/// The window's use over the hour before `now`: every rise between reads,
/// and after a reset what the new window already shows.
fn last_hour(window: &[&PlanRead], now: i64) -> Option<f64> {
    let start = window.partition_point(|read| read.at < now - HOUR_MS);
    // A read from before the hour anchors it; without one the hour is not
    // covered.
    let first = start.checked_sub(1)?;
    let last = window.last()?;
    if now - last.at > 20 * 60 * 1000 || now - window[first].at > 2 * HOUR_MS {
        return None;
    }
    let mut used = 0.;
    for pair in window[first..].windows(2) {
        let reset = match (pair[0].resets_at, pair[1].resets_at) {
            (Some(a), Some(b)) => (a - b).abs() > RESET_SLACK_MS,
            _ => false,
        } || pair[1].used < pair[0].used;
        used += if reset {
            pair[1].used
        } else {
            pair[1].used - pair[0].used
        };
    }
    Some(used)
}

/// Spend of each chat session with a reply in the last day, newest first.
fn sessions(replies: &[Reply], fits: &[ProviderFit], now: i64) -> Vec<SessionSpend> {
    let mut spend: HashMap<&str, (i64, SessionSpend)> = HashMap::new();
    for reply in replies {
        let Some(name) = provider(&reply.model) else {
            continue;
        };
        let fit = fits.iter().find(|fit| fit.provider == name);
        let weight = fit.and_then(|fit| weight(fit, &reply.model));
        let dollars = reply.dollars();
        let entry = spend.entry(&reply.session).or_insert_with(|| {
            (
                reply.at,
                SessionSpend {
                    session: reply.session.clone(),
                    provider: name.to_owned(),
                    dollars: 0.,
                    percent: Some(0.),
                    replies: 0,
                },
            )
        });
        // Shares of different plans' windows cannot be added: a chat that
        // switched providers (Pi can) shows only its dollars, under the
        // provider it used last.
        let mixed = entry.1.provider != name;
        if reply.at >= entry.0 {
            entry.0 = reply.at;
            entry.1.provider = name.to_owned();
        }
        entry.1.dollars += dollars;
        entry.1.replies += 1;
        entry.1.percent = match (entry.1.percent, weight) {
            (Some(percent), Some(weight)) if !mixed => Some(percent + weight * dollars),
            _ => None,
        };
    }
    let mut recent: Vec<(i64, SessionSpend)> = spend
        .into_values()
        .filter(|(last, _)| now - last <= 24 * HOUR_MS)
        .collect();
    recent.sort_by_key(|(last, _)| std::cmp::Reverse(*last));
    recent.into_iter().map(|(_, spend)| spend).collect()
}

/// The family each chat model choice ran as most often.
fn choices(turns: &[TurnSetting], replies: &[Reply]) -> BTreeMap<String, String> {
    let mut by_session: HashMap<&str, Vec<&Reply>> = HashMap::new();
    for reply in replies {
        by_session.entry(&reply.session).or_default().push(reply);
    }
    let mut prompts: HashMap<&str, Vec<&TurnSetting>> = HashMap::new();
    for turn in turns {
        prompts.entry(&turn.session).or_default().push(turn);
    }
    let mut counts: HashMap<(&str, &'static str), usize> = HashMap::new();
    for (session, prompts) in &prompts {
        let Some(answers) = by_session.get(session) else {
            continue;
        };
        for (index, turn) in prompts.iter().enumerate() {
            let Some(choice) = turn.model.as_deref() else {
                continue;
            };
            let until = prompts.get(index + 1).map_or(i64::MAX, |next| next.at);
            // Only the prompt's first reply teaches which model the choice
            // runs: later ones may be sub-agents on other models, whose
            // spending the session keeps.
            let from = answers.partition_point(|reply| reply.at <= turn.at);
            if let Some(reply) = answers.get(from).filter(|reply| reply.at <= until)
                && let Some(family) = price::family(&reply.model)
            {
                *counts.entry((choice, family)).or_default() += 1;
            }
        }
    }
    let mut best: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for ((choice, family), count) in counts {
        let entry = best
            .entry(choice.to_owned())
            .or_insert_with(|| (family.to_owned(), 0));
        if count > entry.1 || (count == entry.1 && family < entry.0.as_str()) {
            *entry = (family.to_owned(), count);
        }
    }
    best.into_iter()
        .map(|(choice, (family, _))| (choice, family))
        .collect()
}

/// `model`'s weight in `fit`: its own when fitted, else the provider's.
fn weight(fit: &ProviderFit, model: &str) -> Option<f64> {
    let family = price::family(model);
    fit.models
        .iter()
        .find(|known| Some(known.family.as_str()) == family)
        .filter(|known| known.measured)
        .map(|known| known.per_dollar)
        .or(fit.per_dollar)
}

/// Words that name a vendor or a menu's wording rather than a model.
const GENERIC: &[&str] = &[
    "claude",
    "default",
    "model",
    "gpt",
    "gemini",
    "codex",
    "openai",
    "anthropic",
    "recommended",
    "latest",
    "preview",
    "new",
];

/// Whether a chat's choice `text`, such as `opus` or `Opus 5.5`, names the
/// priced `family`: one of its own words, such as `opus`, is the family's,
/// and so is every version number it gives. A version the family lacks,
/// as `gpt-6.1-sol` for `gpt-6.2-sol`, is another model, left unmatched
/// rather than priced as a neighbour.
fn names(text: &str, family: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let tokens = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|token| !token.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let own = tokens(family);
    let words = tokens(&lower);
    let numbers_match = words
        .iter()
        .filter(|word| word.chars().all(|c| c.is_ascii_digit()))
        .all(|number| own.contains(number));
    let named = words.iter().any(|word| {
        word.len() >= 3
            && word.chars().all(|c| c.is_ascii_alphabetic())
            && !GENERIC.contains(&word.as_str())
            && own.contains(word)
    });
    numbers_match && named
}

impl Factor {
    /// As the app shows it, such as `0.3×` or `~2.1×` while estimated.
    pub fn label(self) -> String {
        let mark = if self.measured { "" } else { "~" };
        let ratio = self.ratio;
        if ratio >= 10. {
            format!("{mark}{ratio:.0}×")
        } else if ratio >= 0.1 {
            format!("{mark}{ratio:.1}×")
        } else {
            format!("{mark}{ratio:.2}×")
        }
    }
}

impl Estimate {
    pub fn provider(&self, name: &str) -> Option<&ProviderFit> {
        self.providers.iter().find(|fit| fit.provider == name)
    }

    pub fn session(&self, session: &str) -> Option<&SessionSpend> {
        self.sessions.iter().find(|spend| spend.session == session)
    }

    /// The priced family a chat's model choice runs: learned from prompts,
    /// else the newest family whose name holds the choice's id or name.
    pub fn family(&self, id: &str, name: &str) -> Option<String> {
        if let Some(family) = self.choices.get(id) {
            return Some(family.clone());
        }
        if let Some(family) = price::family(id) {
            return Some(family.to_owned());
        }
        // Newest first in the price table; a family used here wins.
        let used = |family: &str| {
            self.providers
                .iter()
                .any(|fit| fit.models.iter().any(|model| model.family == family))
        };
        [id, name].into_iter().find_map(|text| {
            let candidates: Vec<&'static str> = price::families()
                .filter(|family| names(text, family))
                .collect();
            candidates
                .iter()
                .find(|family| used(family))
                .or_else(|| candidates.first())
                .map(|family| (*family).to_owned())
        })
    }

    /// One prompt's estimated cost at `family` and thinking level `effort`.
    pub fn turn(&self, family: &str, effort: Option<&str>) -> Option<TurnCost> {
        let name = provider(family)?;
        let fit = self.provider(name)?;
        let price = price::price(family)?;
        let (scale, scale_measured) = effort.map_or((1., true), |effort| {
            fit.efforts
                .iter()
                .find(|known| known.effort.eq_ignore_ascii_case(effort))
                .map_or((default_scale(effort), false), |known| {
                    (known.output_scale, known.measured)
                })
        });
        let mut reply = fit.reply;
        if reply.is_empty() {
            return None;
        }
        reply.output = (reply.output as f64 * scale).round() as i64;
        let dollars = price.cost(&reply, Speed::Standard).total() * fit.replies_per_turn;
        let model = fit.models.iter().find(|model| model.family == family);
        let weight = model
            .filter(|model| model.measured)
            .map(|model| model.per_dollar)
            .or(fit.per_dollar);
        Some(TurnCost {
            dollars,
            percent: weight.map(|weight| weight * dollars),
            measured: scale_measured && model.is_some_and(|model| model.measured),
        })
    }

    /// How much credit `to` uses for the same work as `from`, each a family
    /// and thinking level; `None` across providers, whose credit differs.
    pub fn factor(&self, from: (&str, Option<&str>), to: (&str, Option<&str>)) -> Option<Factor> {
        if provider(from.0) != provider(to.0) {
            return None;
        }
        let (a, b) = (self.turn(from.0, from.1)?, self.turn(to.0, to.1)?);
        let ratio = match (a.percent, b.percent) {
            (Some(a), Some(b)) if a > 0. => b / a,
            _ if a.dollars > 0. => b.dollars / a.dollars,
            _ => return None,
        };
        Some(Factor {
            ratio,
            measured: a.measured && b.measured,
        })
    }
}

#[cfg(test)]
mod tests;

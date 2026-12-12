//! A range of token usage folded into what the Usage screens show: totals,
//! a series by agent, and shares by agent, model, machine, and project,
//! with costs estimated by [`super::price`]. It is plain data, serialized
//! as is for the phone apps and the command line.

use super::{
    Speed, Tokens,
    price::{Cost, price},
    project,
};
use crate::habits::{MAX_POSTED, clip};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
/// The most heaviest sessions a summary lists.
pub const TOP_SESSIONS: usize = 8;
/// The most models, machines, or projects a summary lists.
pub const MAX_SHARES: usize = 24;

/// The span a summary covers, ending now.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Range {
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[default]
    #[serde(rename = "30d")]
    Month,
    #[serde(rename = "90d")]
    Quarter,
}

impl Range {
    pub const ALL: [Self; 4] = [Self::Day, Self::Week, Self::Month, Self::Quarter];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Day => "24h",
            Self::Week => "7d",
            Self::Month => "30d",
            Self::Quarter => "90d",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|range| range.as_str() == text)
    }

    fn buckets(self) -> i64 {
        match self {
            Self::Day => 24,
            Self::Week => 7,
            Self::Month => 30,
            Self::Quarter => 90,
        }
    }

    pub fn bucket(self) -> Bucket {
        match self {
            Self::Day => Bucket::Hour,
            _ => Bucket::Day,
        }
    }
}

/// How long one point of the series is.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Bucket {
    Hour,
    #[default]
    Day,
}

impl Bucket {
    pub fn millis(self) -> i64 {
        match self {
            Self::Hour => HOUR,
            Self::Day => DAY,
        }
    }
}

/// What to summarize. Times are Unix milliseconds; `offset` is the
/// viewer's offset from UTC in milliseconds, so days start at their
/// midnight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    pub range: Range,
    pub since: i64,
    pub until: i64,
    pub offset: i64,
    /// Only this machine's sessions, by host id.
    pub host: Option<String>,
}

impl Query {
    /// `range` up to `now`: whole hours or whole local days, the current
    /// one included.
    pub fn ending(range: Range, now: i64, offset: i64, host: Option<String>) -> Self {
        let step = range.bucket().millis();
        let start = (now + offset).div_euclid(step) * step - offset;
        Self {
            range,
            since: start - (range.buckets() - 1) * step,
            until: now,
            offset,
            host,
        }
    }

    /// The same span just before this one, ending as far into its last
    /// point as this one does, so the two cover equal lengths.
    pub fn previous(&self) -> Self {
        let span = self.range.buckets() * self.range.bucket().millis();
        Self {
            since: self.since - span,
            until: (self.until - span).min(self.since - 1),
            ..self.clone()
        }
    }

    pub(crate) fn bucket_of(&self, at: i64) -> i64 {
        let step = self.range.bucket().millis();
        (at + self.offset).div_euclid(step) * step - self.offset
    }
}

/// Totals of a span.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Totals {
    pub tokens: Tokens,
    pub processed: i64,
    pub cost: Cost,
    /// Cost of replies served in fast mode, and what that cost above
    /// standard speed.
    pub fast_cost: f64,
    pub fast_premium: f64,
    /// What cache reads saved over reading the same input fresh.
    pub cache_savings: f64,
    /// Tokens of models without a known price, left out of every cost.
    pub unpriced: i64,
    pub sessions: i64,
    /// Points of the series with any use.
    pub active: i64,
}

/// One agent's use within one point of the series.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct AgentPoint {
    pub agent: String,
    pub tokens: i64,
    pub cost: f64,
}

/// One point of the series, oldest first; empty points are kept.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Point {
    pub start: i64,
    pub agents: Vec<AgentPoint>,
}

/// One agent's, model's, machine's, or project's part of the span.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Share {
    pub key: String,
    pub label: String,
    /// The agent a model belongs to.
    pub agent: Option<String>,
    pub tokens: i64,
    pub cost: f64,
    /// Whether any of its tokens has a price; a share of only unpriced
    /// models has no cost to show.
    pub priced: bool,
}

/// A machine that has usage in the span, for choosing one.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default)]
pub struct Machine {
    pub id: String,
    pub label: String,
}

/// One of the span's heaviest sessions.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct TopSession {
    pub id: String,
    pub title: Option<String>,
    pub agent: String,
    pub host: String,
    pub project: Option<String>,
    pub started_at: Option<i64>,
    pub updated_at: Option<i64>,
    pub tokens: i64,
    pub cost: f64,
}

/// Everything the Usage screens draw for one span. Every field defaults,
/// so a phone can post one back for a card.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Summary {
    pub range: Range,
    pub since: i64,
    pub until: i64,
    pub bucket: Bucket,
    pub totals: Totals,
    /// The same span just before, for the change.
    pub previous: Totals,
    pub series: Vec<Point>,
    pub agents: Vec<Share>,
    pub models: Vec<Share>,
    pub hosts: Vec<Share>,
    pub projects: Vec<Share>,
    pub sessions: Vec<TopSession>,
    /// Every machine with usage in the span, whatever `host` chose.
    pub machines: Vec<Machine>,
}

impl Summary {
    /// The summary of a span without any usage: every point, all zero.
    pub fn empty(query: &Query) -> Self {
        fold(query, &[], Totals::default(), Vec::new())
    }

    /// The summary a phone posted back, bounded for drawing: at most
    /// [`MAX_POINTS`] points, else an error; lists cut to
    /// [`MAX_POSTED`] and labels to [`MAX_LABEL`](crate::habits::MAX_LABEL)
    /// characters.
    pub fn bounded(mut self) -> Result<Self, TooManyPoints> {
        if self.series.len() > MAX_POINTS {
            return Err(TooManyPoints);
        }
        for point in &mut self.series {
            point.agents.truncate(MAX_POSTED);
            for agent in &mut point.agents {
                clip(&mut agent.agent);
            }
        }
        for shares in [
            &mut self.agents,
            &mut self.models,
            &mut self.hosts,
            &mut self.projects,
        ] {
            shares.truncate(MAX_POSTED);
            for share in shares {
                clip(&mut share.key);
                clip(&mut share.label);
                if let Some(agent) = &mut share.agent {
                    clip(agent);
                }
            }
        }
        self.sessions.truncate(MAX_POSTED);
        for session in &mut self.sessions {
            for text in [&mut session.id, &mut session.agent, &mut session.host] {
                clip(text);
            }
            for text in [&mut session.title, &mut session.project]
                .into_iter()
                .flatten()
            {
                clip(text);
            }
        }
        self.machines.truncate(MAX_POSTED);
        for machine in &mut self.machines {
            clip(&mut machine.id);
            clip(&mut machine.label);
        }
        Ok(self)
    }
}

/// The most points a summary posted back for a card may hold.
pub const MAX_POINTS: usize = 400;

/// A summary posted back for a card holds more points than any range has.
#[derive(Debug, thiserror::Error)]
#[error("a summary holds at most {MAX_POINTS} points")]
pub struct TooManyPoints;

/// One session's usage of one model at one speed within a chart bucket.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub bucket: i64,
    pub host_id: String,
    pub id: String,
    pub title: Option<String>,
    pub agent: String,
    pub host: String,
    pub cwd: Option<String>,
    pub started_at: Option<i64>,
    pub updated_at: Option<i64>,
    pub model: String,
    pub speed: Speed,
    pub tokens: Tokens,
}

/// What one group of tokens costs: by type, the fast premium, the cache
/// savings, and whether it was priced at all.
struct Priced {
    cost: Cost,
    premium: f64,
    savings: f64,
    priced: bool,
}

fn priced(model: &str, speed: Speed, tokens: &Tokens) -> Priced {
    match price(model) {
        Some(price) => {
            let cost = price.cost(tokens, speed);
            let premium = match speed {
                Speed::Fast => cost.total() - price.cost(tokens, Speed::Standard).total(),
                Speed::Standard => 0.,
            };
            Priced {
                cost,
                premium,
                savings: price.cache_savings(tokens, speed),
                priced: true,
            }
        }
        None => Priced {
            cost: Cost::default(),
            premium: 0.,
            savings: 0.,
            priced: false,
        },
    }
}

#[derive(Default)]
struct Tally {
    label: String,
    agent: Option<String>,
    tokens: i64,
    cost: f64,
    priced: bool,
}

impl Tally {
    fn add(&mut self, tokens: i64, cost: f64, priced: bool) {
        self.tokens = self.tokens.saturating_add(tokens);
        self.cost += cost;
        self.priced |= priced && tokens > 0;
    }
}

fn shares(map: HashMap<String, Tally>, limit: usize) -> Vec<Share> {
    let mut shares: Vec<Share> = map
        .into_iter()
        .filter(|(_, tally)| tally.tokens > 0)
        .map(|(key, tally)| Share {
            label: if tally.label.is_empty() {
                key.clone()
            } else {
                tally.label
            },
            key,
            agent: tally.agent,
            tokens: tally.tokens,
            cost: tally.cost,
            priced: tally.priced,
        })
        .collect();
    shares.sort_by(|a, b| {
        b.cost
            .total_cmp(&a.cost)
            .then(b.tokens.cmp(&a.tokens))
            .then_with(|| a.key.cmp(&b.key))
    });
    shares.truncate(limit);
    shares
}

/// A session can span several buckets, models, and speeds.
pub(crate) fn totals(rows: &[Row]) -> Totals {
    let mut totals = Totals::default();
    let mut active = HashSet::new();
    let mut sessions = HashSet::new();
    for row in rows {
        let cost = priced(&row.model, row.speed, &row.tokens);
        sessions.insert(&row.id);
        totals.tokens.add(&row.tokens);
        totals.cost.add(&cost.cost);
        totals.cache_savings += cost.savings;
        if row.speed == Speed::Fast {
            totals.fast_cost += cost.cost.total();
            totals.fast_premium += cost.premium;
        }
        if !cost.priced {
            totals.unpriced = totals.unpriced.saturating_add(row.tokens.processed());
        }
        if !row.tokens.is_empty() {
            active.insert(row.bucket);
        }
    }
    totals.processed = totals.tokens.processed();
    totals.sessions = sessions.len() as i64;
    totals.active = active.len() as i64;
    totals
}

/// Folds what the store read into a summary.
pub(crate) fn fold(
    query: &Query,
    rows: &[Row],
    previous: Totals,
    machines: Vec<Machine>,
) -> Summary {
    let step = query.range.bucket().millis();
    let first = query.bucket_of(query.since);
    let mut series: Vec<Point> = (0..query.range.buckets())
        .map(|index| Point {
            start: first + index * step,
            agents: Vec::new(),
        })
        .collect();
    let mut agents: HashMap<String, Tally> = HashMap::new();
    let mut models: HashMap<String, Tally> = HashMap::new();
    let mut hosts: HashMap<String, Tally> = HashMap::new();
    let mut projects: HashMap<String, Tally> = HashMap::new();
    for row in rows {
        let cost = priced(&row.model, row.speed, &row.tokens);
        let (tokens, total) = (row.tokens.processed(), cost.cost.total());
        let index = (row.bucket - first).div_euclid(step);
        if let Some(point) = usize::try_from(index).ok().and_then(|i| series.get_mut(i)) {
            match point.agents.iter_mut().find(|a| a.agent == row.agent) {
                Some(entry) => {
                    entry.tokens = entry.tokens.saturating_add(tokens);
                    entry.cost += total;
                }
                None => point.agents.push(AgentPoint {
                    agent: row.agent.clone(),
                    tokens,
                    cost: total,
                }),
            }
        }
        agents
            .entry(row.agent.clone())
            .or_default()
            .add(tokens, total, cost.priced);
        let model = models.entry(row.model.clone()).or_default();
        model.agent.get_or_insert_with(|| row.agent.clone());
        model.add(tokens, total, cost.priced);
        let host = hosts.entry(row.host_id.clone()).or_default();
        host.label.clone_from(&row.host);
        host.add(tokens, total, cost.priced);
        let name = row.cwd.as_deref().map(project).unwrap_or_default();
        projects
            .entry(name)
            .or_default()
            .add(tokens, total, cost.priced);
    }
    Summary {
        range: query.range,
        since: query.since,
        until: query.until,
        bucket: query.range.bucket(),
        totals: totals(rows),
        previous,
        series,
        agents: shares(agents, MAX_SHARES),
        models: shares(models, MAX_SHARES),
        hosts: shares(hosts, MAX_SHARES),
        projects: shares(projects, MAX_SHARES),
        sessions: top_sessions(rows),
        machines,
    }
}

fn top_sessions(rows: &[Row]) -> Vec<TopSession> {
    let mut sessions: HashMap<&str, TopSession> = HashMap::new();
    for row in rows {
        let cost = priced(&row.model, row.speed, &row.tokens).cost.total();
        let entry = sessions.entry(&row.id).or_insert_with(|| TopSession {
            id: row.id.clone(),
            title: row.title.clone(),
            agent: row.agent.clone(),
            host: row.host.clone(),
            project: row.cwd.as_deref().map(project).filter(|p| !p.is_empty()),
            started_at: row.started_at,
            updated_at: row.updated_at,
            tokens: 0,
            cost: 0.,
        });
        entry.tokens = entry.tokens.saturating_add(row.tokens.processed());
        entry.cost += cost;
    }
    let mut sessions: Vec<TopSession> = sessions.into_values().collect();
    sessions.sort_by(|a, b| {
        b.cost
            .total_cmp(&a.cost)
            .then(b.tokens.cmp(&a.tokens))
            .then_with(|| a.id.cmp(&b.id))
    });
    sessions.truncate(TOP_SESSIONS);
    sessions
}

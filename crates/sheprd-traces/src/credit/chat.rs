//! Plan credit for one chat, as every client shows it: what a prompt costs
//! at the chat's model and thinking level, what the chat and the last hour
//! used, each other choice's factor, and a lighter or stronger model for
//! the draft. The desktop draws it from its own estimate; the phone API
//! sends it as JSON, so both apps show the same numbers.
//!
//! It takes the chat's settings as plain ids and names, so it needs no chat
//! protocol types.

mod need;

pub use super::estimate::PaceWindow;
use super::estimate::{Estimate, Factor, WindowPace, provider};
pub use need::{Need, need};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A select setting of the chat, such as its model or thinking level.
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub id: String,
    pub current: String,
    /// Each choice's id and name.
    pub choices: Vec<(String, String)>,
}

impl Setting {
    fn current_name(&self) -> &str {
        self.choices
            .iter()
            .find(|(id, _)| *id == self.current)
            .map_or(self.current.as_str(), |(_, name)| name.as_str())
    }
}

/// What the chat runs and says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chat {
    pub model: Option<Setting>,
    pub effort: Option<Setting>,
    /// The agent's session id (the index's `native_id`).
    pub session: Option<String>,
    /// Whether the agent waits for a prompt; suggestions wait for it.
    pub idle: bool,
}

/// A share of the 5-hour window, or API dollars while the plan is not
/// measured, ready to show.
pub fn amount(percent: Option<f64>, dollars: f64) -> String {
    match percent {
        Some(percent) if percent < 0.1 => "<0.1%".to_owned(),
        Some(percent) if percent < 10. => format!("{percent:.1}%"),
        Some(percent) => format!("{percent:.0}%"),
        None if dollars < 0.01 => "<$0.01".to_owned(),
        None => format!("${dollars:.2}"),
    }
}

/// How sure the numbers are.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    /// The plan and this model and thinking level were measured.
    Measured,
    /// The plan's average was measured; this model or level is estimated.
    Partly,
    /// API prices only, until the plan's usage was read enough times.
    Estimated,
}

/// What a chat used.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Spent {
    pub amount: String,
    /// At API prices, such as `$0.88`.
    pub dollars: String,
}

/// Another choice worth taking for the draft.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Suggestion {
    pub need: Need,
    /// The setting and choice to send to switch.
    pub option: String,
    pub choice: String,
    pub name: String,
    /// Such as `0.4×`, or `~0.4×` while estimated.
    pub factor: String,
}

/// How fast a plan's budget window (usually weekly) is being spent, ready to
/// show.
pub fn pace_rate(ratio: f64) -> String {
    if ratio < 0.1 {
        "<0.1×".to_owned()
    } else if ratio < 10. {
        format!("{ratio:.1}×")
    } else {
        format!("{ratio:.0}×")
    }
}

/// `47m`, `2h 53m`, `1d 4h`: the coarsest two units that still say when,
/// matching `sheprd_usage::model::countdown`.
pub fn countdown(seconds: i64) -> String {
    let minutes = u64::try_from(seconds.max(0)).unwrap_or(0).div_ceil(60);
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    match (days, hours) {
        (0, 0) => format!("{minutes}m"),
        (0, _) => format!("{hours}h {minutes}m"),
        _ => format!("{days}d {hours}h"),
    }
}

/// How fast the plan's budget window (usually weekly) is being used compared
/// to an even pace across it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Pace {
    /// Pace multiplier against an even spend across the window, such as
    /// `1.5×` or `0.6×`. Above `1×` means running out before reset.
    pub rate: String,
    /// Numeric multiplier (`1.5` for `1.5×`), so clients can judge whether
    /// the plan is ahead of pace without parsing `rate`.
    pub ratio: f64,
    /// Which window this pace measures (`weekly`, `monthly`, `daily`, or
    /// `session`).
    pub window: PaceWindow,
    /// Time until the window runs out at this pace (such as `1d 4h`), when
    /// ahead of pace and not yet spent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs_out: Option<String>,
    /// Time until the window resets (such as `3d 12h`).
    pub resets_in: String,
    /// Whether the window is already at 100% used.
    #[serde(default)]
    pub exhausted: bool,
}

fn pace_of(pace: WindowPace) -> Pace {
    let resets_in = countdown(pace.resets_in_s);
    let exhausted = pace.used >= 100.;
    let runs_out = (!exhausted)
        .then_some(pace.runs_out_s)
        .flatten()
        .map(countdown)
        .filter(|out| out != &resets_in);
    Pace {
        rate: pace_rate(pace.ratio),
        ratio: pace.ratio,
        window: pace.window,
        runs_out,
        resets_in,
        exhausted,
    }
}

/// Everything a client shows about one chat's plan credit.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ChatCredit {
    /// The priced family the chat's model runs, such as `claude-opus-5-5`.
    pub family: String,
    /// One prompt at the current model and thinking level.
    pub prompt: Option<String>,
    pub chat: Option<Spent>,
    pub hour: String,
    pub basis: Basis,
    /// Stretches between plan reads the fit used.
    pub spans: usize,
    /// Each other choice's factor against the current one, by setting id
    /// then choice id, such as `{"model": {"sonnet": "~0.4×"}}`.
    pub factors: BTreeMap<String, BTreeMap<String, String>>,
    pub suggestion: Option<Suggestion>,
    /// Pace against the plan's budget window (usually weekly), when a fresh
    /// read covers enough of the window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pace: Option<Pace>,
}

/// The family and thinking level `chat` runs now.
pub fn selection(chat: &Chat, estimate: &Estimate) -> Option<(String, Option<String>)> {
    let model = chat.model.as_ref()?;
    let family = estimate.family(&model.current, model.current_name())?;
    Some((
        family,
        chat.effort.as_ref().map(|effort| effort.current.clone()),
    ))
}

/// What `choice` of the model or thinking setting would use against the
/// chat's current choices; `None` for the current one or one that cannot
/// be told.
pub fn factor(
    chat: &Chat,
    estimate: &Estimate,
    model_setting: bool,
    choice: (&str, &str),
) -> Option<Factor> {
    let (family, effort) = selection(chat, estimate)?;
    let from = (family.as_str(), effort.as_deref());
    if model_setting {
        let other = estimate.family(choice.0, choice.1)?;
        if other == family {
            return None;
        }
        estimate.factor(from, (&other, effort.as_deref()))
    } else {
        if Some(choice.0) == effort.as_deref() {
            return None;
        }
        estimate.factor(from, (&family, Some(choice.0)))
    }
}

/// `chat`'s plan credit from `estimate`, with a suggestion for `draft`.
pub fn credit(chat: &Chat, estimate: &Estimate, draft: &str) -> Option<ChatCredit> {
    let (family, effort) = selection(chat, estimate)?;
    let fit = estimate.provider(provider(&family)?)?;
    let turn = estimate.turn(&family, effort.as_deref());
    let mut factors = BTreeMap::new();
    for (setting, is_model) in [(&chat.model, true), (&chat.effort, false)] {
        let Some(setting) = setting else {
            continue;
        };
        let labels: BTreeMap<String, String> = setting
            .choices
            .iter()
            .filter_map(|(id, name)| {
                let factor = factor(chat, estimate, is_model, (id, name))?;
                Some((id.clone(), factor.label()))
            })
            .collect();
        if !labels.is_empty() {
            factors.insert(setting.id.clone(), labels);
        }
    }
    Some(ChatCredit {
        prompt: turn.map(|turn| amount(turn.percent, turn.dollars)),
        chat: chat
            .session
            .as_deref()
            .and_then(|session| estimate.session(session))
            .map(|spend| Spent {
                amount: amount(spend.percent, spend.dollars),
                dollars: format!("${:.2}", spend.dollars),
            }),
        hour: amount(fit.last_hour, fit.last_hour_dollars),
        basis: match fit.per_dollar {
            Some(_) if turn.is_some_and(|turn| turn.measured) => Basis::Measured,
            Some(_) => Basis::Partly,
            None => Basis::Estimated,
        },
        spans: fit.spans,
        suggestion: suggestion(chat, estimate, draft),
        factors,
        family,
        pace: fit.pace.map(pace_of),
    })
}

/// A lighter model for a light draft, the smallest step down that saves
/// about half; a stronger one for deep work, the smallest step up.
pub fn suggestion(chat: &Chat, estimate: &Estimate, draft: &str) -> Option<Suggestion> {
    if !chat.idle {
        return None;
    }
    let need = need(draft)?;
    let model = chat.model.as_ref()?;
    let factors = model
        .choices
        .iter()
        .filter_map(|(id, name)| Some((id, name, factor(chat, estimate, true, (id, name))?)));
    let (choice, name, factor) = match need {
        Need::Light => factors
            .filter(|(_, _, factor)| factor.ratio <= 0.6)
            .max_by(|a, b| a.2.ratio.total_cmp(&b.2.ratio)),
        Need::Deep => factors
            .filter(|(_, _, factor)| factor.ratio >= 1.2)
            .min_by(|a, b| a.2.ratio.total_cmp(&b.2.ratio)),
    }?;
    Some(Suggestion {
        need,
        option: model.id.clone(),
        choice: choice.clone(),
        name: name.clone(),
        factor: factor.label(),
    })
}

#[cfg(test)]
mod tests;

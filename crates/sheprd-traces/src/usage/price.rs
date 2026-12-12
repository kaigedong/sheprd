//! Estimated cost of token usage at each provider's public API prices, in
//! US dollars. Plans do not bill this way; the estimate says what the same
//! work would cost on the API. A model this table does not know is
//! unpriced and left out of every cost, never guessed.
//!
//! Prices are per million tokens and matched by the longest model name
//! prefix, so dated or suffixed ids (`claude-sonnet-4-5-20250929`,
//! `gpt-5-codex`) find their family.

use super::{Speed, Tokens};
use serde::{Deserialize, Serialize};

/// One family's prices, US dollars per million tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write_5m: f64,
    pub cache_write_1h: f64,
    /// How much fast mode multiplies every price, where the model has it.
    pub fast: Option<f64>,
}

/// Cost by token type, US dollars.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Cost {
    pub input: f64,
    pub cache_write: f64,
    pub cache_read: f64,
    pub output: f64,
}

impl Cost {
    pub fn total(&self) -> f64 {
        self.input + self.cache_write + self.cache_read + self.output
    }

    pub fn add(&mut self, other: &Self) {
        self.input += other.input;
        self.cache_write += other.cache_write;
        self.cache_read += other.cache_read;
        self.output += other.output;
    }
}

const fn anthropic(input: f64, output: f64, cache_read: f64, fast: Option<f64>) -> Price {
    Price {
        input,
        output,
        cache_read,
        cache_write_5m: input * 1.25,
        cache_write_1h: input * 2.,
        fast,
    }
}

/// OpenAI and Google bill cache writes as plain input.
const fn plain(input: f64, output: f64, cache_read: f64) -> Price {
    Price {
        input,
        output,
        cache_read,
        cache_write_5m: input,
        cache_write_1h: input,
        fast: None,
    }
}

/// Longest prefix first is not required: [`price`] picks the longest match.
const PRICES: &[(&str, Price)] = &[
    ("claude-fable-5-2", anthropic(10., 50., 0.25, None)),
    ("claude-fable-5-1", anthropic(10., 50., 0.25, None)),
    ("claude-fable-5", anthropic(10., 50., 1., None)),
    ("claude-mythos-5-1", anthropic(10., 50., 0.25, None)),
    ("claude-mythos-5", anthropic(10., 50., 1., None)),
    ("claude-opus-5-5", anthropic(4., 20., 0.2, Some(2.))),
    ("claude-opus-5", anthropic(5., 25., 0.5, Some(2.))),
    ("claude-opus-4-8", anthropic(5., 25., 0.5, None)),
    ("claude-opus-4-7", anthropic(5., 25., 0.5, None)),
    ("claude-opus-4-6", anthropic(5., 25., 0.5, Some(6.))),
    ("claude-opus-4-5", anthropic(5., 25., 0.5, None)),
    ("claude-opus-4", anthropic(15., 75., 1.5, None)),
    ("claude-3-opus", anthropic(15., 75., 1.5, None)),
    ("claude-sonnet-5", anthropic(2., 10., 0.2, None)),
    ("claude-sonnet-4", anthropic(3., 15., 0.3, None)),
    ("claude-3-7-sonnet", anthropic(3., 15., 0.3, None)),
    ("claude-3-5-sonnet", anthropic(3., 15., 0.3, None)),
    ("claude-haiku-5-5", anthropic(0.1, 0.5, 0.01, None)),
    ("claude-haiku-4-5", anthropic(1., 5., 0.1, None)),
    ("claude-3-5-haiku", anthropic(0.8, 4., 0.08, None)),
    ("claude-3-haiku", anthropic(0.25, 1.25, 0.03, None)),
    ("gpt-6.2-astra", plain(8., 40., 0.4)),
    ("gpt-6.2-sol", plain(2., 10., 0.1)),
    ("gpt-6-astra", plain(10., 50., 1.)),
    ("gpt-6-sol", plain(2., 10., 0.2)),
    ("gpt-5-mini", plain(0.25, 2., 0.025)),
    ("gpt-5-nano", plain(0.05, 0.4, 0.005)),
    ("gpt-5", plain(1.25, 10., 0.125)),
    ("gpt-4.1", plain(2., 8., 0.5)),
    ("gpt-4o", plain(2.5, 10., 1.25)),
    ("o3", plain(2., 8., 0.5)),
    ("o4-mini", plain(1.1, 4.4, 0.275)),
    ("gemini-2.5-pro", plain(1.25, 10., 0.31)),
    ("gemini-2.5-flash", plain(0.3, 2.5, 0.075)),
];

/// The model's bare id: lowercase, without a provider or region prefix
/// such as `anthropic/` or `us.anthropic.`.
fn bare(model: &str) -> String {
    let model = model.trim().to_ascii_lowercase();
    let model = model.rsplit('/').next().unwrap_or_default();
    match model.find("claude-") {
        Some(start) => model[start..].to_owned(),
        None => model.to_owned(),
    }
}

/// The prices of `model`, if known.
pub fn price(model: &str) -> Option<Price> {
    priced(model).map(|(_, price)| price)
}

/// The priced family `model` belongs to, such as `claude-opus-5-5` for
/// `claude-opus-5-5-20261001`.
pub fn family(model: &str) -> Option<&'static str> {
    priced(model).map(|(family, _)| family)
}

/// Every priced family, newest of each line first as the table lists them.
pub fn families() -> impl Iterator<Item = &'static str> {
    PRICES.iter().map(|(family, _)| *family)
}

fn priced(model: &str) -> Option<(&'static str, Price)> {
    let model = bare(model);
    PRICES
        .iter()
        .filter(|(prefix, _)| {
            model.starts_with(prefix)
                && model[prefix.len()..]
                    .chars()
                    .next()
                    .is_none_or(|next| matches!(next, '-' | '@' | '.' | '_' | ':' | '['))
        })
        .max_by_key(|(prefix, _)| prefix.len())
        .map(|(family, price)| (*family, *price))
}

impl Price {
    fn scale(&self, speed: Speed) -> f64 {
        match speed {
            Speed::Fast => self.fast.unwrap_or(1.),
            Speed::Standard => 1.,
        }
    }

    /// What `tokens` cost at `speed`.
    pub fn cost(&self, tokens: &Tokens, speed: Speed) -> Cost {
        let m = self.scale(speed) / 1e6;
        Cost {
            input: tokens.input as f64 * self.input * m,
            cache_write: (tokens.cache_write_5m as f64 * self.cache_write_5m
                + tokens.cache_write_1h as f64 * self.cache_write_1h)
                * m,
            cache_read: tokens.cache_read as f64 * self.cache_read * m,
            output: tokens.output as f64 * self.output * m,
        }
    }

    /// What reading from the cache saved over reading the same input fresh.
    pub fn cache_savings(&self, tokens: &Tokens, speed: Speed) -> f64 {
        let m = self.scale(speed) / 1e6;
        tokens.cache_read as f64 * (self.input - self.cache_read).max(0.) * m
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::*;

    #[test]
    fn longest_prefix_finds_the_family() {
        assert_eq!(price("claude-opus-5-5").map(|p| p.input), Some(4.));
        assert_eq!(price("claude-opus-5").map(|p| p.input), Some(5.));
        assert_eq!(
            price("claude-opus-4-1-20250805").map(|p| p.input),
            Some(15.)
        );
        assert_eq!(
            price("claude-sonnet-4-5-20250929").map(|p| p.input),
            Some(3.)
        );
        assert_eq!(
            price("us.anthropic.claude-haiku-5-5").map(|p| p.input),
            Some(0.1)
        );
        assert_eq!(price("gpt-5-codex").map(|p| p.input), Some(1.25));
        assert_eq!(price("gpt-6.2-astra").map(|p| p.output), Some(40.));
        assert_eq!(price("gpt-6-solar"), None);
        assert_eq!(price("qwen3-coder"), None);
        assert_eq!(family("claude-opus-5-5-20261001"), Some("claude-opus-5-5"));
        assert_eq!(family("qwen3-coder"), None);
        assert!(families().any(|family| family == "claude-opus-5-5"));
    }

    #[test]
    fn fast_mode_multiplies_and_cache_types_are_priced_apart() {
        let price = price("claude-opus-5-5").expect("priced");
        let tokens = Tokens {
            input: 1_000_000,
            cache_write_5m: 1_000_000,
            cache_write_1h: 1_000_000,
            cache_read: 1_000_000,
            output: 1_000_000,
            reasoning: 0,
        };
        let standard = price.cost(&tokens, Speed::Standard);
        assert_eq!(standard.input, 4.);
        assert_eq!(standard.cache_write, 5. + 8.);
        assert!((standard.cache_read - 0.2).abs() < 1e-9);
        assert_eq!(standard.output, 20.);
        let fast = price.cost(&tokens, Speed::Fast);
        assert!((fast.total() - 2. * standard.total()).abs() < 1e-9);
        assert!((price.cache_savings(&tokens, Speed::Standard) - 3.8).abs() < 1e-9);
    }
}

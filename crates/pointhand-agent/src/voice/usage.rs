// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Voice usage meter: counters from the sidecar's "usage" events, a
//! user-editable price table (TOML; the defaults ship as a data file with the
//! date they were taken, no prices in code) and the monthly cap check.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The price table PointHand writes on first use; the user edits the copy.
pub const DEFAULT_PRICES: &str = include_str!("../../data/voice-prices.toml");

/// What one session used. The sidecar reports these as running totals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Counters {
    pub audio_in_secs: f64,
    pub audio_out_secs: f64,
    pub frames: u64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0)
        .unwrap_or(0.0)
}

fn int(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(Value::as_u64).unwrap_or(0)
}

impl Counters {
    pub fn from_event(v: &Value) -> Self {
        Self {
            audio_in_secs: num(v, "audio_in_secs"),
            audio_out_secs: num(v, "audio_out_secs"),
            frames: int(v, "frames"),
            prompt_tokens: int(v, "prompt_tokens"),
            completion_tokens: int(v, "completion_tokens"),
        }
    }

    /// What was added since prev. A sidecar restart starts its totals at
    /// zero again; then everything in self is new.
    pub fn since(&self, prev: &Self) -> Self {
        let restarted = self.audio_in_secs < prev.audio_in_secs
            || self.audio_out_secs < prev.audio_out_secs
            || self.frames < prev.frames
            || self.prompt_tokens < prev.prompt_tokens
            || self.completion_tokens < prev.completion_tokens;
        if restarted {
            return *self;
        }
        Self {
            audio_in_secs: self.audio_in_secs - prev.audio_in_secs,
            audio_out_secs: self.audio_out_secs - prev.audio_out_secs,
            frames: self.frames - prev.frames,
            prompt_tokens: self.prompt_tokens - prev.prompt_tokens,
            completion_tokens: self.completion_tokens - prev.completion_tokens,
        }
    }

    pub fn add(&mut self, other: &Self) {
        self.audio_in_secs += other.audio_in_secs;
        self.audio_out_secs += other.audio_out_secs;
        self.frames += other.frames;
        self.prompt_tokens += other.prompt_tokens;
        self.completion_tokens += other.completion_tokens;
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Prices {
    pub model: String,
    pub audio_in_per_minute: f64,
    pub audio_out_per_minute: f64,
    pub per_frame: f64,
    pub text_in_per_million: f64,
    pub text_out_per_million: f64,
    pub tokens_include_audio: bool,
}

impl Prices {
    fn check(&self, provider: &str) -> Result<(), String> {
        for (name, v) in [
            ("audio_in_per_minute", self.audio_in_per_minute),
            ("audio_out_per_minute", self.audio_out_per_minute),
            ("per_frame", self.per_frame),
            ("text_in_per_million", self.text_in_per_million),
            ("text_out_per_million", self.text_out_per_million),
        ] {
            if !v.is_finite() || v < 0.0 {
                return Err(format!("{provider}.{name} must be a number of 0 or more"));
            }
        }
        Ok(())
    }

    pub fn cost(&self, c: &Counters) -> f64 {
        let mut total = c.audio_in_secs / 60.0 * self.audio_in_per_minute
            + c.audio_out_secs / 60.0 * self.audio_out_per_minute
            + c.frames as f64 * self.per_frame;
        if !self.tokens_include_audio {
            total += c.prompt_tokens as f64 / 1e6 * self.text_in_per_million
                + c.completion_tokens as f64 / 1e6 * self.text_out_per_million;
        }
        total
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriceTable {
    /// The day the prices were taken (YYYY-MM-DD).
    pub taken: String,
    #[serde(default = "usd")]
    pub currency: String,
    #[serde(default)]
    pub providers: BTreeMap<String, Prices>,
}

fn usd() -> String {
    "USD".into()
}

impl PriceTable {
    pub fn parse(text: &str) -> Result<Self, String> {
        let t: Self = toml::from_str(text).map_err(|e| e.message().to_string())?;
        let ok_date = t.taken.len() == 10
            && t.taken.char_indices().all(|(i, ch)| {
                if i == 4 || i == 7 {
                    ch == '-'
                } else {
                    ch.is_ascii_digit()
                }
            });
        if !ok_date {
            return Err("taken must be a date like 2026-12-16".into());
        }
        let cur = t.currency.trim();
        if cur.is_empty() || cur.len() > 8 {
            return Err("currency must be a short code such as USD".into());
        }
        for (name, p) in &t.providers {
            p.check(name)?;
        }
        Ok(t)
    }

    pub fn defaults() -> Self {
        Self::parse(DEFAULT_PRICES).expect("the shipped price table parses")
    }

    /// The estimated cost, or None when the table has no prices for the
    /// provider.
    pub fn cost(&self, provider: &str, c: &Counters) -> Option<f64> {
        self.providers.get(provider).map(|p| p.cost(c))
    }
}

/// A monthly cap of 0 means no cap.
pub fn cap_reached(month_cost: f64, cap: f64) -> bool {
    cap > 0.0 && month_cost >= cap
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn shipped_table_parses_with_a_date_and_every_provider() {
        let t = PriceTable::defaults();
        assert_eq!(t.taken.len(), 10);
        assert_eq!(t.currency, "USD");
        for p in ["gemini_live", "openai_realtime", "local"] {
            assert!(t.providers.contains_key(p), "{p}");
        }
        let local = Counters {
            audio_in_secs: 600.0,
            frames: 100,
            ..Default::default()
        };
        assert_eq!(t.cost("local", &local), Some(0.0));
    }

    #[test]
    fn costs_add_audio_frames_and_tokens_unless_included() {
        let mut p = Prices {
            audio_in_per_minute: 0.01,
            audio_out_per_minute: 0.02,
            per_frame: 0.001,
            text_in_per_million: 1.0,
            text_out_per_million: 2.0,
            ..Default::default()
        };
        let c = Counters {
            audio_in_secs: 120.0,
            audio_out_secs: 60.0,
            frames: 10,
            prompt_tokens: 1_000_000,
            completion_tokens: 500_000,
        };
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(close(p.cost(&c), 0.02 + 0.02 + 0.01 + 1.0 + 1.0));
        p.tokens_include_audio = true;
        assert!(close(p.cost(&c), 0.05));
    }

    #[test]
    fn bad_tables_are_refused_with_a_reason() {
        assert!(PriceTable::parse("currency = \"USD\"").is_err());
        assert!(PriceTable::parse("taken = \"yesterday\"")
            .unwrap_err()
            .contains("date"));
        let neg = "taken = \"2026-01-01\"\n[providers.x]\nper_frame = -1\n";
        assert!(PriceTable::parse(neg).unwrap_err().contains("x.per_frame"));
        let typo = "taken = \"2026-01-01\"\n[providers.x]\nper_frames = 1\n";
        assert!(PriceTable::parse(typo).is_err());
        let ok = PriceTable::parse("taken = \"2026-01-01\"\n").unwrap();
        assert_eq!(ok.cost("gemini_live", &Counters::default()), None);
    }

    #[test]
    fn running_totals_become_deltas_and_survive_a_restart() {
        let a = Counters::from_event(
            &json!({ "audio_in_secs": 10.5, "frames": 3, "prompt_tokens": 100 }),
        );
        let b = Counters::from_event(
            &json!({ "audio_in_secs": 12.0, "frames": 5, "prompt_tokens": 150, "audio_out_secs": 4 }),
        );
        let d = b.since(&a);
        assert!((d.audio_in_secs - 1.5).abs() < 1e-9);
        assert_eq!((d.frames, d.prompt_tokens), (2, 50));
        assert_eq!(d.audio_out_secs, 4.0);
        let restarted = Counters::from_event(&json!({ "audio_in_secs": 1.0, "frames": 1 }));
        assert_eq!(restarted.since(&b), restarted);
        let junk = Counters::from_event(&json!({ "audio_in_secs": -5, "frames": "x" }));
        assert!(junk.is_empty());
        let mut sum = a;
        sum.add(&d);
        assert_eq!(sum.frames, 5);
    }

    #[test]
    fn cap_zero_is_off() {
        assert!(!cap_reached(100.0, 0.0));
        assert!(!cap_reached(4.99, 5.0));
        assert!(cap_reached(5.0, 5.0));
    }
}

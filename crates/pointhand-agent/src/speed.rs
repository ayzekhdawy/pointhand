// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Model speed (Settings → Agent → Speed): how much the task model sees and
//! thinks per step. Applied when a task starts. The model itself stays the
//! one the user picked.

use crate::provider::ProviderKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelSpeed {
    Fast,
    Balanced,
    Economy,
}

impl ModelSpeed {
    pub fn parse(s: &str) -> Self {
        match s {
            "fast" => Self::Fast,
            "economy" => Self::Economy,
            _ => Self::Balanced,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Balanced => "balanced",
            Self::Economy => "economy",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpeedProfile {
    /// Long edge of the screenshot sent each step.
    pub image_edge: u32,
    /// JPEG quality of that screenshot.
    pub jpeg_quality: u8,
    /// Reasoning effort for models that take one (OpenAI o-series, GPT-5).
    pub reasoning_effort: Option<&'static str>,
}

/// Models that accept reasoning_effort. Sending it to others is an error.
pub fn takes_reasoning_effort(kind: ProviderKind, model: &str) -> bool {
    let m = model.trim().to_ascii_lowercase();
    let m = m.rsplit('/').next().unwrap_or("");
    kind == ProviderKind::OpenAi
        && (m.starts_with("gpt-5")
            || (m.starts_with('o') && m.chars().nth(1).is_some_and(|c| c.is_ascii_digit())))
}

pub fn profile(kind: ProviderKind, model: &str, speed: ModelSpeed) -> SpeedProfile {
    // Local models read big images slowly on a laptop; keep them smaller.
    let local = kind == ProviderKind::Ollama;
    let (image_edge, jpeg_quality, effort) = match speed {
        ModelSpeed::Fast => (if local { 896 } else { 1024 }, 70, "low"),
        ModelSpeed::Balanced => (if local { 1024 } else { 1280 }, 80, "medium"),
        ModelSpeed::Economy => (if local { 768 } else { 960 }, 65, "low"),
    };
    SpeedProfile {
        image_edge,
        jpeg_quality,
        reasoning_effort: takes_reasoning_effort(kind, model).then_some(effort),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_round_trips_and_defaults_to_balanced() {
        for s in [ModelSpeed::Fast, ModelSpeed::Balanced, ModelSpeed::Economy] {
            assert_eq!(ModelSpeed::parse(s.as_str()), s);
        }
        assert_eq!(ModelSpeed::parse("warp"), ModelSpeed::Balanced);
    }

    #[test]
    fn mapping_per_provider() {
        let b = profile(
            ProviderKind::Anthropic,
            "claude-sonnet-4-5",
            ModelSpeed::Balanced,
        );
        assert_eq!((b.image_edge, b.reasoning_effort), (1280, None));
        let e = profile(
            ProviderKind::Anthropic,
            "claude-sonnet-4-5",
            ModelSpeed::Economy,
        );
        assert!(e.image_edge < b.image_edge && e.jpeg_quality < b.jpeg_quality);
        let f = profile(ProviderKind::OpenAi, "gpt-5-mini", ModelSpeed::Fast);
        assert_eq!(f.reasoning_effort, Some("low"));
        assert_eq!(
            profile(ProviderKind::OpenAi, "o4-mini", ModelSpeed::Balanced).reasoning_effort,
            Some("medium")
        );
        assert_eq!(
            profile(ProviderKind::OpenAi, "gpt-4o", ModelSpeed::Fast).reasoning_effort,
            None
        );
        assert_eq!(
            profile(ProviderKind::Ollama, "openai/gpt-5", ModelSpeed::Fast).reasoning_effort,
            None
        );
        let local = profile(ProviderKind::Ollama, "qwen2.5vl:7b", ModelSpeed::Balanced);
        assert!(local.image_edge < b.image_edge);
    }
}

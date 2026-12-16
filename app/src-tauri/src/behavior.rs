// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Settings → Agent → Speed and behaviour: model speed, mouse speed, custom
//! instructions and "Keep focus in PointHand". Read from config.toml
//! ([agent]) at start-up and after every change.

use std::sync::RwLock;

use pointhand_agent::provider::ProviderKind;
use pointhand_agent::speed::{self, ModelSpeed, SpeedProfile};
use serde::Serialize;

use crate::config::schema::AgentSection;

static CURRENT: RwLock<Option<AgentSection>> = RwLock::new(None);

/// Installs the [agent] settings: the pointer speed and background default
/// take effect at once; speed and instructions at the next task or voice
/// session.
pub fn apply(agent: &AgentSection) {
    #[cfg(target_os = "windows")]
    {
        pointhand_core::set_motion_speed(motion_speed(&agent.mouse_speed));
        pointhand_core::set_background_default(agent.keep_focus);
    }
    *CURRENT.write().unwrap() = Some(agent.clone());
}

pub fn current() -> AgentSection {
    CURRENT.read().unwrap().clone().unwrap_or_default()
}

#[cfg(target_os = "windows")]
pub fn motion_speed(s: &str) -> pointhand_core::MotionSpeed {
    match s {
        "instant" => pointhand_core::MotionSpeed::Instant,
        "followable" => pointhand_core::MotionSpeed::Followable,
        _ => pointhand_core::MotionSpeed::Fast,
    }
}

pub fn speed_profile(kind: ProviderKind, model: &str) -> SpeedProfile {
    speed::profile(kind, model, ModelSpeed::parse(&current().speed))
}

#[derive(Serialize)]
pub struct PromptPreview {
    pub worker: String,
    pub voice: String,
}

pub fn preview(agent: &AgentSection) -> PromptPreview {
    let worker = pointhand_agent::worker::WorkerConfig {
        instructions: agent.custom_instructions.clone(),
        keep_focus: agent.keep_focus,
        ..Default::default()
    }
    .system_prompt();
    let voice = pointhand_agent::prompt::with_user_instructions(
        pointhand_agent::voice::FRONT_PROMPT,
        &agent.custom_instructions,
    );
    PromptPreview { worker, voice }
}

/// The final system prompts with the saved settings, for the preview in
/// Settings.
#[tauri::command]
pub fn preview_system_prompts() -> PromptPreview {
    preview(&current())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_shows_instructions_in_both_lanes() {
        let agent = AgentSection {
            custom_instructions: "Always answer in Turkish.".into(),
            ..Default::default()
        };
        let p = preview(&agent);
        assert!(p.worker.ends_with("Always answer in Turkish."));
        assert!(p.voice.ends_with("Always answer in Turkish."));
        assert!(!p.worker.contains("background: true"));
    }

    #[test]
    fn speed_comes_from_the_saved_settings() {
        apply(&AgentSection {
            speed: "economy".into(),
            ..Default::default()
        });
        let p = speed_profile(ProviderKind::Anthropic, "claude");
        assert_eq!(p.image_edge, 960);
        apply(&AgentSection::default());
        assert_eq!(
            speed_profile(ProviderKind::Anthropic, "claude").image_edge,
            1280
        );
    }
}

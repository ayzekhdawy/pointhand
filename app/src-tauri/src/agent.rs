// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
//! Agent mode: the commands the chat UI already uses, now backed by the
//! coordinator in `crate::tasks`.
//!
//! Every run is a coordinator task. A worker works one step at a time over
//! the host's element table, checks every action against the safety policy
//! and waits on the user for anything risky (no "learning" auto-approve).
//! Coordinator events are mirrored to the old `pointhand://agent` stream so
//! the current indicator and confirmation card keep working.

use std::sync::{Arc, Mutex};

use pointhand_agent::confirm::AnswerSource;
use pointhand_agent::coordinator::board::TaskState;
use pointhand_agent::coordinator::CoordinatorEvent;
use serde::{Deserialize, Serialize};
use tauri::Emitter;

use crate::providers::{self, ProviderConfig};
use crate::tasks::TaskRuntime;

// ─── Status types ───────────────────────────────────────────────────────────────

/// Current status of the agent.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    Idle,
    Capturing,
    Analyzing,
    Executing,
    WaitingConfirmation,
    Done,
    Error,
}

/// An event emitted to the frontend on `pointhand://agent`.
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum AgentEvent {
    StatusChanged(AgentStatus),
    ActionExecuted {
        action: String,
        result: String,
    },
    Reasoning(String),
    ScreenshotTaken(String),
    ConfirmationRequired {
        action_id: String,
        action: String,
        description: String,
        /// The window and element the action will touch, when known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<pointhand_agent::confirm::ConfirmTarget>,
    },
    Error(String),
    Done {
        summary: String,
    },
}

/// The agent's last status and the provider the user picked. API keys are
/// not kept here: they live in Credential Manager (`crate::keys`).
pub struct AgentState {
    status: Mutex<AgentStatus>,
    provider_config: Mutex<Option<ProviderConfig>>,
}

impl Default for AgentState {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentState {
    pub fn new() -> Self {
        Self {
            status: Mutex::new(AgentStatus::Idle),
            provider_config: Mutex::new(None),
        }
    }

    pub fn get_status(&self) -> AgentStatus {
        self.status.lock().unwrap().clone()
    }

    fn set_status(&self, status: AgentStatus) {
        *self.status.lock().unwrap() = status;
    }

    pub fn set_provider_config(&self, config: ProviderConfig) {
        *self.provider_config.lock().unwrap() = Some(config);
    }

    pub fn get_provider_config(&self) -> Option<ProviderConfig> {
        self.provider_config.lock().unwrap().clone()
    }
}

/// The old agent event for a coordinator event, when there is one.
pub fn agent_event_for(event: &CoordinatorEvent) -> Option<AgentEvent> {
    Some(match event {
        CoordinatorEvent::TaskStateChanged { state, .. } => {
            AgentEvent::StatusChanged(match state {
                TaskState::Queued | TaskState::Paused => AgentStatus::Analyzing,
                TaskState::Running => AgentStatus::Executing,
                TaskState::WaitingUser => AgentStatus::WaitingConfirmation,
                TaskState::Done => AgentStatus::Done,
                TaskState::Failed | TaskState::Cancelled => AgentStatus::Error,
            })
        }
        CoordinatorEvent::ConfirmationRequested {
            id,
            action,
            reason,
            target,
            ..
        } => AgentEvent::ConfirmationRequired {
            action_id: id.to_string(),
            action: action.clone(),
            description: reason.clone(),
            target: target.clone(),
        },
        CoordinatorEvent::Report { text, .. } => AgentEvent::Reasoning(text.clone()),
        CoordinatorEvent::Question { question, .. } => AgentEvent::Reasoning(question.clone()),
        CoordinatorEvent::TaskFinished {
            success: true,
            summary,
            ..
        } => AgentEvent::Done {
            summary: summary.clone(),
        },
        CoordinatorEvent::TaskFinished { summary, .. } => AgentEvent::Error(summary.clone()),
        CoordinatorEvent::ConfirmationResolved { .. } | CoordinatorEvent::UserTakeover { .. } => {
            return None
        }
    })
}

/// Mirrors one coordinator event to the agent stream and the status.
pub fn forward(app_handle: &tauri::AppHandle, state: &AgentState, event: &CoordinatorEvent) {
    if let Some(ev) = agent_event_for(event) {
        if let AgentEvent::StatusChanged(s) = &ev {
            state.set_status(s.clone());
        }
        let _ = app_handle.emit("pointhand://agent", ev);
    }
}

/// Keeps PointHand's own windows out of screenshots while any task runs.
pub fn set_capture_excluded(app_handle: &tauri::AppHandle, excluded: bool) {
    use tauri::Manager;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };
    let affinity = if excluded {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    let handles = app_handle
        .webview_windows()
        .values()
        .filter_map(|w| w.hwnd().ok().map(|h| h.0 as isize))
        .collect::<Vec<_>>();
    for_each_window(handles, |hwnd| {
        // SAFETY: the handle belongs to a live Tauri window of this process.
        let _ = unsafe { SetWindowDisplayAffinity(HWND(hwnd as _), affinity) };
    });
}

/// Runs apply for every one of PointHand's top-level windows; returns how
/// many it touched. Kept separate so a test can check none is skipped.
pub fn for_each_window(
    handles: impl IntoIterator<Item = isize>,
    mut apply: impl FnMut(isize),
) -> usize {
    let mut n = 0;
    for h in handles {
        apply(h);
        n += 1;
    }
    n
}

pub(crate) fn parse_provider(provider: &str) -> Result<providers::Provider, String> {
    match provider.to_lowercase().as_str() {
        "ollama" => Ok(providers::Provider::Ollama),
        "openai" => Ok(providers::Provider::OpenAI),
        "anthropic" => Ok(providers::Provider::Anthropic),
        _ => Err(format!("Unknown provider: {}", provider)),
    }
}

/// The provider for a run: the one picked in Settings, or local Ollama with
/// the chat model.
fn run_config(state: &AgentState, model: String, ollama_url: String) -> ProviderConfig {
    state.get_provider_config().unwrap_or(ProviderConfig {
        provider: providers::Provider::Ollama,
        model,
        base_url: ollama_url,
        api_key: String::new(),
    })
}

// ─── Tauri commands ──────────────────────────────────────────────────────────────

/// Starts a run (the "/do" command and agent intent). Returns at once; the
/// work happens in a coordinator task.
#[tauri::command]
pub async fn start_agent_mode(
    state: tauri::State<'_, Arc<AgentState>>,
    runtime: tauri::State<'_, Arc<TaskRuntime>>,
    task: String,
    model: String,
    ollama_url: String,
) -> Result<(), String> {
    let config = run_config(&state, model, ollama_url);
    runtime.delegate(&task, config)?;
    Ok(())
}

#[tauri::command]
pub fn stop_agent_mode(runtime: tauri::State<'_, Arc<TaskRuntime>>) -> Result<(), String> {
    runtime.stop_all();
    Ok(())
}

#[tauri::command]
pub fn get_agent_status(state: tauri::State<'_, Arc<AgentState>>) -> Result<AgentStatus, String> {
    Ok(state.get_status())
}

fn answer(runtime: &TaskRuntime, action_id: &str, approve: bool) -> Result<String, String> {
    let id: u64 = action_id
        .parse()
        .map_err(|_| "No pending action with that ID".to_string())?;
    if runtime
        .coordinator
        .answer_confirmation(id, AnswerSource::Click { approve })
    {
        Ok(if approve { "Confirmed" } else { "Rejected" }.to_string())
    } else {
        Err("No pending action with that ID".to_string())
    }
}

/// Approve a pending action (a click on the card).
#[tauri::command]
pub fn confirm_agent_action(
    runtime: tauri::State<'_, Arc<TaskRuntime>>,
    action_id: String,
) -> Result<String, String> {
    answer(&runtime, &action_id, true)
}

/// Reject a pending action.
#[tauri::command]
pub fn reject_agent_action(
    runtime: tauri::State<'_, Arc<TaskRuntime>>,
    action_id: String,
) -> Result<String, String> {
    answer(&runtime, &action_id, false)
}

/// Set the provider for agent runs. A non-empty `api_key` is stored in
/// Credential Manager; the key itself is never kept in memory state.
#[tauri::command]
pub fn set_agent_provider(
    state: tauri::State<'_, Arc<AgentState>>,
    provider: String,
    model: String,
    base_url: String,
    api_key: String,
) -> Result<(), String> {
    let kind = parse_provider(&provider)?;
    if !api_key.trim().is_empty() && kind != providers::Provider::Ollama {
        crate::keys::set(crate::keys::store().as_ref(), &provider, &api_key)?;
    }
    state.set_provider_config(ProviderConfig {
        provider: kind,
        model,
        base_url,
        api_key: String::new(),
    });
    Ok(())
}

/// The provider for agent runs; `has_api_key` reads Credential Manager.
#[tauri::command]
pub fn get_agent_provider(
    state: tauri::State<'_, Arc<AgentState>>,
) -> Result<serde_json::Value, String> {
    match state.get_provider_config() {
        Some(config) => {
            let name = serde_json::to_value(&config.provider)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default();
            Ok(serde_json::json!({
                "provider": config.provider,
                "model": config.model,
                "base_url": config.base_url,
                "has_api_key": crate::keys::has(crate::keys::store().as_ref(), &name),
            }))
        }
        None => Ok(serde_json::json!({
            "provider": null,
            "model": null,
            "base_url": null,
            "has_api_key": false,
        })),
    }
}

// ─── Tests ───────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_status_serialization() {
        let status = AgentStatus::Capturing;
        let json = serde_json::to_string(&status).unwrap();
        assert_eq!(json, "\"capturing\"");
    }

    #[test]
    fn agent_status_roundtrip() {
        let statuses = vec![
            AgentStatus::Idle,
            AgentStatus::Capturing,
            AgentStatus::Analyzing,
            AgentStatus::Executing,
            AgentStatus::WaitingConfirmation,
            AgentStatus::Done,
            AgentStatus::Error,
        ];
        for s in statuses {
            let json = serde_json::to_string(&s).unwrap();
            let deserialized: AgentStatus = serde_json::from_str(&json).unwrap();
            assert_eq!(s, deserialized);
        }
    }

    #[test]
    fn agent_event_serialization() {
        let event = AgentEvent::StatusChanged(AgentStatus::Executing);
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains("status_changed"));

        let event = AgentEvent::ActionExecuted {
            action: "Click".to_string(),
            result: "ok".to_string(),
        };
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains("action_executed"));

        let event = AgentEvent::Done {
            summary: "done".to_string(),
        };
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains("done"));

        let event = AgentEvent::ConfirmationRequired {
            action_id: "abc".to_string(),
            action: "Click".to_string(),
            description: "Click at (100, 200)".to_string(),
            target: None,
        };
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains("confirmation_required"));
    }

    #[test]
    fn capture_exclusion_reaches_every_window() {
        let mut seen = Vec::new();
        let n = for_each_window([11isize, 22, 33], |h| seen.push(h));
        assert_eq!(n, 3);
        assert_eq!(seen, vec![11, 22, 33]);
    }

    #[test]
    fn agent_state_new_is_idle() {
        let state = AgentState::new();
        assert_eq!(state.get_status(), AgentStatus::Idle);
    }

    #[test]
    fn agent_state_set_status() {
        let state = AgentState::new();
        state.set_status(AgentStatus::Executing);
        assert_eq!(state.get_status(), AgentStatus::Executing);
    }

    #[test]
    fn coordinator_events_map_to_agent_events() {
        let ev = agent_event_for(&CoordinatorEvent::ConfirmationRequested {
            id: 7,
            task_id: 1,
            action: "click on \"Send\"".into(),
            reason: "sends a message".into(),
            target: Some(pointhand_agent::confirm::ConfirmTarget {
                element: Some("Send".into()),
                ..Default::default()
            }),
        });
        match ev {
            Some(AgentEvent::ConfirmationRequired {
                action_id, target, ..
            }) => {
                assert_eq!(action_id, "7");
                assert_eq!(target.and_then(|t| t.element).as_deref(), Some("Send"));
            }
            other => panic!("{other:?}"),
        }
        let ev = agent_event_for(&CoordinatorEvent::TaskStateChanged {
            task_id: 1,
            state: TaskState::WaitingUser,
        });
        assert!(matches!(
            ev,
            Some(AgentEvent::StatusChanged(AgentStatus::WaitingConfirmation))
        ));
        let ev = agent_event_for(&CoordinatorEvent::TaskFinished {
            task_id: 1,
            success: false,
            summary: "stopped".into(),
        });
        assert!(matches!(ev, Some(AgentEvent::Error(_))));
        assert!(agent_event_for(&CoordinatorEvent::ConfirmationResolved {
            id: 7,
            approved: true
        })
        .is_none());
    }

    #[test]
    fn run_config_defaults_to_local_model() {
        let state = AgentState::new();
        let c = run_config(&state, "llava".into(), "http://127.0.0.1:11434".into());
        assert_eq!(c.provider, providers::Provider::Ollama);
        assert_eq!(c.model, "llava");
        assert!(parse_provider("nope").is_err());
    }

    #[test]
    fn agent_provider_config() {
        let state = AgentState::new();
        assert!(state.get_provider_config().is_none());

        let config = ProviderConfig {
            provider: providers::Provider::OpenAI,
            model: "gpt-4o".to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            api_key: String::new(),
        };
        state.set_provider_config(config);
        let retrieved = state.get_provider_config().unwrap();
        assert_eq!(retrieved.model, "gpt-4o");
        assert_eq!(run_config(&state, "x".into(), "y".into()).model, "gpt-4o");
    }
}

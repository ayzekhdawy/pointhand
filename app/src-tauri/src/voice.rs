// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Settings → Voice and the realtime voice session.
//!
//! PointHand starts the voice sidecar (voice/), serves it on 127.0.0.1 and
//! runs every tool call it forwards through the same policy, confirmation
//! cards and executor as typed requests (pointhand_agent::voice). The API
//! key is read from Credential Manager and passed in memory in the config
//! message. Before the first session the user sees which provider is used
//! and what is sent.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use pointhand_agent::confirm::Verdict;
use pointhand_agent::coordinator::memory::SharedMemory;
use pointhand_agent::coordinator::Coordinator;
use pointhand_agent::policy::ActionContext;
use pointhand_agent::voice::front::BoxFut;
use pointhand_agent::voice::{
    front_tools, FrontAgent, FrontHost, Launch, PipecatBridge, ProcessSpawner, RestartPolicy,
    Supervisor, VoiceEvent, VoiceState, FRONT_PROMPT,
};
use pointhand_agent::worker::Executor;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};
use tokio_util::sync::CancellationToken;

use crate::tasks::{HostExecutor, TaskRuntime};

pub const VOICE_EVENT: &str = "pointhand://voice";
pub const TRANSCRIPT_EVENT: &str = "pointhand://voice-transcript";
const KEY: &str = "voice.settings";
/// Bump when the disclosure text changes so the user sees it again.
pub const DISCLOSURE_VERSION: u32 = 1;

/// Voice providers: settings id, Credential Manager provider, display name.
pub const PROVIDERS: &[(&str, &str, &str)] = &[
    ("gemini_live", "google", "Gemini Live"),
    ("openai_realtime", "openai", "OpenAI Realtime"),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceSettings {
    pub provider: String,
    /// Screen frames per second sent to the provider (0.2–2, default 1).
    pub max_fps: f64,
    pub input_device: Option<u32>,
    pub output_device: Option<u32>,
    /// The disclosure version the user accepted (0 = never).
    pub disclosure_version: u32,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            provider: "gemini_live".into(),
            max_fps: 1.0,
            input_device: None,
            output_device: None,
            disclosure_version: 0,
        }
    }
}

impl VoiceSettings {
    pub fn normalized(mut self) -> Self {
        if !PROVIDERS.iter().any(|(id, ..)| *id == self.provider) {
            self.provider = Self::default().provider;
        }
        if !self.max_fps.is_finite() {
            self.max_fps = 1.0;
        }
        self.max_fps = self.max_fps.clamp(0.2, 2.0);
        self
    }

    pub fn parse(text: Option<&str>) -> Self {
        text.and_then(|t| serde_json::from_str::<Self>(t).ok())
            .unwrap_or_default()
            .normalized()
    }

    pub fn disclosed(&self) -> bool {
        self.disclosure_version >= DISCLOSURE_VERSION
    }
}

pub fn key_provider(provider: &str) -> Option<&'static str> {
    PROVIDERS
        .iter()
        .find(|(id, ..)| *id == provider)
        .map(|(_, key, _)| *key)
}

struct Session {
    bridge: PipecatBridge,
    supervisor: Supervisor,
    forwarder: tauri::async_runtime::JoinHandle<()>,
}

static DB: OnceLock<Mutex<Connection>> = OnceLock::new();
static APP: OnceLock<AppHandle> = OnceLock::new();
static SESSION: Mutex<Option<Session>> = Mutex::new(None);

pub fn init(conn: Connection, app: AppHandle) {
    let _ = DB.set(Mutex::new(conn));
    let _ = APP.set(app);
}

fn load() -> VoiceSettings {
    let stored = DB.get().and_then(|db| {
        let conn = db.lock().ok()?;
        crate::database::get_config(&conn, KEY).ok().flatten()
    });
    VoiceSettings::parse(stored.as_deref())
}

fn save(settings: &VoiceSettings) -> Result<(), String> {
    let db = DB.get().ok_or("settings are not open")?;
    let conn = db.lock().map_err(|_| "settings are busy")?;
    let json = serde_json::to_string(settings).map_err(|e| e.to_string())?;
    crate::database::set_config(&conn, KEY, &json).map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct VoiceStatus {
    pub state: VoiceState,
    pub provider: String,
    pub provider_name: String,
    pub disclosed: bool,
    pub has_key: bool,
    pub installed: bool,
}

fn status_now() -> VoiceStatus {
    let s = load();
    let state = SESSION
        .lock()
        .unwrap()
        .as_ref()
        .map(|x| x.bridge.state().borrow().clone())
        .unwrap_or(VoiceState::Off);
    VoiceStatus {
        state,
        provider_name: PROVIDERS
            .iter()
            .find(|(id, ..)| *id == s.provider)
            .map(|(.., n)| n.to_string())
            .unwrap_or_default(),
        has_key: key_provider(&s.provider)
            .map(|k| crate::keys::has(crate::keys::store().as_ref(), k))
            .unwrap_or(false),
        disclosed: s.disclosed(),
        installed: APP.get().and_then(launch).is_some(),
        provider: s.provider,
    }
}

#[tauri::command]
pub fn get_voice_settings() -> VoiceSettings {
    load()
}

/// Saves the provider, frame rate and devices. The disclosure answer is
/// kept; only voice_ack_disclosure changes it.
#[tauri::command]
pub fn set_voice_settings(settings: VoiceSettings) -> Result<VoiceSettings, String> {
    let old = load();
    let mut new = settings.normalized();
    new.disclosure_version = if new.provider == old.provider {
        old.disclosure_version
    } else {
        0
    };
    save(&new)?;
    Ok(new)
}

#[tauri::command]
pub fn voice_ack_disclosure() -> Result<(), String> {
    let mut s = load();
    s.disclosure_version = DISCLOSURE_VERSION;
    save(&s)
}

#[tauri::command]
pub fn voice_status() -> VoiceStatus {
    status_now()
}

/// How to start the sidecar: the bundled Python (installer), or uv in a
/// development checkout. None when neither is present.
fn launch(app: &AppHandle) -> Option<Launch> {
    if let Ok(res) = app.path().resource_dir() {
        let python = res.join("voice").join("python").join("python.exe");
        if python.is_file() {
            return Some(Launch {
                program: python,
                args: vec!["-I".into(), "-m".into(), "pointhand_voice".into()],
                cwd: Some(res.join("voice")),
            });
        }
    }
    dev_checkout().map(|dir| Launch {
        program: PathBuf::from("uv"),
        args: vec![
            "run".into(),
            "--locked".into(),
            "--extra".into(),
            "local".into(),
            "pointhand-voice".into(),
        ],
        cwd: Some(dir),
    })
}

/// voice/ next to the executable or a parent folder (cargo tauri dev).
fn dev_checkout() -> Option<PathBuf> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .map(|p| p.join("voice"))
        .find(|p| p.join("pyproject.toml").is_file() && p.join("uv.lock").is_file())
}

struct VoiceHost {
    exec: Arc<HostExecutor>,
    coordinator: Coordinator,
    runtime: Arc<TaskRuntime>,
    agent: Arc<crate::agent::AgentState>,
    memory: Option<SharedMemory>,
    cancel: CancellationToken,
}

impl FrontHost for VoiceHost {
    fn context(&self, _tool: String, args: Value) -> BoxFut<ActionContext> {
        let exec = self.exec.clone();
        Box::pin(async move {
            let ctx = crate::tasks::voice_context(&args).await;
            exec.note_context(ctx.clone());
            ctx
        })
    }

    fn execute(&self, tool: String, args: Value) -> BoxFut<Result<Value, String>> {
        let exec = self.exec.clone();
        Box::pin(async move { exec.execute(&tool, &args).await.map(Value::String) })
    }

    fn confirm(&self, tool: String, args: Value, reason: String) -> BoxFut<bool> {
        let coordinator = self.coordinator.clone();
        let cancel = self.cancel.child_token();
        Box::pin(async move {
            let action = crate::action_log::describe(&tool, &args, None).text;
            coordinator
                .confirm_front(&action, &reason, None, cancel)
                .await
                == Verdict::Approved
        })
    }

    fn remember(&self, text: &str) -> u64 {
        self.memory.as_ref().map(|m| m.remember(text)).unwrap_or(0)
    }

    fn delegate(&self, goal: &str, _title: Option<&str>) -> Result<u64, String> {
        let config = self.agent.get_provider_config().unwrap_or_default();
        self.runtime.delegate(goal, config)
    }
}

fn session_config(settings: &VoiceSettings, api_key: String) -> Value {
    let tools: Vec<Value> = front_tools(pointhand_agent::tools::shell_available())
        .into_iter()
        .map(|t| json!({ "name": t.name, "description": t.description, "parameters": t.input_schema }))
        .collect();
    json!({
        "provider": settings.provider,
        "api_key": api_key,
        "system_prompt": FRONT_PROMPT,
        "tools": tools,
        "max_fps": settings.max_fps,
        "input_device": settings.input_device,
        "output_device": settings.output_device,
    })
}

fn emit_state(app: &AppHandle, state: &VoiceState) {
    let _ = app.emit(VOICE_EVENT, state);
}

#[tauri::command]
pub async fn voice_start(
    app: AppHandle,
    runtime: tauri::State<'_, Arc<TaskRuntime>>,
    agent: tauri::State<'_, Arc<crate::agent::AgentState>>,
) -> Result<(), String> {
    if SESSION.lock().unwrap().is_some() {
        return Ok(());
    }
    let settings = load();
    if !settings.disclosed() {
        return Err("disclosure".into());
    }
    let key_name = key_provider(&settings.provider).ok_or("unknown voice provider")?;
    let api_key = crate::keys::get(crate::keys::store().as_ref(), key_name).ok_or("no_key")?;
    let launch = launch(&app).ok_or("not_installed")?;
    let runtime = runtime.inner().clone();
    let cancel = CancellationToken::new();
    let memory = app
        .path()
        .app_data_dir()
        .ok()
        .map(|d| SharedMemory::new(&d.join("memory")));
    let host = Arc::new(VoiceHost {
        exec: Arc::new(HostExecutor::default()),
        coordinator: runtime.coordinator.clone(),
        runtime: runtime.clone(),
        agent: agent.inner().clone(),
        memory,
        cancel: cancel.clone(),
    });
    let front = Arc::new(FrontAgent::new(
        host,
        runtime.coordinator.clone(),
        pointhand_agent::tools::shell_available(),
    ));
    let bridge = PipecatBridge::bind(front, session_config(&settings, api_key))
        .await
        .map_err(|e| e.to_string())?;
    let supervisor = Supervisor::start(
        Arc::new(ProcessSpawner { launch }),
        bridge.clone(),
        RestartPolicy::default(),
    );
    let forwarder = {
        let app = app.clone();
        let mut events = bridge.subscribe();
        let mut state = bridge.state();
        tauri::async_runtime::spawn(async move {
            emit_state(&app, &state.borrow().clone());
            loop {
                tokio::select! {
                    changed = state.changed() => {
                        if changed.is_err() { break; }
                        let s = state.borrow().clone();
                        emit_state(&app, &s);
                    }
                    ev = events.recv() => match ev {
                        // Transcripts go to the UI only; they are never logged.
                        Ok(VoiceEvent::TranscriptPartial(text)) => {
                            let _ = app.emit(TRANSCRIPT_EVENT, json!({ "text": text, "final": false }));
                        }
                        Ok(VoiceEvent::TranscriptFinal(text)) => {
                            let _ = app.emit(TRANSCRIPT_EVENT, json!({ "text": text, "final": true }));
                        }
                        Ok(_) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(_) => break,
                    }
                }
            }
            cancel.cancel();
        })
    };
    *SESSION.lock().unwrap() = Some(Session {
        bridge,
        supervisor,
        forwarder,
    });
    Ok(())
}

#[tauri::command]
pub fn voice_stop() {
    if let Some(s) = SESSION.lock().unwrap().take() {
        s.supervisor.stop();
        s.bridge.shutdown();
        s.forwarder.abort();
        if let Some(app) = APP.get() {
            emit_state(app, &VoiceState::Off);
        }
    }
}

#[tauri::command]
pub fn voice_mute(on: bool) -> bool {
    SESSION
        .lock()
        .unwrap()
        .as_ref()
        .map(|s| s.bridge.mute(on))
        .unwrap_or(false)
}

/// A voice session is on (the live screen may stream for it).
pub fn active() -> bool {
    SESSION.lock().unwrap().is_some()
}

/// A live-screen frame for the voice provider (in memory only).
pub fn forward_frame(jpeg: &[u8], width: u32, height: u32) {
    if let Some(s) = SESSION.lock().unwrap().as_ref() {
        s.bridge.send_frame(jpeg, width, height);
    }
}

/// Stop / double Escape: cut the voice right away (the session stays on).
pub fn stop_speaking() {
    if let Some(s) = SESSION.lock().unwrap().as_ref() {
        s.bridge.stop_speaking();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_parse_with_defaults_and_limits() {
        assert_eq!(VoiceSettings::parse(None), VoiceSettings::default());
        assert_eq!(
            VoiceSettings::parse(Some("not json")),
            VoiceSettings::default()
        );
        let s = VoiceSettings::parse(Some(r#"{"provider":"nope","max_fps":9}"#));
        assert_eq!(s.provider, "gemini_live");
        assert_eq!(s.max_fps, 2.0);
        let s = VoiceSettings::parse(Some(r#"{"provider":"openai_realtime","max_fps":0.01}"#));
        assert_eq!((s.provider.as_str(), s.max_fps), ("openai_realtime", 0.2));
        assert!(!s.disclosed());
    }

    #[test]
    fn providers_map_to_key_names() {
        assert_eq!(key_provider("gemini_live"), Some("google"));
        assert_eq!(key_provider("openai_realtime"), Some("openai"));
        assert_eq!(key_provider("x"), None);
        for (_, key, _) in PROVIDERS {
            assert!(crate::keys::secret_name(key).is_ok(), "{key}");
        }
    }

    #[test]
    fn session_config_carries_prompt_tools_and_rate() {
        let s = VoiceSettings {
            max_fps: 0.5,
            ..Default::default()
        };
        let c = session_config(&s, "k".into());
        assert_eq!(c["provider"], "gemini_live");
        assert_eq!(c["max_fps"], 0.5);
        assert!(c["system_prompt"].as_str().unwrap().contains("PointHand"));
        let tools = c["tools"].as_array().unwrap();
        assert!(tools.iter().any(|t| t["name"] == "delegate_task"));
        assert!(tools.iter().all(|t| t["parameters"].is_object()));
    }
}

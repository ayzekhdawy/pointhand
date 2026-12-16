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
/// Short notices for the UI, e.g. dictated text that was not typed.
pub const NOTICE_EVENT: &str = "pointhand://voice-notice";
const KEY: &str = "voice.settings";
/// Bump when the disclosure text changes so the user sees it again.
pub const DISCLOSURE_VERSION: u32 = 1;

pub const MODELS_EVENT: &str = "pointhand://voice-models";

/// Voice providers: settings id, Credential Manager provider ("" = no key),
/// display name. Profiles in Settings: Balanced = Gemini Live, Fast = OpenAI
/// Realtime, Local = Whisper + Ollama + Piper on this PC.
pub const PROVIDERS: &[(&str, &str, &str)] = &[
    ("gemini_live", "google", "Gemini Live"),
    ("openai_realtime", "openai", "OpenAI Realtime"),
    ("local", "", "Local (on this PC)"),
];

/// Local-mode downloads the user can ask for (checked again by the sidecar
/// against its pinned SHA-256 manifest).
pub const LOCAL_MODELS: &[&str] = &[
    "whisper-base",
    "whisper-small",
    "piper-runtime",
    "voice-tr",
    "voice-en",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalVoiceSettings {
    /// "whisper-small" (default, accurate in Turkish) or "whisper-base"
    /// (smaller download, faster, more mistakes).
    pub stt_model: String,
    /// "tr" or "en": what Whisper listens for and which Piper voice speaks.
    pub language: String,
    pub ollama_model: String,
    /// Optional Ollama model that sees images (gets the screen frames).
    pub vision_model: String,
}

impl Default for LocalVoiceSettings {
    fn default() -> Self {
        Self {
            stt_model: "whisper-small".into(),
            language: "tr".into(),
            ollama_model: "qwen2.5:3b".into(),
            vision_model: String::new(),
        }
    }
}

/// An Ollama model name such as "qwen2.5:3b" or "library/llama3.2:latest".
pub fn valid_model_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '/' | '-'))
}

impl LocalVoiceSettings {
    fn normalized(mut self) -> Self {
        let d = Self::default();
        if !matches!(self.stt_model.as_str(), "whisper-base" | "whisper-small") {
            self.stt_model = d.stt_model;
        }
        if !matches!(self.language.as_str(), "tr" | "en") {
            self.language = d.language;
        }
        self.ollama_model = self.ollama_model.trim().to_string();
        if !valid_model_name(&self.ollama_model) {
            self.ollama_model = d.ollama_model;
        }
        self.vision_model = self.vision_model.trim().to_string();
        if !self.vision_model.is_empty() && !valid_model_name(&self.vision_model) {
            self.vision_model.clear();
        }
        self
    }

    pub fn voice(&self) -> &'static str {
        if self.language == "en" {
            "voice-en"
        } else {
            "voice-tr"
        }
    }

    /// What the local mode needs on disk.
    pub fn required(&self) -> [&str; 3] {
        [self.stt_model.as_str(), "piper-runtime", self.voice()]
    }
}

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
    pub local: LocalVoiceSettings,
    /// Ignore distant voices: "off", "normal" or "strict".
    pub speaker_filter: String,
    /// "Hey Point": the model hears nothing until the wake word, read on
    /// this PC with the local Whisper model. Off by default.
    pub wake_word: bool,
    /// Saying "dur" / "stop" stops the action in flight at once, read on
    /// this PC. On by default; needs a local Whisper model.
    pub spoken_stop: bool,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            provider: "gemini_live".into(),
            max_fps: 1.0,
            input_device: None,
            output_device: None,
            disclosure_version: 0,
            local: LocalVoiceSettings::default(),
            speaker_filter: "normal".into(),
            wake_word: false,
            spoken_stop: true,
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
        self.local = self.local.normalized();
        if !matches!(self.speaker_filter.as_str(), "off" | "normal" | "strict") {
            self.speaker_filter = "normal".into();
        }
        self
    }

    pub fn is_local(&self) -> bool {
        self.provider == "local"
    }

    pub fn parse(text: Option<&str>) -> Self {
        text.and_then(|t| serde_json::from_str::<Self>(t).ok())
            .unwrap_or_default()
            .normalized()
    }

    /// The local mode sends nothing anywhere, so it needs no disclosure.
    pub fn disclosed(&self) -> bool {
        self.is_local() || self.disclosure_version >= DISCLOSURE_VERSION
    }
}

/// The Credential Manager provider for a cloud voice provider (None for
/// the local mode and unknown ids).
pub fn key_provider(provider: &str) -> Option<&'static str> {
    PROVIDERS
        .iter()
        .find(|(id, ..)| *id == provider)
        .map(|(_, key, _)| *key)
        .filter(|k| !k.is_empty())
}

/// Where local voice models live: %LOCALAPPDATA%\PointHand\voice-models.
fn models_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_local_data_dir()
        .ok()
        .map(|d| d.join("voice-models"))
}

/// A model folder the sidecar finished and verified (it writes .verified
/// only after every SHA-256 matched).
pub fn model_installed(dir: &std::path::Path, id: &str) -> bool {
    dir.join(id).join(".verified").is_file()
}

/// The Whisper model the wake word and spoken stop use: base (faster) when
/// downloaded, else small. None when neither is on this PC.
pub fn keywords_model(dir: Option<&std::path::Path>) -> Option<&'static str> {
    let dir = dir?;
    ["whisper-base", "whisper-small"]
        .into_iter()
        .find(|id| model_installed(dir, id))
}

fn missing_models(dir: Option<&std::path::Path>, local: &LocalVoiceSettings) -> Vec<String> {
    local
        .required()
        .iter()
        .filter(|id| !dir.is_some_and(|d| model_installed(d, id)))
        .map(|id| id.to_string())
        .collect()
}

struct Session {
    /// Dictation: speech is typed into the focused field, no model.
    dictation: bool,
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
    pub needs_key: bool,
    /// Local mode only: the models it needs that are not downloaded yet.
    pub missing_models: Vec<String>,
    /// "assistant" or "dictation" while a session runs, "" when off.
    pub mode: String,
    /// The Whisper model dictation needs is downloaded.
    pub dictation_ready: bool,
    /// A Whisper model for "Hey Point" and spoken stop is downloaded.
    pub keywords_ready: bool,
}

fn status_now() -> VoiceStatus {
    let s = load();
    let (state, mode) = SESSION
        .lock()
        .unwrap()
        .as_ref()
        .map(|x| {
            let mode = if x.dictation {
                "dictation"
            } else {
                "assistant"
            };
            (x.bridge.state().borrow().clone(), mode.to_string())
        })
        .unwrap_or((VoiceState::Off, String::new()));
    let models = APP.get().and_then(models_dir);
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
        needs_key: !s.is_local(),
        missing_models: if s.is_local() {
            missing_models(models.as_deref(), &s.local)
        } else {
            Vec::new()
        },
        keywords_ready: keywords_model(models.as_deref()).is_some(),
        dictation_ready: models
            .as_deref()
            .is_some_and(|d| model_installed(d, &s.local.stt_model)),
        mode,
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

    fn remember(&self, text: &str) -> Result<u64, String> {
        crate::memories::propose(&self.coordinator, text, "voice")
    }

    fn delegate(&self, goal: &str, _title: Option<&str>) -> Result<u64, String> {
        let config =
            crate::role_providers::background(self.agent.get_provider_config().unwrap_or_default());
        self.runtime.delegate(goal, config)
    }
}

/// The voice prompt with confirmed memories and the user's instructions.
fn voice_prompt() -> String {
    let memory = crate::memories::prompt_block("");
    let base = if memory.is_empty() {
        FRONT_PROMPT.to_string()
    } else {
        format!("{FRONT_PROMPT}\n\n{memory}")
    };
    pointhand_agent::prompt::with_user_instructions(
        &base,
        &crate::behavior::current().custom_instructions,
    )
}

fn session_config(
    settings: &VoiceSettings,
    api_key: String,
    models: Option<&std::path::Path>,
) -> Value {
    let tools: Vec<Value> = front_tools(pointhand_agent::tools::shell_available())
        .into_iter()
        .map(|t| json!({ "name": t.name, "description": t.description, "parameters": t.input_schema }))
        .collect();
    let mut config = json!({
        "provider": settings.provider,
        "api_key": api_key,
        "system_prompt": voice_prompt(),
        "tools": tools,
        "max_fps": settings.max_fps,
        "input_device": settings.input_device,
        "output_device": settings.output_device,
        "speaker_filter": settings.speaker_filter,
    });
    if settings.is_local() {
        let l = &settings.local;
        config["local"] = json!({
            "models_dir": models.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
            "stt_model": l.stt_model,
            "language": l.language,
            "voice": l.voice(),
            // Ollama on this PC only; the sidecar refuses anything else.
            "ollama_url": "http://127.0.0.1:11434",
            "ollama_model": l.ollama_model,
            "vision_model": if l.vision_model.is_empty() { Value::Null } else { json!(l.vision_model) },
        });
    }
    if settings.wake_word || settings.spoken_stop {
        if let Some(model) = keywords_model(models) {
            config["keywords"] = json!({
                "wake": settings.wake_word,
                "stop": settings.spoken_stop,
                "models_dir": models.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
                "stt_model": model,
                "language": settings.local.language,
            });
        }
    }
    config
}

/// Dictation: local Whisper only, no tools, no prompt, no speaker. Nothing
/// leaves this PC.
fn dictation_config(settings: &VoiceSettings, models: Option<&std::path::Path>) -> Value {
    let l = &settings.local;
    json!({
        "provider": "local",
        "mode": "dictation",
        "api_key": "",
        "system_prompt": "",
        "tools": [],
        "input_device": settings.input_device,
        "speaker_filter": settings.speaker_filter,
        "local": {
            "models_dir": models.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
            "stt_model": l.stt_model,
            "language": l.language,
            "voice": l.voice(),
        },
    })
}

fn emit_state(app: &AppHandle, state: &VoiceState, dictation: bool) {
    let _ = app.emit(VOICE_EVENT, state);
    crate::tray_status::update(app, state, dictation);
}

#[tauri::command]
pub async fn voice_start(
    app: AppHandle,
    runtime: tauri::State<'_, Arc<TaskRuntime>>,
    agent: tauri::State<'_, Arc<crate::agent::AgentState>>,
    mode: Option<String>,
) -> Result<(), String> {
    let dictation = mode.as_deref() == Some("dictation");
    let running = SESSION.lock().unwrap().as_ref().map(|s| s.dictation);
    match running {
        Some(d) if d == dictation => return Ok(()),
        Some(_) => voice_stop(),
        None => {}
    }
    let settings = load();
    let models = models_dir(&app);
    if dictation
        && !models
            .as_deref()
            .is_some_and(|d| model_installed(d, &settings.local.stt_model))
    {
        return Err("models_missing".into());
    }
    if !dictation && !settings.disclosed() {
        return Err("disclosure".into());
    }
    let api_key = if dictation {
        String::new()
    } else if settings.is_local() {
        if !missing_models(models.as_deref(), &settings.local).is_empty() {
            return Err("models_missing".into());
        }
        String::new()
    } else {
        let key_name = key_provider(&settings.provider).ok_or("unknown voice provider")?;
        crate::keys::get(crate::keys::store().as_ref(), key_name).ok_or("no_key")?
    };
    if !dictation && !settings.is_local() && crate::usage::cap_already_reached() {
        return Err("usage_cap".into());
    }
    let launch = launch(&app).ok_or("not_installed")?;
    let runtime = runtime.inner().clone();
    let cancel = CancellationToken::new();
    let host = Arc::new(VoiceHost {
        exec: Arc::new(HostExecutor::default()),
        coordinator: runtime.coordinator.clone(),
        runtime: runtime.clone(),
        agent: agent.inner().clone(),
        cancel: cancel.clone(),
    });
    let front = Arc::new(FrontAgent::new(
        host,
        runtime.coordinator.clone(),
        pointhand_agent::tools::shell_available(),
    ));
    let config = if dictation {
        dictation_config(&settings, models.as_deref())
    } else {
        session_config(&settings, api_key, models.as_deref())
    };
    let bridge = PipecatBridge::bind(front, config)
        .await
        .map_err(|e| e.to_string())?;
    let supervisor = Supervisor::start(
        Arc::new(ProcessSpawner { launch }),
        bridge.clone(),
        RestartPolicy::default(),
    );
    let forwarder = {
        let app = app.clone();
        let tasks = runtime.clone();
        let mut events = bridge.subscribe();
        let mut state = bridge.state();
        tauri::async_runtime::spawn(async move {
            emit_state(&app, &state.borrow().clone(), dictation);
            loop {
                tokio::select! {
                    changed = state.changed() => {
                        if changed.is_err() { break; }
                        let s = state.borrow().clone();
                        emit_state(&app, &s, dictation);
                    }
                    ev = events.recv() => match ev {
                        // Transcripts go to the UI only; they are never logged.
                        Ok(VoiceEvent::TranscriptPartial(text)) => {
                            let _ = app.emit(TRANSCRIPT_EVENT, json!({ "text": text, "final": false }));
                        }
                        Ok(VoiceEvent::TranscriptFinal(text)) => {
                            let _ = app.emit(TRANSCRIPT_EVENT, json!({ "text": text, "final": true }));
                        }
                        // "Dur" / "stop", heard on this PC: the same as the
                        // Stop button, without waiting for the model.
                        Ok(VoiceEvent::StopRequested) => {
                            tasks.stop_all();
                            let _ = app.emit(NOTICE_EVENT, json!({ "code": "voice_stop" }));
                        }
                        // A new spoken request after a stop: like a new /do,
                        // it clears the stop so the next actions can run.
                        Ok(VoiceEvent::UserCommand) => crate::pointhand_bridge::begin_run(),
                        // Dictated text that was not typed (password field,
                        // declined card). The reason only, never the text.
                        Ok(VoiceEvent::Error { fatal: false, code: Some(code), .. })
                            if code.starts_with("dictation_") =>
                        {
                            let _ = app.emit(NOTICE_EVENT, json!({ "code": code }));
                        }
                        // Counters only. At the monthly cap the session ends.
                        Ok(VoiceEvent::Usage(v)) => {
                            if crate::usage::record(&app, &v) {
                                let app = app.clone();
                                tauri::async_runtime::spawn(async move {
                                    voice_stop();
                                    emit_state(
                                        &app,
                                        &VoiceState::Error {
                                            message: "The monthly voice cap is reached.".into(),
                                            code: Some("usage_cap".into()),
                                        },
                                        false,
                                    );
                                });
                            }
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
    crate::usage::begin_session(if dictation {
        "local"
    } else {
        &settings.provider
    });
    *SESSION.lock().unwrap() = Some(Session {
        dictation,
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
            emit_state(app, &VoiceState::Off, false);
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

/// A voice session that watches the screen is on (dictation does not need
/// the live screen).
pub fn active() -> bool {
    SESSION
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|s| !s.dictation)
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

/// Runs the sidecar's model command ("models list|download ID --dir DIR").
fn models_command(app: &AppHandle, args: &[&str]) -> Result<std::process::Command, String> {
    let launch = launch(app).ok_or("not_installed")?;
    let dir = models_dir(app).ok_or("no data folder")?;
    let mut cmd = std::process::Command::new(&launch.program);
    cmd.args(&launch.args)
        .arg("models")
        .args(args)
        .arg("--dir")
        .arg(dir);
    if let Some(cwd) = &launch.cwd {
        cmd.current_dir(cwd);
    }
    // Same rule as the voice sidecar: no secrets in its environment.
    cmd.env_clear();
    for (k, v) in std::env::vars_os() {
        if let Some(name) = k.to_str() {
            if !pointhand_agent::voice::supervisor::is_secret_env(name) {
                cmd.env(&k, v);
            }
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(cmd)
}

/// The local voice models (id, title, licence, size, space needed, whether
/// installed) and the free space on the disk that holds them.
#[tauri::command]
pub async fn voice_models(app: AppHandle) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let out = models_command(&app, &["list"])?
            .output()
            .map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text
            .lines()
            .last()
            .ok_or("no answer from the voice sidecar")?;
        let v: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        Ok(json!({ "models": v["models"].clone(), "free": v["free"].clone() }))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Downloads one local model (the sidecar checks every file's SHA-256).
/// Progress, done and error arrive as MODELS_EVENT events.
#[tauri::command]
pub fn voice_download_model(app: AppHandle, id: String) -> Result<(), String> {
    if !LOCAL_MODELS.contains(&id.as_str()) {
        return Err("unknown model".into());
    }
    let mut cmd = models_command(&app, &["download", &id])?;
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().ok_or("no output")?;
    std::thread::Builder::new()
        .name("pointhand-voice-models".into())
        .spawn(move || {
            use std::io::BufRead;
            let mut finished = false;
            for line in std::io::BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    finished |= matches!(v["event"].as_str(), Some("done" | "error"));
                    let _ = app.emit(MODELS_EVENT, v);
                }
            }
            let ok = child.wait().map(|s| s.success()).unwrap_or(false);
            if !finished {
                let _ = app.emit(
                    MODELS_EVENT,
                    json!({ "event": if ok { "done" } else { "error" }, "id": id, "message": "download stopped" }),
                );
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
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
        assert_eq!(key_provider("local"), None);
        for (_, key, _) in PROVIDERS.iter().filter(|p| !p.1.is_empty()) {
            assert!(crate::keys::secret_name(key).is_ok(), "{key}");
        }
    }

    #[test]
    fn dictation_config_is_local_without_tools_or_prompt() {
        let mut s = VoiceSettings::default();
        s.local.language = "en".into();
        let c = dictation_config(&s, Some(std::path::Path::new("models")));
        assert_eq!(c["provider"], "local");
        assert_eq!(c["mode"], "dictation");
        assert_eq!(c["api_key"], "");
        assert_eq!(c["tools"], json!([]));
        assert_eq!(c["local"]["language"], "en");
        assert_eq!(c["local"]["stt_model"], "whisper-small");
        assert!(c["local"].get("ollama_url").is_none());
        assert_eq!(c["speaker_filter"], "normal");
        let odd = VoiceSettings::parse(Some(r#"{"speaker_filter":"loud"}"#));
        assert_eq!(odd.speaker_filter, "normal");
    }

    #[test]
    fn session_config_carries_prompt_tools_and_rate() {
        let s = VoiceSettings {
            max_fps: 0.5,
            ..Default::default()
        };
        let c = session_config(&s, "k".into(), None);
        assert_eq!(c["provider"], "gemini_live");
        assert_eq!(c["max_fps"], 0.5);
        assert!(c["system_prompt"].as_str().unwrap().contains("PointHand"));
        let tools = c["tools"].as_array().unwrap();
        assert!(tools.iter().any(|t| t["name"] == "delegate_task"));
        assert!(tools.iter().all(|t| t["parameters"].is_object()));
    }

    #[test]
    fn wake_word_is_off_and_spoken_stop_on_by_default() {
        let s = VoiceSettings::default();
        assert!(!s.wake_word);
        assert!(s.spoken_stop);
        let old = VoiceSettings::parse(Some(r#"{"provider":"gemini_live"}"#));
        assert!(
            !old.wake_word && old.spoken_stop,
            "older saved settings get the defaults"
        );
    }

    #[test]
    fn keywords_go_to_the_sidecar_only_with_a_whisper_model() {
        let dir = std::env::temp_dir().join(format!("ph-kw-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = VoiceSettings {
            wake_word: true,
            ..Default::default()
        };
        let c = session_config(&s, "k".into(), Some(&dir));
        assert!(c.get("keywords").is_none(), "no model, no keywords");
        assert_eq!(keywords_model(Some(&dir)), None);

        std::fs::create_dir_all(dir.join("whisper-small")).unwrap();
        std::fs::write(dir.join("whisper-small").join(".verified"), "").unwrap();
        let c = session_config(&s, "k".into(), Some(&dir));
        assert_eq!(c["keywords"]["wake"], true);
        assert_eq!(c["keywords"]["stop"], true);
        assert_eq!(c["keywords"]["stt_model"], "whisper-small");

        std::fs::create_dir_all(dir.join("whisper-base")).unwrap();
        std::fs::write(dir.join("whisper-base").join(".verified"), "").unwrap();
        assert_eq!(keywords_model(Some(&dir)), Some("whisper-base"));

        let off = VoiceSettings {
            wake_word: false,
            spoken_stop: false,
            ..Default::default()
        };
        assert!(session_config(&off, "k".into(), Some(&dir))
            .get("keywords")
            .is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn local_settings_are_checked() {
        let s = VoiceSettings::parse(Some(
            r#"{"provider":"local","local":{"stt_model":"whisper-huge","language":"de","ollama_model":"bad name; rm","vision_model":"x y"}}"#,
        ));
        assert!(s.is_local());
        assert_eq!(s.local, LocalVoiceSettings::default());
        assert!(s.disclosed(), "nothing leaves the PC in local mode");
        let s = VoiceSettings::parse(Some(
            r#"{"provider":"local","local":{"stt_model":"whisper-small","language":"en","ollama_model":"llama3.2:3b","vision_model":"qwen2.5vl:3b"}}"#,
        ));
        assert_eq!(
            s.local.required(),
            ["whisper-small", "piper-runtime", "voice-en"]
        );
        assert!(valid_model_name("library/qwen2.5:3b-instruct"));
        assert!(!valid_model_name(""));
    }

    #[test]
    fn local_config_has_no_key_and_only_talks_to_this_pc() {
        let s = VoiceSettings {
            provider: "local".into(),
            ..Default::default()
        };
        let dir = std::path::Path::new("C:/models");
        let c = session_config(&s, String::new(), Some(dir));
        assert_eq!(c["api_key"], "");
        assert_eq!(c["local"]["ollama_url"], "http://127.0.0.1:11434");
        assert_eq!(c["local"]["voice"], "voice-tr");
        assert_eq!(c["local"]["models_dir"], "C:/models");
        assert!(c["local"]["vision_model"].is_null());
        let cloud = session_config(&VoiceSettings::default(), "k".into(), Some(dir));
        assert!(cloud.get("local").is_none());
    }

    #[test]
    fn missing_models_are_listed_until_verified() {
        let dir = std::env::temp_dir().join(format!("ph-voice-models-{}", std::process::id()));
        let local = LocalVoiceSettings::default();
        assert_eq!(missing_models(None, &local).len(), 3);
        std::fs::create_dir_all(dir.join("whisper-small")).unwrap();
        std::fs::create_dir_all(dir.join("piper-runtime")).unwrap();
        std::fs::write(dir.join("whisper-small").join(".verified"), "{}").unwrap();
        // A folder without .verified (an interrupted download) does not count.
        assert_eq!(
            missing_models(Some(&dir), &local),
            ["piper-runtime", "voice-tr"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

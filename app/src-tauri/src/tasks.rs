// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy.
//! Background tasks: the coordinator, its SQLite task board, and the worker
//! that drives the PointHand host through `pointhand_bridge`.
//!
//! Privacy: the board keeps the user's goal, state changes and action names
//! with ok/failed. Typed text, clipboard and screenshots are never stored;
//! screenshots stay in memory for one model call.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use pointhand_agent::confirm::{AnswerSource, ConfirmTarget};
use pointhand_agent::coordinator::board::{TaskEvent, TaskRecord, TaskState, TaskStore};
use pointhand_agent::coordinator::lease::Priority;
use pointhand_agent::coordinator::{
    Coordinator, CoordinatorEvent, PendingConfirmation, PendingQuestion, Runner, ScheduledExecutor,
    TaskHandle, DEFAULT_RESUME_AFTER_MS,
};
use pointhand_agent::observe::{fit_long_edge, parse_focus, parse_tree, Observation};
use pointhand_agent::policy::{ActionContext, ElementInfo, Policy, WindowInfo};
use pointhand_agent::provider::{HttpStepProvider, ProviderKind, TextSink, Transport};
use pointhand_agent::tools::{needs, Needs};
use pointhand_agent::verify::FocusState;
use pointhand_agent::worker::{Executor, Outcome, Worker, WorkerConfig};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use tauri::Emitter;

use crate::providers::{Provider, ProviderConfig};

/// Event name for the task board stream.
pub const TASK_EVENT: &str = "pointhand://tasks";
/// Event with model text as it streams in (not stored anywhere).
pub const TASK_TEXT_EVENT: &str = "pointhand://task-text";
/// Long edge of the screenshot sent to the model.
const MAX_IMAGE_EDGE: u32 = 1280;

// ─── SQLite task board ──────────────────────────────────────────────────────

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS tasks (
  id INTEGER PRIMARY KEY, title TEXT NOT NULL, goal TEXT NOT NULL,
  state TEXT NOT NULL, provider TEXT NOT NULL, created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL, last_note TEXT, result_summary TEXT);
CREATE TABLE IF NOT EXISTS task_steps (
  task_id INTEGER NOT NULL, ord INTEGER NOT NULL, title TEXT NOT NULL,
  state TEXT NOT NULL, PRIMARY KEY (task_id, ord));
CREATE TABLE IF NOT EXISTS task_events (
  id INTEGER PRIMARY KEY AUTOINCREMENT, task_id INTEGER NOT NULL,
  ts INTEGER NOT NULL, kind TEXT NOT NULL, payload_json TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS task_events_task ON task_events (task_id);
";

pub struct SqliteBoard(Mutex<Connection>);

fn state_str(s: TaskState) -> String {
    serde_json::to_value(s)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn parse_state(s: &str) -> TaskState {
    serde_json::from_value(Value::String(s.to_string())).unwrap_or(TaskState::Failed)
}

/// The policy context for shell commands: the scope and lists from
/// Settings → Shell.
fn shell_context() -> ActionContext {
    let mut ctx = ActionContext {
        scope: Some(crate::shell_settings::scope()),
        shell_lists: Some(crate::shell_settings::lists()),
        dev: crate::dev_mode::effective(),
        autonomy: Some(crate::autonomy_settings::current()),
        ..Default::default()
    };
    crate::apps_settings::current().apply(&mut ctx);
    ctx
}

impl SqliteBoard {
    /// Creates the tables. Tasks that were still open when the app last
    /// closed are marked cancelled: their worker is gone.
    pub fn open(conn: Connection) -> Result<Self, String> {
        conn.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE tasks SET state = 'cancelled' WHERE state IN ('queued','running','waiting_user','paused')",
            [],
        )
        .map_err(|e| e.to_string())?;
        Ok(Self(Mutex::new(conn)))
    }

    fn with<T>(&self, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let conn = self.0.lock().map_err(|e| e.to_string())?;
        f(&conn).map_err(|e| e.to_string())
    }
}

impl TaskStore for SqliteBoard {
    fn insert(&self, t: &TaskRecord) -> Result<(), String> {
        self.with(|c| {
            c.execute(
                "INSERT INTO tasks (id, title, goal, state, provider, created_at, updated_at, last_note, result_summary)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![t.id as i64, t.title, t.goal, state_str(t.state), t.provider,
                        t.created_at as i64, t.updated_at as i64, t.last_note, t.result_summary],
            )
            .map(|_| ())
        })
    }

    fn update(&self, t: &TaskRecord) -> Result<(), String> {
        self.with(|c| {
            c.execute(
                "UPDATE tasks SET title = ?2, state = ?3, updated_at = ?4, last_note = ?5, result_summary = ?6 WHERE id = ?1",
                params![t.id as i64, t.title, state_str(t.state), t.updated_at as i64, t.last_note, t.result_summary],
            )
            .map(|_| ())
        })
    }

    fn add_event(&self, e: &TaskEvent) -> Result<(), String> {
        self.with(|c| {
            c.execute(
                "INSERT INTO task_events (task_id, ts, kind, payload_json) VALUES (?1, ?2, ?3, ?4)",
                params![e.task_id as i64, e.ts as i64, e.kind, e.payload_json],
            )
            .map(|_| ())
        })
    }

    fn set_steps(&self, task_id: u64, steps: &[(String, String)]) -> Result<(), String> {
        self.with(|c| {
            c.execute(
                "DELETE FROM task_steps WHERE task_id = ?1",
                [task_id as i64],
            )?;
            for (i, (title, state)) in steps.iter().enumerate() {
                c.execute(
                    "INSERT INTO task_steps (task_id, ord, title, state) VALUES (?1, ?2, ?3, ?4)",
                    params![task_id as i64, i as i64, title, state],
                )?;
            }
            Ok(())
        })
    }

    fn list(&self) -> Result<Vec<TaskRecord>, String> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT id, title, goal, state, provider, created_at, updated_at, last_note, result_summary
                 FROM tasks ORDER BY id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(TaskRecord {
                    id: r.get::<_, i64>(0)? as u64,
                    title: r.get(1)?,
                    goal: r.get(2)?,
                    state: parse_state(&r.get::<_, String>(3)?),
                    provider: r.get(4)?,
                    created_at: r.get::<_, i64>(5)? as u64,
                    updated_at: r.get::<_, i64>(6)? as u64,
                    last_note: r.get(7)?,
                    result_summary: r.get(8)?,
                })
            })?;
            rows.collect()
        })
    }

    fn events(&self, task_id: u64) -> Result<Vec<TaskEvent>, String> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT task_id, ts, kind, payload_json FROM task_events WHERE task_id = ?1 ORDER BY id",
            )?;
            let rows = stmt.query_map([task_id as i64], |r| {
                Ok(TaskEvent {
                    task_id: r.get::<_, i64>(0)? as u64,
                    ts: r.get::<_, i64>(1)? as u64,
                    kind: r.get(2)?,
                    payload_json: r.get(3)?,
                })
            })?;
            rows.collect()
        })
    }
}

// ─── Model transport ────────────────────────────────────────────────────────

pub struct ReqwestTransport(reqwest::Client);

impl ReqwestTransport {
    pub fn new() -> Self {
        Self(reqwest::Client::new())
    }
}

impl Transport for ReqwestTransport {
    async fn post_json(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &Value,
    ) -> Result<Value, String> {
        let mut req = self
            .0
            .post(url)
            .json(body)
            .timeout(Duration::from_secs(120));
        for (k, v) in headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let resp = req.send().await.map_err(|e| e.without_url().to_string())?;
        let status = resp.status();
        let value: Value = resp.json().await.map_err(|e| e.without_url().to_string())?;
        if !status.is_success() {
            let msg = value
                .pointer("/error/message")
                .or_else(|| value.get("error"))
                .map(|v| v.to_string())
                .unwrap_or_default();
            return Err(format!(
                "HTTP {status}: {}",
                msg.chars().take(300).collect::<String>()
            ));
        }
        Ok(value)
    }

    async fn post_lines(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &Value,
        on_line: &mut (dyn FnMut(&str) -> bool + Send),
    ) -> Result<(), String> {
        let mut req = self
            .0
            .post(url)
            .json(body)
            .timeout(Duration::from_secs(180));
        for (k, v) in headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let mut resp = req.send().await.map_err(|e| e.without_url().to_string())?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(format!(
                "HTTP {status}: {}",
                text.chars().take(300).collect::<String>()
            ));
        }
        let mut buf: Vec<u8> = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| e.without_url().to_string())?
        {
            buf.extend_from_slice(&chunk);
            if !drain_lines(&mut buf, on_line) {
                return Ok(());
            }
        }
        if !buf.is_empty() {
            buf.push(b'\n');
            drain_lines(&mut buf, on_line);
        }
        Ok(())
    }
}

/// Passes every complete line in `buf` to `on_line` and keeps the rest.
/// Returns false once `on_line` asks to stop.
fn drain_lines(buf: &mut Vec<u8>, on_line: &mut (dyn FnMut(&str) -> bool + Send)) -> bool {
    while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
        let line: Vec<u8> = buf.drain(..=pos).collect();
        let line = String::from_utf8_lossy(&line);
        if !on_line(line.trim_end_matches(['\r', '\n'])) {
            return false;
        }
    }
    true
}

type Emit = Box<dyn Fn(u64, &str) + Send + Sync>;

/// Where streamed text goes (set once by `start`). Kept free of Tauri types
/// so unit tests don't link the webview runtime.
static TEXT_SINK: std::sync::OnceLock<Emit> = std::sync::OnceLock::new();

/// Streams a task's model text to the UI; nothing is stored.
fn text_sink(task_id: u64) -> Option<TextSink> {
    let emit = TEXT_SINK.get()?;
    Some(Arc::new(move |delta: &str| emit(task_id, delta)))
}

// ─── Host executor ──────────────────────────────────────────────────────────

pub(crate) async fn host(method: &str, params: Value) -> Result<Value, String> {
    let method = method.to_string();
    tokio::task::spawn_blocking(move || crate::pointhand_bridge::call(&method, params))
        .await
        .map_err(|e| e.to_string())?
}

/// The window the user sees: the topmost window that is not PointHand's own.
pub fn foreground(list: &Value) -> Option<&Value> {
    list.as_array()?.iter().find(|w| {
        !w.get("app")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase()
            .contains("pointhand")
    })
}

fn str_field<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// The tree text, whether the host sent one string or a list of lines.
pub(crate) fn tree_text(state: &Value) -> String {
    match state.pointer("/accessibility/tree") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(lines)) => lines
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// PNG data URL from the host → JPEG bytes, long edge at most 1280.
#[cfg(test)]
pub fn png_url_to_jpeg(url: &str) -> Option<Vec<u8>> {
    png_url_to_jpeg_sized(url, MAX_IMAGE_EDGE, 80)
}

/// The same with the long edge and JPEG quality of the model speed.
pub fn png_url_to_jpeg_sized(url: &str, edge: u32, quality: u8) -> Option<Vec<u8>> {
    let b64 = url.split_once("base64,")?.1;
    let png = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let img = image::load_from_memory(&png).ok()?;
    let (w, h) = fit_long_edge(img.width(), img.height(), edge.clamp(320, 2560));
    let img = if (w, h) == (img.width(), img.height()) {
        img
    } else {
        img.resize_exact(w, h, image::imageops::FilterType::Triangle)
    };
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(30, 95))
        .encode_image(&img.to_rgb8())
        .ok()?;
    Some(out)
}

/// Removes images and raw text from a tool result before the model sees it.
fn compact_result(mut v: Value) -> String {
    if let Some(o) = v.as_object_mut() {
        o.remove("screenshot");
        o.remove("screenshots");
    }
    let s = v.to_string();
    if s.chars().count() > 2000 {
        s.chars().take(2000).collect::<String>() + "…"
    } else {
        s
    }
}

/// Works on the foreground window through the host.
#[derive(Default)]
pub struct HostExecutor {
    window: Mutex<Option<i64>>,
    elevated: Mutex<bool>,
    generation: AtomicU64,
    /// The policy context of the action about to run (for its caption and
    /// log line).
    last: Mutex<Option<ActionContext>>,
    /// Screenshot long edge and JPEG quality for the model (0 = defaults).
    image: Mutex<(u32, u8)>,
}

impl HostExecutor {
    /// Screenshots for this task follow the model speed.
    pub fn with_speed(profile: &pointhand_agent::speed::SpeedProfile) -> Self {
        let exec = Self::default();
        *exec.image.lock().unwrap() = (profile.image_edge, profile.jpeg_quality);
        exec
    }

    fn image_size(&self) -> (u32, u8) {
        match *self.image.lock().unwrap() {
            (0, _) => (MAX_IMAGE_EDGE, 80),
            other => other,
        }
    }
}

impl HostExecutor {
    /// The policy context of the voice action about to run (caption and log).
    pub fn note_context(&self, ctx: ActionContext) {
        *self.last.lock().unwrap() = Some(ctx);
    }
}

/// Policy context for a voice front-agent action: the target window (by
/// window_id, else the foreground window), the element by element_index,
/// and the user's settings. Missing pieces stay None; pointhand-core's own
/// checks (elevated windows, password fields) still apply when the action runs.
pub async fn voice_context(args: &Value) -> ActionContext {
    let mut ctx = shell_context();
    let Ok(list) = host("list_windows", json!({})).await else {
        return ctx;
    };
    let wanted = args.get("window_id").and_then(Value::as_i64);
    let win = match wanted {
        Some(id) => list.as_array().and_then(|a| {
            a.iter()
                .find(|w| w.get("id").and_then(Value::as_i64) == Some(id))
        }),
        None => foreground(&list),
    };
    let Some(win) = win else {
        return ctx;
    };
    let id = win.get("id").and_then(Value::as_i64);
    let mut info = WindowInfo {
        title: str_field(win, "title").to_string(),
        process: str_field(win, "app").to_string(),
        elevated: win
            .get("elevated")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        secure_desktop: false,
    };
    if let Some(index) = args.get("element_index").and_then(Value::as_u64) {
        if let Ok(state) = host(
            "get_window_state",
            json!({ "window_id": id, "include_screenshot": false, "include_text": true }),
        )
        .await
        {
            if let Some(w) = state.get("window") {
                info.elevated = w
                    .get("elevated")
                    .and_then(Value::as_bool)
                    .unwrap_or(info.elevated);
            }
            let table = parse_tree(&tree_text(&state), 0);
            ctx.element = table
                .elements
                .iter()
                .find(|e| e.index as u64 == index)
                .map(|e| ElementInfo {
                    role: e.role.clone(),
                    name: e.name.clone(),
                    is_password: e.is_password,
                });
        }
    }
    ctx.window = Some(info);
    ctx
}

impl Executor for HostExecutor {
    async fn observe(&self) -> Result<Observation, String> {
        let list = host("list_windows", json!({})).await?;
        let win = foreground(&list).ok_or("no window to work on")?;
        let id = win.get("id").and_then(Value::as_i64);
        *self.window.lock().unwrap() = id;
        let state = host(
            "get_window_state",
            json!({ "window_id": id, "include_screenshot": true, "include_text": true, "scale": 1.0 }),
        )
        .await?;
        let w = state.get("window").unwrap_or(win);
        *self.elevated.lock().unwrap() =
            w.get("elevated").and_then(Value::as_bool).unwrap_or(false);
        let url = state
            .pointer("/screenshots/0/url")
            .and_then(Value::as_str)
            .map(str::to_string);
        let jpeg = match url {
            Some(u) => {
                let (edge, quality) = self.image_size();
                tokio::task::spawn_blocking(move || png_url_to_jpeg_sized(&u, edge, quality))
                    .await
                    .ok()
                    .flatten()
            }
            None => None,
        };
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        Ok(Observation {
            window_id: id,
            title: str_field(w, "title").to_string(),
            process: str_field(w, "app").to_string(),
            jpeg,
            table: parse_tree(&tree_text(&state), generation),
        })
    }

    fn context(&self, _tool: &str, args: &Value, obs: &Observation) -> ActionContext {
        let element = args
            .get("element_index")
            .and_then(Value::as_u64)
            .and_then(|i| obs.table.elements.iter().find(|e| e.index as u64 == i))
            .map(|e| ElementInfo {
                role: e.role.clone(),
                name: e.name.clone(),
                is_password: e.is_password,
            });
        let mut ctx = ActionContext {
            window: Some(WindowInfo {
                title: obs.title.clone(),
                process: obs.process.clone(),
                elevated: *self.elevated.lock().unwrap(),
                secure_desktop: false,
            }),
            element,
            allow_list: None,
            blocked_apps: None,
            scope: Some(crate::shell_settings::scope()),
            shell_lists: Some(crate::shell_settings::lists()),
            dev: crate::dev_mode::effective(),
            autonomy: Some(crate::autonomy_settings::current()),
        };
        crate::apps_settings::current().apply(&mut ctx);
        *self.last.lock().unwrap() = Some(ctx.clone());
        ctx
    }

    async fn execute(&self, tool: &str, args: &Value) -> Result<String, String> {
        // Escape (or Stop) aborts what is left of the run.
        if crate::pointhand_bridge::is_stopped() {
            return Err("Stopped by the user.".into());
        }
        let mut args = args.clone();
        let current = *self.window.lock().unwrap();
        if let (Some(o), Some(id)) = (args.as_object_mut(), current) {
            o.entry("window_id").or_insert(json!(id));
        }
        if tool == "run_command" {
            if let Some(o) = args.as_object_mut() {
                o.remove("window_id");
            }
            let risk = pointhand_agent::policy::Policy::standard()
                .classify(tool, &args, &shell_context())
                .risk;
            return crate::full_access::run_for_task(&args, risk).await;
        }
        let input = !matches!(needs(tool, &args), Needs::None);
        let logged = matches!(tool, "fs_delete" | "process_stop").then(|| args.clone());
        // Live caption and action log (no typed text).
        let action = crate::action_log::is_logged_action(tool).then(|| {
            let ctx = self
                .last
                .lock()
                .unwrap()
                .take()
                .unwrap_or_else(shell_context);
            let caption = crate::action_log::describe(tool, &args, ctx.element.as_ref());
            let risk = pointhand_agent::policy::Policy::standard()
                .classify(tool, &args, &ctx)
                .risk;
            crate::action_log::announce(&caption);
            (caption.text, risk)
        });
        let started = std::time::Instant::now();
        let result = host(tool, args).await.map(compact_result);
        if let Some((text, risk)) = &action {
            let ms = started.elapsed().as_millis() as u64;
            crate::action_log::record(tool, text, *risk, result.is_ok(), ms);
        }
        if let Some(a) = logged {
            let risk =
                pointhand_agent::paths::classify(tool, &a, &crate::shell_settings::scope()).risk;
            let ms = started.elapsed().as_millis() as u64;
            if let Some(e) = crate::command_log::native_entry(tool, &a, risk, result.is_ok(), ms) {
                crate::command_log::log(&e);
            }
        }
        if input {
            crate::live_stream::mark_action();
        }
        result
    }

    fn takeovers(&self) -> u64 {
        crate::pointhand_bridge::takeovers()
    }

    fn user_idle_ms(&self) -> u64 {
        crate::pointhand_bridge::user_idle_ms()
    }

    /// Android phones over adb (Settings → Phones), unless POINTHAND_PHONE=off
    /// or no adb was found.
    fn phone(&self) -> Option<pointhand_phone::Phone<Box<dyn pointhand_phone::AdbRunner>>> {
        if std::env::var("POINTHAND_PHONE").is_ok_and(|v| v.eq_ignore_ascii_case("off")) {
            return None;
        }
        let adb = pointhand_phone::ProcessAdb::locate().ok()?;
        Some(pointhand_phone::Phone::new(
            Box::new(adb) as Box<dyn pointhand_phone::AdbRunner>
        ))
    }

    async fn focus(&self) -> FocusState {
        let Ok(list) = host("list_windows", json!({})).await else {
            return parse_focus(None, "", None);
        };
        let Some(win) = foreground(&list) else {
            return parse_focus(None, "", None);
        };
        let id = win.get("id").and_then(Value::as_i64);
        let process = str_field(win, "app").to_string();
        let state = host(
            "get_window_state",
            json!({ "window_id": id, "include_screenshot": false, "include_text": true }),
        )
        .await
        .unwrap_or(Value::Null);
        let line = state
            .pointer("/accessibility/focused_element")
            .and_then(Value::as_str);
        parse_focus(id, &process, line)
    }
}

// ─── Runtime ────────────────────────────────────────────────────────────────

fn kind_of(p: &Provider) -> ProviderKind {
    match p {
        Provider::Ollama => ProviderKind::Ollama,
        Provider::OpenAI => ProviderKind::OpenAi,
        Provider::Anthropic => ProviderKind::Anthropic,
    }
}

fn provider_name(p: &Provider) -> &'static str {
    match p {
        Provider::Ollama => "ollama",
        Provider::OpenAI => "openai",
        Provider::Anthropic => "anthropic",
    }
}

/// Builds the worker for a task: the provider picked for it, the host
/// executor behind the scheduler, and the task itself as the user channel.
fn runner(configs: Arc<Mutex<std::collections::HashMap<u64, ProviderConfig>>>) -> Runner {
    Arc::new(move |h: TaskHandle| {
        let config = configs.lock().unwrap().remove(&h.id).unwrap_or_default();
        Box::pin(async move {
            let api_key = crate::keys::get(
                crate::keys::store().as_ref(),
                provider_name(&config.provider),
            )
            .unwrap_or_default();
            if config.provider != Provider::Ollama && api_key.is_empty() {
                return Outcome::Failed(
                    "No API key saved for this provider. Add one in Settings → Agent.".into(),
                );
            }
            let kind = kind_of(&config.provider);
            let speed = crate::behavior::speed_profile(kind, &config.model);
            let behavior = crate::behavior::current();
            let provider = HttpStepProvider {
                kind,
                base_url: config.base_url,
                model: config.model,
                api_key,
                transport: ReqwestTransport::new(),
                stream: true,
                on_text: text_sink(h.id),
                reasoning_effort: speed.reasoning_effort.map(str::to_string),
            };
            let exec = ScheduledExecutor {
                inner: HostExecutor::with_speed(&speed),
                task: h.clone(),
                priority: Priority::Worker,
            };
            let policy = Policy::standard();
            let worker = Worker {
                goal: h.goal.clone(),
                provider: &provider,
                exec: &exec,
                user: &h,
                policy: &policy,
                config: WorkerConfig {
                    instructions: behavior.custom_instructions,
                    keep_focus: behavior.keep_focus,
                    memory: crate::memories::prompt_block(&h.goal),
                    ..WorkerConfig::default()
                },
            };
            worker.run(&h.cancel).await.0
        })
    })
}

/// Default number of workers that run at once.
pub const DEFAULT_MAX_WORKERS: usize = 2;

pub struct TaskRuntime {
    pub coordinator: Coordinator,
    configs: Arc<Mutex<std::collections::HashMap<u64, ProviderConfig>>>,
}

impl TaskRuntime {
    pub fn new(store: Arc<dyn TaskStore>, max_workers: usize) -> Self {
        let configs = Arc::new(Mutex::new(std::collections::HashMap::new()));
        // Task ids are only known after delegate_task; the runner starts on a
        // spawned task, after `delegate` has stored the config.
        let coordinator = Coordinator::new(store, max_workers, runner(configs.clone()));
        Self {
            coordinator,
            configs,
        }
    }

    /// Starts a task with this provider. A new user request also clears an
    /// earlier Escape stop.
    pub fn delegate(&self, goal: &str, config: ProviderConfig) -> Result<u64, String> {
        let goal = goal.trim();
        if goal.is_empty() {
            return Err("Say what to do.".into());
        }
        crate::pointhand_bridge::begin_run();
        let name = provider_name(&config.provider);
        let mut configs = self.configs.lock().unwrap();
        let id = self.coordinator.delegate_task(goal, None, name);
        configs.insert(id, config);
        Ok(id)
    }

    /// Stops every task and the action in flight.
    pub fn stop_all(&self) {
        self.coordinator.stop_all();
        crate::pointhand_bridge::stop();
        crate::voice::stop_speaking();
    }

    /// Tray and minibar Pause: holds every unfinished task.
    pub fn pause_all(&self) -> usize {
        self.unfinished(|s| s != TaskState::Paused)
            .filter(|id| self.coordinator.pause_task(*id))
            .count()
    }

    /// Tray and minibar Resume.
    pub fn resume_all(&self) -> usize {
        self.unfinished(|s| s == TaskState::Paused)
            .filter(|id| self.coordinator.resume_task(*id))
            .count()
    }

    fn unfinished(&self, keep: impl Fn(TaskState) -> bool) -> std::vec::IntoIter<u64> {
        self.coordinator
            .list_tasks()
            .into_iter()
            .filter(|t| !t.state.is_finished() && keep(t.state))
            .map(|t| t.id)
            .collect::<Vec<_>>()
            .into_iter()
    }

    /// A task is working (not queued, paused or waiting for the user).
    fn acting(&self) -> bool {
        self.coordinator
            .list_tasks()
            .iter()
            .any(|t| t.state == TaskState::Running)
    }

    fn running(&self) -> bool {
        self.coordinator
            .list_tasks()
            .iter()
            .any(|t| !t.state.is_finished())
    }
}

/// The "Tasks that can run at once" setting, 1 to 4.
pub fn max_workers(setting: Option<String>) -> usize {
    setting
        .and_then(|s| s.trim().parse::<usize>().ok())
        .map(|n| n.clamp(1, 4))
        .unwrap_or(DEFAULT_MAX_WORKERS)
}

// ─── Control: takeover, Escape, Stop ────────────────────────────────────────

/// Overlay label while the user has control (the UI sends the translation).
pub const DEFAULT_NOTICE: &str = "Paused · you have control";
static NOTICE_TEXT: Mutex<String> = Mutex::new(String::new());
static TAKEN_OVER: Mutex<Vec<u64>> = Mutex::new(Vec::new());

fn notice_text() -> String {
    let text = NOTICE_TEXT.lock().map(|t| t.clone()).unwrap_or_default();
    if text.trim().is_empty() {
        DEFAULT_NOTICE.into()
    } else {
        text
    }
}

/// Tracks which tasks wait for the user after a takeover. Returns whether
/// the "you have control" label should show.
pub fn note_takeover(taken: &mut Vec<u64>, task_id: u64, paused: bool) -> bool {
    taken.retain(|id| *id != task_id);
    if paused {
        taken.push(task_id);
    }
    !taken.is_empty()
}

fn on_takeover(task_id: u64, paused: bool) {
    let show = TAKEN_OVER
        .lock()
        .map(|mut t| note_takeover(&mut t, task_id, paused))
        .unwrap_or(false);
    crate::pointhand_bridge::set_notice(show.then(notice_text).as_deref());
}

/// What the control loop does on one tick.
#[derive(Debug, Default, PartialEq)]
pub struct ControlTick {
    pub stop_all: bool,
    pub reject_pending: bool,
}

/// Double Escape (or a stop from an MCP host) cancels every task; a new
/// single Escape rejects pending confirmation cards.
pub fn control_tick(stopped: bool, running: bool, escapes: u64, seen_escapes: u64) -> ControlTick {
    ControlTick {
        stop_all: stopped && running,
        reject_pending: escapes != seen_escapes,
    }
}

fn control_loop(rt: Arc<TaskRuntime>) {
    let mut seen = crate::pointhand_bridge::escapes();
    loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let running = rt.running();
        // Input counts as a takeover only while a task is acting, not while
        // it waits for the user's answer.
        crate::pointhand_bridge::set_agent_active(rt.acting());
        crate::live_stream::tick(running || crate::voice::active());
        let escapes = crate::pointhand_bridge::escapes();
        let tick = control_tick(
            crate::pointhand_bridge::is_stopped(),
            running,
            escapes,
            seen,
        );
        seen = escapes;
        if tick.stop_all {
            rt.coordinator.stop_all();
        }
        if tick.reject_pending {
            for p in rt.coordinator.pending_confirmations() {
                rt.coordinator
                    .answer_confirmation(p.id, AnswerSource::Click { approve: false });
            }
        }
    }
}

/// Opens the board and starts forwarding coordinator events to the UI.
pub fn start(
    app: &tauri::AppHandle,
    conn: Connection,
    agent: Arc<crate::agent::AgentState>,
    max_workers: usize,
    auto_resume: bool,
) -> Result<Arc<TaskRuntime>, String> {
    let board: Arc<dyn TaskStore> = Arc::new(SqliteBoard::open(conn)?);
    let text_app = app.clone();
    let emit: Emit = Box::new(move |task_id: u64, delta: &str| {
        let _ = text_app.emit(
            TASK_TEXT_EVENT,
            json!({ "task_id": task_id, "delta": delta }),
        );
    });
    let _ = TEXT_SINK.set(emit);
    let runtime =
        tauri::async_runtime::block_on(async { Arc::new(TaskRuntime::new(board, max_workers)) });
    runtime
        .coordinator
        .set_takeover_policy(auto_resume, DEFAULT_RESUME_AFTER_MS);
    crate::pointhand_bridge::configure_control();
    {
        let rt = runtime.clone();
        std::thread::Builder::new()
            .name("pointhand-control".into())
            .spawn(move || control_loop(rt))
            .map_err(|e| e.to_string())?;
    }
    let mut rx = runtime.coordinator.subscribe();
    let (app, rt) = (app.clone(), runtime.clone());
    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if let CoordinatorEvent::TaskStateChanged {
                        state: TaskState::Running,
                        ..
                    } = ev
                    {
                        crate::agent::set_capture_excluded(&app, true);
                    }
                    if let CoordinatorEvent::UserTakeover { task_id, paused } = ev {
                        on_takeover(task_id, paused);
                    }
                    if let CoordinatorEvent::TaskFinished { task_id, .. } = ev {
                        on_takeover(task_id, false);
                        if !rt.running() {
                            crate::agent::set_capture_excluded(&app, false);
                        }
                    }
                    let _ = app.emit(TASK_EVENT, &ev);
                    crate::agent::forward(&app, &agent, &ev);
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    });
    Ok(runtime)
}

// ─── Tauri commands ─────────────────────────────────────────────────────────

type Rt<'a> = tauri::State<'a, Arc<TaskRuntime>>;

/// Starts a background task with the background-task provider (Settings →
/// Agent → Provider per role; the Agent provider unless set).
#[tauri::command]
pub async fn delegate_task(
    runtime: Rt<'_>,
    agent: tauri::State<'_, Arc<crate::agent::AgentState>>,
    goal: String,
) -> Result<u64, String> {
    let config = crate::role_providers::background(agent.get_provider_config().unwrap_or_default());
    runtime.delegate(&goal, config)
}

#[tauri::command]
pub fn list_tasks(runtime: Rt<'_>) -> Vec<TaskRecord> {
    runtime.coordinator.list_tasks()
}

#[tauri::command]
pub fn cancel_task(runtime: Rt<'_>, task_id: u64) -> bool {
    runtime.coordinator.cancel_task(task_id)
}

#[tauri::command]
pub fn pause_task(runtime: Rt<'_>, task_id: u64) -> bool {
    runtime.coordinator.pause_task(task_id)
}

#[tauri::command]
pub fn resume_task(runtime: Rt<'_>, task_id: u64) -> bool {
    runtime.coordinator.resume_task(task_id)
}

#[tauri::command]
pub fn stop_all_tasks(runtime: Rt<'_>) {
    runtime.stop_all();
}

#[tauri::command]
pub fn pause_all_tasks(runtime: Rt<'_>) -> usize {
    runtime.pause_all()
}

#[tauri::command]
pub fn resume_all_tasks(runtime: Rt<'_>) -> usize {
    runtime.resume_all()
}

/// "Resume by itself when I stop using the mouse" (Settings → Agent).
#[tauri::command]
pub fn set_auto_resume(runtime: Rt<'_>, enabled: bool) {
    runtime
        .coordinator
        .set_takeover_policy(enabled, DEFAULT_RESUME_AFTER_MS);
}

/// The overlay label in the UI language.
#[tauri::command]
pub fn set_takeover_notice_text(text: String) {
    if let Ok(mut t) = NOTICE_TEXT.lock() {
        *t = text.chars().take(60).collect();
    }
}

/// The "Resume by itself" setting; on unless turned off.
pub fn auto_resume(setting: Option<String>) -> bool {
    setting.as_deref().map(str::trim) != Some("false")
}

#[tauri::command]
pub fn pending_confirmations(runtime: Rt<'_>) -> Vec<PendingConfirmation> {
    runtime.coordinator.pending_confirmations()
}

#[tauri::command]
pub fn pending_questions(runtime: Rt<'_>) -> Vec<PendingQuestion> {
    runtime.coordinator.pending_questions()
}

/// Annotation id of the brief "here it is" spotlight.
pub const PEEK_MARK: &str = "ph-confirm-peek";
/// How long the spotlight stays.
pub const PEEK_MS: u64 = 1600;

/// The annotation that points at a confirmation's target: a spotlight on the
/// element for a moment. None when the action has no element number.
pub fn peek_params(target: &ConfirmTarget) -> Option<Value> {
    let (Some(window_id), Some(index)) = (target.window_id, target.element_index) else {
        return None;
    };
    Some(json!({
        "window_id": window_id,
        "annotations": [
            { "id": PEEK_MARK, "kind": "spotlight", "element_index": index, "ttl_ms": PEEK_MS },
        ],
    }))
}

/// "Show on screen" on the confirmation card: points at the target again.
/// Shows only; sends no input. Returns false when there is nothing to show.
#[tauri::command]
pub async fn show_confirmation_target(runtime: Rt<'_>, id: u64) -> Result<bool, String> {
    let target = runtime
        .coordinator
        .pending_confirmations()
        .into_iter()
        .find(|p| p.id == id)
        .and_then(|p| p.target);
    let Some(params) = target.as_ref().and_then(peek_params) else {
        return Ok(false);
    };
    host("annotate", params).await?;
    Ok(true)
}

/// A click on Approve or Reject. Only clicks and the user's own words count
/// as consent; see `pointhand_agent::confirm`.
#[tauri::command]
pub fn answer_confirmation(runtime: Rt<'_>, id: u64, approve: bool) -> bool {
    runtime
        .coordinator
        .answer_confirmation(id, AnswerSource::Click { approve })
}

/// The user's typed answer to a worker's question.
#[tauri::command]
pub fn answer_worker(runtime: Rt<'_>, task_id: u64, answer: String) -> bool {
    runtime.coordinator.answer_worker(task_id, &answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: u64, state: TaskState) -> TaskRecord {
        TaskRecord {
            id,
            title: "Mail".into(),
            goal: "send the report".into(),
            state,
            provider: "ollama".into(),
            created_at: 1,
            updated_at: 2,
            last_note: None,
            result_summary: None,
        }
    }

    #[test]
    fn board_round_trips_and_closes_stale_tasks() {
        let conn = Connection::open_in_memory().unwrap();
        let board = SqliteBoard::open(conn).unwrap();
        board.insert(&record(1, TaskState::Running)).unwrap();
        let mut r = record(2, TaskState::Queued);
        board.insert(&r).unwrap();
        r.state = TaskState::Done;
        r.result_summary = Some("sent".into());
        board.update(&r).unwrap();
        board
            .add_event(&TaskEvent {
                task_id: 2,
                ts: 3,
                kind: "action".into(),
                payload_json: "{}".into(),
            })
            .unwrap();
        board
            .set_steps(
                2,
                &[
                    ("open".into(), "done".into()),
                    ("send".into(), "done".into()),
                ],
            )
            .unwrap();
        let list = board.list().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].state, TaskState::Done);
        assert_eq!(list[1].result_summary.as_deref(), Some("sent"));
        assert_eq!(board.events(2).unwrap().len(), 1);
        // Reopening marks the task that was running as cancelled.
        let conn = board.0.into_inner().unwrap();
        let board = SqliteBoard::open(conn).unwrap();
        assert_eq!(board.list().unwrap()[0].state, TaskState::Cancelled);
        assert_eq!(state_str(TaskState::WaitingUser), "waiting_user");
        assert_eq!(parse_state("bogus"), TaskState::Failed);
    }

    #[test]
    fn drains_complete_lines_only() {
        let mut seen = Vec::new();
        let mut buf = b"data: a\r\ndata: b\npart".to_vec();
        let mut on = |l: &str| {
            seen.push(l.to_string());
            true
        };
        assert!(drain_lines(&mut buf, &mut on));
        assert_eq!(seen, ["data: a", "data: b"]);
        assert_eq!(buf, b"part");
        let mut stop = |_: &str| false;
        let mut buf = b"x\ny\n".to_vec();
        assert!(!drain_lines(&mut buf, &mut stop));
        assert_eq!(buf, b"y\n");
        assert!(text_sink(1).is_none());
    }

    #[test]
    fn takeover_label_shows_while_any_task_waits() {
        let mut taken = Vec::new();
        assert!(note_takeover(&mut taken, 1, true));
        assert!(note_takeover(&mut taken, 2, true));
        assert!(note_takeover(&mut taken, 1, false));
        assert!(!note_takeover(&mut taken, 2, false));
        assert!(!note_takeover(&mut taken, 3, false));
        assert!(note_takeover(&mut taken, 3, true));
        assert!(note_takeover(&mut taken, 3, true));
        assert_eq!(taken, vec![3]);
    }

    #[test]
    fn control_tick_stops_and_rejects() {
        assert_eq!(control_tick(false, true, 0, 0), ControlTick::default());
        assert!(control_tick(true, true, 0, 0).stop_all);
        assert!(!control_tick(true, false, 0, 0).stop_all);
        let t = control_tick(false, false, 3, 2);
        assert!(t.reject_pending && !t.stop_all);
    }

    #[test]
    fn peek_needs_window_and_element() {
        let mut t = ConfirmTarget {
            window_id: Some(9),
            element_index: Some(3),
            ..Default::default()
        };
        let p = peek_params(&t).unwrap();
        assert_eq!(p["window_id"], 9);
        assert_eq!(p["annotations"][0]["kind"], "spotlight");
        assert_eq!(p["annotations"][0]["element_index"], 3);
        assert_eq!(p["annotations"][0]["ttl_ms"], PEEK_MS);
        t.element_index = None;
        assert!(peek_params(&t).is_none());
    }

    #[test]
    fn auto_resume_defaults_on() {
        assert!(auto_resume(None));
        assert!(auto_resume(Some("true".into())));
        assert!(!auto_resume(Some(" false ".into())));
    }

    #[test]
    fn notice_falls_back_to_english() {
        set_takeover_notice_text("   ".into());
        assert_eq!(notice_text(), DEFAULT_NOTICE);
        set_takeover_notice_text("Duraklatıldı · kontrol sende".into());
        assert_eq!(notice_text(), "Duraklatıldı · kontrol sende");
        set_takeover_notice_text(String::new());
    }

    #[test]
    fn max_workers_setting_is_clamped() {
        assert_eq!(max_workers(None), DEFAULT_MAX_WORKERS);
        assert_eq!(max_workers(Some("3".into())), 3);
        assert_eq!(max_workers(Some("9".into())), 4);
        assert_eq!(max_workers(Some("0".into())), 1);
        assert_eq!(max_workers(Some("x".into())), DEFAULT_MAX_WORKERS);
    }

    #[test]
    fn picks_foreground_window_and_tree_text() {
        let list = json!([{ "id": 1, "app": "PointHand.exe" }, { "id": 2, "app": "notepad.exe" }]);
        assert_eq!(foreground(&list).unwrap()["id"], 2);
        assert!(foreground(&json!([])).is_none());
        let s = json!({ "accessibility": { "tree": ["[1] Button \"OK\"", "[2] Edit"] } });
        assert_eq!(tree_text(&s), "[1] Button \"OK\"\n[2] Edit");
        assert_eq!(tree_text(&json!({})), "");
    }

    #[test]
    fn compacts_results_and_converts_images() {
        let s = compact_result(json!({ "ok": true, "screenshots": [1], "screenshot": "x" }));
        assert_eq!(s, "{\"ok\":true}");
        assert!(compact_result(json!("a".repeat(3000))).ends_with('…'));
        let img = image::RgbImage::from_pixel(2000, 1000, image::Rgb([10, 20, 30]));
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png.into_inner())
        );
        let jpeg = png_url_to_jpeg(&url).unwrap();
        let back = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((back.width(), back.height()), (1280, 640));
        assert!(png_url_to_jpeg("data:image/png;base64,!!").is_none());
        let small = png_url_to_jpeg_sized(&url, 960, 65).unwrap();
        let back = image::load_from_memory(&small).unwrap();
        assert_eq!(back.width(), 960);
    }

    #[test]
    fn context_resolves_target_element() {
        let exec = HostExecutor::default();
        let obs = Observation {
            window_id: Some(2),
            title: "Mail".into(),
            process: "outlook.exe".into(),
            jpeg: None,
            table: parse_tree("[4] Button \"Send\"", 1),
        };
        let ctx = exec.context("click", &json!({ "element_index": 4 }), &obs);
        assert_eq!(ctx.element.unwrap().name, "Send");
        assert_eq!(ctx.window.unwrap().process, "outlook.exe");
        assert!(exec.context("click", &json!({}), &obs).element.is_none());
        assert_eq!(provider_name(&Provider::Anthropic), "anthropic");
        assert!(matches!(kind_of(&Provider::OpenAI), ProviderKind::OpenAi));
    }
}

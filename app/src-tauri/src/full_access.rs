// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! The app's side of Full Access: consent, pairing, the on/off switch, and
//! running the worker's run_command through the add-on.
//!
//! Consent is stored with the copy version (fa.copy_version); turning Full
//! Access off forgets it, so turning it back on shows the explanation again.
//! The worker only gets run_command while the add-on is paired, connected
//! and switched on.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use pointhand_agent::policy::Risk;
use pointhand_fullaccess::client::{self, Client, Connected, Pairing};
use pointhand_fullaccess::{proto, win};
use rusqlite::Connection;
use serde::Serialize;
use serde_json::{json, Value};

use crate::command_log::{self, Decision, NewEntry, Origin};
use crate::shell_events::{self, ShellEvent};

/// Version of the consent text in i18n (fa.*). Raise it when the copy
/// changes materially; users then see the screen again.
pub const COPY_VERSION: &str = "1";
pub const DOWNLOAD_URL: &str = "https://github.com/ayzekhdawy/pointhand/releases";
pub const WINGET: &str = "winget install PointHand.FullAccess";
/// The add-on has no signed build on GitHub Releases or winget yet, and an
/// unsigned add-on refuses the app. Until it ships, Settings says so instead
/// of pointing to a download that does not exist.
pub const ADDON_AVAILABLE: bool = false;

#[derive(Default)]
struct State {
    client: Option<Arc<Client>>,
    pairing: Option<Pairing>,
    last_error: Option<String>,
}

fn state() -> &'static tokio::sync::Mutex<State> {
    static S: OnceLock<tokio::sync::Mutex<State>> = OnceLock::new();
    S.get_or_init(Default::default)
}

static DB: OnceLock<Mutex<Connection>> = OnceLock::new();
static APP: OnceLock<tauri::AppHandle> = OnceLock::new();
static ENABLED: AtomicBool = AtomicBool::new(false);

fn running() -> &'static Mutex<HashSet<u64>> {
    static R: OnceLock<Mutex<HashSet<u64>>> = OnceLock::new();
    R.get_or_init(Default::default)
}

fn cfg_get(key: &str) -> Option<String> {
    let c = DB.get()?.lock().ok()?;
    crate::database::get_config(&c, key).ok().flatten()
}

fn cfg_set(key: &str, value: &str) {
    if let Some(Ok(c)) = DB.get().map(|m| m.lock()) {
        let _ = crate::database::set_config(&c, key, value);
    }
}

/// Consent is current when it was given for this copy version.
pub fn consent_current(stored: Option<&str>) -> bool {
    stored == Some(COPY_VERSION)
}

fn consented() -> bool {
    consent_current(cfg_get("fa.copy_version").as_deref())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn publish_tools(connected: bool) {
    pointhand_agent::tools::set_shell_available(connected && ENABLED.load(Ordering::Acquire));
}

/// Opens the settings store, registers the Stop hook and reconnects when
/// Full Access was left on.
pub fn init(conn: Connection, app: tauri::AppHandle) {
    let _ = DB.set(Mutex::new(conn));
    let _ = APP.set(app);
    ENABLED.store(
        consented() && cfg_get("fa.enabled").as_deref() == Some("1"),
        Ordering::Release,
    );
    shell_events::set_stopper(Box::new(|id| {
        let n = match id {
            Some(i) => usize::from(running().lock().unwrap().contains(&i)),
            None => running().lock().unwrap().len(),
        };
        tauri::async_runtime::spawn(async move {
            let c = state().lock().await.client.clone();
            if let Some(c) = c {
                let _ = match id {
                    Some(i) => c.kill(i).await.map(|_| ()),
                    None => c.stop_all().await.map(|_| ()),
                };
            }
        });
        n
    }));
    if ENABLED.load(Ordering::Acquire) {
        tauri::async_runtime::spawn(async {
            let _ = connect(false).await;
        });
    }
}

async fn connect(pair: bool) -> Result<Option<String>, String> {
    let pipe = proto::pipe_name(&win::current_sid()?);
    let store = pointhand_agent::secrets::system_store();
    let mut st = state().lock().await;
    st.pairing = None;
    match client::connect(&pipe, win::dev_mode(), store, pair).await {
        Ok(Connected::Ready(c)) => {
            st.client = Some(Arc::new(c));
            st.last_error = None;
            publish_tools(true);
            Ok(None)
        }
        Ok(Connected::NeedsPairing(p)) => {
            let code = p.code.clone();
            st.client = None;
            st.pairing = Some(p);
            publish_tools(false);
            Ok(Some(code))
        }
        Err(e) => {
            st.client = None;
            st.last_error = Some(e.clone());
            publish_tools(false);
            Err(e)
        }
    }
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Status {
    pub consented: bool,
    pub copy_version: &'static str,
    pub enabled: bool,
    /// off, connected, pairing, not_found, error
    pub status: &'static str,
    pub addon_version: Option<String>,
    pub message: Option<String>,
    pub pairing_code: Option<String>,
    /// store or direct
    pub edition: &'static str,
    pub download_url: &'static str,
    pub winget: &'static str,
    /// False until the add-on is published (see ADDON_AVAILABLE).
    pub addon_available: bool,
    pub running: usize,
}

pub fn status_word(
    enabled: bool,
    connected: bool,
    pairing: bool,
    error: Option<&str>,
) -> &'static str {
    if !enabled {
        "off"
    } else if connected {
        "connected"
    } else if pairing {
        "pairing"
    } else if error.is_some_and(|e| e.starts_with("not_found")) {
        "not_found"
    } else {
        "error"
    }
}

#[tauri::command]
pub async fn fa_status() -> Status {
    let st = state().lock().await;
    let enabled = ENABLED.load(Ordering::Acquire);
    let connected = st.client.as_ref().is_some_and(|c| c.alive());
    Status {
        consented: consented(),
        copy_version: COPY_VERSION,
        enabled,
        status: status_word(
            enabled,
            connected,
            st.pairing.is_some(),
            st.last_error.as_deref(),
        ),
        addon_version: st.client.as_ref().map(|c| c.addon_version.clone()),
        message: st.last_error.clone(),
        pairing_code: st.pairing.as_ref().map(|p| p.code.clone()),
        edition: if win::package_family(std::process::id()).is_some() {
            "store"
        } else {
            "direct"
        },
        download_url: DOWNLOAD_URL,
        winget: WINGET,
        // Developer mode (POINTHAND_FULLACCESS_DEV=1) runs an unsigned add-on
        // built from source, so the full screen is shown for it.
        addon_available: ADDON_AVAILABLE || win::dev_mode(),
        running: running().lock().unwrap().len(),
    }
}

/// The user ticked the box and chose to turn Full Access on.
#[tauri::command]
pub async fn fa_consent() -> Result<Option<String>, String> {
    cfg_set("fa.copy_version", COPY_VERSION);
    cfg_set("fa.consent_ts", &now_ms().to_string());
    cfg_set("fa.enabled", "1");
    ENABLED.store(true, Ordering::Release);
    match connect(false).await {
        Ok(code) => Ok(code),
        // Not installed yet: consent stays; the page shows how to get it.
        Err(e) if e.starts_with("not_found") => Ok(None),
        Err(e) => Err(e),
    }
}

/// Turns Full Access off at once: the worker loses run_command, running
/// commands stop and the pipe closes. Consent is forgotten.
#[tauri::command]
pub async fn fa_disable() -> Result<(), String> {
    ENABLED.store(false, Ordering::Release);
    publish_tools(false);
    cfg_set("fa.enabled", "0");
    cfg_set("fa.copy_version", "");
    let mut st = state().lock().await;
    if let Some(c) = st.client.take() {
        let _ = c.stop_all().await;
    }
    if let Some(p) = st.pairing.take() {
        p.cancel().await;
    }
    Ok(())
}

#[tauri::command]
pub async fn fa_connect() -> Result<Option<String>, String> {
    if !ENABLED.load(Ordering::Acquire) {
        return Err("off: Full Access is switched off".into());
    }
    connect(false).await
}

#[tauri::command]
pub async fn fa_pair_start() -> Result<Option<String>, String> {
    if !ENABLED.load(Ordering::Acquire) {
        return Err("off: Full Access is switched off".into());
    }
    connect(true).await
}

#[tauri::command]
pub async fn fa_pair_confirm() -> Result<(), String> {
    let mut st = state().lock().await;
    let p = st.pairing.take().ok_or("no pairing in progress")?;
    let c = p.confirm().await?;
    st.client = Some(Arc::new(c));
    st.last_error = None;
    publish_tools(true);
    Ok(())
}

#[tauri::command]
pub async fn fa_pair_cancel() {
    let p = state().lock().await.pairing.take();
    if let Some(p) = p {
        p.cancel().await;
    }
}

#[tauri::command]
pub async fn fa_unpair() -> Result<(), String> {
    let c = state().lock().await.client.take();
    publish_tools(false);
    let store = pointhand_agent::secrets::system_store();
    match c {
        Some(c) => c.unpair(store.as_ref()).await,
        None => store.delete(proto::APP_SECRET),
    }
}

/// Model-facing result of one command.
pub fn result_text(exit: &Value) -> String {
    let mut out = json!({
        "exit_code": exit["exit_code"],
        "end": exit["end"]["kind"],
        "output": exit["text"],
        "truncated": exit["truncated"],
        "duration_ms": exit["duration_ms"],
    });
    if exit["end"]["kind"] == "waiting_for_input" {
        out["note"] = json!("The command asked for input and was stopped. PointHand never answers prompts or types passwords; ask the user to run it themselves.");
    }
    out.to_string()
}

fn workspace() -> Result<String, String> {
    let profile = std::env::var("USERPROFILE").map_err(|_| "USERPROFILE is not set".to_string())?;
    let dir = format!(r"{profile}\Documents\PointHand Workspace");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {dir}: {e}"))?;
    Ok(dir)
}

/// Runs the worker's run_command through the add-on. risk is the app's own
/// classification (with the user's Settings → Shell scope and lists); the
/// worker already asked the user for R2. The add-on judges with the default
/// scope and no lists, so a run also carries a confirmation token when the
/// add-on would ask but the user's own settings allow it.
/// Whether a run needs a token: the app approved it (R2 asked, or R0/R1
/// through the user's settings) and the add-on would otherwise ask.
fn needs_token(app: Risk, addon: Risk) -> bool {
    app == Risk::R2 || (addon == Risk::R2 && app != Risk::R3)
}

pub async fn run_for_task(args: &Value, risk: Risk) -> Result<String, String> {
    let client = state().lock().await.client.clone().filter(|c| c.alive()).ok_or(
        "full_access_off: Full Access is not connected. Tell the user it can be turned on in Settings → Full access, or do the work with the mouse and keyboard.",
    )?;
    let command = args["command"].as_str().unwrap_or("").trim().to_string();
    let shell = if args["shell"].as_str() == Some("cmd") {
        "cmd"
    } else {
        "powershell"
    };
    let cwd = match args["cwd"]
        .as_str()
        .map(str::trim)
        .filter(|c| !c.is_empty())
    {
        Some(c) => c.to_string(),
        None => workspace()?,
    };
    let timeout = args["timeout_s"].as_u64().unwrap_or(120).clamp(1, 1800);
    let mut msg = json!({ "command": command, "shell": shell, "cwd": cwd, "timeout_s": timeout });
    let approved = needs_token(
        risk,
        pointhand_fullaccess::gate::classify(&command, &cwd).risk,
    );
    if approved {
        msg["token"] = client.token(&command, &cwd, None).to_json();
    }
    let app = APP.get().cloned();
    let mut pane: Option<u64> = None;
    let started = std::time::Instant::now();
    let result = client
        .run(msg, |e| {
            let Some(app) = &app else { return };
            match e["type"].as_str() {
                Some("started") => {
                    let id = e["id"].as_u64().unwrap_or(0);
                    pane = Some(id);
                    running().lock().unwrap().insert(id);
                    shell_events::emit(
                        app,
                        &ShellEvent::Started {
                            id,
                            task_id: None,
                            title: "Task".into(),
                            command: command.clone(),
                            cwd: cwd.clone(),
                            risk: e["risk"].as_str().unwrap_or("R2").into(),
                            origin: "worker".into(),
                        },
                    );
                }
                Some("output") => {
                    if let Some(id) = pane {
                        shell_events::emit(
                            app,
                            &ShellEvent::Output {
                                id,
                                data: e["data"].as_str().unwrap_or("").into(),
                            },
                        );
                    }
                }
                _ => {}
            }
        })
        .await;
    if let Some(id) = pane {
        running().lock().unwrap().remove(&id);
    }
    let ms = started.elapsed().as_millis() as u64;
    let entry = |decision: Decision, exit_code: Option<i32>| NewEntry {
        task_id: None,
        origin: Origin::Worker,
        tool: "run_command".into(),
        command: command.clone(),
        cwd: cwd.clone(),
        risk,
        decision,
        exit_code,
        duration_ms: Some(ms),
    };
    match result {
        Ok(exit) => {
            if let (Some(app), Some(id)) = (&app, pane) {
                shell_events::emit(
                    app,
                    &ShellEvent::Ended {
                        id,
                        end: exit["end"]["kind"].as_str().unwrap_or("exited").into(),
                        exit_code: exit["exit_code"].as_i64().map(|c| c as i32),
                        duration_ms: exit["duration_ms"].as_u64().unwrap_or(ms),
                        prompt: exit["end"]["line"].as_str().map(String::from),
                    },
                );
            }
            let code = exit["exit_code"].as_i64().map(|c| c as i32);
            command_log::log(&entry(
                if approved {
                    Decision::Approved
                } else {
                    Decision::Auto
                },
                code,
            ));
            Ok(result_text(&exit))
        }
        Err(e) => {
            if let (Some(app), Some(id)) = (&app, pane) {
                shell_events::emit(
                    app,
                    &ShellEvent::Ended {
                        id,
                        end: "stopped".into(),
                        exit_code: None,
                        duration_ms: ms,
                        prompt: None,
                    },
                );
            }
            let refused = e.starts_with("refused")
                || e.starts_with("confirmation_required")
                || e.starts_with("token_");
            command_log::log(&entry(
                if refused {
                    Decision::Refused
                } else {
                    Decision::Auto
                },
                None,
            ));
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn token_follows_the_app_decision_and_the_addon_rules() {
        assert!(needs_token(Risk::R2, Risk::R2));
        assert!(needs_token(Risk::R2, Risk::R0));
        assert!(
            needs_token(Risk::R1, Risk::R2),
            "allowed in Settings, add-on would ask"
        );
        assert!(!needs_token(Risk::R1, Risk::R1));
        assert!(!needs_token(Risk::R0, Risk::R0));
        assert!(!needs_token(Risk::R3, Risk::R2));
    }
    use super::*;

    #[test]
    fn consent_needs_the_current_copy() {
        assert!(consent_current(Some(COPY_VERSION)));
        assert!(!consent_current(Some("")));
        assert!(!consent_current(Some("0")));
        assert!(!consent_current(None));
    }

    #[test]
    fn status_words() {
        assert_eq!(status_word(false, true, false, None), "off");
        assert_eq!(status_word(true, true, false, None), "connected");
        assert_eq!(status_word(true, false, true, None), "pairing");
        assert_eq!(
            status_word(true, false, false, Some("not_found: x")),
            "not_found"
        );
        assert_eq!(
            status_word(true, false, false, Some("auth_failed: x")),
            "error"
        );
    }

    #[test]
    fn result_text_explains_input_prompts() {
        let t = result_text(
            &json!({"exit_code": null, "end": {"kind": "waiting_for_input", "line": "Password:"}, "text": "x", "truncated": false, "duration_ms": 5}),
        );
        let v: Value = serde_json::from_str(&t).unwrap();
        assert_eq!(v["end"], "waiting_for_input");
        assert!(v["note"]
            .as_str()
            .unwrap()
            .contains("never answers prompts"));
        let t = result_text(
            &json!({"exit_code": 0, "end": {"kind": "exited"}, "text": "ok", "truncated": false, "duration_ms": 1}),
        );
        assert!(!t.contains("note"));
    }

    #[test]
    fn workspace_is_under_documents() {
        if std::env::var("USERPROFILE").is_ok() {
            assert!(workspace()
                .unwrap()
                .ends_with(r"Documents\PointHand Workspace"));
        }
    }
}

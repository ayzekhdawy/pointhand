// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Updates for the direct (installer) channel: the Tauri updater with signed
//! manifests on GitHub Releases. Checked a minute after start and then once a
//! day; "Update and restart" in the tray and in Settings → About. Never
//! installs while a task is unfinished. The Store channel builds without the
//! "updater" feature: the Store updates the app itself.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

pub const UPDATE_EVENT: &str = "pointhand://update";
const FIRST_CHECK_SECS: u64 = 60;
const CHECK_EVERY_SECS: u64 = 24 * 60 * 60;

static AVAILABLE: Mutex<Option<String>> = Mutex::new(None);

/// The tray's update item, relabelled when an update is found.
#[cfg_attr(not(feature = "updater"), allow(dead_code))]
pub struct UpdateMenu(pub tauri::menu::MenuItem<tauri::Wry>);

pub fn channel() -> &'static str {
    if cfg!(feature = "updater") {
        "direct"
    } else {
        "store"
    }
}

/// True when this build can update itself: the updater feature is on and the
/// config carries an updater public key (the release workflow adds it).
pub fn configured(config: &tauri::Config) -> bool {
    cfg!(feature = "updater")
        && config
            .plugins
            .0
            .get("updater")
            .and_then(|u| u.get("pubkey"))
            .and_then(|k| k.as_str())
            .is_some_and(|k| !k.trim().is_empty())
}

/// Updating restarts PointHand, so wait while any task is unfinished.
pub fn blocks_update(states: &[pointhand_agent::coordinator::board::TaskState]) -> bool {
    states.iter().any(|s| !s.is_finished())
}

fn busy(app: &AppHandle) -> bool {
    #[cfg(windows)]
    {
        if let Some(rt) = app.try_state::<std::sync::Arc<crate::tasks::TaskRuntime>>() {
            let states: Vec<_> = rt
                .coordinator
                .list_tasks()
                .iter()
                .map(|t| t.state)
                .collect();
            return blocks_update(&states);
        }
    }
    let _ = app;
    false
}

#[derive(Clone, Debug, Serialize)]
pub struct UpdateStatus {
    /// "direct" (installer) or "store".
    pub channel: &'static str,
    pub configured: bool,
    /// The newer version, when one was found.
    pub available: Option<String>,
    pub notes: Option<String>,
    /// A task is unfinished, so installing waits.
    pub busy: bool,
}

fn status(app: &AppHandle, notes: Option<String>) -> UpdateStatus {
    UpdateStatus {
        channel: channel(),
        configured: configured(app.config()),
        available: AVAILABLE.lock().unwrap().clone(),
        notes,
        busy: busy(app),
    }
}

#[cfg(feature = "updater")]
fn found(app: &AppHandle, version: Option<String>) {
    *AVAILABLE.lock().unwrap() = version.clone();
    if let Some(menu) = app.try_state::<UpdateMenu>() {
        let label = match &version {
            Some(v) => crate::tray_text::update_to(v, crate::tray_text::turkish()),
            None => crate::tray_text::label("update", crate::tray_text::turkish()).to_string(),
        };
        let _ = menu.0.set_text(label);
    }
    let _ = app.emit(UPDATE_EVENT, status(app, None));
}

#[cfg(feature = "updater")]
async fn check_now(app: &AppHandle) -> Result<Option<tauri_plugin_updater::Update>, String> {
    use tauri_plugin_updater::UpdaterExt;
    let update = app
        .updater()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())?;
    found(app, update.as_ref().map(|u| u.version.clone()));
    Ok(update)
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<UpdateStatus, String> {
    if !configured(app.config()) {
        return Ok(status(&app, None));
    }
    #[cfg(feature = "updater")]
    {
        let update = check_now(&app).await?;
        return Ok(status(&app, update.and_then(|u| u.body)));
    }
    #[allow(unreachable_code)]
    Ok(status(&app, None))
}

/// Downloads the update (its signature is checked by the updater) and
/// restarts. Refused while a task is unfinished.
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), String> {
    if !configured(app.config()) {
        return Err("This copy of PointHand does not update itself.".into());
    }
    if busy(&app) {
        return Err("A task is still running. PointHand updates after it finishes.".into());
    }
    #[cfg(feature = "updater")]
    {
        let update = check_now(&app).await?.ok_or("PointHand is up to date.")?;
        update
            .download_and_install(|_, _| {}, || {})
            .await
            .map_err(|e| e.to_string())?;
        app.restart();
    }
    #[allow(unreachable_code)]
    Err("This copy of PointHand does not update itself.".into())
}

/// Tray "Check for updates" / "Update to … and restart".
pub fn tray_clicked(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let has = AVAILABLE.lock().unwrap().is_some();
        let result = if has {
            update_install(app.clone()).await
        } else {
            update_check(app.clone()).await.map(|_| ())
        };
        if let Err(message) = result {
            let _ = app.emit(UPDATE_EVENT, serde_json::json!({ "error": message }));
            notify(&app, &message);
        } else if !has {
            let text = match AVAILABLE.lock().unwrap().clone() {
                Some(v) => {
                    format!("PointHand {v} is ready. Choose Update and restart in the tray.")
                }
                None => "PointHand is up to date.".to_string(),
            };
            notify(&app, &text);
        }
    });
}

fn notify(app: &AppHandle, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    let _ = app
        .notification()
        .builder()
        .title("PointHand")
        .body(body)
        .show();
}

/// Checks a minute after start and then daily (direct channel only).
pub fn start_background(app: &AppHandle) {
    if !configured(app.config()) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut wait = FIRST_CHECK_SECS;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
            wait = CHECK_EVERY_SECS;
            let before = AVAILABLE.lock().unwrap().clone();
            let _ = update_check(app.clone()).await;
            let after = AVAILABLE.lock().unwrap().clone();
            if after.is_some() && after != before {
                notify(
                    &app,
                    &format!(
                        "PointHand {} is ready. Choose Update and restart in the tray or in Settings → About.",
                        after.unwrap_or_default()
                    ),
                );
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use pointhand_agent::coordinator::board::TaskState;

    fn config(json: &str) -> tauri::Config {
        let mut c = tauri::Config::default();
        c.plugins = serde_json::from_str(json).unwrap();
        c
    }

    #[test]
    fn needs_the_feature_and_a_public_key() {
        assert!(!configured(&config("{}")));
        assert!(!configured(&config(r#"{"updater":{"pubkey":"  "}}"#)));
        let with_key = config(r#"{"updater":{"pubkey":"dW50cnVzdGVk","endpoints":["https://x"]}}"#);
        assert_eq!(configured(&with_key), cfg!(feature = "updater"));
    }

    #[test]
    fn unfinished_tasks_block_the_update() {
        assert!(!blocks_update(&[]));
        assert!(!blocks_update(&[
            TaskState::Done,
            TaskState::Failed,
            TaskState::Cancelled
        ]));
        for s in [
            TaskState::Queued,
            TaskState::Running,
            TaskState::WaitingUser,
            TaskState::Paused,
        ] {
            assert!(blocks_update(&[TaskState::Done, s]), "{s:?}");
        }
    }

    #[test]
    fn channel_follows_the_feature() {
        assert_eq!(channel() == "direct", cfg!(feature = "updater"));
    }
}

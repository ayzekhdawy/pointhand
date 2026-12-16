// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Store (MSIX) flavour extras.
//!
//! - Start with Windows goes through the package's StartupTask
//!   ("PointHandStartup" in the MSIX manifest) instead of Task Scheduler.
//! - Borderless window capture: a packaged app must ask the user before
//!   Windows lets it capture a window without the yellow capture border.
//!   PointHand asks once, with an explanation. If the user declines, the
//!   border stays and everything still works.

use std::sync::Mutex;

use rusqlite::Connection;

const ASKED_KEY: &str = "store.borderless_capture_asked";
const TASK_ID: &str = "PointHandStartup";

static DB: Mutex<Option<Connection>> = Mutex::new(None);

pub fn init(conn: Connection) {
    *DB.lock().unwrap() = Some(conn);
}

/// True in the Store build, which has no self-updater.
pub fn is_store() -> bool {
    crate::updater::channel() == "store"
}

#[cfg(windows)]
fn init_winrt() {
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
    // Already initialised on this thread is fine.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
}

// ─── Start with Windows (StartupTask) ────────────────────────────────────────

#[cfg(windows)]
mod startup {
    use super::{init_winrt, TASK_ID};
    use windows::core::HSTRING;
    use windows::ApplicationModel::{StartupTask, StartupTaskState};

    fn task() -> Result<StartupTask, String> {
        init_winrt();
        StartupTask::GetAsync(&HSTRING::from(TASK_ID))
            .and_then(|op| op.get())
            .map_err(|e| format!("Start with Windows is not available: {e}"))
    }

    fn on(state: StartupTaskState) -> bool {
        state == StartupTaskState::Enabled || state == StartupTaskState::EnabledByPolicy
    }

    pub fn is_enabled() -> Result<bool, String> {
        Ok(on(task()?.State().map_err(|e| e.to_string())?))
    }

    pub fn enable() -> Result<(), String> {
        let state = task()?
            .RequestEnableAsync()
            .and_then(|op| op.get())
            .map_err(|e| e.to_string())?;
        if on(state) {
            Ok(())
        } else if state == StartupTaskState::DisabledByUser {
            Err(
                "You turned PointHand off in Windows Settings, Apps, Startup. Turn it on there."
                    .to_string(),
            )
        } else if state == StartupTaskState::DisabledByPolicy {
            Err("Start with Windows is turned off by your organisation's policy.".to_string())
        } else {
            Err("Windows did not turn on start with Windows.".to_string())
        }
    }

    pub fn disable() -> Result<(), String> {
        let t = task()?;
        let state = t.State().map_err(|e| e.to_string())?;
        if state == StartupTaskState::EnabledByPolicy {
            return Err("Start with Windows is kept on by your organisation's policy.".to_string());
        }
        t.Disable().map_err(|e| e.to_string())
    }
}

pub fn startup_is_enabled() -> Result<bool, String> {
    #[cfg(windows)]
    return startup::is_enabled();
    #[cfg(not(windows))]
    #[allow(unreachable_code)]
    Ok(false)
}

pub fn startup_enable() -> Result<(), String> {
    #[cfg(windows)]
    return startup::enable();
    #[cfg(not(windows))]
    #[allow(unreachable_code)]
    Err("Start with Windows is only available on Windows.".to_string())
}

pub fn startup_disable() -> Result<(), String> {
    #[cfg(windows)]
    return startup::disable();
    #[cfg(not(windows))]
    #[allow(unreachable_code)]
    Ok(())
}

// ─── Borderless capture consent ─────────────────────────────────────────────

/// What the UI needs to decide whether to show the explanation.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct BorderlessStatus {
    /// Only the Store build asks.
    pub store: bool,
    /// The user has already answered (allowed or not now).
    pub asked: bool,
}

pub fn asked() -> bool {
    let guard = DB.lock().unwrap();
    guard
        .as_ref()
        .and_then(|c| crate::database::get_config(c, ASKED_KEY).ok().flatten())
        .map(|v| v == "1")
        .unwrap_or(false)
}

fn mark_asked() -> Result<(), String> {
    let guard = DB.lock().unwrap();
    let conn = guard.as_ref().ok_or("settings are not open")?;
    crate::database::set_config(conn, ASKED_KEY, "1").map_err(|e| e.to_string())
}

/// Asks Windows for borderless capture. Returns the status name; anything
/// but "allowed" leaves the capture border visible.
#[cfg(windows)]
fn request_borderless() -> String {
    use windows::Graphics::Capture::{GraphicsCaptureAccess, GraphicsCaptureAccessKind};
    use windows::Security::Authorization::AppCapabilityAccess::AppCapabilityAccessStatus as S;
    init_winrt();
    match GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)
        .and_then(|op| op.get())
    {
        Ok(S::Allowed) => "allowed",
        Ok(S::DeniedByUser) => "denied_by_user",
        Ok(S::DeniedBySystem) => "denied_by_system",
        Ok(S::NotDeclaredByApp) => "not_declared",
        Ok(_) => "prompt_required",
        Err(_) => "unavailable",
    }
    .to_string()
}

#[tauri::command]
pub fn borderless_capture_status() -> BorderlessStatus {
    BorderlessStatus {
        store: is_store(),
        asked: asked(),
    }
}

/// The user's answer to the explanation. "allow" asks Windows; either way
/// the question is not asked again.
#[tauri::command]
pub async fn borderless_capture_answer(allow: bool) -> Result<String, String> {
    mark_asked()?;
    if !allow || !is_store() {
        return Ok("not_requested".to_string());
    }
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(request_borderless)
            .await
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    #[allow(unreachable_code)]
    Ok("unavailable".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_serialises_for_the_ui() {
        let s = BorderlessStatus {
            store: true,
            asked: false,
        };
        assert_eq!(
            serde_json::to_value(&s).unwrap(),
            serde_json::json!({"store": true, "asked": false})
        );
        assert_eq!(TASK_ID, "PointHandStartup");
    }
}

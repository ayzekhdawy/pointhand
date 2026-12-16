// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Settings → Agent → Autonomy: Fluid (default) or Careful. Saved per
//! Windows user, mirrored to policy.json for the MCP server and the Full
//! Access add-on, and every change is written to the command log.

use std::sync::{Mutex, OnceLock, RwLock};

use pointhand_agent::autonomy::{Autonomy, AutonomyMode};
use pointhand_agent::policy::Risk;
use rusqlite::Connection;
use tauri::{AppHandle, Emitter};

use crate::command_log::{self, Decision, NewEntry, Origin};

const KEY: &str = "agent.autonomy";
pub const AUTONOMY_EVENT: &str = "pointhand://autonomy";

static DB: OnceLock<Mutex<Connection>> = OnceLock::new();
static APP: OnceLock<AppHandle> = OnceLock::new();

fn cache() -> &'static RwLock<Autonomy> {
    static C: OnceLock<RwLock<Autonomy>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// The stored choice; Fluid when missing or invalid.
pub fn parse_stored(text: Option<&str>) -> Autonomy {
    text.and_then(|s| serde_json::from_str::<Autonomy>(s).ok())
        .unwrap_or_default()
}

pub fn current() -> Autonomy {
    *cache().read().unwrap()
}

pub fn describe(a: &Autonomy) -> String {
    let base = match a.mode {
        AutonomyMode::Fluid => "Autonomy: Fluid (only money, permanent deletes outside the workspace and administrator rights ask)",
        AutonomyMode::Careful => "Autonomy: Careful (asks before every sensitive action)",
    };
    let s = a.always_ask;
    let on: Vec<&str> = [
        (s.messages, "messages"),
        (s.shell, "shell"),
        (s.delete, "delete"),
        (s.outside_files, "outside_files"),
        (s.stop_programs, "stop_programs"),
        (s.private_files, "private_files"),
        (s.open_apps, "open_apps"),
        (s.sensitive, "sensitive"),
    ]
    .into_iter()
    .filter_map(|(v, n)| v.then_some(n))
    .collect();
    if on.is_empty() {
        base.to_string()
    } else {
        format!("{base}; always ask: {}", on.join(", "))
    }
}

pub fn init(conn: Connection, app: AppHandle) {
    let stored = crate::database::get_config(&conn, KEY).ok().flatten();
    *cache().write().unwrap() = parse_stored(stored.as_deref());
    let _ = DB.set(Mutex::new(conn));
    let _ = APP.set(app);
    crate::policy_file::write();
}

#[tauri::command]
pub fn get_autonomy() -> Autonomy {
    current()
}

#[tauri::command]
pub fn set_autonomy(autonomy: Autonomy) -> Result<Autonomy, String> {
    let old = current();
    {
        let db = DB.get().ok_or("settings are not open")?;
        let conn = db.lock().map_err(|_| "settings are busy")?;
        let json = serde_json::to_string(&autonomy).map_err(|e| e.to_string())?;
        crate::database::set_config(&conn, KEY, &json).map_err(|e| e.to_string())?;
    }
    *cache().write().unwrap() = autonomy;
    if old != autonomy {
        command_log::log(&NewEntry {
            task_id: None,
            origin: Origin::Worker,
            tool: "autonomy".into(),
            command: describe(&autonomy),
            cwd: String::new(),
            risk: Risk::R0,
            decision: Decision::Auto,
            exit_code: None,
            duration_ms: None,
        });
    }
    crate::policy_file::write();
    if let Some(app) = APP.get() {
        let _ = app.emit(AUTONOMY_EVENT, autonomy);
    }
    Ok(autonomy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fluid_is_the_default_and_bad_values_fall_back_to_it() {
        assert_eq!(parse_stored(None), Autonomy::FLUID);
        assert_eq!(parse_stored(Some("garbage")), Autonomy::FLUID);
        assert_eq!(
            parse_stored(Some(r#"{"mode":"careful"}"#)),
            Autonomy::CAREFUL
        );
        assert_eq!(
            parse_stored(Some(r#"{"mode":"reckless"}"#)),
            Autonomy::FLUID
        );
    }

    #[test]
    fn both_modes_are_described_for_the_log() {
        assert!(describe(&Autonomy::FLUID).contains("Fluid"));
        assert!(describe(&Autonomy::CAREFUL).contains("Careful"));
        let mut a = Autonomy::FLUID;
        a.always_ask.shell = true;
        assert!(describe(&a).ends_with("always ask: shell"));
    }
}

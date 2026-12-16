// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Settings → Shell: the workspace scope and the user's always-allowed and
//! blocked commands. Only the Settings window changes these; nothing the
//! agent reads (pages, files, command output) can add entries. The types
//! and validation live in pointhand_agent::user_policy, shared with the MCP
//! host and the Full Access add-on (see policy_file.rs).
//!
//! The scope also applies to the native file tools: writing outside it
//! always asks first, and deleting always asks.

use std::sync::{Mutex, OnceLock, RwLock};

use pointhand_agent::paths::Scope;
use pointhand_agent::shell::ShellLists;
pub use pointhand_agent::user_policy::{drives, ShellSettings};
use rusqlite::Connection;

const KEY: &str = "shell.settings";

static DB: OnceLock<Mutex<Connection>> = OnceLock::new();

fn cache() -> &'static RwLock<ShellSettings> {
    static C: OnceLock<RwLock<ShellSettings>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// The stored settings, validated; defaults when missing or invalid.
pub fn parse_stored(text: Option<&str>) -> ShellSettings {
    text.and_then(|s| serde_json::from_str::<ShellSettings>(s).ok())
        .and_then(|s| s.validated().ok())
        .unwrap_or_default()
}

pub fn init(conn: Connection) {
    let stored = crate::database::get_config(&conn, KEY).ok().flatten();
    *cache().write().unwrap() = parse_stored(stored.as_deref());
    let _ = DB.set(Mutex::new(conn));
}

pub fn current() -> ShellSettings {
    cache().read().unwrap().clone()
}

pub fn scope() -> Scope {
    current().scope_with(&drives())
}

pub fn lists() -> ShellLists {
    current().lists()
}

#[tauri::command]
pub fn get_shell_settings() -> ShellSettings {
    current()
}

#[tauri::command]
pub fn set_shell_settings(settings: ShellSettings) -> Result<ShellSettings, String> {
    let s = settings.validated()?;
    let db = DB.get().ok_or("settings are not open")?;
    let conn = db.lock().map_err(|_| "settings are busy")?;
    let json = serde_json::to_string(&s).map_err(|e| e.to_string())?;
    crate::database::set_config(&conn, KEY, &json).map_err(|e| e.to_string())?;
    *cache().write().unwrap() = s.clone();
    drop(conn);
    crate::policy_file::write();
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pointhand_agent::policy::Risk;
    use pointhand_agent::shell::classify_command_with;
    use pointhand_agent::user_policy::{AllowRow, ScopeChoice};

    fn row(command: &str, folder: &str) -> AllowRow {
        AllowRow {
            command: command.into(),
            folder: folder.into(),
        }
    }

    #[test]
    fn stored_text_is_validated_with_defaults_on_error() {
        assert_eq!(parse_stored(None), ShellSettings::default());
        assert_eq!(parse_stored(Some("garbage")), ShellSettings::default());
        assert_eq!(
            parse_stored(Some(r#"{"deny":["*"]}"#)),
            ShellSettings::default()
        );
        let s = parse_stored(Some(r#"{"scope":"computer","deny":[" curl * "]}"#));
        assert_eq!(s.scope, ScopeChoice::Computer);
        assert_eq!(s.deny, vec!["curl *"]);
    }

    fn env(k: &str) -> Option<String> {
        (k == "USERPROFILE").then(|| r"C:\Users\ayse".to_string())
    }

    fn classify(cmd: &str, cwd: &str, s: &ShellSettings) -> Risk {
        let scope = s.scope_with(&[r"C:\".into(), r"D:\".into()]);
        classify_command_with(
            cmd,
            cwd,
            &scope,
            &s.lists(),
            pointhand_agent::shell::ShellRules::standard(),
            pointhand_agent::paths::PathRules::standard(),
            &env,
        )
        .risk
    }

    #[test]
    fn whole_computer_lifts_writes_but_deletes_still_ask() {
        let folders = ShellSettings::default();
        let computer = ShellSettings {
            scope: ScopeChoice::Computer,
            ..Default::default()
        };
        let write = r"New-Item -ItemType Directory D:\Projects\new";
        assert_eq!(classify(write, r"D:\Projects", &folders), Risk::R2);
        assert_eq!(classify(write, r"D:\Projects", &computer), Risk::R1);
        assert_eq!(
            classify(
                r"Remove-Item D:\Projects\old.txt",
                r"D:\Projects",
                &computer
            ),
            Risk::R2
        );
        assert_eq!(
            classify(r"Set-Content C:\Windows\win.ini x", r"C:\", &computer),
            Risk::R3,
            "system folders keep their rule"
        );
    }

    #[test]
    fn lists_are_honoured_and_deny_wins() {
        let s = ShellSettings {
            scope: ScopeChoice::Folders,
            allow: vec![row("npm install", r"D:\proj")],
            deny: vec!["npm install*".into()],
        };
        assert_eq!(
            classify("npm install", r"D:\proj", &s),
            Risk::R3,
            "deny beats allow"
        );
        let s = ShellSettings { deny: vec![], ..s };
        assert_eq!(classify("npm install", r"D:\proj", &s), Risk::R1);
        assert_eq!(classify("npm install", r"D:\other", &s), Risk::R2);
    }
}

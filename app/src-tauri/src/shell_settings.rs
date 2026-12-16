// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Settings → Shell: the workspace scope and the user's always-allowed and
//! blocked commands. Only the Settings window changes these; nothing the
//! agent reads (pages, files, command output) can add entries.
//!
//! The scope also applies to the native file tools: writing outside it
//! always asks first, and deleting always asks.

use std::sync::{Mutex, OnceLock, RwLock};

use pointhand_agent::paths::Scope;
use pointhand_agent::shell::{AllowEntry, ShellLists};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

pub const MAX_ENTRIES: usize = 200;
pub const MAX_PATTERN: usize = 300;
const KEY: &str = "shell.settings";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScopeChoice {
    /// Only the PointHand Workspace folder.
    #[default]
    Folders,
    /// Every drive (system folders and private data keep their own rules).
    Computer,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowRow {
    pub command: String,
    pub folder: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellSettings {
    #[serde(default)]
    pub scope: ScopeChoice,
    #[serde(default)]
    pub allow: Vec<AllowRow>,
    #[serde(default)]
    pub deny: Vec<String>,
}

fn absolute(folder: &str) -> bool {
    let b = folder.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
        || folder.starts_with('%')
}

impl ShellSettings {
    /// Trims entries and rejects anything that could not match safely.
    pub fn validated(mut self) -> Result<Self, String> {
        if self.allow.len() > MAX_ENTRIES || self.deny.len() > MAX_ENTRIES {
            return Err(format!("at most {MAX_ENTRIES} entries per list"));
        }
        for row in &mut self.allow {
            row.command = row.command.trim().to_string();
            row.folder = row.folder.trim().to_string();
            if row.command.is_empty() || row.command.len() > MAX_PATTERN {
                return Err("an always-allowed command is empty or too long".into());
            }
            if row.command.contains('*') {
                return Err("always-allowed commands must be exact (no *)".into());
            }
            if !absolute(&row.folder) {
                return Err(format!("{} is not a full folder path", row.folder));
            }
        }
        for p in &mut self.deny {
            *p = p.trim().to_string();
            if p.is_empty() || p.len() > MAX_PATTERN {
                return Err("a blocked pattern is empty or too long".into());
            }
            if p.chars().all(|c| c == '*' || c.is_whitespace()) {
                return Err("a blocked pattern needs some text besides *".into());
            }
        }
        self.allow.dedup();
        self.deny.dedup();
        Ok(self)
    }

    pub fn lists(&self) -> ShellLists {
        ShellLists {
            allow: self
                .allow
                .iter()
                .map(|r| AllowEntry {
                    command: r.command.clone(),
                    folder: r.folder.clone(),
                })
                .collect(),
            deny: self.deny.clone(),
        }
    }

    pub fn scope_with(&self, drives: &[String]) -> Scope {
        let mut scope = Scope::default();
        if self.scope == ScopeChoice::Computer {
            scope.roots.extend(drives.iter().cloned());
        }
        scope
    }
}

/// Drive roots that exist ("C:\", "D:\", …).
pub fn drives() -> Vec<String> {
    (b'A'..=b'Z')
        .map(|c| format!("{}:\\", c as char))
        .filter(|d| std::path::Path::new(d).exists())
        .collect()
}

static DB: OnceLock<Mutex<Connection>> = OnceLock::new();

fn cache() -> &'static RwLock<ShellSettings> {
    static C: OnceLock<RwLock<ShellSettings>> = OnceLock::new();
    C.get_or_init(Default::default)
}

pub fn init(conn: Connection) {
    let stored = crate::database::get_config(&conn, KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<ShellSettings>(&s).ok())
        .and_then(|s| s.validated().ok())
        .unwrap_or_default();
    *cache().write().unwrap() = stored;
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
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pointhand_agent::policy::Risk;
    use pointhand_agent::shell::classify_command_with;

    fn row(command: &str, folder: &str) -> AllowRow {
        AllowRow {
            command: command.into(),
            folder: folder.into(),
        }
    }

    #[test]
    fn validation_trims_and_rejects_unsafe_entries() {
        let s = ShellSettings {
            scope: ScopeChoice::Folders,
            allow: vec![row("  npm install  ", r" C:\proj ")],
            deny: vec![" curl * ".into()],
        }
        .validated()
        .unwrap();
        assert_eq!(s.allow[0], row("npm install", r"C:\proj"));
        assert_eq!(s.deny, vec!["curl *"]);
        assert!(ShellSettings {
            allow: vec![row("", r"C:\x")],
            ..Default::default()
        }
        .validated()
        .is_err());
        assert!(ShellSettings {
            allow: vec![row("npm *", r"C:\x")],
            ..Default::default()
        }
        .validated()
        .is_err());
        assert!(ShellSettings {
            allow: vec![row("npm i", "relative")],
            ..Default::default()
        }
        .validated()
        .is_err());
        assert!(ShellSettings {
            deny: vec!["*".into()],
            ..Default::default()
        }
        .validated()
        .is_err());
        assert!(ShellSettings {
            deny: vec!["x".repeat(MAX_PATTERN + 1)],
            ..Default::default()
        }
        .validated()
        .is_err());
        assert!(ShellSettings {
            deny: vec!["a".into(); MAX_ENTRIES + 1],
            ..Default::default()
        }
        .validated()
        .is_err());
    }

    #[test]
    fn stored_json_round_trips_and_defaults_to_folders() {
        let s = ShellSettings {
            scope: ScopeChoice::Computer,
            allow: vec![row("npm test", r"C:\p")],
            deny: vec!["git push*".into()],
        };
        let back: ShellSettings =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        let empty: ShellSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.scope, ScopeChoice::Folders);
    }

    #[test]
    fn scope_choice_sets_the_roots() {
        let drives = vec![r"C:\".to_string(), r"D:\".to_string()];
        let folders = ShellSettings::default().scope_with(&drives);
        assert_eq!(folders, Scope::default());
        let computer = ShellSettings {
            scope: ScopeChoice::Computer,
            ..Default::default()
        }
        .scope_with(&drives);
        assert_eq!(computer.roots.len(), 3);
        assert!(computer.roots.contains(&r"D:\".to_string()));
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
        assert_eq!(
            classify("npm install", r"D:\proj", &s),
            Risk::R1,
            "allowed in its folder"
        );
        assert_eq!(
            classify("npm install", r"D:\other", &s),
            Risk::R2,
            "only in that folder"
        );
    }
}

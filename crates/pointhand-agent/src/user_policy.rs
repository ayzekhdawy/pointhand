// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! The owner's per-user policy choices: Settings → Shell (workspace scope,
//! always-allowed and blocked commands) and Developer mode.
//!
//! The app is the only writer. It stores them in its database and mirrors
//! them to %APPDATA%\com.pointhand.app\policy.json, so the MCP host and the
//! Full Access add-on apply the same choices. That folder is private data
//! for every PointHand tool (sensitive-paths.toml), so no agent can change
//! it. Readers treat the file as read-only, validate it and fall back to the
//! defaults when it is missing, too large or invalid.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::autonomy::Autonomy;
use crate::devmode::{DevMode, DevSwitches};
use crate::paths::Scope;
use crate::shell::{AllowEntry, ShellLists};

pub const APP_DIR: &str = "com.pointhand.app";
pub const FILE: &str = "policy.json";
pub const VERSION: u32 = 1;
pub const MAX_ENTRIES: usize = 200;
pub const MAX_PATTERN: usize = 300;
const MAX_FILE: u64 = 1 << 20;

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserPolicy {
    pub version: u32,
    #[serde(default)]
    pub shell: ShellSettings,
    #[serde(default)]
    pub dev: DevMode,
    /// Fluid (default) or Careful.
    #[serde(default)]
    pub autonomy: Autonomy,
    /// Settings → Phones.
    #[serde(default)]
    pub phone: PhoneSettings,
}

/// Settings → Phones choices the MCP host applies too.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhoneSettings {
    /// Android packages PointHand must not act in (refused, like blocked apps).
    pub blocked_packages: Vec<String>,
}

impl PhoneSettings {
    /// Drops entries that are not package names and duplicates.
    pub fn normalized(mut self) -> Self {
        let mut seen = std::collections::HashSet::new();
        self.blocked_packages = self
            .blocked_packages
            .into_iter()
            .map(|p| p.trim().to_string())
            .filter(|p| pointhand_phone::input::check_package(p).is_ok())
            .filter(|p| seen.insert(p.to_ascii_lowercase()))
            .take(500)
            .collect();
        self
    }
}

impl Default for UserPolicy {
    fn default() -> Self {
        Self {
            version: VERSION,
            shell: ShellSettings::default(),
            dev: DevMode::default(),
            autonomy: Autonomy::default(),
            phone: PhoneSettings::default(),
        }
    }
}

impl UserPolicy {
    /// %APPDATA%\com.pointhand.app\policy.json
    pub fn path_with(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
        let base = env("APPDATA").filter(|a| !a.trim().is_empty())?;
        Some(PathBuf::from(base).join(APP_DIR).join(FILE))
    }

    pub fn path() -> Option<PathBuf> {
        Self::path_with(&|n| std::env::var(n).ok())
    }

    /// The file's choices; each part falls back to its defaults when it is
    /// invalid, and everything does when the file is not ours.
    pub fn parse(text: &str) -> Self {
        let Ok(raw) = serde_json::from_str::<serde_json::Value>(text) else {
            return Self::default();
        };
        if raw.get("version").and_then(|v| v.as_u64()) != Some(VERSION as u64) {
            return Self::default();
        }
        let shell = raw
            .get("shell")
            .cloned()
            .and_then(|v| serde_json::from_value::<ShellSettings>(v).ok())
            .and_then(|s| s.validated().ok())
            .unwrap_or_default();
        let dev = raw
            .get("dev")
            .cloned()
            .and_then(|v| serde_json::from_value::<DevMode>(v).ok())
            .map(DevMode::normalized)
            .unwrap_or_default();
        let autonomy = raw
            .get("autonomy")
            .cloned()
            .and_then(|v| serde_json::from_value::<Autonomy>(v).ok())
            .unwrap_or_default();
        let phone = raw
            .get("phone")
            .cloned()
            .and_then(|v| serde_json::from_value::<PhoneSettings>(v).ok())
            .map(PhoneSettings::normalized)
            .unwrap_or_default();
        Self {
            version: VERSION,
            shell,
            dev,
            autonomy,
            phone,
        }
    }

    pub fn load_from(path: &std::path::Path) -> Self {
        match std::fs::metadata(path) {
            Ok(m) if m.is_file() && m.len() <= MAX_FILE => std::fs::read_to_string(path)
                .map(|t| Self::parse(&t))
                .unwrap_or_default(),
            _ => Self::default(),
        }
    }

    /// The current choices (defaults when there is no valid file).
    pub fn load() -> Self {
        Self::path()
            .map(|p| Self::load_from(&p))
            .unwrap_or_default()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".into())
    }

    /// Writes the file (the app only): a temporary file, then a rename.
    pub fn save_to(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, self.to_json())?;
        std::fs::rename(&tmp, path)
    }

    pub fn scope(&self) -> Scope {
        self.shell.scope_with(&drives())
    }

    pub fn lists(&self) -> ShellLists {
        self.shell.lists()
    }

    pub fn dev(&self) -> DevSwitches {
        self.dev.effective()
    }

    /// Risk class for a shell command under these choices.
    /// Risk class for a shell command under these choices, autonomy
    /// included (Fluid runs most R2 commands directly).
    pub fn classify_command(&self, command: &str, cwd: &str) -> crate::policy::Decision {
        let dev = self.dev();
        let d =
            crate::shell::classify_command_dev(command, cwd, &self.scope(), &self.lists(), &dev);
        crate::autonomy::AutonomyRules::standard().apply(d, &self.autonomy, &dev)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::Risk;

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
        let bad = |s: ShellSettings| s.validated().is_err();
        assert!(bad(ShellSettings {
            allow: vec![row("", r"C:\x")],
            ..Default::default()
        }));
        assert!(bad(ShellSettings {
            allow: vec![row("npm *", r"C:\x")],
            ..Default::default()
        }));
        assert!(bad(ShellSettings {
            allow: vec![row("npm i", "relative")],
            ..Default::default()
        }));
        assert!(bad(ShellSettings {
            deny: vec!["*".into()],
            ..Default::default()
        }));
        assert!(bad(ShellSettings {
            deny: vec!["x".repeat(MAX_PATTERN + 1)],
            ..Default::default()
        }));
        assert!(bad(ShellSettings {
            deny: vec!["a".into(); MAX_ENTRIES + 1],
            ..Default::default()
        }));
    }

    #[test]
    fn scope_choice_sets_the_roots() {
        let drives = vec![r"C:\".to_string(), r"D:\".to_string()];
        assert_eq!(
            ShellSettings::default().scope_with(&drives),
            Scope::default()
        );
        let computer = ShellSettings {
            scope: ScopeChoice::Computer,
            ..Default::default()
        }
        .scope_with(&drives);
        assert_eq!(computer.roots.len(), 3);
    }

    #[test]
    fn the_file_round_trips() {
        let mut p = UserPolicy::default();
        p.shell.scope = ScopeChoice::Computer;
        p.shell.deny = vec!["git push*".into()];
        p.dev.enabled = true;
        p.dev.switches.allow_elevation = true;
        assert_eq!(UserPolicy::parse(&p.to_json()), p);
        let dir = std::env::temp_dir().join(format!("ph-policy-{}", std::process::id()));
        let path = dir.join(APP_DIR).join(FILE);
        p.save_to(&path).unwrap();
        assert_eq!(UserPolicy::load_from(&path), p);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_corrupt_or_foreign_files_mean_defaults() {
        assert_eq!(UserPolicy::parse("not json"), UserPolicy::default());
        assert_eq!(UserPolicy::parse("{}"), UserPolicy::default());
        assert_eq!(
            UserPolicy::parse(r#"{"version":2,"dev":{"enabled":true}}"#),
            UserPolicy::default()
        );
        assert_eq!(
            UserPolicy::load_from(std::path::Path::new("Z:/no/such/policy.json")),
            UserPolicy::default()
        );
        // An invalid part falls back alone.
        let p = UserPolicy::parse(
            r#"{"version":1,"shell":{"deny":["*"]},"dev":{"enabled":true,"switches":{"shell_deletes":true}}}"#,
        );
        assert_eq!(p.shell, ShellSettings::default());
        assert!(p.dev().shell_deletes);
        // Switches without the master switch are dropped.
        let p = UserPolicy::parse(
            r#"{"version":1,"dev":{"enabled":false,"switches":{"allow_elevation":true}}}"#,
        );
        assert_eq!(p.dev, DevMode::default());
    }

    #[test]
    fn the_path_is_under_appdata() {
        let p = UserPolicy::path_with(&|n| {
            (n == "APPDATA").then(|| r"C:\Users\a\AppData\Roaming".to_string())
        })
        .unwrap();
        assert!(
            p.ends_with(r"com.pointhand.app\policy.json")
                || p.ends_with("com.pointhand.app/policy.json")
        );
        assert!(UserPolicy::path_with(&|_| None).is_none());
    }

    #[test]
    fn phone_settings_round_trip_and_drop_bad_entries() {
        let text = r#"{"version":$V,"phone":{"blocked_packages":["com.instagram.android"," com.instagram.android ","rm -rf","com.tiktok"]}}"#
            .replace("$V", &VERSION.to_string());
        let p = UserPolicy::parse(&text);
        assert_eq!(
            p.phone.blocked_packages,
            vec!["com.instagram.android", "com.tiktok"]
        );
        assert_eq!(UserPolicy::parse(&p.to_json()), p);
    }

    #[test]
    fn classification_uses_the_choices() {
        let mut p = UserPolicy {
            autonomy: Autonomy::CAREFUL,
            ..UserPolicy::default()
        };
        let cmd = "Start-Process powershell -Verb RunAs";
        assert_eq!(p.classify_command(cmd, r"C:\").risk, Risk::R3);
        p.dev.enabled = true;
        p.dev.switches.allow_elevation = true;
        assert_eq!(p.classify_command(cmd, r"C:\").risk, Risk::R2);
        p.shell.deny = vec!["git status*".into()];
        assert_eq!(p.classify_command("git status", r"C:\").risk, Risk::R3);
    }

    #[test]
    fn autonomy_defaults_to_fluid_and_applies_to_commands() {
        let p = UserPolicy::default();
        assert!(p.autonomy.is_fluid());
        assert_eq!(
            UserPolicy::parse(r#"{"version":1}"#).autonomy,
            Autonomy::FLUID
        );
        let careful = UserPolicy::parse(r#"{"version":1,"autonomy":{"mode":"careful"}}"#);
        assert_eq!(careful.autonomy, Autonomy::CAREFUL);
        assert_eq!(
            UserPolicy::parse(r#"{"version":1,"autonomy":{"mode":"wild"}}"#).autonomy,
            Autonomy::FLUID
        );
        // git push asks in Careful, runs in Fluid; a permanent delete outside
        // the workspace asks in both; system folders stay refused.
        assert_eq!(
            careful
                .classify_command("git push origin main", r"D:\p")
                .risk,
            Risk::R2
        );
        assert_eq!(
            p.classify_command("git push origin main", r"D:\p").risk,
            Risk::R1
        );
        assert_eq!(
            p.classify_command(r"Remove-Item D:\p\a.txt", r"D:\p").risk,
            Risk::R2
        );
        assert_eq!(
            p.classify_command(r"del C:\Windows\win.ini", r"C:\").risk,
            Risk::R3
        );
        // A chain cannot hide the delete behind another R2 part.
        assert_eq!(
            p.classify_command(r"git push; Remove-Item D:\p\a.txt", r"D:\p")
                .risk,
            Risk::R2
        );
    }
}

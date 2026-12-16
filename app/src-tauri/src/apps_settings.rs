// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Settings → Agent → Allowed apps. By default PointHand may work in every
//! app except the ones you turn off; you can switch to "only these apps".
//! Password managers and Windows sign-in and security prompts are always
//! off, whatever this says (pointhand_agent::policy). Only the Settings
//! window and the first-run wizard change this list.

use std::sync::{Mutex, OnceLock, RwLock};

use pointhand_agent::policy::{ActionContext, Policy};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const KEY: &str = "agent.allowed_apps";
const MAX_APPS: usize = 200;
const MAX_NAME: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppsMode {
    /// Every app except `apps`.
    #[default]
    AllExcept,
    /// Only `apps`.
    Only,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowedApps {
    #[serde(default)]
    pub mode: AppsMode,
    /// Process names, lower case, without ".exe".
    #[serde(default)]
    pub apps: Vec<String>,
}

/// "C:\\Apps\\Slack.EXE" → "slack". None when it is not a plausible name.
pub fn normalize(name: &str) -> Option<String> {
    let base = name.trim().rsplit(['\\', '/']).next().unwrap_or("").trim();
    let lower = base.to_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower).trim();
    let ok = !stem.is_empty()
        && stem.chars().count() <= MAX_NAME
        && !stem
            .chars()
            .any(|c| c.is_control() || ":*?\"<>|".contains(c));
    ok.then(|| stem.to_string())
}

impl AllowedApps {
    pub fn validated(self) -> Result<Self, String> {
        let mut apps: Vec<String> = Vec::new();
        for raw in &self.apps {
            let name = normalize(raw).ok_or_else(|| format!("\"{raw}\" is not an app name"))?;
            if !apps.contains(&name) {
                apps.push(name);
            }
        }
        if apps.len() > MAX_APPS {
            return Err(format!("At most {MAX_APPS} apps"));
        }
        if self.mode == AppsMode::Only && apps.is_empty() {
            return Err("Add at least one app, or allow every app".into());
        }
        Ok(Self {
            mode: self.mode,
            apps,
        })
    }

    /// The POINTHAND_ALLOW value for MCP clients ("only these apps" only).
    pub fn allow_env(&self) -> Option<String> {
        (self.mode == AppsMode::Only).then(|| {
            self.apps
                .iter()
                .map(|a| format!("{a}.exe"))
                .collect::<Vec<_>>()
                .join(",")
        })
    }

    /// Puts the list into a policy context.
    pub fn apply(&self, ctx: &mut ActionContext) {
        match self.mode {
            AppsMode::AllExcept => {
                ctx.allow_list = None;
                ctx.blocked_apps = (!self.apps.is_empty()).then(|| self.apps.clone());
            }
            AppsMode::Only => {
                ctx.allow_list = Some(self.apps.clone());
                ctx.blocked_apps = None;
            }
        }
    }
}

static DB: OnceLock<Mutex<Connection>> = OnceLock::new();

fn cache() -> &'static RwLock<AllowedApps> {
    static C: OnceLock<RwLock<AllowedApps>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// The stored list, validated; every app allowed when missing or invalid
/// (the built-in refusals still apply).
pub fn parse_stored(text: Option<&str>) -> AllowedApps {
    text.and_then(|s| serde_json::from_str::<AllowedApps>(s).ok())
        .and_then(|s| s.validated().ok())
        .unwrap_or_default()
}

pub fn init(conn: Connection) {
    let stored = crate::database::get_config(&conn, KEY).ok().flatten();
    *cache().write().unwrap() = parse_stored(stored.as_deref());
    let _ = DB.set(Mutex::new(conn));
}

pub fn current() -> AllowedApps {
    cache().read().unwrap().clone()
}

/// Names from a list_windows answer, without duplicates or apps that are
/// always off, sorted.
pub fn open_app_names(windows: &Value, off_limits: &[String]) -> Vec<String> {
    let mut names: Vec<String> = windows
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|w| w.get("app").and_then(Value::as_str))
                .filter_map(normalize)
                .filter(|n| !off_limits.contains(n))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names.dedup();
    names
}

#[tauri::command]
pub fn get_allowed_apps() -> Value {
    json!({
        "settings": current(),
        "always_off": Policy::standard().off_limits_apps(),
    })
}

#[tauri::command]
pub fn set_allowed_apps(settings: AllowedApps) -> Result<AllowedApps, String> {
    let s = settings.validated()?;
    let db = DB.get().ok_or("settings are not open")?;
    let conn = db.lock().map_err(|_| "settings are busy")?;
    let json = serde_json::to_string(&s).map_err(|e| e.to_string())?;
    crate::database::set_config(&conn, KEY, &json).map_err(|e| e.to_string())?;
    *cache().write().unwrap() = s.clone();
    Ok(s)
}

/// Apps with a window open now, to pick from.
#[tauri::command]
pub async fn list_open_apps() -> Vec<String> {
    let off = Policy::standard().off_limits_apps();
    match crate::tasks::host("list_windows", json!({})).await {
        Ok(list) => open_app_names(&list, &off),
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_folded_to_process_stems() {
        assert_eq!(normalize("C:\\Apps\\Slack.EXE").as_deref(), Some("slack"));
        assert_eq!(normalize(" notepad ").as_deref(), Some("notepad"));
        assert_eq!(normalize(""), None);
        assert_eq!(normalize("a|b"), None);
        assert_eq!(normalize(&"x".repeat(65)), None);
    }

    #[test]
    fn validation_dedupes_and_needs_an_app_in_only_mode() {
        let s = AllowedApps {
            mode: AppsMode::AllExcept,
            apps: vec!["Slack.exe".into(), "slack".into()],
        };
        assert_eq!(s.validated().unwrap().apps, vec!["slack"]);
        let only = AllowedApps {
            mode: AppsMode::Only,
            apps: vec![],
        };
        assert!(only.validated().is_err());
        let bad = AllowedApps {
            mode: AppsMode::AllExcept,
            apps: vec!["a?b".into()],
        };
        assert!(bad.validated().is_err());
    }

    #[test]
    fn stored_text_falls_back_to_every_app() {
        assert_eq!(parse_stored(None), AllowedApps::default());
        assert_eq!(parse_stored(Some("{nope")), AllowedApps::default());
        let s = parse_stored(Some(r#"{"mode":"only","apps":["Notepad.exe"]}"#));
        assert_eq!(s.mode, AppsMode::Only);
        assert_eq!(s.apps, vec!["notepad"]);
    }

    #[test]
    fn apply_sets_the_policy_lists() {
        let mut ctx = ActionContext::default();
        let off = AllowedApps {
            mode: AppsMode::AllExcept,
            apps: vec!["slack".into()],
        };
        off.apply(&mut ctx);
        assert_eq!(ctx.blocked_apps, Some(vec!["slack".to_string()]));
        assert_eq!(ctx.allow_list, None);
        assert_eq!(off.allow_env(), None);
        let only = AllowedApps {
            mode: AppsMode::Only,
            apps: vec!["notepad".into(), "mspaint".into()],
        };
        only.apply(&mut ctx);
        assert_eq!(ctx.blocked_apps, None);
        assert_eq!(
            ctx.allow_list,
            Some(vec!["notepad".into(), "mspaint".into()])
        );
        assert_eq!(only.allow_env().as_deref(), Some("notepad.exe,mspaint.exe"));
        AllowedApps::default().apply(&mut ctx);
        assert_eq!((ctx.allow_list, ctx.blocked_apps), (None, None));
    }

    #[test]
    fn open_apps_skip_duplicates_and_always_off_apps() {
        let list = json!([
            {"app": "C:\\Windows\\notepad.exe"},
            {"app": "notepad.exe"},
            {"app": "KeePassXC.exe"},
            {"title": "no app"}
        ]);
        let off = vec!["keepassxc".to_string()];
        assert_eq!(open_app_names(&list, &off), vec!["notepad"]);
    }
}

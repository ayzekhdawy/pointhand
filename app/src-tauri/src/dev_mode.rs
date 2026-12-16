// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Settings → Developer: the master switch (off by default) and the
//! individual relaxations (pointhand_agent::devmode). Saved per Windows
//! user in the app database and mirrored to policy.json. Turning the master
//! switch off restores every default at once. Every switch change and every
//! relaxation the policy applies goes to the command log.

use std::sync::{Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use pointhand_agent::devmode::{DevMode, DevSwitches, Relaxation};
use pointhand_agent::policy::Risk;
use rusqlite::Connection;
use tauri::{AppHandle, Emitter};

use crate::command_log::{self, Decision, NewEntry, Origin};

const KEY: &str = "dev.mode";
pub const DEVMODE_EVENT: &str = "pointhand://devmode";

static DB: OnceLock<Mutex<Connection>> = OnceLock::new();
static APP: OnceLock<AppHandle> = OnceLock::new();

fn cache() -> &'static RwLock<DevMode> {
    static C: OnceLock<RwLock<DevMode>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// The stored setting; defaults when missing or invalid.
pub fn parse_stored(text: Option<&str>) -> DevMode {
    text.and_then(|s| serde_json::from_str::<DevMode>(s).ok())
        .map(DevMode::normalized)
        .unwrap_or_default()
}

pub fn current() -> DevMode {
    *cache().read().unwrap()
}

/// The switches that apply now (none while the master switch is off).
pub fn effective() -> DevSwitches {
    current().effective()
}

/// What changed, in words for the command log.
pub fn changes(old: &DevMode, new: &DevMode) -> Vec<String> {
    let mut out = Vec::new();
    if old.enabled != new.enabled {
        out.push(format!(
            "Developer mode {}",
            if new.enabled {
                "on"
            } else {
                "off (defaults restored)"
            }
        ));
    }
    let (a, b) = (old.effective(), new.effective());
    for name in DevSwitches::NAMES {
        if a.get(name) != b.get(name) {
            let on = b.get(name) == Some(true);
            out.push(format!(
                "Developer mode switch {name} {}",
                if on { "on" } else { "off" }
            ));
        }
    }
    out
}

/// The live screen's on/off when you never chose it yourself.
pub fn live_default(explicit: Option<&str>, dev: &DevSwitches) -> Option<bool> {
    match explicit {
        Some(_) => None,
        None => Some(dev.live_screen_default),
    }
}

fn log_line(command: String, risk: Risk, decision: Decision) {
    command_log::log(&NewEntry {
        task_id: None,
        origin: Origin::Worker,
        tool: "developer_mode".into(),
        command,
        cwd: String::new(),
        risk,
        decision,
        exit_code: None,
        duration_ms: None,
    });
}

/// The text logged for one relaxation.
pub fn relaxation_line(r: &Relaxation) -> String {
    format!(
        "{}: {} relaxed {:?} to {:?}: {}",
        r.switch, r.rule, r.from, r.to, r.subject
    )
}

fn on_relax(r: &Relaxation) {
    // The same decision is often classified twice for one action.
    static LAST: Mutex<Option<(String, Instant)>> = Mutex::new(None);
    let line = relaxation_line(r);
    {
        let mut last = LAST.lock().unwrap();
        if let Some((l, at)) = last.as_ref() {
            if *l == line && at.elapsed() < Duration::from_secs(2) {
                return;
            }
        }
        *last = Some((line.clone(), Instant::now()));
    }
    log_line(line, r.to, Decision::Relaxed);
}

fn apply_live_default() {
    #[cfg(target_os = "windows")]
    {
        let explicit = DB.get().and_then(|db| {
            let conn = db.lock().ok()?;
            crate::database::get_config(&conn, "live_stream")
                .ok()
                .flatten()
        });
        if let Some(on) = live_default(explicit.as_deref(), &effective()) {
            let mut s = crate::live_stream::settings();
            if s.enabled != on {
                s.enabled = on;
                crate::live_stream::configure(s, None);
            }
        }
    }
}

pub fn init(conn: Connection, app: AppHandle) {
    let stored = crate::database::get_config(&conn, KEY).ok().flatten();
    *cache().write().unwrap() = parse_stored(stored.as_deref());
    let _ = DB.set(Mutex::new(conn));
    let _ = APP.set(app);
    pointhand_agent::devmode::set_observer(on_relax);
    apply_live_default();
    crate::policy_file::write();
}

#[tauri::command]
pub fn get_dev_mode() -> DevMode {
    current()
}

#[tauri::command]
pub fn set_dev_mode(mode: DevMode) -> Result<DevMode, String> {
    let new = mode.normalized();
    let old = current();
    {
        let db = DB.get().ok_or("settings are not open")?;
        let conn = db.lock().map_err(|_| "settings are busy")?;
        let json = serde_json::to_string(&new).map_err(|e| e.to_string())?;
        crate::database::set_config(&conn, KEY, &json).map_err(|e| e.to_string())?;
    }
    *cache().write().unwrap() = new;
    for line in changes(&old, &new) {
        log_line(line, Risk::R0, Decision::Auto);
    }
    apply_live_default();
    crate::policy_file::write();
    if let Some(app) = APP.get() {
        let _ = app.emit(DEVMODE_EVENT, new);
    }
    Ok(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(f: impl Fn(&mut DevSwitches)) -> DevMode {
        let mut m = DevMode {
            enabled: true,
            ..Default::default()
        };
        f(&mut m.switches);
        m
    }

    #[test]
    fn stored_setting_defaults_and_drops_switches_without_master() {
        assert_eq!(parse_stored(None), DevMode::default());
        assert_eq!(parse_stored(Some("nope")), DevMode::default());
        let m = parse_stored(Some(
            r#"{"enabled":false,"switches":{"allow_elevation":true}}"#,
        ));
        assert_eq!(m, DevMode::default());
        let m = parse_stored(Some(r#"{"enabled":true,"switches":{"no_countdown":true}}"#));
        assert!(m.effective().no_countdown);
    }

    #[test]
    fn every_switch_change_is_described() {
        let off = DevMode::default();
        let master = DevMode {
            enabled: true,
            ..Default::default()
        };
        assert_eq!(changes(&off, &master), vec!["Developer mode on"]);
        for name in DevSwitches::NAMES {
            let with = on(|s| {
                *match name {
                    "allow_elevation" => &mut s.allow_elevation,
                    "shell_deletes" => &mut s.shell_deletes,
                    "package_installs" => &mut s.package_installs,
                    "live_screen_default" => &mut s.live_screen_default,
                    "no_countdown" => &mut s.no_countdown,
                    "relax_allow_list" => &mut s.relax_allow_list,
                    "fluid_payments" => &mut s.fluid_payments,
                    _ => &mut s.elevation_no_card,
                } = true
            });
            assert_eq!(
                changes(&master, &with),
                vec![format!("Developer mode switch {name} on")]
            );
            assert_eq!(
                changes(&with, &master),
                vec![format!("Developer mode switch {name} off")]
            );
            // Master off: the switch goes too, and both are logged.
            let reset = DevMode::default().normalized();
            let c = changes(&with, &reset);
            assert_eq!(c.len(), 2, "{c:?}");
            assert!(c[0].contains("defaults restored"));
        }
    }

    #[test]
    fn live_screen_default_only_when_you_never_chose() {
        let dev = on(|s| s.live_screen_default = true).effective();
        assert_eq!(live_default(None, &dev), Some(true));
        assert_eq!(live_default(Some("false"), &dev), None);
        assert_eq!(live_default(None, &DevSwitches::default()), Some(false));
    }

    #[test]
    fn relaxation_lines_name_the_switch_and_rule() {
        let l = relaxation_line(&Relaxation {
            switch: "shell_deletes",
            rule: "shell_delete",
            from: Risk::R2,
            to: Risk::R1,
            subject: "remove-item a.txt".into(),
        });
        assert_eq!(
            l,
            "shell_deletes: shell_delete relaxed R2 to R1: remove-item a.txt"
        );
    }
}

// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Settings → Phones: adb status and download, phones, Wireless debugging
//! pairing, a live phone view, apps PointHand must not touch on the phone,
//! and whether the user's own Manina is installed.
//!
//! adb (Google's Android SDK Platform-Tools) is never bundled: the user
//! either has it, or downloads it here from dl.google.com after seeing
//! Google's terms (not offered in the Store edition). Manina is never
//! bundled or downloaded; PointHand only looks for the user's install.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, RwLock};

use pointhand_agent::policy::Risk;
use pointhand_agent::user_policy::PhoneSettings;
use pointhand_phone::adb::{own_platform_tools, OsEnv};
use pointhand_phone::{locate_adb, Phone, ProcessAdb};
use rusqlite::Connection;
use serde::Serialize;

use crate::command_log::{self, Decision, NewEntry, Origin};

const KEY: &str = "phone.settings";
pub const PLATFORM_TOOLS_URL: &str =
    "https://dl.google.com/android/repository/platform-tools-latest-windows.zip";
pub const PLATFORM_TOOLS_TERMS: &str =
    "https://developer.android.com/studio/releases/platform-tools";
const MAX_ZIP_BYTES: usize = 60 * 1024 * 1024;

static DB: OnceLock<Mutex<Connection>> = OnceLock::new();

fn cache() -> &'static RwLock<PhoneSettings> {
    static C: OnceLock<RwLock<PhoneSettings>> = OnceLock::new();
    C.get_or_init(Default::default)
}

pub fn parse_stored(text: Option<&str>) -> PhoneSettings {
    text.and_then(|s| serde_json::from_str::<PhoneSettings>(s).ok())
        .map(PhoneSettings::normalized)
        .unwrap_or_default()
}

pub fn current() -> PhoneSettings {
    cache()
        .read()
        .map(|c| PhoneSettings::clone(&c))
        .unwrap_or_default()
}

pub fn init(conn: Connection) {
    let stored = crate::database::get_config(&conn, KEY).ok().flatten();
    if let Ok(mut c) = cache().write() {
        *c = parse_stored(stored.as_deref());
    }
    let _ = DB.set(Mutex::new(conn));
    crate::policy_file::write();
}

#[derive(Serialize)]
pub struct PhoneDevice {
    serial: String,
    name: String,
    state: String,
    ready: bool,
    wireless: bool,
}

#[derive(Serialize)]
pub struct PhoneStatus {
    /// The adb in use, if any.
    adb: Option<String>,
    /// That adb is PointHand's own download.
    own_copy: bool,
    devices: Vec<PhoneDevice>,
    /// Why the device list is empty, when adb failed.
    error: Option<String>,
    /// The user's own Manina, if installed.
    manina: Option<String>,
    blocked_packages: Vec<String>,
    /// The download is offered (not in the Store edition).
    can_download: bool,
    platform_tools_url: &'static str,
    platform_tools_terms: &'static str,
}

fn own_dir() -> Option<PathBuf> {
    own_platform_tools(&OsEnv)
}

fn status_now() -> PhoneStatus {
    let adb = locate_adb();
    let own_copy = match (&adb, own_dir()) {
        (Some(a), Some(own)) => a.starts_with(own),
        _ => false,
    };
    let (devices, error) = match &adb {
        Some(path) => match Phone::new(ProcessAdb::new(path.clone())).devices() {
            Ok(list) => (
                list.into_iter()
                    .map(|d| PhoneDevice {
                        name: d.name(),
                        ready: d.ready(),
                        serial: d.serial,
                        state: d.state,
                        wireless: d.wireless,
                    })
                    .collect(),
                None,
            ),
            Err(e) => (Vec::new(), Some(e.to_string())),
        },
        None => (Vec::new(), None),
    };
    PhoneStatus {
        adb: adb.map(|p| p.display().to_string()),
        own_copy,
        devices,
        error,
        manina: pointhand_phone::manina::locate_manina().map(|p| p.display().to_string()),
        blocked_packages: current().blocked_packages,
        can_download: crate::updater::channel() != "store",
        platform_tools_url: PLATFORM_TOOLS_URL,
        platform_tools_terms: PLATFORM_TOOLS_TERMS,
    }
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

fn phone() -> Result<Phone<ProcessAdb>, String> {
    ProcessAdb::locate()
        .map(Phone::new)
        .map_err(|e| e.to_string())
}

fn log(command: String) {
    command_log::log(&NewEntry {
        task_id: None,
        origin: Origin::Front,
        tool: "phone".into(),
        command,
        cwd: String::new(),
        risk: Risk::R0,
        decision: Decision::Auto,
        exit_code: None,
        duration_ms: None,
    });
}

#[tauri::command]
pub async fn phone_status() -> Result<PhoneStatus, String> {
    blocking(|| Ok(status_now())).await
}

/// Unpacks platform-tools/… from Google's zip into `dest` (the folder that
/// will hold platform-tools), refusing any entry outside it.
pub fn unpack_platform_tools(zip_bytes: &[u8], dest: &Path) -> Result<PathBuf, String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes)).map_err(|e| e.to_string())?;
    let staging = dest.join("platform-tools.new");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let mut saw_adb = false;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(name) = file.enclosed_name() else {
            return Err("the download has an unsafe path".into());
        };
        let Ok(rel) = name.strip_prefix("platform-tools") else {
            return Err("the download is not Google's platform-tools".into());
        };
        let out = staging.join(rel);
        if file.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        if rel == Path::new("adb.exe") || rel == Path::new("adb") {
            saw_adb = true;
        }
        let mut f = std::fs::File::create(&out).map_err(|e| e.to_string())?;
        std::io::copy(&mut file, &mut f).map_err(|e| e.to_string())?;
    }
    if !saw_adb {
        let _ = std::fs::remove_dir_all(&staging);
        return Err("the download has no adb".into());
    }
    let final_dir = dest.join("platform-tools");
    let _ = std::fs::remove_dir_all(&final_dir);
    std::fs::rename(&staging, &final_dir).map_err(|e| e.to_string())?;
    Ok(final_dir)
}

/// Downloads platform-tools from Google (the user accepted Google's terms in
/// the panel first). Not offered in the Store edition.
#[tauri::command]
pub async fn phone_download_platform_tools(accepted_terms: bool) -> Result<PhoneStatus, String> {
    if !accepted_terms {
        return Err("Accept Google's terms for Android SDK Platform-Tools first".into());
    }
    if crate::updater::channel() == "store" {
        return Err(
            "The Store edition does not download programs: install Android platform-tools yourself"
                .into(),
        );
    }
    let own = own_dir().ok_or("no folder for PointHand's own files")?;
    let dest = own
        .parent()
        .ok_or("no folder for PointHand's own files")?
        .to_path_buf();
    // Stop PointHand's own adb server first, so its files can be replaced.
    if let Some(adb) = locate_adb().filter(|a| a.starts_with(&own)) {
        let _ = blocking(move || {
            use pointhand_phone::AdbRunner;
            let _ = ProcessAdb::new(adb)
                .run(&["kill-server".into()], std::time::Duration::from_secs(10));
            Ok(())
        })
        .await;
    }
    let resp = reqwest::get(PLATFORM_TOOLS_URL)
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("download failed: {e}"))?;
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("download failed: {e}"))?;
    if bytes.len() > MAX_ZIP_BYTES {
        return Err("the download is larger than expected".into());
    }
    let dir = blocking(move || unpack_platform_tools(&bytes, &dest)).await?;
    log(format!(
        "Downloaded Android platform-tools to {}",
        dir.display()
    ));
    blocking(|| Ok(status_now())).await
}

#[tauri::command]
pub async fn phone_pair(host_port: String, code: String) -> Result<String, String> {
    let out = blocking(move || {
        phone()?
            .pair(host_port.trim(), code.trim())
            .map_err(|e| e.to_string())
    })
    .await?;
    log(format!("Paired a phone over Wireless debugging: {out}"));
    Ok(out)
}

#[tauri::command]
pub async fn phone_connect(host_port: String) -> Result<String, String> {
    blocking(move || {
        phone()?
            .connect(host_port.trim())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn phone_disconnect(host_port: String) -> Result<(), String> {
    blocking(move || {
        phone()?
            .disconnect(host_port.trim())
            .map_err(|e| e.to_string())
    })
    .await
}

#[derive(Serialize)]
pub struct PhoneFrame {
    png_base64: String,
    width: u32,
    height: u32,
}

/// One frame for the live phone view (a read: it changes nothing).
#[tauri::command]
pub async fn phone_view_frame(serial: String) -> Result<PhoneFrame, String> {
    blocking(move || {
        let p = phone()?;
        let s = p.resolve(Some(&serial)).map_err(|e| e.to_string())?;
        let shot = p.screenshot(&s).map_err(|e| e.to_string())?;
        Ok(PhoneFrame {
            png_base64: shot.base64(),
            width: shot.width,
            height: shot.height,
        })
    })
    .await
}

#[tauri::command]
pub fn set_phone_blocked_packages(packages: Vec<String>) -> Result<Vec<String>, String> {
    let next = PhoneSettings {
        blocked_packages: packages,
    }
    .normalized();
    {
        let db = DB.get().ok_or("settings are not open")?;
        let conn = db.lock().map_err(|_| "settings are busy")?;
        let json = serde_json::to_string(&next).map_err(|e| e.to_string())?;
        crate::database::set_config(&conn, KEY, &json).map_err(|e| e.to_string())?;
    }
    let old = current();
    if let Ok(mut c) = cache().write() {
        *c = next.clone();
    }
    if old != next {
        log(format!(
            "Phone apps PointHand must not touch: {}",
            if next.blocked_packages.is_empty() {
                "none".to_string()
            } else {
                next.blocked_packages.join(", ")
            }
        ));
    }
    crate::policy_file::write();
    Ok(next.blocked_packages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let opts: zip::write::SimpleFileOptions = Default::default();
            for (name, data) in entries {
                w.start_file(*name, opts).unwrap();
                w.write_all(data).unwrap();
            }
            w.finish().unwrap();
        }
        buf.into_inner()
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ph-phone-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn unpacks_google_layout() {
        let d = temp("ok");
        let z = zip_of(&[
            ("platform-tools/adb.exe", b"MZ"),
            ("platform-tools/NOTICE.txt", b"n"),
        ]);
        let out = unpack_platform_tools(&z, &d).unwrap();
        assert!(out.join("adb.exe").is_file());
        assert!(out.join("NOTICE.txt").is_file());
        // A second download replaces the first.
        unpack_platform_tools(&z, &d).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn refuses_other_zips() {
        let d = temp("bad");
        assert!(unpack_platform_tools(&zip_of(&[("evil/adb.exe", b"x")]), &d).is_err());
        assert!(unpack_platform_tools(&zip_of(&[("platform-tools/readme", b"x")]), &d).is_err());
        assert!(unpack_platform_tools(b"not a zip", &d).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn stored_settings_fall_back_to_empty() {
        assert!(parse_stored(None).blocked_packages.is_empty());
        assert!(parse_stored(Some("garbage")).blocked_packages.is_empty());
        assert_eq!(
            parse_stored(Some(r#"{"blocked_packages":["com.tiktok","bad pkg"]}"#)).blocked_packages,
            vec!["com.tiktok"]
        );
    }
}

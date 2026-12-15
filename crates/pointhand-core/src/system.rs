// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Native system tools: files, processes, opening files and links, the
//! registry (read only), environment and system facts.
//!
//! These never start a shell. Risk classes come from the agent's policy
//! (R0 to R3, with the sensitive-path list); this module adds the limits
//! that hold for every caller: size caps, no writes through junctions or
//! symbolic links, Recycle Bin deletes by default, no stopping of
//! session-critical processes, masked secrets, and only http/https links.

use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde_json::{json, Value};

use crate::system_text::*;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn str_param<'a>(params: &'a Value, key: &str) -> Result<&'a str, String> {
    params
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("missing {key}"))
}

/// An absolute local path. Relative paths, device paths and ".." are refused.
fn abs_path(params: &Value, key: &str) -> Result<PathBuf, String> {
    let raw = str_param(params, key)?;
    let expanded = expand_env(raw);
    let p = PathBuf::from(&expanded);
    if raw.starts_with(r"\\?\") || raw.starts_with(r"\\.\") {
        return Err("device paths are not supported".into());
    }
    if !p.is_absolute() {
        return Err(format!(
            "{key} must be a full path such as C:\\Users\\you\\Documents\\file.txt"
        ));
    }
    if p.components().any(|c| c == Component::ParentDir) {
        return Err(format!("{key} must not contain .."));
    }
    Ok(p)
}

/// %VAR% expansion for the user's own variables.
fn expand_env(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Writes never go through a junction or symbolic link anywhere on the
/// path, so a link cannot redirect them outside the folder the user approved.
fn refuse_links(path: &Path) -> Result<(), String> {
    let mut cur = PathBuf::new();
    for c in path.components() {
        cur.push(c);
        if let Ok(m) = fs::symlink_metadata(&cur) {
            if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Err(format!(
                    "linked_path: {} is a junction or link; PointHand does not write through links",
                    cur.display()
                ));
            }
        }
    }
    Ok(())
}

fn modified_secs(m: &fs::Metadata) -> Option<u64> {
    m.modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

fn entry_json(name: &str, m: &fs::Metadata) -> Value {
    let kind = if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        "link"
    } else if m.is_dir() {
        "dir"
    } else {
        "file"
    };
    json!({ "name": name, "kind": kind, "size": if m.is_dir() { Value::Null } else { json!(m.len()) }, "modified": modified_secs(m) })
}

pub fn fs_list(params: &Value) -> Result<Value, String> {
    let dir = abs_path(params, "path")?;
    let limit = params
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(200)
        .clamp(1, LIST_MAX as u64) as usize;
    let mut entries = Vec::new();
    let mut total = 0usize;
    for e in fs::read_dir(&dir)
        .map_err(|e| format!("cannot list {}: {e}", dir.display()))?
        .flatten()
    {
        total += 1;
        if entries.len() < limit {
            if let Ok(m) = e.metadata() {
                entries.push(entry_json(&e.file_name().to_string_lossy(), &m));
            }
        }
    }
    Ok(
        json!({ "path": dir, "entries": entries, "total": total, "truncated": total > entries.len() }),
    )
}

pub fn fs_stat(params: &Value) -> Result<Value, String> {
    let p = abs_path(params, "path")?;
    let m = fs::symlink_metadata(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
    let mut v = entry_json(
        &p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        &m,
    );
    v["path"] = json!(p);
    v["readonly"] = json!(m.permissions().readonly());
    v["hidden"] = json!(m.file_attributes() & 0x2 != 0);
    Ok(v)
}

pub fn fs_read(params: &Value) -> Result<Value, String> {
    use std::io::Read;
    let p = abs_path(params, "path")?;
    let max = params
        .get("max_bytes")
        .and_then(Value::as_u64)
        .unwrap_or(READ_DEFAULT_BYTES as u64)
        .clamp(1, READ_MAX_BYTES as u64) as usize;
    let mut f = fs::File::open(&p).map_err(|e| format!("cannot open {}: {e}", p.display()))?;
    let size = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut buf = Vec::with_capacity(max.min(size as usize));
    f.by_ref()
        .take(max as u64)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    let (text, encoding) = decode_text(&buf)?;
    Ok(
        json!({ "path": p, "text": text, "encoding": encoding, "size": size, "truncated": size > buf.len() as u64 }),
    )
}

pub fn fs_search(params: &Value) -> Result<Value, String> {
    let root = abs_path(params, "path")?;
    let pattern = params
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("*")
        .to_string();
    let contains = params
        .get("contains")
        .and_then(Value::as_str)
        .map(str::to_lowercase)
        .filter(|s| !s.is_empty());
    let max = params
        .get("max_results")
        .and_then(Value::as_u64)
        .unwrap_or(50)
        .clamp(1, SEARCH_MAX_RESULTS as u64) as usize;
    let depth = params
        .get("max_depth")
        .and_then(Value::as_u64)
        .unwrap_or(4)
        .min(SEARCH_MAX_DEPTH as u64) as usize;
    let mut found = Vec::new();
    let mut visited = 0usize;
    let mut stack = vec![(root.clone(), 0usize)];
    while let Some((dir, d)) = stack.pop() {
        crate::check_running()?;
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            visited += 1;
            if visited > SEARCH_MAX_VISITED || found.len() >= max {
                break;
            }
            let Ok(m) = e.metadata() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            let is_link = m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0;
            if m.is_dir() && !is_link && d < depth {
                stack.push((e.path(), d + 1));
            }
            if !glob_match(&pattern, &name) {
                continue;
            }
            if let Some(needle) = &contains {
                if m.is_dir() || m.len() > READ_MAX_BYTES as u64 {
                    continue;
                }
                let hit = fs::read(e.path())
                    .ok()
                    .and_then(|b| decode_text(&b).ok())
                    .is_some_and(|(t, _)| t.to_lowercase().contains(needle.as_str()));
                if !hit {
                    continue;
                }
            }
            let mut v = entry_json(&name, &m);
            v["path"] = json!(e.path());
            found.push(v);
        }
    }
    Ok(json!({ "results": found, "truncated": found.len() >= max || visited > SEARCH_MAX_VISITED }))
}

fn text_param(params: &Value) -> Result<&str, String> {
    let text = params
        .get("text")
        .and_then(Value::as_str)
        .ok_or("missing text")?;
    if text.len() > WRITE_MAX_BYTES {
        return Err("text is larger than 1 MB".into());
    }
    Ok(text)
}

pub fn fs_write(params: &Value, append: bool) -> Result<Value, String> {
    use std::io::Write;
    let p = abs_path(params, "path")?;
    let text = text_param(params)?;
    refuse_links(&p)?;
    let overwrite = params
        .get("overwrite")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !append && p.exists() && !overwrite {
        return Err(format!(
            "exists: {} already exists; pass overwrite: true to replace it",
            p.display()
        ));
    }
    let mut f = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(append)
        .truncate(!append)
        .open(&p)
        .map_err(|e| format!("cannot write {}: {e}", p.display()))?;
    f.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(json!({ "path": p, "bytes": text.len(), "appended": append }))
}

pub fn fs_mkdir(params: &Value) -> Result<Value, String> {
    let p = abs_path(params, "path")?;
    refuse_links(&p)?;
    fs::create_dir_all(&p).map_err(|e| format!("cannot create {}: {e}", p.display()))?;
    Ok(json!({ "path": p, "created": true }))
}

pub fn fs_copy_move(params: &Value, mv: bool) -> Result<Value, String> {
    let from = abs_path(params, "from")?;
    let to = abs_path(params, "to")?;
    refuse_links(&from)?;
    refuse_links(&to)?;
    let overwrite = params
        .get("overwrite")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if to.exists() && !overwrite {
        return Err(format!(
            "exists: {} already exists; pass overwrite: true to replace it",
            to.display()
        ));
    }
    if fs::symlink_metadata(&from)
        .map_err(|e| format!("cannot read {}: {e}", from.display()))?
        .is_dir()
    {
        if !mv {
            return Err(
                "fs_copy copies files; copy folders one file at a time or ask the user".into(),
            );
        }
        fs::rename(&from, &to).map_err(|e| e.to_string())?;
    } else if mv {
        if fs::rename(&from, &to).is_err() {
            fs::copy(&from, &to).map_err(|e| e.to_string())?;
            fs::remove_file(&from).map_err(|e| e.to_string())?;
        }
    } else {
        fs::copy(&from, &to).map_err(|e| e.to_string())?;
    }
    Ok(json!({ "from": from, "to": to, "moved": mv }))
}

/// Recycle Bin by default; "permanent": true deletes for good.
pub fn fs_delete(params: &Value) -> Result<Value, String> {
    use windows::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
        SHFILEOPSTRUCTW,
    };
    let p = abs_path(params, "path")?;
    refuse_links(&p)?;
    if p.parent().is_none() {
        return Err("refused: PointHand never deletes a whole drive".into());
    }
    let m = fs::symlink_metadata(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
    let permanent = params
        .get("permanent")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if permanent {
        if m.is_dir() {
            fs::remove_dir_all(&p)
        } else {
            fs::remove_file(&p)
        }
        .map_err(|e| format!("cannot delete {}: {e}", p.display()))?;
        return Ok(json!({ "path": p, "deleted": true, "recycle_bin": false }));
    }
    // Double-NUL terminated list of one path.
    let mut from: Vec<u16> = p.as_os_str().to_string_lossy().encode_utf16().collect();
    from.extend([0, 0]);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: windows::core::PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        ..Default::default()
    };
    let code = unsafe { SHFileOperationW(&mut op) };
    if code != 0 || op.fAnyOperationsAborted.as_bool() {
        return Err(format!(
            "cannot move {} to the Recycle Bin (code {code})",
            p.display()
        ));
    }
    Ok(json!({ "path": p, "deleted": true, "recycle_bin": true }))
}

// ─── Processes ──────────────────────────────────────────────────────────────

fn window_titles() -> std::collections::HashMap<u32, String> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    };
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        let map = &mut *(lp.0 as *mut std::collections::HashMap<u32, String>);
        if IsWindowVisible(hwnd).as_bool() {
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(hwnd, &mut buf);
            if n > 0 {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                map.entry(pid)
                    .or_insert_with(|| String::from_utf16_lossy(&buf[..n as usize]));
            }
        }
        true.into()
    }
    let mut map = std::collections::HashMap::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut map as *mut _ as isize));
    }
    map
}

pub fn process_list(params: &Value) -> Result<Value, String> {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    let query = params
        .get("query")
        .and_then(Value::as_str)
        .map(str::to_lowercase);
    let limit = params
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(100)
        .clamp(1, 500) as usize;
    let titles = window_titles();
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map_err(|e| e.to_string())?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap, &mut entry).is_ok();
        while ok {
            let end = entry
                .szExeFile
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
            let pid = entry.th32ProcessID;
            let title = titles.get(&pid).cloned();
            let wanted = query.as_ref().is_none_or(|q| {
                name.to_lowercase().contains(q.as_str())
                    || title
                        .as_deref()
                        .is_some_and(|t| t.to_lowercase().contains(q.as_str()))
            });
            if wanted {
                let (mut memory, mut cpu) = (None, None);
                if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    let mut pmc = PROCESS_MEMORY_COUNTERS {
                        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                        ..Default::default()
                    };
                    if K32GetProcessMemoryInfo(h, &mut pmc, pmc.cb).as_bool() {
                        memory = Some(pmc.WorkingSetSize as u64);
                    }
                    let (mut c, mut e, mut k, mut u) = (
                        FILETIME::default(),
                        FILETIME::default(),
                        FILETIME::default(),
                        FILETIME::default(),
                    );
                    if GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u).is_ok() {
                        let t = |f: FILETIME| {
                            ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as f64 / 1e7
                        };
                        cpu = Some(((t(k) + t(u)) * 10.0).round() / 10.0);
                    }
                    let _ = CloseHandle(h);
                }
                out.push(json!({ "pid": pid, "name": name, "window_title": title, "memory_bytes": memory, "cpu_seconds": cpu, "parent_pid": entry.th32ParentProcessID }));
            }
            ok = Process32NextW(snap, &mut entry).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    // Biggest memory users first.
    out.sort_by(|a, b| b["memory_bytes"].as_u64().cmp(&a["memory_bytes"].as_u64()));
    let total = out.len();
    out.truncate(limit);
    Ok(json!({ "processes": out, "total": total }))
}

fn process_name(pid: u32) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(h);
        r.ok()?;
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
    }
}

/// Session-critical and PointHand's own processes are never stopped.
pub fn stop_refusal(pid: u32, name: &str) -> Option<String> {
    let n = name.to_lowercase();
    if pid <= 4 || pid == std::process::id() {
        return Some("refused: that is a system process or PointHand itself".into());
    }
    if crate::desktop::is_protected_process(&n) {
        return Some(format!("refused: {name} keeps Windows running"));
    }
    if n.starts_with("pointhand") {
        return Some("refused: PointHand does not stop its own processes; use Stop".into());
    }
    None
}

/// Asks the app to close (WM_CLOSE to its windows); "force": true ends it.
pub fn process_stop(params: &Value) -> Result<Value, String> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
    use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
    };
    let pid = params
        .get("pid")
        .and_then(Value::as_u64)
        .ok_or("missing pid")? as u32;
    let name =
        process_name(pid).ok_or_else(|| format!("no process {pid}, or it cannot be inspected"))?;
    if let Some(why) = stop_refusal(pid, &name) {
        return Err(why);
    }
    if params
        .get("force")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, false, pid)
                .map_err(|e| format!("cannot stop {name}: {e}"))?;
            let r = TerminateProcess(h, 1);
            let _ = CloseHandle(h);
            r.map_err(|e| format!("cannot stop {name}: {e}"))?;
        }
        return Ok(json!({ "pid": pid, "name": name, "stopped": true, "forced": true }));
    }
    struct Ctx {
        pid: u32,
        sent: u32,
    }
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut Ctx);
        let mut owner = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut owner));
        if owner == ctx.pid
            && IsWindowVisible(hwnd).as_bool()
            && PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok()
        {
            ctx.sent += 1;
        }
        true.into()
    }
    let mut ctx = Ctx { pid, sent: 0 };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut ctx as *mut _ as isize));
    }
    if ctx.sent == 0 {
        return Err(format!("no_window: {name} has no window to close; stopping it needs force: true and the user's second confirmation"));
    }
    Ok(
        json!({ "pid": pid, "name": name, "close_requested": ctx.sent, "forced": false, "note": "The app may ask to save first. Check again before forcing." }),
    )
}

// ─── Opening files and links ────────────────────────────────────────────────

fn shell_open(target: &str) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let file = wide(target);
    let verb = wide("open");
    let r = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if r.0 as isize <= 32 {
        return Err(format!("Windows could not open it (code {})", r.0 as isize));
    }
    Ok(())
}

pub fn open_path(params: &Value) -> Result<Value, String> {
    let p = abs_path(params, "path")?;
    if !p.exists() {
        return Err(format!("{} does not exist", p.display()));
    }
    shell_open(&p.to_string_lossy())?;
    Ok(json!({ "opened": p }))
}

pub fn open_url(params: &Value) -> Result<Value, String> {
    let url = str_param(params, "url")?.trim();
    if !is_web_url(url) {
        return Err("only http and https links open in the browser".into());
    }
    shell_open(url)?;
    Ok(json!({ "opened": url }))
}

// ─── Registry, environment, system facts ────────────────────────────────────

fn reg_root(key: &str) -> Result<(windows::Win32::System::Registry::HKEY, &str), String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let (root, rest) = key.split_once('\\').unwrap_or((key, ""));
    match root.to_ascii_uppercase().as_str() {
        "HKCU" | "HKEY_CURRENT_USER" => Ok((HKEY_CURRENT_USER, rest)),
        "HKLM" | "HKEY_LOCAL_MACHINE" => Ok((HKEY_LOCAL_MACHINE, rest)),
        _ => Err("only HKCU and HKLM can be read".into()),
    }
}

fn reg_value_json(name: &str, kind: u32, data: &[u8]) -> Value {
    let text = |d: &[u8]| {
        let units: Vec<u16> = d
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
            .trim_end_matches('\0')
            .to_string()
    };
    let (ty, value) = match kind {
        1 | 2 => ("string", json!(masked(name, &text(data)))),
        7 => (
            "multi_string",
            json!(text(data)
                .split('\0')
                .filter(|s| !s.is_empty())
                .map(|s| masked(name, s))
                .collect::<Vec<_>>()),
        ),
        4 if data.len() >= 4 => (
            "dword",
            json!(u32::from_le_bytes([data[0], data[1], data[2], data[3]])),
        ),
        11 if data.len() >= 8 => (
            "qword",
            json!(u64::from_le_bytes(data[..8].try_into().unwrap_or([0; 8]))),
        ),
        _ => ("binary", json!(format!("{} bytes", data.len()))),
    };
    let value = if is_secret_name(name) {
        json!(MASK)
    } else {
        value
    };
    json!({ "name": name, "type": ty, "value": value })
}

pub fn registry_read(params: &Value) -> Result<Value, String> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, HKEY, KEY_READ,
    };
    let key = str_param(params, "key")?;
    let (root, sub) = reg_root(key)?;
    let only = params.get("value").and_then(Value::as_str);
    let sub_w = wide(sub);
    let mut h = HKEY::default();
    unsafe {
        let r = RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), None, KEY_READ, &mut h);
        if r != ERROR_SUCCESS {
            return Err(format!("cannot open {key} (code {})", r.0));
        }
        let mut values = Vec::new();
        let mut i = 0u32;
        loop {
            let mut name = [0u16; 512];
            let mut name_len = name.len() as u32;
            let mut kind = 0u32;
            let mut data = vec![0u8; 16 * 1024];
            let mut data_len = data.len() as u32;
            let r = RegEnumValueW(
                h,
                i,
                Some(PWSTR(name.as_mut_ptr())),
                &mut name_len,
                None,
                Some(&mut kind),
                Some(data.as_mut_ptr()),
                Some(&mut data_len),
            );
            if r != ERROR_SUCCESS || values.len() >= 200 {
                break;
            }
            let n = String::from_utf16_lossy(&name[..name_len as usize]);
            if only.is_none_or(|o| o.eq_ignore_ascii_case(&n)) {
                values.push(reg_value_json(&n, kind, &data[..data_len as usize]));
            }
            i += 1;
        }
        let mut subkeys = Vec::new();
        let mut j = 0u32;
        while only.is_none() && subkeys.len() < 200 {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(
                h,
                j,
                Some(PWSTR(name.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            ) != ERROR_SUCCESS
            {
                break;
            }
            subkeys.push(String::from_utf16_lossy(&name[..len as usize]));
            j += 1;
        }
        let _ = RegCloseKey(h);
        Ok(json!({ "key": key, "values": values, "subkeys": subkeys }))
    }
}

pub fn env_read(params: &Value) -> Result<Value, String> {
    if let Some(name) = params.get("name").and_then(Value::as_str) {
        let value = std::env::var(name).ok().map(|v| masked(name, &v));
        return Ok(json!({ "name": name, "value": value }));
    }
    let mut vars: Vec<(String, String)> = std::env::vars()
        .map(|(k, v)| {
            let m = masked(&k, &v);
            (k, m)
        })
        .collect();
    vars.sort();
    Ok(
        json!({ "variables": vars.into_iter().map(|(k, v)| json!({ "name": k, "value": v })).collect::<Vec<_>>() }),
    )
}

pub fn system_info() -> Result<Value, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW,
    };
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let os =
        registry_read(&json!({ "key": r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion" })).ok();
    let pick = |name: &str| {
        os.as_ref()
            .and_then(|o| {
                o["values"]
                    .as_array()?
                    .iter()
                    .find(|v| v["name"] == name)
                    .map(|v| v["value"].clone())
            })
            .unwrap_or(Value::Null)
    };
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let memory = unsafe { GlobalMemoryStatusEx(&mut mem) }
        .ok()
        .map(|_| json!({ "total_bytes": mem.ullTotalPhys, "available_bytes": mem.ullAvailPhys }));
    let mut disks = Vec::new();
    let mut buf = [0u16; 512];
    let n = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) } as usize;
    for root in String::from_utf16_lossy(&buf[..n.min(buf.len())])
        .split('\0')
        .filter(|s| !s.is_empty())
    {
        let w = wide(root);
        let kind = match unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) } {
            2 => "removable",
            3 => "fixed",
            4 => "network",
            5 => "cd",
            6 => "ram",
            _ => "unknown",
        };
        let (mut free, mut total) = (0u64, 0u64);
        let ok = unsafe {
            GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut free), Some(&mut total), None)
        }
        .is_ok();
        disks.push(json!({ "root": root, "type": kind, "total_bytes": ok.then_some(total), "free_bytes": ok.then_some(free) }));
    }
    Ok(json!({
        "os": { "product": pick("ProductName"), "version": pick("DisplayVersion"), "build": pick("CurrentBuild") },
        "logical_processors": std::thread::available_parallelism().map(|n| n.get()).ok(),
        "memory": memory,
        "disks": disks,
        "architecture": std::env::consts::ARCH,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_must_be_full_and_without_dotdot() {
        assert!(abs_path(&json!({ "path": "notes.txt" }), "path")
            .unwrap_err()
            .contains("full path"));
        assert!(abs_path(&json!({ "path": r"C:\Users\a\..\b" }), "path")
            .unwrap_err()
            .contains(".."));
        assert!(abs_path(&json!({ "path": r"\\?\C:\x" }), "path").is_err());
        assert!(abs_path(&json!({ "path": r"C:\Users\a\b.txt" }), "path").is_ok());
        assert!(abs_path(&json!({}), "path")
            .unwrap_err()
            .contains("missing"));
    }

    #[test]
    fn env_expansion_keeps_unknown_names() {
        std::env::set_var("PH_TEST_DIR", r"C:\Data");
        assert_eq!(expand_env(r"%PH_TEST_DIR%\a.txt"), r"C:\Data\a.txt");
        assert_eq!(expand_env("%PH_NOPE_X%/b"), "%PH_NOPE_X%/b");
        assert_eq!(expand_env("50% off"), "50% off");
    }

    #[test]
    fn critical_and_own_processes_are_refused() {
        assert!(stop_refusal(4, "System").is_some());
        assert!(stop_refusal(std::process::id(), "x.exe").is_some());
        assert!(stop_refusal(1234, "csrss.exe").is_some());
        assert!(stop_refusal(1234, "Explorer.EXE").is_some());
        assert!(stop_refusal(1234, "pointhand.exe").is_some());
        assert!(stop_refusal(1234, "notepad.exe").is_none());
    }

    #[test]
    fn registry_values_mask_secrets() {
        let s: Vec<u8> = "abc"
            .encode_utf16()
            .chain(Some(0))
            .flat_map(|u| u.to_le_bytes())
            .collect();
        assert_eq!(reg_value_json("Theme", 1, &s)["value"], "abc");
        assert_eq!(reg_value_json("ApiToken", 1, &s)["value"], MASK);
        assert_eq!(reg_value_json("n", 4, &7u32.to_le_bytes())["value"], 7);
        assert_eq!(reg_value_json("b", 3, &[1, 2])["type"], "binary");
        assert!(reg_root(r"HKCR\x").is_err());
        assert!(reg_root(r"HKCU\Software").is_ok());
    }

    #[test]
    fn files_round_trip_and_refuse_overwrite() {
        let dir = std::env::temp_dir().join(format!("ph-sys-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let d = dir.to_string_lossy().to_string();
        fs_mkdir(&json!({ "path": d })).unwrap();
        let f = dir.join("not.txt").to_string_lossy().to_string();
        fs_write(&json!({ "path": f, "text": "merhaba" }), false).unwrap();
        assert!(fs_write(&json!({ "path": f, "text": "x" }), false)
            .unwrap_err()
            .starts_with("exists"));
        fs_write(&json!({ "path": f, "text": " dünya" }), true).unwrap();
        assert_eq!(
            fs_read(&json!({ "path": f })).unwrap()["text"],
            "merhaba dünya"
        );
        let listed = fs_list(&json!({ "path": d })).unwrap();
        assert_eq!(listed["entries"][0]["name"], "not.txt");
        let found = fs_search(&json!({ "path": d, "name": "*.TXT", "contains": "DÜNYA" })).unwrap();
        assert_eq!(found["results"].as_array().unwrap().len(), 1);
        let g = dir.join("copy.txt").to_string_lossy().to_string();
        fs_copy_move(&json!({ "from": f, "to": g }), false).unwrap();
        fs_delete(&json!({ "path": g, "permanent": true })).unwrap();
        assert!(!Path::new(&g).exists());
        let _ = fs::remove_dir_all(&dir);
    }
}

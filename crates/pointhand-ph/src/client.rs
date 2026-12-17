// SPDX-License-Identifier: Apache-2.0
//! The `ph <command>` side: hand the command to the background core and
//! print its answer. Starts the core when it is not running.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

/// Where the core writes its port and token (only this user can read it).
pub fn home() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("PointHand").join("ph")
}

pub fn address_file() -> PathBuf {
    home().join("core.addr")
}

/// This program's own build: the version plus the exe's size and time, so a
/// newly copied ph.exe never talks to a core left running from the old one.
pub fn build_id() -> String {
    let stamp = std::env::current_exe()
        .and_then(std::fs::metadata)
        .map(|m| {
            let time = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            format!("{}-{time}", m.len())
        })
        .unwrap_or_default();
    format!("{}+{stamp}", env!("CARGO_PKG_VERSION"))
}

/// The address file: "address token build" on the first line, the core's exe path on the second.
pub fn address_text() -> String {
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    format!("{}\n{exe}", build_id())
}

struct Core {
    addr: String,
    token: String,
    build: String,
    exe: String,
}

fn read_address() -> Option<Core> {
    let raw = std::fs::read_to_string(address_file()).ok()?;
    let mut lines = raw.lines();
    let mut parts = lines.next()?.split_whitespace();
    Some(Core {
        addr: parts.next()?.to_string(),
        token: parts.next()?.to_string(),
        build: parts.next().unwrap_or("").to_string(),
        exe: lines.next().unwrap_or("").trim().to_string(),
    })
}

fn same_place(a: &str) -> bool {
    std::env::current_exe().is_ok_and(|me| me.display().to_string().eq_ignore_ascii_case(a))
}

fn open(addr: &str) -> Option<TcpStream> {
    TcpStream::connect_timeout(&addr.parse().ok()?, Duration::from_millis(300)).ok()
}

fn connect() -> Option<(TcpStream, String)> {
    let core = read_address()?;
    let stream = open(&core.addr)?;
    // this same ph.exe was replaced by a new build: the old core leaves.
    // A core run from another copy of ph is used as it is.
    if core.build != build_id() && (core.exe.is_empty() || same_place(&core.exe)) {
        let mut old = stream;
        let bye = serde_json::json!({ "token": core.token, "args": ["_quit"] }).to_string();
        let _ = old.write_all(format!("{bye}\n").as_bytes());
        let _ = old.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = BufReader::new(old).lines().next();
        return None;
    }
    Some((stream, core.token))
}

/// The running core, described without touching it (for `ph version`).
pub fn core_status() -> String {
    match read_address() {
        Some(core) if open(&core.addr).is_some() => {
            if core.build == build_id() {
                "core running".into()
            } else {
                format!("core running from {} (build {})", core.exe, core.build)
            }
        }
        _ => "core not running".into(),
    }
}

/// Windows hands every inheritable handle to a child, so a core started
/// from `ph x | program` would hold that pipe open for its whole life and
/// the program would wait forever. Our own std handles are not passed on.
#[cfg(windows)]
fn keep_std_handles() {
    use windows::Win32::Foundation::{SetHandleInformation, HANDLE_FLAGS, HANDLE_FLAG_INHERIT};
    use windows::Win32::System::Console::{
        GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        if let Ok(h) = unsafe { GetStdHandle(which) } {
            if !h.is_invalid() && !h.0.is_null() {
                let _ = unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) };
            }
        }
    }
}

fn start_core() -> Result<(), String> {
    #[cfg(windows)]
    keep_std_handles();
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(exe);
    cmd.arg("serve");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW
        cmd.creation_flags(0x0000_0008 | 0x0000_0200 | 0x0800_0000);
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("could not start the PointHand core: {e}"))?;
    Ok(())
}

fn connect_or_start() -> Result<(TcpStream, String), String> {
    if let Some(c) = connect() {
        return Ok(c);
    }
    let _ = std::fs::remove_file(address_file());
    start_core()?;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if let Some(c) = connect() {
            return Ok(c);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err("the PointHand core did not start".into())
}

pub fn run(args: &[String]) -> i32 {
    let json = args.iter().any(|a| a == "--json");
    let args: Vec<String> = args.iter().filter(|a| *a != "--json").cloned().collect();
    let lines = match ask(&args) {
        Ok(lines) => lines,
        Err(e) => vec![format!("fail · {e}")],
    };
    let ok = !lines.iter().any(|l| l.starts_with("fail"));
    if json {
        println!("{}", as_json(&lines));
    } else {
        for line in &lines {
            println!("{line}");
        }
    }
    if ok {
        0
    } else {
        1
    }
}

/// The answer as one JSON object, for programs: {"ok", "ms", "say", "lines"}.
pub fn as_json(lines: &[String]) -> String {
    let first = lines.first().map(String::as_str).unwrap_or("");
    let ok = !lines.iter().any(|l| l.starts_with("fail"));
    let (head, said) = first.split_once(" · ").unwrap_or((first, ""));
    let ms = head
        .split_whitespace()
        .nth(1)
        .and_then(|t| t.strip_suffix("ms"))
        .and_then(|t| t.parse::<u64>().ok());
    serde_json::json!({
        "ok": ok,
        "ms": ms,
        "say": said,
        "lines": lines.iter().skip(1).collect::<Vec<_>>(),
    })
    .to_string()
}

fn ask(args: &[String]) -> Result<Vec<String>, String> {
    let (mut stream, token) = connect_or_start()?;
    let request = serde_json::json!({ "token": token, "args": args }).to_string();
    stream
        .write_all(format!("{request}\n").as_bytes())
        .and_then(|_| stream.flush())
        .map_err(|_| "could not reach the PointHand core".to_string())?;
    // the core answers every command within 45 s; past that it is gone
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let lines: Vec<String> = BufReader::new(stream)
        .lines()
        .map_while(Result::ok)
        .collect();
    if lines.is_empty() {
        return Err("the PointHand core gave no answer; run the command again".into());
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::as_json;

    #[test]
    fn answers_turn_into_json() {
        let lines = vec![
            "ok 12ms · now: notepad.exe \"x\" · 2 items".to_string(),
            "1 Button \"Kaydet\"".to_string(),
        ];
        let v: serde_json::Value = serde_json::from_str(&as_json(&lines)).unwrap();
        assert_eq!(v["ok"], true);
        assert_eq!(v["ms"], 12);
        assert_eq!(v["lines"][0], "1 Button \"Kaydet\"");
        let bad: serde_json::Value =
            serde_json::from_str(&as_json(&["fail 3ms · no".to_string()])).unwrap();
        assert_eq!(bad["ok"], false);
        assert_eq!(bad["say"], "no");
    }
}

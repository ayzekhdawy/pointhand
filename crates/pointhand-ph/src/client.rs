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

fn read_address() -> Option<(String, String)> {
    let raw = std::fs::read_to_string(address_file()).ok()?;
    let mut parts = raw.split_whitespace();
    Some((parts.next()?.to_string(), parts.next()?.to_string()))
}

fn connect() -> Option<(TcpStream, String)> {
    let (addr, token) = read_address()?;
    let stream = TcpStream::connect_timeout(&addr.parse().ok()?, Duration::from_millis(300)).ok()?;
    Some((stream, token))
}

fn start_core() -> Result<(), String> {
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
    let (mut stream, token) = match connect_or_start() {
        Ok(c) => c,
        Err(e) => {
            println!("fail · {e}");
            return 1;
        }
    };
    let request = serde_json::json!({ "token": token, "args": args }).to_string();
    if stream
        .write_all(format!("{request}\n").as_bytes())
        .and_then(|_| stream.flush())
        .is_err()
    {
        println!("fail · could not reach the PointHand core");
        return 1;
    }
    let mut ok = true;
    for line in BufReader::new(stream).lines().map_while(Result::ok) {
        if line.starts_with("fail") {
            ok = false;
        }
        println!("{line}");
    }
    if ok {
        0
    } else {
        1
    }
}

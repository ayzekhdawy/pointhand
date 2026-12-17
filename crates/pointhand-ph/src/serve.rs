// SPDX-License-Identifier: Apache-2.0
//! `ph serve`: the background PointHand core.
//!
//! It listens on 127.0.0.1 with a random token written to a file only this
//! user can read. One worker thread owns the desktop session and runs the
//! commands that act on the PC, one at a time. Stop, faster, slower and say
//! never wait for that worker: they act at once.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Sender};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::client::{address_file, home};
use crate::commands::{self, Job};

/// Programs `ph` may act on when no list is set (a new install).
const DEFAULT_ALLOW: &str =
    "chrome.exe,msedge.exe,brave.exe,firefox.exe,notepad.exe,explorer.exe,calc.exe,CalculatorApp.exe";

fn token() -> String {
    let mut out = String::new();
    for salt in 0..2u64 {
        let mut h = RandomState::new().build_hasher();
        h.write_u128(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default(),
        );
        h.write_u32(std::process::id());
        h.write_u64(salt);
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

/// The allow list: POINTHAND_ALLOW, else izin.txt next to the core's files.
fn load_allow_list() {
    if std::env::var("POINTHAND_ALLOW").is_ok_and(|v| !v.trim().is_empty()) {
        return;
    }
    let file = home().join("izin.txt");
    let list = std::fs::read_to_string(&file).unwrap_or_else(|_| {
        let _ = std::fs::write(&file, DEFAULT_ALLOW);
        DEFAULT_ALLOW.to_string()
    });
    std::env::set_var("POINTHAND_ALLOW", list.trim());
}

pub fn run() -> i32 {
    let _ = std::fs::create_dir_all(home());
    load_allow_list();
    let listener = match TcpListener::bind("127.0.0.1:0") {
        Ok(l) => l,
        Err(e) => {
            eprintln!("ph core: {e}");
            return 1;
        }
    };
    let addr = listener
        .local_addr()
        .map(|a| a.to_string())
        .unwrap_or_default();
    let secret = token();
    if std::fs::write(
        address_file(),
        format!("{addr} {secret} {}", crate::client::address_text()),
    )
    .is_err()
    {
        return 1;
    }

    let (jobs, queue) = channel::<Job>();
    thread::spawn(move || commands::worker(queue));
    thread::spawn(crate::motion::run);
    thread::spawn(crate::commands::live_loop);

    for stream in listener.incoming().map_while(Result::ok) {
        let jobs = jobs.clone();
        let secret = secret.clone();
        thread::spawn(move || handle(stream, &secret, jobs));
    }
    0
}

fn handle(stream: TcpStream, secret: &str, jobs: Sender<Job>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let mut out = &stream;
    let Ok(request) = serde_json::from_str::<Value>(&line) else {
        let _ = writeln!(out, "fail · bad request");
        return;
    };
    if request.get("token").and_then(Value::as_str) != Some(secret) {
        let _ = writeln!(out, "fail · wrong token");
        return;
    }
    let args: Vec<String> = request
        .get("args")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let answer = commands::handle(args, &jobs);
    let _ = out.write_all(answer.as_bytes());
    let _ = out.flush();
}

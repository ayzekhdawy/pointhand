// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! The add-on's pipe server.

use std::collections::HashSet;
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pointhand_agent::secrets::SecretStore;
use pointhand_shell_host::runner::{self, RunSpec};
use pointhand_shell_host::shells::ShellKind;
use serde_json::{json, Value};
use tokio::io::{split, AsyncBufRead, AsyncReadExt, BufReader};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::mpsc;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Pipes::GetNamedPipeClientProcessId;

use crate::audit;
use crate::gate::{self, Request};
use crate::proto::*;
use crate::win::{self, Peer};
use crate::wire::{read_msg, write_msg};

/// Shows (Some) or hides (None) the pairing code.
pub type ShowCode = Arc<dyn Fn(Option<&str>) + Send + Sync>;

pub struct Config {
    pub pipe: String,
    /// Accept unsigned peers (development and tests).
    pub dev: bool,
    pub store: Arc<dyn SecretStore>,
    pub audit: Option<PathBuf>,
    /// Shows (Some) or hides (None) the pairing code in the add-on's window.
    pub show_code: ShowCode,
    pub used: Mutex<UsedNonces>,
}

/// Serves connections until an error; fails when another add-on already
/// owns the pipe name.
pub async fn serve(cfg: Arc<Config>) -> Result<(), String> {
    let sid = win::current_sid()?;
    let sa = win::UserOnly::new(&sid)?;
    let mut first = true;
    loop {
        // SAFETY: sa outlives the call.
        let server = unsafe {
            ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(&cfg.pipe, sa.as_ptr())
        }
        .map_err(|e| {
            if first {
                format!("another PointHand Full Access is already running ({e})")
            } else {
                e.to_string()
            }
        })?;
        first = false;
        server.connect().await.map_err(|e| e.to_string())?;
        let c = cfg.clone();
        tokio::spawn(async move {
            let _ = session(server, c).await;
        });
    }
}

fn client_pid(pipe: &NamedPipeServer) -> Result<u32, String> {
    let mut pid = 0u32;
    // SAFETY: valid connected pipe handle.
    unsafe { GetNamedPipeClientProcessId(HANDLE(pipe.as_raw_handle()), &mut pid) }
        .map_err(|e| e.to_string())?;
    Ok(pid)
}

async fn session(pipe: NamedPipeServer, cfg: Arc<Config>) -> Result<(), String> {
    let pid = client_pid(&pipe)?;
    let (r, mut w) = split(pipe);
    let mut r = BufReader::new(r);
    let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
    let writer = tokio::spawn(async move {
        while let Some(v) = rx.recv().await {
            if write_msg(&mut w, &v).await.is_err() {
                break;
            }
        }
    });
    let result = handle(&mut r, &tx, pid, &cfg).await;
    if let Err(e) = &result {
        let code = e.split(':').next().unwrap_or("error").to_string();
        let _ = tx.send(error(None, &code, e));
    }
    drop(tx);
    let _ = tokio::time::timeout(Duration::from_secs(2), writer).await;
    if result.is_err() {
        // Closing at once can drop the unread error; wait (briefly) until
        // the app has read it and hung up.
        let _ = tokio::time::timeout(Duration::from_secs(2), async {
            let mut buf = [0u8; 256];
            while matches!(r.read(&mut buf).await, Ok(n) if n > 0) {}
        })
        .await;
    }
    result
}

async fn expect<R: AsyncBufRead + Unpin>(r: &mut R) -> Result<Value, String> {
    read_msg(r)
        .await?
        .ok_or_else(|| "closed: the other side went away".to_string())
}

async fn handle<R: AsyncBufRead + Unpin>(
    r: &mut R,
    tx: &mpsc::UnboundedSender<Value>,
    pid: u32,
    cfg: &Arc<Config>,
) -> Result<(), String> {
    // Read the hello first so a refusal below reaches the app as a message.
    let hello = expect(r).await?;
    win::verify_peer(pid, cfg.dev, Peer::App)?;
    if kind(&hello) != "hello" || hello["version"].as_u64() != Some(PROTOCOL_VERSION) {
        return Err(format!(
            "version_mismatch: this add-on speaks protocol {PROTOCOL_VERSION}"
        ));
    }
    let cn = hello["nonce"]
        .as_str()
        .filter(|n| n.len() == 32 && unhex(n).is_some())
        .ok_or("bad_hello: missing nonce")?
        .to_string();
    let sn = nonce();
    let stored = cfg
        .store
        .get(ADDON_SECRET)
        .ok()
        .flatten()
        .and_then(|h| unhex(&h));
    let _ = tx.send(json!({
        "type": "challenge", "version": PROTOCOL_VERSION, "features": FEATURES, "nonce": sn,
        "paired": stored.is_some(), "addon_version": env!("CARGO_PKG_VERSION"),
    }));
    let msg = expect(r).await?;
    let secret = match kind(&msg) {
        "auth" => {
            let s = stored.ok_or("not_paired: pair the add-on first")?;
            if !verify(&s, &["auth", &sn, &cn], msg["mac"].as_str().unwrap_or("")) {
                return Err("auth_failed: the pairing does not match; pair again".into());
            }
            s
        }
        "pair_start" => {
            let s = random(32);
            (cfg.show_code)(Some(&pair_code(&s, &cn, &sn)));
            let _ = tx.send(json!({ "type": "pair_offer", "secret": hex(&s) }));
            let answer = expect(r).await;
            (cfg.show_code)(None);
            let answer = answer?;
            if kind(&answer) != "pair_confirm"
                || !verify(
                    &s,
                    &["confirm", &sn, &cn],
                    answer["mac"].as_str().unwrap_or(""),
                )
            {
                return Err("pair_cancelled: pairing was not confirmed".into());
            }
            cfg.store.set(ADDON_SECRET, &hex(&s))?;
            s
        }
        other => return Err(format!("bad_handshake: unexpected {other}")),
    };
    let _ = tx.send(json!({ "type": "ready", "mac": server_mac(&secret, &cn, &sn) }));

    let mine: Arc<Mutex<HashSet<u64>>> = Arc::default();
    let result = serve_requests(r, tx, cfg, &secret, &mine).await;
    // The app went away: its commands stop too.
    let ids: Vec<u64> = mine.lock().unwrap().drain().collect();
    for id in ids {
        runner::kill(id);
    }
    result
}

async fn serve_requests<R: AsyncBufRead + Unpin>(
    r: &mut R,
    tx: &mpsc::UnboundedSender<Value>,
    cfg: &Arc<Config>,
    secret: &[u8],
    mine: &Arc<Mutex<HashSet<u64>>>,
) -> Result<(), String> {
    while let Some(m) = read_msg(r).await? {
        let req = m["req"].as_u64();
        let reply = match kind(&m) {
            "run" => {
                start_run(&m, req, secret, cfg, tx.clone(), mine.clone());
                continue;
            }
            "kill" => {
                let id = m["id"].as_u64().unwrap_or(0);
                json!({ "type": "killed", "req": req, "id": id, "ok": runner::kill(id) })
            }
            "stop_all" => json!({ "type": "stopped", "req": req, "count": runner::kill_all() }),
            "status" => json!({
                "type": "status", "req": req, "running": runner::running(),
                "addon_version": env!("CARGO_PKG_VERSION"), "paired": true,
            }),
            "audit_query" => {
                let limit = m["limit"].as_u64().unwrap_or(200).min(5000) as usize;
                let entries = cfg
                    .audit
                    .as_deref()
                    .map(|p| audit::read_last(p, limit))
                    .unwrap_or_default();
                json!({ "type": "audit", "req": req, "entries": entries })
            }
            "audit_clear" => {
                let ok = cfg
                    .audit
                    .as_deref()
                    .map(|p| audit::clear(p).is_ok())
                    .unwrap_or(true);
                json!({ "type": "audit_cleared", "req": req, "ok": ok })
            }
            "unpair" => {
                cfg.store.delete(ADDON_SECRET)?;
                let _ = tx.send(json!({ "type": "unpaired", "req": req }));
                return Ok(());
            }
            "ping" => json!({ "type": "pong", "req": req }),
            other => error(req, "unknown", &format!("unknown request {other}")),
        };
        let _ = tx.send(reply);
    }
    Ok(())
}

struct Audit {
    path: Option<PathBuf>,
    task_id: Option<u64>,
}

impl Audit {
    fn log(
        &self,
        d: &pointhand_agent::policy::Decision,
        outcome: &str,
        exit: Option<i32>,
        ms: Option<u64>,
        command: &str,
        cwd: &str,
    ) {
        if let Some(p) = &self.path {
            let _ = audit::append(
                p,
                &audit::Entry {
                    ts: now_s(),
                    task_id: self.task_id,
                    command,
                    cwd,
                    risk: risk_name(d.risk),
                    rule: d.rule,
                    outcome,
                    exit_code: exit,
                    duration_ms: ms,
                },
            );
        }
    }
}

fn start_run(
    m: &Value,
    req: Option<u64>,
    secret: &[u8],
    cfg: &Arc<Config>,
    tx: mpsc::UnboundedSender<Value>,
    mine: Arc<Mutex<HashSet<u64>>>,
) {
    let command = m["command"].as_str().unwrap_or("").trim().to_string();
    let cwd = m["cwd"].as_str().unwrap_or("").to_string();
    let task_id = m["task_id"].as_u64();
    let token = m.get("token").and_then(Token::from_json);
    let shell = match m["shell"].as_str().unwrap_or("powershell") {
        "cmd" => ShellKind::Cmd,
        _ => ShellKind::PowerShell,
    };
    let timeout = Duration::from_secs(m["timeout_s"].as_u64().unwrap_or(120).clamp(1, 1800));
    let log = Audit {
        path: cfg.audit.clone(),
        task_id,
    };
    if command.is_empty() || command.len() > 8_000 || !std::path::Path::new(&cwd).is_dir() {
        let _ = tx.send(json!({ "type": "refused", "req": req, "message": "bad_request: a command and an existing folder are required" }));
        return;
    }
    let request = Request {
        command: &command,
        cwd: &cwd,
        task_id,
        token: token.as_ref(),
    };
    let decision = {
        let mut used = cfg.used.lock().unwrap();
        gate::admit(&request, secret, now_s(), &mut used)
    };
    let d = match decision {
        Ok(d) => d,
        Err(why) => {
            log.log(
                &gate::classify(&command, &cwd),
                "refused",
                None,
                None,
                &command,
                &cwd,
            );
            let _ = tx.send(json!({ "type": "refused", "req": req, "message": why }));
            return;
        }
    };
    tokio::task::spawn_blocking(move || {
        let mut spec = RunSpec::new(shell, command.clone(), &cwd);
        spec.timeout = timeout;
        let tx_out = tx.clone();
        let tx_start = tx.clone();
        let mine2 = mine.clone();
        let (risk, rule) = (risk_name(d.risk), d.rule);
        let res = runner::run_observed(
            &spec,
            |id| {
                mine2.lock().unwrap().insert(id);
                let _ = tx_start.send(
                    json!({ "type": "started", "req": req, "id": id, "risk": risk, "rule": rule }),
                );
            },
            |chunk| {
                let _ = tx_out.send(json!({ "type": "output", "req": req, "data": chunk }));
            },
        );
        match res {
            Ok(o) => {
                mine.lock().unwrap().remove(&o.id);
                log.log(&d, "ran", o.exit_code, Some(o.duration_ms), &command, &cwd);
                let _ = tx.send(json!({
                    "type": "exit", "req": req, "id": o.id, "exit_code": o.exit_code, "end": o.end,
                    "text": o.text, "truncated": o.truncated, "total_bytes": o.total_bytes,
                    "duration_ms": o.duration_ms, "pty": o.pty,
                }));
            }
            Err(e) => {
                let _ = tx.send(error(req, "run_failed", &e));
            }
        }
    });
}

pub fn risk_name(r: pointhand_agent::policy::Risk) -> &'static str {
    use pointhand_agent::policy::Risk::*;
    match r {
        R0 => "R0",
        R1 => "R1",
        R2 => "R2",
        R3 => "R3",
    }
}

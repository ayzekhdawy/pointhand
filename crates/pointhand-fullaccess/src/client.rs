// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! The app's side of the pipe.

use std::collections::HashMap;
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pointhand_agent::secrets::SecretStore;
use serde_json::{json, Value};
use tokio::io::{split, BufReader, ReadHalf, WriteHalf};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use tokio::sync::mpsc;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;

use crate::proto::*;
use crate::win::{self, Peer};
use crate::wire::{read_msg, write_msg};

type Reader = BufReader<ReadHalf<NamedPipeClient>>;
type Writer = WriteHalf<NamedPipeClient>;
type Pending = Arc<Mutex<HashMap<u64, mpsc::UnboundedSender<Value>>>>;

/// A paired, authenticated connection.
pub struct Client {
    tx: mpsc::UnboundedSender<Value>,
    pending: Pending,
    next: AtomicU64,
    secret: Vec<u8>,
    pub addon_version: String,
    alive: Arc<AtomicBool>,
}

/// The add-on is reachable but not paired with this app yet.
pub struct Pairing {
    pub code: String,
    secret: Vec<u8>,
    cn: String,
    sn: String,
    addon_version: String,
    r: Reader,
    w: Writer,
    store: Arc<dyn SecretStore>,
}

pub enum Connected {
    Ready(Client),
    NeedsPairing(Pairing),
}

async fn open(pipe: &str) -> Result<NamedPipeClient, String> {
    for _ in 0..20 {
        match ClientOptions::new().open(pipe) {
            Ok(c) => return Ok(c),
            // ERROR_PIPE_BUSY: every instance is in use; wait briefly.
            Err(e) if e.raw_os_error() == Some(231) => {
                tokio::time::sleep(Duration::from_millis(100)).await
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err("not_found: the Full Access add-on is not running".into())
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("busy: the Full Access add-on did not answer".into())
}

/// Connects and authenticates; with pair = true it always pairs again.
pub async fn connect(
    pipe: &str,
    dev: bool,
    store: Arc<dyn SecretStore>,
    pair: bool,
) -> Result<Connected, String> {
    let c = open(pipe).await?;
    let mut pid = 0u32;
    // SAFETY: connected pipe handle.
    unsafe { GetNamedPipeServerProcessId(HANDLE(c.as_raw_handle()), &mut pid) }
        .map_err(|e| e.to_string())?;
    win::verify_peer(pid, dev, Peer::AddOn)?;
    let (r, mut w) = split(c);
    let mut r = BufReader::new(r);
    let cn = nonce();
    write_msg(&mut w, &hello(&cn)).await?;
    let ch = next(&mut r).await?;
    if kind(&ch) != "challenge" {
        return Err(fail(&ch));
    }
    let sn = ch["nonce"].as_str().unwrap_or("").to_string();
    let addon_version = ch["addon_version"].as_str().unwrap_or("").to_string();
    let ours = store.get(APP_SECRET).ok().flatten().and_then(|h| unhex(&h));
    if let (false, true, Some(s)) = (pair, ch["paired"].as_bool() == Some(true), ours) {
        write_msg(
            &mut w,
            &json!({ "type": "auth", "mac": auth_mac(&s, &cn, &sn) }),
        )
        .await?;
        let ready = next(&mut r).await?;
        if kind(&ready) != "ready" {
            return Err(fail(&ready));
        }
        if !verify(
            &s,
            &["server", &cn, &sn],
            ready["mac"].as_str().unwrap_or(""),
        ) {
            return Err("auth_failed: the add-on could not prove the pairing".into());
        }
        return Ok(Connected::Ready(Client::start(r, w, s, addon_version)));
    }
    write_msg(&mut w, &json!({ "type": "pair_start" })).await?;
    let offer = next(&mut r).await?;
    let secret = offer["secret"]
        .as_str()
        .and_then(unhex)
        .filter(|s| s.len() == 32)
        .ok_or_else(|| fail(&offer))?;
    Ok(Connected::NeedsPairing(Pairing {
        code: pair_code(&secret, &cn, &sn),
        secret,
        cn,
        sn,
        addon_version,
        r,
        w,
        store,
    }))
}

async fn next(r: &mut Reader) -> Result<Value, String> {
    read_msg(r)
        .await?
        .ok_or_else(|| "closed: the add-on closed the connection".to_string())
}

fn fail(v: &Value) -> String {
    v["message"]
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| format!("unexpected answer: {}", kind(v)))
}

impl Pairing {
    /// The user saw the same code in both windows.
    pub async fn confirm(mut self) -> Result<Client, String> {
        let mac = confirm_mac(&self.secret, &self.cn, &self.sn);
        write_msg(&mut self.w, &json!({ "type": "pair_confirm", "mac": mac })).await?;
        let ready = next(&mut self.r).await?;
        if kind(&ready) != "ready"
            || !verify(
                &self.secret,
                &["server", &self.cn, &self.sn],
                ready["mac"].as_str().unwrap_or(""),
            )
        {
            return Err(fail(&ready));
        }
        self.store.set(APP_SECRET, &hex(&self.secret))?;
        Ok(Client::start(
            self.r,
            self.w,
            self.secret,
            self.addon_version,
        ))
    }

    pub async fn cancel(mut self) {
        let _ = write_msg(&mut self.w, &json!({ "type": "pair_cancel" })).await;
    }
}

fn terminal(v: &Value) -> bool {
    !matches!(kind(v), "started" | "output")
}

impl Client {
    fn start(mut r: Reader, mut w: Writer, secret: Vec<u8>, addon_version: String) -> Client {
        let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
        let pending: Pending = Arc::default();
        let alive = Arc::new(AtomicBool::new(true));
        tokio::spawn(async move {
            while let Some(v) = rx.recv().await {
                if write_msg(&mut w, &v).await.is_err() {
                    break;
                }
            }
        });
        let p = pending.clone();
        let a = alive.clone();
        tokio::spawn(async move {
            while let Ok(Some(v)) = read_msg(&mut r).await {
                let Some(req) = v["req"].as_u64() else {
                    continue;
                };
                let mut map = p.lock().unwrap();
                if let Some(ch) = map.get(&req) {
                    let _ = ch.send(v.clone());
                }
                if terminal(&v) {
                    map.remove(&req);
                }
            }
            a.store(false, Ordering::Release);
            p.lock().unwrap().clear();
        });
        Client {
            tx,
            pending,
            next: AtomicU64::new(1),
            secret,
            addon_version,
            alive,
        }
    }

    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    fn send(&self, mut v: Value) -> Result<mpsc::UnboundedReceiver<Value>, String> {
        if !self.alive() {
            return Err("disconnected: the Full Access add-on went away".into());
        }
        let req = self.next.fetch_add(1, Ordering::Relaxed);
        v["req"] = json!(req);
        let (tx, rx) = mpsc::unbounded_channel();
        self.pending.lock().unwrap().insert(req, tx);
        self.tx
            .send(v)
            .map_err(|_| "disconnected: the Full Access add-on went away".to_string())?;
        Ok(rx)
    }

    async fn request(&self, v: Value) -> Result<Value, String> {
        let mut rx = self.send(v)?;
        let answer = rx
            .recv()
            .await
            .ok_or("disconnected: the Full Access add-on went away")?;
        if kind(&answer) == "error" {
            return Err(fail(&answer));
        }
        Ok(answer)
    }

    /// Permission for one R2 command the user just approved.
    pub fn token(&self, command: &str, cwd: &str, task_id: Option<u64>) -> Token {
        Token::mint(&self.secret, command, cwd, task_id, now_s(), TOKEN_MAX_S)
    }

    /// Runs a command. on_event gets started and output messages; the result
    /// is the exit message, or an error for refused and failed runs.
    pub async fn run(&self, run: Value, mut on_event: impl FnMut(&Value)) -> Result<Value, String> {
        let mut msg = run;
        msg["type"] = json!("run");
        let mut rx = self.send(msg)?;
        while let Some(v) = rx.recv().await {
            match kind(&v) {
                "started" | "output" => on_event(&v),
                "exit" => return Ok(v),
                _ => return Err(fail(&v)),
            }
        }
        Err("disconnected: the Full Access add-on went away".into())
    }

    pub async fn kill(&self, id: u64) -> Result<bool, String> {
        Ok(self.request(json!({ "type": "kill", "id": id })).await?["ok"].as_bool() == Some(true))
    }
    pub async fn stop_all(&self) -> Result<u64, String> {
        Ok(self.request(json!({ "type": "stop_all" })).await?["count"]
            .as_u64()
            .unwrap_or(0))
    }
    pub async fn status(&self) -> Result<Value, String> {
        self.request(json!({ "type": "status" })).await
    }
    pub async fn audit(&self, limit: u64) -> Result<Vec<Value>, String> {
        let v = self
            .request(json!({ "type": "audit_query", "limit": limit }))
            .await?;
        Ok(v["entries"].as_array().cloned().unwrap_or_default())
    }
    /// Forgets the pairing on both sides.
    pub async fn unpair(&self, store: &dyn SecretStore) -> Result<(), String> {
        let r = self.request(json!({ "type": "unpair" })).await;
        store.delete(APP_SECRET)?;
        r.map(|_| ())
    }
}

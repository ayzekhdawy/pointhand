// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! End to end over a real named pipe: pairing, auth, runs, tokens, stop.
#![cfg(windows)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pointhand_agent::secrets::{MemoryStore, SecretStore};
use pointhand_fullaccess::client::{connect, Client, Connected};
use pointhand_fullaccess::proto::{UsedNonces, ADDON_SECRET, APP_SECRET};
use pointhand_fullaccess::server::{serve, Config};
use serde_json::{json, Value};

/// Commands share one runner per process; run these one at a time.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static N: AtomicU64 = AtomicU64::new(1);

struct Rig {
    pipe: String,
    addon: Arc<MemoryStore>,
    app: Arc<MemoryStore>,
    code: Arc<Mutex<Option<String>>>,
    audit: PathBuf,
    cwd: String,
}

fn rig(dev: bool) -> Rig {
    let n = N.fetch_add(1, Ordering::Relaxed);
    let pipe = format!(
        r"\\.\pipe\PointHand.FullAccess.test-{}-{n}",
        std::process::id()
    );
    let dir = std::env::temp_dir().join(format!("ph-fa-e2e-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let addon = Arc::new(MemoryStore::default());
    let code: Arc<Mutex<Option<String>>> = Arc::default();
    let c = code.clone();
    let cfg = Arc::new(Config {
        pipe: pipe.clone(),
        dev,
        store: addon.clone(),
        audit: Some(dir.join("audit.jsonl")),
        show_code: Arc::new(move |s: Option<&str>| {
            if let Some(s) = s {
                *c.lock().unwrap() = Some(s.to_string());
            }
        }),
        used: Mutex::new(UsedNonces::default()),
    });
    tokio::spawn(async move {
        let _ = serve(cfg).await;
    });
    Rig {
        pipe,
        addon,
        app: Arc::new(MemoryStore::default()),
        code,
        audit: dir.join("audit.jsonl"),
        cwd: dir.to_string_lossy().to_string(),
    }
}

/// Connects, waiting for the server to come up.
async fn dial(r: &Rig, dev: bool) -> Result<Connected, String> {
    for _ in 0..100 {
        match connect(&r.pipe, dev, r.app.clone(), false).await {
            Err(e) if e.starts_with("not_found") => {
                tokio::time::sleep(Duration::from_millis(20)).await
            }
            other => return other,
        }
    }
    Err("not_found: server never came up".into())
}

async fn paired(r: &Rig) -> Client {
    match dial(r, true).await.unwrap() {
        Connected::NeedsPairing(p) => {
            assert_eq!(
                Some(p.code.clone()),
                *r.code.lock().unwrap(),
                "both sides show the same code"
            );
            assert_eq!(p.code.len(), 6);
            p.confirm().await.unwrap()
        }
        Connected::Ready(_) => panic!("a fresh app must pair"),
    }
}

fn run_msg(command: &str, shell: &str, cwd: &str) -> Value {
    json!({ "command": command, "shell": shell, "cwd": cwd, "timeout_s": 60 })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pairs_then_authenticates_and_runs() {
    let _g = SERIAL.lock().await;
    let r = rig(true);
    let client = paired(&r).await;
    assert!(r.addon.get(ADDON_SECRET).unwrap().is_some());
    assert_eq!(
        r.addon.get(ADDON_SECRET).unwrap(),
        r.app.get(APP_SECRET).unwrap()
    );
    let mut events = Vec::new();
    let exit = client
        .run(run_msg("echo hello-ph", "cmd", &r.cwd), |e| {
            events.push(e.clone())
        })
        .await
        .unwrap();
    assert_eq!(exit["exit_code"], 0, "{exit}");
    assert!(
        exit["text"].as_str().unwrap().contains("hello-ph"),
        "{exit}"
    );
    assert!(events
        .iter()
        .any(|e| e["type"] == "started" && e["risk"] == "R0"));
    assert!(client.status().await.unwrap()["paired"].as_bool().unwrap());
    let audit = client.audit(10).await.unwrap();
    assert_eq!(audit[0]["command"], "echo hello-ph");
    assert_eq!(audit[0]["outcome"], "ran");
    assert!(r.audit.exists());
    // A second connection authenticates with the stored secret.
    match dial(&r, true).await.unwrap() {
        Connected::Ready(c) => assert!(c.alive()),
        Connected::NeedsPairing(_) => panic!("already paired"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_wrong_secret_fails_auth_and_cancelled_pairing_stores_nothing() {
    let _g = SERIAL.lock().await;
    let r = rig(true);
    let _client = paired(&r).await;
    r.app.set(APP_SECRET, &"ab".repeat(32)).unwrap();
    let e = dial(&r, true).await.err().unwrap();
    assert!(e.starts_with("auth_failed"), "{e}");

    let r2 = rig(true);
    match dial(&r2, true).await.unwrap() {
        Connected::NeedsPairing(p) => p.cancel().await,
        Connected::Ready(_) => panic!("fresh"),
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(r2.addon.get(ADDON_SECRET).unwrap().is_none());
    assert!(r2.app.get(APP_SECRET).unwrap().is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r2_needs_a_fresh_token_and_r3_is_always_refused() {
    let _g = SERIAL.lock().await;
    let r = rig(true);
    let client = paired(&r).await;
    let del = r"del C:\ph-test-nonexistent\x.txt";
    let e = client
        .run(run_msg(del, "cmd", &r.cwd), |_| {})
        .await
        .unwrap_err();
    assert!(e.starts_with("confirmation_required"), "{e}");
    let token = client.token(del, &r.cwd, None);
    let mut with = run_msg(del, "cmd", &r.cwd);
    with["token"] = token.to_json();
    assert!(
        client.run(with.clone(), |_| {}).await.is_ok(),
        "approved R2 runs"
    );
    let e = client.run(with, |_| {}).await.unwrap_err();
    assert!(e.starts_with("token_reused"), "{e}");
    // A token for another folder does not fit.
    let mut other = run_msg(del, "cmd", &r.cwd);
    other["token"] = client.token(del, r"C:\Windows", None).to_json();
    assert!(client
        .run(other, |_| {})
        .await
        .unwrap_err()
        .starts_with("token_invalid"));
    let wipe = "vssadmin delete shadows /all";
    let mut r3 = run_msg(wipe, "cmd", &r.cwd);
    r3["token"] = client.token(wipe, &r.cwd, None).to_json();
    let e = client.run(r3, |_| {}).await.unwrap_err();
    assert!(e.starts_with("refused"), "{e}");
    let audit = client.audit(10).await.unwrap();
    assert!(audit
        .iter()
        .any(|a| a["outcome"] == "refused" && a["risk"] == "R3"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stop_all_kills_a_running_command() {
    let _g = SERIAL.lock().await;
    let r = rig(true);
    let client = Arc::new(paired(&r).await);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let c = client.clone();
    let cwd = r.cwd.clone();
    let job = tokio::spawn(async move {
        c.run(run_msg("ping -n 60 127.0.0.1", "cmd", &cwd), move |e| {
            if e["type"] == "started" {
                let _ = tx.send(());
            }
        })
        .await
    });
    tokio::time::timeout(Duration::from_secs(20), rx.recv())
        .await
        .expect("started");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(client.stop_all().await.unwrap(), 1);
    let exit = tokio::time::timeout(Duration::from_secs(15), job)
        .await
        .expect("ends after stop")
        .unwrap()
        .unwrap();
    assert_eq!(exit["end"]["kind"], "stopped", "{exit}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unsigned_builds_are_refused_outside_development_mode() {
    let _g = SERIAL.lock().await;
    let r = rig(false);
    let e = dial(&r, true).await.err().unwrap();
    assert!(e.starts_with("unsigned_build"), "{e}");
    let e = dial(&r, false).await.err().unwrap();
    assert!(
        e.starts_with("unsigned_build"),
        "the app checks the add-on too: {e}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unpair_forgets_both_sides() {
    let _g = SERIAL.lock().await;
    let r = rig(true);
    let client = paired(&r).await;
    client.unpair(r.app.as_ref()).await.unwrap();
    assert!(r.addon.get(ADDON_SECRET).unwrap().is_none());
    assert!(r.app.get(APP_SECRET).unwrap().is_none());
}

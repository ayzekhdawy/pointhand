// SPDX-License-Identifier: Apache-2.0
//! In-process bridge to `pointhand-core`.
//!
//! Every desktop action and screen capture of the app goes through PointHand's
//! native core, so the app gets the same safety model as the MCP host: the
//! `POINTHAND_ALLOW` allow-list, idle wait, elevated-window and secure-desktop
//! refusal, the glass overlay, physical Escape stop and the cross-process input
//! lane shared with any running MCP host.
//!
//! `pointhand_core::Session` holds COM objects and must stay on one thread, so
//! a dedicated worker thread owns it together with the input guard and the
//! overlay. Callers send requests over a channel and block for the reply; call
//! from `spawn_blocking` in async code.

use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread;

use serde_json::Value;

type Reply = Sender<Result<Value, String>>;

struct Job {
    method: String,
    params: Value,
    reply: Reply,
}

static WORKER: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();

fn worker() -> Result<Sender<Job>, String> {
    let slot = WORKER.get_or_init(|| Mutex::new(spawn_worker()));
    slot.lock()
        .map(|sender| sender.clone())
        .map_err(|_| "PointHand core worker is unavailable".to_string())
}

fn spawn_worker() -> Sender<Job> {
    let (tx, rx) = mpsc::channel::<Job>();
    let spawned = thread::Builder::new()
        .name("pointhand-core".into())
        .spawn(move || {
            let _input_guard = pointhand_core::InputGuard::start();
            let _overlay = pointhand_core::Overlay::start();
            let mut session = match pointhand_core::Session::new() {
                Ok(session) => session,
                Err(error) => {
                    eprintln!("pointhand: [core] failed to start: {error}");
                    for job in rx {
                        let _ = job
                            .reply
                            .send(Err(format!("PointHand core failed to start: {error}")));
                    }
                    return;
                }
            };
            for job in rx {
                let outcome = pointhand_core::execute(&mut session, &job.method, &job.params);
                let _ = job.reply.send(outcome);
            }
            pointhand_core::discard_audio();
        });
    if let Err(error) = spawned {
        eprintln!("pointhand: [core] worker thread failed: {error}");
    }
    tx
}

/// Run one host-protocol method (`click`, `type_text`, ...) on the core worker.
/// Blocks until it finishes.
pub fn call(method: &str, params: Value) -> Result<Value, String> {
    let (reply, wait) = mpsc::channel();
    worker()?
        .send(Job {
            method: method.to_string(),
            params,
            reply,
        })
        .map_err(|_| "PointHand core worker stopped".to_string())?;
    wait.recv()
        .map_err(|_| "PointHand core worker stopped".to_string())?
}

/// Start the worker (input guard and overlay) ahead of the first action.
pub fn warm_up() {
    let _ = worker();
}

/// A new user-initiated run starts: clear an earlier Escape stop.
pub fn begin_run() {
    warm_up();
    pointhand_core::clear_stop();
}

/// Stop every action in flight and refuse new ones until the next run.
/// Also stops any PointHand MCP host in this Windows session.
pub fn stop() {
    pointhand_core::broadcast_stop();
}

/// App control model: two Escapes within a second stop everything (one
/// Escape only rejects a pending confirmation), and the user's own mouse or
/// keyboard pauses the agent. Listens for stops broadcast by MCP hosts.
pub fn configure_control() {
    use pointhand_core::control;
    control::set_stop_mode(control::StopMode::Double);
    control::set_takeover(true);
    let _ = thread::Builder::new()
        .name("pointhand-shared-stop".into())
        .spawn(pointhand_core::watch_shared_stop);
}

/// Takeovers so far (only grows).
pub fn takeovers() -> u64 {
    pointhand_core::control::takeovers()
}

/// Single Escape presses so far (only grows).
pub fn escapes() -> u64 {
    pointhand_core::control::escapes()
}

/// Milliseconds since the user's last physical mouse or keyboard event.
pub fn user_idle_ms() -> u64 {
    pointhand_core::physical_idle_ms()
}

/// The agent has work in progress: input between actions also pauses it.
pub fn set_agent_active(active: bool) {
    pointhand_core::control::set_agent_active(active);
}

/// The amber "you have control" label on the screen overlay.
pub fn set_notice(text: Option<&str>) {
    pointhand_core::set_notice(text);
}

/// True after physical Escape or [`stop`].
pub fn is_stopped() -> bool {
    pointhand_core::is_stopped()
}

/// Full-resolution capture of the whole virtual screen. Read-only.
pub fn capture_virtual_screen() -> Result<pointhand_core::ScreenImage, String> {
    let (left, top, width, height) = pointhand_core::virtual_screen();
    if width <= 0 || height <= 0 {
        return Err("Failed to get virtual screen dimensions".to_string());
    }
    pointhand_core::capture_screen(left, top, left + width, top + height)
}

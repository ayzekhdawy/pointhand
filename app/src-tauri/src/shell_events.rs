// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Events that feed the terminal pane, and the Stop button's hook.
//!
//! The pane shows each command and its live output; whatever runs commands
//! (the Full Access client) emits these events and registers a stopper.

// The producer is the Full Access client (next PR in the stack).
#![allow(dead_code)]

use std::sync::{Mutex, OnceLock};

use serde::Serialize;
use tauri::Emitter;

pub const SHELL_EVENT: &str = "pointhand://shell";

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ShellEvent {
    Started {
        id: u64,
        task_id: Option<u64>,
        /// Task title, or "MCP".
        title: String,
        /// The exact command (the log stores it masked).
        command: String,
        cwd: String,
        risk: String,
        origin: String,
    },
    Output {
        id: u64,
        /// Raw terminal text (colours included).
        data: String,
    },
    Ended {
        id: u64,
        /// exited, timed_out, stopped or waiting_for_input.
        end: String,
        exit_code: Option<i32>,
        duration_ms: u64,
        /// For waiting_for_input: the prompt line.
        #[serde(skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
    },
}

pub fn emit(app: &tauri::AppHandle, ev: &ShellEvent) {
    let _ = app.emit(SHELL_EVENT, ev);
}

/// Stops one command (Some(id)) or all (None); returns how many it reached.
pub type Stopper = Box<dyn Fn(Option<u64>) -> usize + Send + Sync>;

fn slot() -> &'static Mutex<Option<Stopper>> {
    static S: OnceLock<Mutex<Option<Stopper>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(None))
}

pub fn set_stopper(f: Stopper) {
    *slot().lock().unwrap() = Some(f);
}

pub fn stop(id: Option<u64>) -> usize {
    slot().lock().unwrap().as_ref().map(|f| f(id)).unwrap_or(0)
}

/// The pane's Stop button (one command) and Stop all.
#[tauri::command]
pub fn stop_shell_command(id: Option<u64>) -> usize {
    stop(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn events_serialise_for_the_pane() {
        let v = serde_json::to_value(ShellEvent::Ended {
            id: 3,
            end: "waiting_for_input".into(),
            exit_code: None,
            duration_ms: 10,
            prompt: Some("Password:".into()),
        })
        .unwrap();
        assert_eq!(v["type"], "ended");
        assert_eq!(v["prompt"], "Password:");
        let v = serde_json::to_value(ShellEvent::Output {
            id: 3,
            data: "x".into(),
        })
        .unwrap();
        assert_eq!(v["type"], "output");
    }

    #[test]
    fn stop_reaches_the_registered_runner() {
        assert_eq!(stop(Some(1)), 0, "nothing registered");
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        set_stopper(Box::new(move |id| {
            c.fetch_add(1, Ordering::SeqCst);
            if id.is_some() {
                1
            } else {
                5
            }
        }));
        assert_eq!(stop(Some(9)), 1);
        assert_eq!(stop(None), 5);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
}

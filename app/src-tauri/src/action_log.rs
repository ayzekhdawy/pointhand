// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Live captions and the action log. Every action the agent takes shows a
//! short caption ("Clicking "Send"") and is written to the command log with
//! its risk class. Captions and log lines never contain typed text,
//! clipboard contents or screenshots: typing is described by its length.

use std::sync::OnceLock;

use pointhand_agent::policy::{ElementInfo, Risk};
use serde_json::Value;
use tauri::{AppHandle, Emitter};

use crate::command_log::{self, Decision, NewEntry, Origin};

pub const CAPTION_EVENT: &str = "pointhand://caption";
const MAX_CAPTION: usize = 80;

static APP: OnceLock<AppHandle> = OnceLock::new();

pub fn init(app: AppHandle) {
    let _ = APP.set(app);
}

/// Tools that change something and are worth a caption and a log line.
/// Shell commands, deletes and program stops have their own log entries.
pub fn is_logged_action(tool: &str) -> bool {
    !pointhand_agent::tools::is_read_only(tool)
        && !pointhand_agent::tools::is_worker_tool(tool)
        && !matches!(
            tool,
            "run_command" | "fs_delete" | "process_stop" | "annotate" | "clear_annotations"
        )
}

fn short(s: &str) -> String {
    let s = s.trim();
    if s.chars().count() <= MAX_CAPTION {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(MAX_CAPTION).collect::<String>())
    }
}

fn host_of(url: &str) -> String {
    url.split("://")
        .nth(1)
        .unwrap_or(url)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("")
        .to_string()
}

/// What PointHand is doing, in a few words, without typed text.
pub fn caption(tool: &str, args: &Value, element: Option<&ElementInfo>) -> String {
    let s = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("");
    let target = element
        .filter(|e| !e.is_password && !e.name.trim().is_empty())
        .map(|e| format!(" \"{}\"", short(&e.name)))
        .unwrap_or_default();
    let text = match tool {
        "click" => format!("Clicking{target}"),
        "perform_secondary_action" => format!("Using{target}"),
        "set_value" | "type_text" => {
            let n = s("text").chars().count().max(s("value").chars().count());
            format!(
                "Typing {n} characters{}",
                if target.is_empty() {
                    String::new()
                } else {
                    format!(" into{target}")
                }
            )
        }
        "press_key" => format!("Pressing {}", short(s("key"))),
        "scroll" => format!("Scrolling{target}"),
        "drag" => "Dragging".to_string(),
        "launch_app" => format!("Opening {}", short(s("app"))),
        "activate_window" => "Switching window".to_string(),
        "open_url" => format!("Opening {}", host_of(s("url"))),
        "open_path" => format!("Opening {}", short(s("path"))),
        "fs_write" | "fs_append" => format!("Writing {}", short(s("path"))),
        "fs_mkdir" => format!("Creating folder {}", short(s("path"))),
        "fs_copy" => format!("Copying {}", short(s("source"))),
        "fs_move" => format!("Moving {}", short(s("source"))),
        other => other.replace('_', " "),
    };
    pointhand_agent::shell::mask_command(&text)
}

pub fn announce(text: &str) {
    if let Some(app) = APP.get() {
        let _ = app.emit(CAPTION_EVENT, serde_json::json!({ "text": text }));
    }
}

pub fn record(tool: &str, text: &str, risk: Risk, ok: bool, ms: u64) {
    command_log::log(&NewEntry {
        task_id: None,
        origin: Origin::Worker,
        tool: tool.into(),
        command: text.into(),
        cwd: String::new(),
        risk,
        decision: Decision::Auto,
        exit_code: Some(if ok { 0 } else { 1 }),
        duration_ms: Some(ms),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn el(name: &str, password: bool) -> ElementInfo {
        ElementInfo {
            role: "Button".into(),
            name: name.into(),
            is_password: password,
        }
    }

    #[test]
    fn captions_never_contain_typed_text() {
        let c = caption(
            "type_text",
            &json!({"text": "my secret note"}),
            Some(&el("Subject", false)),
        );
        assert_eq!(c, "Typing 14 characters into \"Subject\"");
        assert!(!c.contains("secret"));
        let c = caption(
            "type_text",
            &json!({"text": "hunter2"}),
            Some(&el("Password", true)),
        );
        assert_eq!(c, "Typing 7 characters");
    }

    #[test]
    fn captions_name_the_target() {
        assert_eq!(
            caption("click", &json!({}), Some(&el("Send", false))),
            "Clicking \"Send\""
        );
        assert_eq!(caption("click", &json!({}), None), "Clicking");
        assert_eq!(
            caption("launch_app", &json!({"app": "Paint"}), None),
            "Opening Paint"
        );
        assert_eq!(
            caption(
                "open_url",
                &json!({"url": "https://user:pw@example.com/a?b=c"}),
                None
            ),
            "Opening example.com"
        );
        assert_eq!(
            caption("press_key", &json!({"key": "ctrl+s"}), None),
            "Pressing ctrl+s"
        );
        let long = "x".repeat(200);
        assert!(
            caption("click", &json!({}), Some(&el(&long, false)))
                .chars()
                .count()
                < 100
        );
    }

    #[test]
    fn reads_and_separately_logged_tools_are_not_captioned() {
        assert!(is_logged_action("click"));
        assert!(is_logged_action("type_text"));
        for t in ["run_command", "fs_delete", "process_stop", "annotate"] {
            assert!(!is_logged_action(t), "{t}");
        }
    }
}

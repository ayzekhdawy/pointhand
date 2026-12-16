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

/// A caption in a form the UI can translate: an i18n key (caption.*) with
/// its variables, plus the English text used for the log and as a fallback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caption {
    pub key: Option<&'static str>,
    pub vars: Vec<(&'static str, String)>,
    pub text: String,
}

/// What PointHand is doing, in a few words, without typed text.
pub fn describe(tool: &str, args: &Value, element: Option<&ElementInfo>) -> Caption {
    let s = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("");
    let mask = |v: String| pointhand_agent::shell::mask_command(&v);
    let target = element
        .filter(|e| !e.is_password && !e.name.trim().is_empty())
        .map(|e| mask(short(&e.name)));
    let with_target = |plain: &'static str, targeted: &'static str, en: &str| match &target {
        Some(t) => (
            Some(targeted),
            vec![("target", t.clone())],
            format!("{en} \"{t}\""),
        ),
        None => (Some(plain), vec![], en.to_string()),
    };
    let one = |key: &'static str, var: &'static str, value: String, en: &str| {
        let v = mask(value);
        (Some(key), vec![(var, v.clone())], format!("{en} {v}"))
    };
    let (key, vars, text) = match tool {
        "click" => with_target("caption.click", "caption.clickTarget", "Clicking"),
        "perform_secondary_action" => with_target("caption.use", "caption.useTarget", "Using"),
        "set_value" | "type_text" => {
            let n = s("text").chars().count().max(s("value").chars().count());
            match &target {
                Some(t) => (
                    Some("caption.typeTarget"),
                    vec![("n", n.to_string()), ("target", t.clone())],
                    format!("Typing {n} characters into \"{t}\""),
                ),
                None => (
                    Some("caption.type"),
                    vec![("n", n.to_string())],
                    format!("Typing {n} characters"),
                ),
            }
        }
        "press_key" => one("caption.key", "key", short(s("key")), "Pressing"),
        "scroll" => with_target("caption.scroll", "caption.scrollTarget", "Scrolling"),
        "drag" => (Some("caption.drag"), vec![], "Dragging".to_string()),
        "launch_app" => one("caption.open", "name", short(s("app")), "Opening"),
        "activate_window" => (
            Some("caption.switchWindow"),
            vec![],
            "Switching window".to_string(),
        ),
        "open_url" => one("caption.open", "name", host_of(s("url")), "Opening"),
        "open_path" => one("caption.open", "name", short(s("path")), "Opening"),
        "fs_write" | "fs_append" => one("caption.write", "path", short(s("path")), "Writing"),
        "fs_mkdir" => one("caption.mkdir", "path", short(s("path")), "Creating folder"),
        "fs_copy" => one("caption.copy", "path", short(s("source")), "Copying"),
        "fs_move" => one("caption.move", "path", short(s("source")), "Moving"),
        other => (None, vec![], other.replace('_', " ")),
    };
    Caption {
        key,
        vars,
        text: mask(text),
    }
}

/// The English caption (as the command log records it).
#[cfg(test)]
pub fn caption(tool: &str, args: &Value, element: Option<&ElementInfo>) -> String {
    describe(tool, args, element).text
}

pub fn announce(caption: &Caption) {
    if let Some(app) = APP.get() {
        let _ = app.emit(CAPTION_EVENT, caption_payload(caption));
    }
}

fn caption_payload(c: &Caption) -> Value {
    let vars: serde_json::Map<String, Value> = c
        .vars
        .iter()
        .map(|(k, v)| ((*k).to_string(), Value::String(v.clone())))
        .collect();
    serde_json::json!({ "text": c.text, "key": c.key, "vars": vars })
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
    fn captions_carry_a_translatable_key() {
        let c = describe("click", &json!({}), Some(&el("Send", false)));
        assert_eq!(c.key, Some("caption.clickTarget"));
        assert_eq!(c.vars, vec![("target", "Send".to_string())]);
        let c = describe(
            "type_text",
            &json!({"text": "secret"}),
            Some(&el("Pw", true)),
        );
        assert_eq!(c.key, Some("caption.type"));
        assert_eq!(c.vars, vec![("n", "6".to_string())]);
        let p = caption_payload(&c);
        assert!(!p.to_string().contains("secret"));
        let c = describe("launch_app", &json!({"app": "Paint"}), None);
        assert_eq!(
            (c.key, c.text.as_str()),
            (Some("caption.open"), "Opening Paint")
        );
        assert_eq!(describe("wait", &json!({}), None).key, None);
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

// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! The worker's tool table.
//!
//! Desktop tools reuse the MCP server's names and JSON schemas exactly: they
//! come from `tools.json`, which `client/scripts/dump-tool-schemas.mjs` writes
//! from the running server. `client/test/tool-schemas.test.mjs` fails when the
//! server and that file drift apart, and the tests below fail when a tool the
//! worker relies on disappears. Worker-only tools (`ask_user`, `report`,
//! `done`) are defined here.

use serde_json::{json, Value};

const MCP_TOOLS_JSON: &str = include_str!("../tools.json");

/// Desktop tools the worker may call, by MCP name.
pub const WORKER_DESKTOP_TOOLS: &[&str] = &[
    "list_windows",
    "activate_window",
    "launch_app",
    "get_window_state",
    "screenshot",
    "find_elements",
    "get_element",
    "click",
    "move",
    "drag",
    "scroll",
    "type_text",
    "press_key",
    "set_value",
    "perform_secondary_action",
    "paste",
    "wait_for",
    "set_window_state",
    "move_window",
    "close_window",
    "annotate",
    "clear_annotations",
];

/// What a tool call needs from the desktop, for input scheduling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    /// Reads, worker messages: run any time.
    None,
    /// Background-mode input to one window: parallel across windows.
    Background,
    /// Real keyboard or mouse input: needs the foreground lease.
    Foreground,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

/// Every MCP tool exactly as the server publishes it.
pub fn mcp_tools() -> Vec<ToolSpec> {
    let list: Vec<Value> = serde_json::from_str(MCP_TOOLS_JSON).expect("tools.json is valid JSON");
    list.into_iter()
        .map(|t| ToolSpec {
            name: t["name"].as_str().unwrap_or_default().to_string(),
            description: t["description"].as_str().unwrap_or_default().to_string(),
            input_schema: t["inputSchema"].clone(),
        })
        .collect()
}

fn worker_tools() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            name: "ask_user".into(),
            description: "Ask the user one short question and wait for the answer. Use it when the request is unclear or two targets fit equally well (\"A or B?\").".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "question": { "type": "string" },
                    "options": { "type": "array", "items": { "type": "string" }, "maxItems": 4 }
                },
                "required": ["question"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: "report".into(),
            description: "Tell the user about progress in one sentence. Does not end the task.".into(),
            input_schema: json!({
                "type": "object",
                "properties": { "text": { "type": "string" } },
                "required": ["text"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: "done".into(),
            description: "Finish the task with a short summary of what was done, or why it could not be done.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "summary": { "type": "string" },
                    "success": { "type": "boolean" }
                },
                "required": ["summary"],
                "additionalProperties": false
            }),
        },
    ]
}

/// The worker's table: the desktop tools above, then the worker tools.
pub fn table() -> Vec<ToolSpec> {
    let all = mcp_tools();
    let mut out: Vec<ToolSpec> = WORKER_DESKTOP_TOOLS
        .iter()
        .filter_map(|n| all.iter().find(|t| t.name == *n).cloned())
        .collect();
    out.extend(worker_tools());
    out
}

pub fn is_worker_tool(name: &str) -> bool {
    matches!(name, "ask_user" | "report" | "done")
}

/// Read-only desktop tools.
pub fn is_read_only(name: &str) -> bool {
    matches!(
        name,
        "list_windows"
            | "get_window_state"
            | "screenshot"
            | "find_elements"
            | "get_element"
            | "wait_for"
            // Display only: drawn on the overlay, no input.
            | "annotate"
            | "clear_annotations"
    )
}

/// Scheduling class of one call.
pub fn needs(name: &str, args: &Value) -> Needs {
    if is_worker_tool(name) || is_read_only(name) {
        return Needs::None;
    }
    if args.get("background").and_then(Value::as_bool) == Some(true) {
        return Needs::Background;
    }
    Needs::Foreground
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_worker_desktop_tool_exists_in_the_mcp_server() {
        let all = mcp_tools();
        for name in WORKER_DESKTOP_TOOLS {
            assert!(
                all.iter().any(|t| t.name == *name),
                "MCP server has no tool {name}"
            );
        }
        assert_eq!(table().len(), WORKER_DESKTOP_TOOLS.len() + 3);
    }

    #[test]
    fn schemas_are_objects_and_names_are_unique() {
        let t = table();
        let mut names: Vec<_> = t.iter().map(|s| s.name.clone()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), t.len());
        for s in &t {
            assert_eq!(s.input_schema["type"], "object", "{}", s.name);
        }
    }

    #[test]
    fn element_index_is_offered_for_pointer_tools() {
        let t = table();
        let click = t.iter().find(|s| s.name == "click").unwrap();
        assert!(click.input_schema["properties"]["element_index"].is_object());
    }

    #[test]
    fn scheduling_classes() {
        assert_eq!(needs("screenshot", &json!({})), Needs::None);
        assert_eq!(needs("done", &json!({})), Needs::None);
        assert_eq!(
            needs("type_text", &json!({ "background": true })),
            Needs::Background
        );
        assert_eq!(
            needs("type_text", &json!({ "text": "a" })),
            Needs::Foreground
        );
        assert_eq!(
            needs("click", &json!({ "background": false })),
            Needs::Foreground
        );
    }
}

// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Phone tools for the MCP server (phone_* methods).
//!
//! Each call finds adb, reads the owner's choices (policy.json: Fluid or
//! Careful, Developer mode, Settings → Phones), and hands the call to
//! `pointhand_agent::phone_tools::run_tool`, which judges it with the phone
//! policy and asks in the same Windows dialog as run_command when needed.
//! Phone actions never move the desktop mouse or keyboard.

use serde_json::Value;

use pointhand_agent::phone_tools::{gate_task, run_tool, ToolEnv};
use pointhand_agent::user_policy::UserPolicy;
use pointhand_phone::{Phone, ProcessAdb};

/// The phone methods this host runs. phone_task itself runs in Manina,
/// through the MCP server; the host only judges it (phone_task_gate).
pub fn is_phone_method(method: &str) -> bool {
    method == "phone_task_gate"
        || (method != "phone_task" && pointhand_agent::phone::is_phone_tool(method))
}

pub fn run(method: &str, params: &Value) -> Result<Value, String> {
    if method == "phone_task_gate" {
        let policy = UserPolicy::load();
        let confirm = |text: &str| crate::run_command::ask_phone(text);
        let env = ToolEnv {
            autonomy: policy.autonomy,
            dev: policy.dev(),
            blocked_packages: policy.phone.blocked_packages.clone(),
            confirm: &confirm,
            asker: "An MCP client",
        };
        let phone = ProcessAdb::locate().ok().map(Phone::new);
        return gate_task(phone.as_ref(), params, &env);
    }
    let adb = ProcessAdb::locate().map_err(|e| e.to_string())?;
    let adb_path = adb.path.display().to_string();
    let phone = Phone::new(adb);
    let policy = UserPolicy::load();
    let confirm = |text: &str| crate::run_command::ask_phone(text);
    let env = ToolEnv {
        autonomy: policy.autonomy,
        dev: policy.dev(),
        blocked_packages: policy.phone.blocked_packages.clone(),
        confirm: &confirm,
        asker: "An MCP client",
    };
    let mut value = run_tool(&phone, method, params, &env)?;
    if method == "phone_list_devices" {
        if let Some(o) = value.as_object_mut() {
            o.insert("adb".into(), Value::from(adb_path));
        }
    }
    Ok(value)
}

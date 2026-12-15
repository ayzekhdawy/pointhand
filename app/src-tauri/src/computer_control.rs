// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
//! Desktop actions requested by agent mode.
//!
//! The action types and the text parser come from PointHand. Execution no
//! longer uses PointHand's own Win32 input code: every action is translated to a
//! PointHand host-protocol request and run by `pointhand-core` (see
//! `pointhand_bridge`), so the allow-list, idle wait, elevated-window refusal,
//! overlay and Escape stop apply to `/do` as well.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

// ─── Action types ───────────────────────────────────────────────────────────────

/// Actions the agent can request to control the desktop.
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(tag = "type", content = "params")]
pub enum AgentAction {
    Click {
        x: i32,
        y: i32,
    },
    DoubleClick {
        x: i32,
        y: i32,
    },
    RightClick {
        x: i32,
        y: i32,
    },
    Drag {
        start_x: i32,
        start_y: i32,
        end_x: i32,
        end_y: i32,
        duration_ms: u32,
    },
    TypeText {
        text: String,
    },
    KeyPress {
        modifiers: Vec<String>,
        key: String,
    },
    Scroll {
        direction: String,
        amount: i32,
    },
    Launch {
        target: String,
    },
    Done {
        summary: String,
    },
    Screenshot {},
}

/// Direction for scroll actions.
pub const SCROLL_UP: &str = "up";
pub const SCROLL_DOWN: &str = "down";

// ─── Translation to pointhand-core ──────────────────────────────────────────────

/// Map PointHand key names to PointHand's key-chord names.
fn core_key_name(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    match lower.as_str() {
        "back" => "backspace".into(),
        "arrow_up" => "up".into(),
        "arrow_down" => "down".into(),
        "arrow_left" => "left".into(),
        "arrow_right" => "right".into(),
        "caps_lock" => "capslock".into(),
        "print_screen" => "printscreen".into(),
        "menu" => "alt".into(),
        _ => lower,
    }
}

/// Build a PointHand key chord such as `ctrl+shift+s`.
pub fn key_chord(modifiers: &[String], key: &str) -> String {
    modifiers
        .iter()
        .map(|m| core_key_name(m))
        .chain(std::iter::once(core_key_name(key)))
        .collect::<Vec<_>>()
        .join("+")
}

/// Translate an action into one host-protocol request (method, params).
///
/// `pointer` is the current cursor position, used for scrolling where the
/// action has no coordinates. Returns `Ok(None)` for actions that need no
/// desktop input (`Done`, `Screenshot`).
pub fn to_core_request(
    action: &AgentAction,
    pointer: (i32, i32),
) -> Result<Option<(&'static str, Value)>, String> {
    let request = match action {
        AgentAction::Click { x, y } => ("click", json!({ "x": x, "y": y })),
        AgentAction::DoubleClick { x, y } => ("click", json!({ "x": x, "y": y, "click_count": 2 })),
        AgentAction::RightClick { x, y } => ("click", json!({ "x": x, "y": y, "button": "right" })),
        // pointhand-core paces drags itself; PointHand's duration is not needed.
        AgentAction::Drag {
            start_x,
            start_y,
            end_x,
            end_y,
            ..
        } => (
            "drag",
            json!({ "x1": start_x, "y1": start_y, "x2": end_x, "y2": end_y }),
        ),
        AgentAction::TypeText { text } => ("type_text", json!({ "text": text })),
        AgentAction::KeyPress { modifiers, key } => {
            ("press_key", json!({ "key": key_chord(modifiers, key) }))
        }
        AgentAction::Scroll { direction, amount } => {
            let amount = amount.unsigned_abs().clamp(1, 50) as i32;
            // Positive ticks scroll up (wheel forward), negative scroll down.
            let ticks = match direction.trim().to_lowercase().as_str() {
                SCROLL_UP => amount,
                SCROLL_DOWN => -amount,
                other => return Err(format!("Unknown scroll direction: {other}")),
            };
            (
                "scroll",
                json!({ "x": pointer.0, "y": pointer.1, "ticks": ticks }),
            )
        }
        AgentAction::Launch { target } => ("launch_app", json!({ "app": target })),
        AgentAction::Done { .. } | AgentAction::Screenshot {} => return Ok(None),
    };
    Ok(Some(request))
}

/// pointhand-core reports a refused pointer action (for example a point that
/// another window covers) as a result without the success field. Turn those
/// into errors so the agent sees that nothing was sent.
pub fn check_core_result(method: &str, result: &Value) -> Result<(), String> {
    let success_key = match method {
        "click" => "clicked",
        "drag" => "dragged",
        "scroll" => "scrolled",
        "type_text" => "typed",
        "press_key" => "pressed",
        "launch_app" => "launched",
        _ => return Ok(()),
    };
    if result.get(success_key).is_some() {
        return Ok(());
    }
    let reason = result
        .get("error")
        .or_else(|| result.get("reason"))
        .or_else(|| result.get("message"))
        .and_then(|v| v.as_str())
        .unwrap_or("PointHand refused the action; no input was sent");
    Err(reason.to_string())
}

// ─── Action dispatcher ──────────────────────────────────────────────────────────

#[cfg(target_os = "windows")]
fn cursor_position() -> (i32, i32) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut point = POINT::default();
    // SAFETY: GetCursorPos writes into a valid, stack-owned POINT.
    if unsafe { GetCursorPos(&mut point) }.is_ok() {
        (point.x, point.y)
    } else {
        (0, 0)
    }
}

/// Executes a single agent action through pointhand-core. Blocking.
#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn execute_action(action: &AgentAction) -> Result<(), String> {
    let Some((method, params)) = to_core_request(action, cursor_position())? else {
        return Ok(());
    };
    let result = crate::pointhand_bridge::call(method, params)?;
    check_core_result(method, &result)
}

// ─── Tauri command ────────────────────────────────────────────────────────────────

/// Tauri command wrapper for executing a single agent action from the frontend.
#[cfg(target_os = "windows")]
#[tauri::command]
pub async fn execute_action_command(action: AgentAction) -> Result<String, String> {
    tokio::task::spawn_blocking(move || execute_action(&action))
        .await
        .map_err(|e| format!("Action execution panicked: {e}"))?
        .map(|_| "ok".to_string())
}

// ─── Action parsing ─────────────────────────────────────────────────────────────

/// Parses an agent action from a line of text.
/// Format: ACTION_NAME params (e.g., "CLICK 500 300", "TYPE Hello World", "KEY_PRESS ctrl+c")
/// The worker now uses the host's tool calls; kept for its tests.
#[cfg(test)]
pub fn parse_action_line(line: &str) -> Option<AgentAction> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }

    let parts: Vec<&str> = line.splitn(2, ' ').collect();
    let action = parts[0].to_uppercase();
    let params = parts.get(1).unwrap_or(&"");

    match action.as_str() {
        "CLICK" => {
            let nums: Vec<i32> = params
                .split_whitespace()
                .filter_map(|s| s.parse().ok())
                .collect();
            if nums.len() >= 2 {
                Some(AgentAction::Click {
                    x: nums[0],
                    y: nums[1],
                })
            } else {
                None
            }
        }
        "DOUBLE_CLICK" => {
            let nums: Vec<i32> = params
                .split_whitespace()
                .filter_map(|s| s.parse().ok())
                .collect();
            if nums.len() >= 2 {
                Some(AgentAction::DoubleClick {
                    x: nums[0],
                    y: nums[1],
                })
            } else {
                None
            }
        }
        "RIGHT_CLICK" => {
            let nums: Vec<i32> = params
                .split_whitespace()
                .filter_map(|s| s.parse().ok())
                .collect();
            if nums.len() >= 2 {
                Some(AgentAction::RightClick {
                    x: nums[0],
                    y: nums[1],
                })
            } else {
                None
            }
        }
        "DRAG" => {
            let nums: Vec<i32> = params
                .split_whitespace()
                .filter_map(|s| s.parse().ok())
                .collect();
            if nums.len() >= 4 {
                Some(AgentAction::Drag {
                    start_x: nums[0],
                    start_y: nums[1],
                    end_x: nums[2],
                    end_y: nums[3],
                    duration_ms: nums.get(4).copied().unwrap_or(300) as u32,
                })
            } else {
                None
            }
        }
        "TYPE" => Some(AgentAction::TypeText {
            text: params.to_string(),
        }),
        "KEY_PRESS" => {
            let key_parts: Vec<&str> = params.split('+').collect();
            if key_parts.is_empty() {
                return None;
            }
            let modifiers: Vec<String> = key_parts[..key_parts.len() - 1]
                .iter()
                .map(|s| s.to_string())
                .collect();
            let key = key_parts.last()?.to_string();
            Some(AgentAction::KeyPress { modifiers, key })
        }
        "SCROLL" => {
            let parts: Vec<&str> = params.split_whitespace().collect();
            if parts.len() >= 2 {
                let direction = parts[0].to_string();
                let amount = parts[1].parse().unwrap_or(3);
                Some(AgentAction::Scroll { direction, amount })
            } else {
                None
            }
        }
        "LAUNCH" => Some(AgentAction::Launch {
            target: params.to_string(),
        }),
        "DONE" => Some(AgentAction::Done {
            summary: params.to_string(),
        }),
        "SCREENSHOT" => Some(AgentAction::Screenshot {}),
        _ => None,
    }
}

// ─── Tests ───────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_click_action() {
        let action = parse_action_line("CLICK 500 300").unwrap();
        assert!(matches!(action, AgentAction::Click { x: 500, y: 300 }));
    }

    #[test]
    fn parse_double_click_action() {
        let action = parse_action_line("DOUBLE_CLICK 100 200").unwrap();
        assert!(matches!(
            action,
            AgentAction::DoubleClick { x: 100, y: 200 }
        ));
    }

    #[test]
    fn parse_right_click_action() {
        let action = parse_action_line("RIGHT_CLICK 250 450").unwrap();
        assert!(matches!(action, AgentAction::RightClick { x: 250, y: 450 }));
    }

    #[test]
    fn parse_drag_action() {
        let action = parse_action_line("DRAG 100 200 300 400 500").unwrap();
        assert!(matches!(
            action,
            AgentAction::Drag {
                start_x: 100,
                start_y: 200,
                end_x: 300,
                end_y: 400,
                duration_ms: 500
            }
        ));
    }

    #[test]
    fn parse_drag_default_duration() {
        let action = parse_action_line("DRAG 10 20 30 40").unwrap();
        assert!(matches!(
            action,
            AgentAction::Drag {
                start_x: 10,
                start_y: 20,
                end_x: 30,
                end_y: 40,
                duration_ms: 300
            }
        ));
    }

    #[test]
    fn parse_type_action() {
        let action = parse_action_line("TYPE Hello World").unwrap();
        assert!(matches!(action, AgentAction::TypeText { ref text } if text == "Hello World"));
    }

    #[test]
    fn parse_key_press_with_modifiers() {
        let action = parse_action_line("KEY_PRESS ctrl+c").unwrap();
        assert!(
            matches!(action, AgentAction::KeyPress { ref modifiers, ref key } if modifiers.len() == 1 && key == "c")
        );
    }

    #[test]
    fn parse_key_press_multiple_modifiers() {
        let action = parse_action_line("KEY_PRESS ctrl+shift+s").unwrap();
        assert!(
            matches!(action, AgentAction::KeyPress { ref modifiers, ref key } if modifiers.len() == 2 && key == "s")
        );
    }

    #[test]
    fn parse_scroll_up() {
        let action = parse_action_line("SCROLL up 5").unwrap();
        assert!(
            matches!(action, AgentAction::Scroll { ref direction, amount } if direction == "up" && amount == 5)
        );
    }

    #[test]
    fn parse_scroll_down() {
        let action = parse_action_line("SCROLL down 3").unwrap();
        assert!(
            matches!(action, AgentAction::Scroll { ref direction, amount } if direction == "down" && amount == 3)
        );
    }

    #[test]
    fn parse_launch_action() {
        let action = parse_action_line("LAUNCH notepad.exe").unwrap();
        assert!(matches!(action, AgentAction::Launch { ref target } if target == "notepad.exe"));
    }

    #[test]
    fn parse_done_action() {
        let action = parse_action_line("DONE Task completed successfully").unwrap();
        assert!(
            matches!(action, AgentAction::Done { ref summary } if summary == "Task completed successfully")
        );
    }

    #[test]
    fn parse_screenshot_action() {
        let action = parse_action_line("SCREENSHOT").unwrap();
        assert!(matches!(action, AgentAction::Screenshot {}));
    }

    #[test]
    fn parse_unknown_action_returns_none() {
        assert!(parse_action_line("FLY 100 200").is_none());
    }

    #[test]
    fn parse_empty_line_returns_none() {
        assert!(parse_action_line("").is_none());
        assert!(parse_action_line("   ").is_none());
    }

    #[test]
    fn parse_click_with_whitespace() {
        let action = parse_action_line("  CLICK  500  300  ").unwrap();
        assert!(matches!(action, AgentAction::Click { x: 500, y: 300 }));
    }

    #[test]
    fn parse_case_insensitive_action() {
        let action = parse_action_line("click 100 200").unwrap();
        assert!(matches!(action, AgentAction::Click { x: 100, y: 200 }));
    }

    #[test]
    fn action_serialization_roundtrip() {
        let actions = vec![
            AgentAction::Click { x: 100, y: 200 },
            AgentAction::TypeText {
                text: "Hello".to_string(),
            },
            AgentAction::KeyPress {
                modifiers: vec!["ctrl".to_string()],
                key: "c".to_string(),
            },
            AgentAction::Done {
                summary: "Done".to_string(),
            },
        ];
        for action in actions {
            let json = serde_json::to_string(&action).unwrap();
            let deserialized: AgentAction = serde_json::from_str(&json).unwrap();
            assert_eq!(json, serde_json::to_string(&deserialized).unwrap());
        }
    }

    #[test]
    fn scroll_constants() {
        assert_eq!(SCROLL_UP, "up");
        assert_eq!(SCROLL_DOWN, "down");
    }

    fn request(action: AgentAction) -> (&'static str, Value) {
        to_core_request(&action, (640, 360)).unwrap().unwrap()
    }

    #[test]
    fn clicks_map_to_core_click() {
        assert_eq!(
            request(AgentAction::Click { x: 5, y: 6 }),
            ("click", json!({"x": 5, "y": 6}))
        );
        assert_eq!(
            request(AgentAction::DoubleClick { x: 5, y: 6 }),
            ("click", json!({"x": 5, "y": 6, "click_count": 2}))
        );
        assert_eq!(
            request(AgentAction::RightClick { x: 5, y: 6 }),
            ("click", json!({"x": 5, "y": 6, "button": "right"}))
        );
    }

    #[test]
    fn drag_maps_endpoints() {
        let (method, params) = request(AgentAction::Drag {
            start_x: 1,
            start_y: 2,
            end_x: 3,
            end_y: 4,
            duration_ms: 300,
        });
        assert_eq!(method, "drag");
        assert_eq!(params, json!({"x1": 1, "y1": 2, "x2": 3, "y2": 4}));
    }

    #[test]
    fn typing_keys_and_launch_map_to_core_methods() {
        assert_eq!(
            request(AgentAction::TypeText {
                text: "merhaba".into()
            }),
            ("type_text", json!({"text": "merhaba"}))
        );
        assert_eq!(
            request(AgentAction::KeyPress {
                modifiers: vec!["Ctrl".into(), "shift".into()],
                key: "S".into()
            }),
            ("press_key", json!({"key": "ctrl+shift+s"}))
        );
        assert_eq!(
            request(AgentAction::Launch {
                target: "notepad".into()
            }),
            ("launch_app", json!({"app": "notepad"}))
        );
    }

    #[test]
    fn key_names_follow_pointhand_aliases() {
        assert_eq!(key_chord(&[], "arrow_up"), "up");
        assert_eq!(key_chord(&[], "back"), "backspace");
        assert_eq!(key_chord(&["menu".into()], "f4"), "alt+f4");
        assert_eq!(key_chord(&[], "Enter"), "enter");
    }

    #[test]
    fn scroll_uses_pointer_and_wheel_direction() {
        assert_eq!(
            request(AgentAction::Scroll {
                direction: "up".into(),
                amount: 3
            }),
            ("scroll", json!({"x": 640, "y": 360, "ticks": 3}))
        );
        assert_eq!(
            request(AgentAction::Scroll {
                direction: "down".into(),
                amount: 2
            }),
            ("scroll", json!({"x": 640, "y": 360, "ticks": -2}))
        );
        assert!(to_core_request(
            &AgentAction::Scroll {
                direction: "sideways".into(),
                amount: 1
            },
            (0, 0)
        )
        .is_err());
    }

    #[test]
    fn done_and_screenshot_send_nothing() {
        assert!(to_core_request(
            &AgentAction::Done {
                summary: String::new()
            },
            (0, 0)
        )
        .unwrap()
        .is_none());
        assert!(to_core_request(&AgentAction::Screenshot {}, (0, 0))
            .unwrap()
            .is_none());
    }

    #[test]
    fn refused_pointer_results_become_errors() {
        assert!(check_core_result("click", &json!({"clicked": [1, 2]})).is_ok());
        let refused = json!({"error": "covered by explorer.exe", "screenshot": {}});
        assert_eq!(
            check_core_result("click", &refused).unwrap_err(),
            "covered by explorer.exe"
        );
        assert!(check_core_result("drag", &json!({})).is_err());
        assert!(check_core_result("unknown", &json!({})).is_ok());
    }
}

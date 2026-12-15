// SPDX-License-Identifier: Apache-2.0
//! PointHand core: the native Windows desktop layer shared by the MCP host
//! (`pointhand-computer-use.exe`) and, from phase P2, the desktop app.
//!
//! It owns windows, input, the accessibility tree, screenshots, the idle
//! guard, the allow-list, loopback audio, the overlay and the Escape stop.
//!
//! # Public API
//!
//! - [`Session`]: per-process desktop state (screenshot ids, last window, ...).
//! - [`dispatch`]: run one host-protocol method (`click`, `screenshot`, ...)
//!   with JSON parameters, exactly as the MCP host does.
//! - [`execute`]: [`dispatch`] wrapped in the cross-process input lane and the
//!   idle-guard bookkeeping. In-process callers should use this.
//! - [`InputGuard`] and [`Overlay`]: start once per process and keep alive.
//! - [`capture_screen`] and [`virtual_screen`]: full-resolution, read-only desktop capture.
//! - Stop state: [`is_stopped`], [`request_stop`], [`clear_stop`], [`check_running`],
//!   [`allowed_while_stopped`], plus the named stop event ([`signal_stop`],
//!   [`watch_stop_event`]).
//!
//! Everything else is `pub(crate)` and may change without notice.

mod audio;
mod desktop;
mod guard;
mod keys;
mod motion;
mod overlay;
mod timing;
mod window_capture;

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

pub use desktop::Session;
pub use guard::{InputGuard, InputLock};
pub use overlay::Overlay;

static STOPPED: AtomicBool = AtomicBool::new(false);

/// Error text returned for every refused request after a stop.
pub const STOPPED_MESSAGE: &str =
    "stopped by Escape or emergency stop; restart PointHand to resume.";

/// Fails once Escape, `emergency_stop` or the stop event fired, and while the
/// idle guard refuses a new action.
pub fn check_running() -> Result<(), String> {
    if STOPPED.load(Ordering::Relaxed) {
        Err(STOPPED_MESSAGE.into())
    } else {
        guard::check_action()
    }
}

/// True once the process has been stopped. A stop lasts until restart.
pub fn is_stopped() -> bool {
    STOPPED.load(Ordering::Relaxed)
}

/// Stop this process: every later action is refused until restart.
pub fn request_stop() {
    STOPPED.store(true, Ordering::Relaxed);
}

/// Resume after a stop.
///
/// Only for in-process callers that start a new, user-initiated run (the
/// desktop app's `/do`). The MCP host never calls this, so there a stop lasts
/// until restart.
pub fn clear_stop() {
    STOPPED.store(false, Ordering::Relaxed);
}

/// Pixels of the visible desktop, captured at full resolution.
#[derive(Clone, Debug)]
pub struct ScreenImage {
    /// Virtual-screen x of the left edge.
    pub left: i32,
    /// Virtual-screen y of the top edge.
    pub top: i32,
    pub width: u32,
    pub height: u32,
    /// Row-major RGBA8, `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

/// Virtual-screen bounds of all monitors: `(left, top, width, height)`.
pub fn virtual_screen() -> (i32, i32, i32, i32) {
    desktop::virtual_screen()
}

/// Capture the visible desktop composite inside `[left, top, right, bottom)`
/// (virtual-screen pixels) at full resolution.
///
/// Read-only (risk class R0): sends no input and ignores the stop flag, but
/// refuses on the locked or secure desktop. Windows that opted out of capture
/// (such as PointHand's overlay) are not in the image.
pub fn capture_screen(left: i32, top: i32, right: i32, bottom: i32) -> Result<ScreenImage, String> {
    if right <= left || bottom <= top {
        return Err("capture region is empty".into());
    }
    let rect = uiautomation::types::Rect::new(left, top, right, bottom);
    let (width, height, rgba) = desktop::capture_rgba(rect)?;
    if rgba.len() != width as usize * height as usize * 4 {
        return Err("capture returned an unexpected pixel buffer".into());
    }
    Ok(ScreenImage {
        left,
        top,
        width,
        height,
        rgba,
    })
}

/// Send a key chord immediately on behalf of a command the user just
/// invoked in the desktop app (for example Ctrl+C to quote the selection).
///
/// Takes the cross-process input lane, so it never interleaves with an agent
/// or MCP action, and refuses an elevated foreground window. It skips the
/// idle wait, the allow-list and the stop flag because the user is the actor.
pub fn send_user_chord(chord: &str) -> Result<(), String> {
    let _lane = InputLock::for_request("press_key", &Value::Null)?;
    desktop::send_user_chord(chord)
}

/// Methods that still answer after a stop (status, shutdown, ending a recording).
pub fn allowed_while_stopped(method: &str) -> bool {
    matches!(
        method,
        "close"
            | "ping"
            | "overlay_status"
            | "guard_status"
            | "get_system_info"
            | "stop_audio_recording"
    )
}

pub(crate) fn cancellable_wait(duration: Duration) -> Result<(), String> {
    let deadline = std::time::Instant::now() + duration;
    loop {
        check_running()?;
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return Ok(());
        }
        overlay::touch();
        thread::sleep(remaining.min(Duration::from_millis(20)));
    }
}

/// Run one request under the cross-process input lane, then end the action
/// for the idle guard. This is what the host does for every request.
pub fn execute(session: &mut Session, method: &str, params: &Value) -> Result<Value, String> {
    let outcome = (|| {
        let _input_lane = InputLock::for_request(method, params)?;
        dispatch(session, method, params)
    })();
    guard::end_action();
    outcome
}

/// Discard an unfinished loopback recording (call on shutdown).
pub fn discard_audio() {
    audio::discard();
}

/// Run one host-protocol method. `params` may be `Value::Null`.
pub fn dispatch(session: &mut Session, method: &str, params: &Value) -> Result<Value, String> {
    match method {
        "ping" => Ok(json!({
            "name": "pointhand-computer-use",
            "version": env!("CARGO_PKG_VERSION"),
            "engine": "rust",
            "overlay": "rust",
        })),
        "overlay_status" => Ok(overlay::status()),
        "guard_status" => Ok(guard::status()),
        "get_system_info" => desktop::system_info(),
        "list_windows" => {
            session.list_windows(params.get("query").and_then(|v| v.as_str()).unwrap_or(""))
        }
        "list_apps" => session.list_apps(
            params.get("query").and_then(|v| v.as_str()).unwrap_or(""),
            params
                .get("include_start_menu")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        ),
        "get_window" => session.get_window(number(params, "window_id")?),
        "activate_window" => session.activate(number(params, "window_id")?),
        "get_window_state" => session.window_state(
            number(params, "window_id")?,
            params
                .get("include_screenshot")
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
            params
                .get("include_text")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            params.get("scale").and_then(|v| v.as_f64()).unwrap_or(0.5) as f32,
            desktop::wants_background(params),
        ),
        "screenshot" => session.screenshot(params),
        "click" => session.click(params),
        "move" => session.move_to(params),
        "drag" => session.drag(params),
        "draw" => session.draw(params),
        "draw_strokes" => session.draw_strokes(params),
        "scroll" => session.scroll(params),
        "type_text" => session.type_text(params),
        "press_key" => session.press_key(params),
        "set_value" => session.set_value(params),
        "perform_secondary_action" => session.secondary(params),
        "find_elements" => session.find_elements(params),
        "get_element" => session.get_element(params),
        "wait_for" => session.wait_for(params),
        "set_window_state" => session.set_window_state(params),
        "move_window" => session.move_window(params),
        "close_window" => session.close_window(params),
        "paste" => session.paste(params),
        "clipboard_read" => session.clipboard_read(),
        "clipboard_write" => session.clipboard_write(
            params
                .get("text")
                .and_then(|v| v.as_str())
                .ok_or("missing text")?,
        ),
        "launch_app" => session.launch(params.get("app").and_then(|v| v.as_str()).unwrap_or("")),
        "start_audio_recording" => audio::start(params),
        "stop_audio_recording" => audio::stop(),
        "batch" => session.batch(
            params.get("actions").cloned().unwrap_or(Value::Null),
            params.get("background").and_then(|v| v.as_bool()),
        ),
        "close" => Ok(json!({"bye": true})),
        other => Err(format!("unknown method {other}")),
    }
}

fn number(params: &Value, key: &str) -> Result<i64, String> {
    params
        .get(key)
        .and_then(|value| value.as_i64())
        .ok_or_else(|| format!("missing {key}"))
}

/// Block until the process `pid` exits (or cannot be opened).
pub fn wait_for_process_exit(pid: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, false, pid);
        let Ok(handle) = handle else { return };
        let _ = WaitForSingleObject(handle, u32::MAX);
        let _ = CloseHandle(handle);
    }
}

fn stop_event_name(pid: u32) -> Vec<u16> {
    format!("Local\\PointHand.Stop.{pid}")
        .encode_utf16()
        .chain(Some(0))
        .collect()
}
/// Ask the PointHand process `pid` to stop (used by `--stop-pid`).
pub fn signal_stop(pid: u32) -> Result<(), String> {
    use windows::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};
    let name = stop_event_name(pid);
    unsafe {
        let handle = OpenEventW(
            EVENT_MODIFY_STATE,
            false,
            windows::core::PCWSTR(name.as_ptr()),
        )
        .map_err(|e| e.to_string())?;
        let result = SetEvent(handle).map_err(|e| e.to_string());
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        result
    }
}
/// Block on this process's named stop event, then stop. Run on its own thread.
pub fn watch_stop_event() {
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
    let name = stop_event_name(std::process::id());
    unsafe {
        let handle = match CreateEventW(None, true, false, windows::core::PCWSTR(name.as_ptr())) {
            Ok(handle) => handle,
            Err(error) => {
                eprintln!("PointHand cancellation event unavailable: {error}");
                return;
            }
        };
        let _ = WaitForSingleObject(handle, INFINITE);
        STOPPED.store(true, Ordering::Relaxed);
        let _ = windows::Win32::Foundation::CloseHandle(handle);
    }
}

#[cfg(test)]
mod api_tests {
    use super::*;

    #[test]
    fn only_status_and_shutdown_methods_answer_after_a_stop() {
        for method in [
            "close",
            "ping",
            "overlay_status",
            "guard_status",
            "get_system_info",
            "stop_audio_recording",
        ] {
            assert!(allowed_while_stopped(method), "{method}");
        }
        for method in ["click", "type_text", "batch", "launch_app", "screenshot"] {
            assert!(!allowed_while_stopped(method), "{method}");
        }
    }

    #[test]
    fn stop_event_name_is_per_process_and_nul_terminated() {
        let name = stop_event_name(42);
        assert_eq!(name.last(), Some(&0));
        assert_eq!(
            String::from_utf16(&name[..name.len() - 1]).unwrap(),
            "Local\\PointHand.Stop.42"
        );
    }
}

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

pub mod annotations;
mod audio;
pub mod control;
mod desktop;
mod guard;
mod keys;
mod motion;
mod overlay;
mod system;
mod system_text;
mod timing;
mod window_capture;

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

pub use desktop::{set_background_default, Session};
pub use guard::{InputGuard, InputLock};
pub use motion::{set_speed as set_motion_speed, MotionSpeed};
pub use overlay::Overlay;

/// Keeps the overlay frame lit for another moment, as if PointHand had just acted.
pub fn overlay_keep_alive() {
    overlay::touch();
}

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
    if let Ok(mut store) = annotations::STORE.lock() {
        store.clear(None);
    }
}

/// Resume after a stop.
///
/// Only for in-process callers that start a new, user-initiated run (the
/// desktop app's `/do`). The MCP host never calls this, so there a stop lasts
/// until restart.
pub fn clear_stop() {
    STOPPED.store(false, Ordering::Relaxed);
}

/// Milliseconds since the last physical (not injected) mouse or keyboard event.
pub fn physical_idle_ms() -> u64 {
    guard::idle_ms()
}

/// Id of the status label drawn by [`set_notice`].
pub const NOTICE_ID: &str = "ph-notice";

/// Show a short amber status label at the top centre of the main screen
/// (for example "Paused · you have control"), or remove it with `None`.
/// The overlay draws it like an annotation; a stop clears it.
pub fn set_notice(text: Option<&str>) {
    let Ok(mut store) = annotations::STORE.lock() else {
        return;
    };
    match text {
        None => {
            store.clear(Some(&[NOTICE_ID.to_string()]));
        }
        Some(text) => {
            use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN};
            let width = unsafe { GetSystemMetrics(SM_CXSCREEN) };
            let spec = notice_spec(text, width);
            let now = std::time::Instant::now();
            if let Ok(a) = annotations::parse(&spec, annotations::Space::SCREEN, None, now) {
                let _ = store.upsert(a);
            }
        }
    }
}

fn notice_spec(text: &str, screen_width: i32) -> Value {
    let (w, _) = annotations::bubble_size(text, 18);
    json!({
        "id": NOTICE_ID,
        "kind": "text",
        "text": text,
        "x": ((screen_width as f32 - w) / 2.0).max(0.0),
        "y": 24,
        "font_size": 18,
        "background": "#F5B300",
        "text_color": "#1F1400",
        "color": "#8A5A00",
        "z": 100
    })
}

const SHARED_STOP_EVENT: &str = r"Local\PointHand.StopAll";

fn shared_stop_name() -> Vec<u16> {
    SHARED_STOP_EVENT.encode_utf16().chain(Some(0)).collect()
}

/// Stop this process and every other PointHand process in this session
/// (the app and any MCP host), as the Stop button and double Escape do.
pub fn broadcast_stop() {
    use windows::Win32::System::Threading::{CreateEventW, ResetEvent, SetEvent};
    request_stop();
    let name = shared_stop_name();
    unsafe {
        let Ok(handle) = CreateEventW(None, true, false, windows::core::PCWSTR(name.as_ptr()))
        else {
            return;
        };
        let _ = SetEvent(handle);
        let raw = handle.0 as usize;
        // Waiting processes have woken once the event is set; reset it so a
        // later run in the app is not stopped again.
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            let handle = windows::Win32::Foundation::HANDLE(raw as *mut _);
            let _ = ResetEvent(handle);
            let _ = windows::Win32::Foundation::CloseHandle(handle);
        });
    }
}

/// Like [`broadcast_stop`], for a short-lived process (the MCP
/// emergency_stop helper): sets the shared event, waits until listeners have
/// woken, then resets it before returning, so nothing stays stopped by a
/// leftover signal.
pub fn broadcast_stop_and_wait() -> Result<(), String> {
    use windows::Win32::System::Threading::{CreateEventW, ResetEvent, SetEvent};
    let name = shared_stop_name();
    unsafe {
        let handle = CreateEventW(None, true, false, windows::core::PCWSTR(name.as_ptr()))
            .map_err(|e| e.to_string())?;
        let set = SetEvent(handle).map_err(|e| e.to_string());
        thread::sleep(Duration::from_millis(300));
        let _ = ResetEvent(handle);
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        set
    }
}

/// Stop whenever another PointHand process broadcasts a stop. Runs forever
/// on its own thread (the app; the MCP host uses [`watch_stop_event`]).
pub fn watch_shared_stop() {
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
    let name = shared_stop_name();
    let handle =
        match unsafe { CreateEventW(None, true, false, windows::core::PCWSTR(name.as_ptr())) } {
            Ok(handle) => handle,
            Err(error) => {
                eprintln!("PointHand shared stop event unavailable: {error}");
                return;
            }
        };
    loop {
        if unsafe { WaitForSingleObject(handle, INFINITE) } != WAIT_OBJECT_0 {
            return;
        }
        request_stop();
        // Wait for the reset before listening again.
        while unsafe { WaitForSingleObject(handle, 0) } == WAIT_OBJECT_0 {
            thread::sleep(Duration::from_millis(50));
        }
    }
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

/// Title prefix of PointHand's own confirmation dialogs (MCP run_command).
/// PointHand never sends input to a window whose title starts with it, so an
/// agent cannot answer its own confirmation.
pub const CONFIRM_TITLE_PREFIX: &str = "PointHand: confirm command";

/// True for a window title that belongs to a PointHand confirmation dialog.
pub fn is_confirmation_title(title: &str) -> bool {
    title.starts_with(CONFIRM_TITLE_PREFIX)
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
            | "clear_annotations"
    )
}

fn rect4(v: Option<&Value>) -> Option<(f32, f32, f32, f32)> {
    let a = v?.as_array()?;
    let n = |i: usize| a.get(i).and_then(Value::as_f64).map(|f| f as f32);
    Some((n(0)?, n(1)?, n(2)?, n(3)?))
}

/// `annotate`: create or update annotations. Shows only; sends no input.
fn annotate(session: &mut Session, params: &Value) -> Result<Value, String> {
    let list: Vec<Value> = match params.get("annotations") {
        Some(Value::Array(a)) => a.clone(),
        Some(_) => return Err("annotations must be a list".into()),
        None => vec![params.clone()],
    };
    if list.is_empty() {
        return Err("annotations is empty".into());
    }
    let now = std::time::Instant::now();
    let mut built = Vec::with_capacity(list.len());
    for item in &list {
        let window_id = item
            .get("window_id")
            .or_else(|| params.get("window_id"))
            .and_then(Value::as_i64);
        let element_rect = match (window_id, item.get("element_index").and_then(Value::as_u64)) {
            (Some(w), Some(i)) => {
                let e = session.get_element(&json!({ "window_id": w, "element_index": i }))?;
                Some(rect4(e.get("rect")).ok_or("that element has no rectangle on screen")?)
            }
            (None, Some(_)) => return Err("element_index needs window_id".into()),
            _ => None,
        };
        let space = match (
            window_id,
            item.get("coordinate_space").and_then(Value::as_str),
        ) {
            (Some(w), Some("window")) => {
                let info = session.get_window(w)?;
                let r = rect4(info.get("rect")).ok_or("the window has no rectangle")?;
                annotations::Space {
                    origin: (r.0, r.1),
                    scale: item.get("scale").and_then(Value::as_f64).unwrap_or(1.0) as f32,
                }
            }
            (None, Some("window")) => return Err("coordinate_space window needs window_id".into()),
            _ => annotations::Space::SCREEN,
        };
        built.push(annotations::parse(item, space, element_rect, now)?);
    }
    let mut store = annotations::STORE
        .lock()
        .map_err(|_| "annotation store unavailable".to_string())?;
    let ids = built
        .into_iter()
        .map(|a| store.upsert(a))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({ "ids": ids, "count": store.len(), "overlay_ready": overlay::status()["ready"] }))
}

/// `clear_annotations`: remove the given ids, or all of them.
fn clear_annotations(params: &Value) -> Result<Value, String> {
    let ids: Option<Vec<String>> = params.get("ids").and_then(Value::as_array).map(|a| {
        a.iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    });
    let mut store = annotations::STORE
        .lock()
        .map_err(|_| "annotation store unavailable".to_string())?;
    let cleared = store.clear(ids.as_deref());
    Ok(json!({ "cleared": cleared, "remaining": store.len() }))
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
        "quick_items" => session.quick_items(params),
        "read_text" => session.read_text(params),
        "quick_click" => session.quick_click(params),
        "get_element" => session.get_element(params),
        "annotate" => annotate(session, params),
        "fs_list" => system::fs_list(params),
        "fs_stat" => system::fs_stat(params),
        "fs_read" => system::fs_read(params),
        "fs_search" => system::fs_search(params),
        "fs_write" => system::fs_write(params, false),
        "fs_append" => system::fs_write(params, true),
        "fs_mkdir" => system::fs_mkdir(params),
        "fs_copy" => system::fs_copy_move(params, false),
        "fs_move" => system::fs_copy_move(params, true),
        "fs_delete" => system::fs_delete(params),
        "process_list" => system::process_list(params),
        "process_stop" => system::process_stop(params),
        "open_path" => system::open_path(params),
        "open_url" => system::open_url(params),
        "registry_read" => system::registry_read(params),
        "env_read" => system::env_read(params),
        "system_info" => system::system_info(),
        "clear_annotations" => clear_annotations(params),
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
    use windows::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects, INFINITE};
    let name = stop_event_name(std::process::id());
    let shared = shared_stop_name();
    unsafe {
        let handle = match CreateEventW(None, true, false, windows::core::PCWSTR(name.as_ptr())) {
            Ok(handle) => handle,
            Err(error) => {
                eprintln!("PointHand cancellation event unavailable: {error}");
                return;
            }
        };
        // A stop broadcast by the app (or another host) stops this host too.
        match CreateEventW(None, true, false, windows::core::PCWSTR(shared.as_ptr())) {
            Ok(all) => {
                let _ = WaitForMultipleObjects(&[handle, all], false, INFINITE);
                let _ = windows::Win32::Foundation::CloseHandle(all);
            }
            Err(_) => {
                let _ = WaitForMultipleObjects(&[handle], false, INFINITE);
            }
        }
        STOPPED.store(true, Ordering::Relaxed);
        // A stop also clears everything PointHand drew on the screen.
        if let Ok(mut store) = annotations::STORE.lock() {
            store.clear(None);
        }
        let _ = windows::Win32::Foundation::CloseHandle(handle);
    }
}

#[cfg(test)]
mod api_tests {
    use super::*;

    #[test]
    fn confirmation_titles_are_recognised() {
        assert!(is_confirmation_title("PointHand: confirm command #12-1"));
        assert!(!is_confirmation_title("Untitled - Notepad"));
        assert!(!is_confirmation_title("PointHand"));
    }

    #[test]
    fn only_status_and_shutdown_methods_answer_after_a_stop() {
        for method in [
            "close",
            "ping",
            "overlay_status",
            "guard_status",
            "get_system_info",
            "stop_audio_recording",
            "clear_annotations",
        ] {
            assert!(allowed_while_stopped(method), "{method}");
        }
        assert!(!allowed_while_stopped("annotate"));
        for method in ["click", "type_text", "batch", "launch_app", "screenshot"] {
            assert!(!allowed_while_stopped(method), "{method}");
        }
    }

    #[test]
    fn shared_stop_event_is_session_wide() {
        let name = shared_stop_name();
        assert_eq!(name.last(), Some(&0));
        assert_eq!(
            String::from_utf16(&name[..name.len() - 1]).unwrap(),
            r"Local\PointHand.StopAll"
        );
    }

    #[test]
    fn notice_is_centred_text_on_top() {
        let spec = notice_spec("Paused · you have control", 1920);
        assert_eq!(spec["id"], NOTICE_ID);
        let a = annotations::parse(
            &spec,
            annotations::Space::SCREEN,
            None,
            std::time::Instant::now(),
        )
        .unwrap();
        assert_eq!(a.kind, annotations::Kind::Text);
        let mid = a.rect.0 + a.rect.2 / 2.0;
        assert!((mid - 960.0).abs() < 2.0, "{mid}");
        assert!(a.z > 50);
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

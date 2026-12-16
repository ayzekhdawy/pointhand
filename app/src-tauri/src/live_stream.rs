// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Live screen stream while tasks run (Settings → Agent → Live screen).
//!
//! Off by default. When on, the monitor under the foreground window is
//! sampled a few times a second and a frame is kept only when the screen
//! changed, right after an action, or as a slow heartbeat. Frames and UI
//! summaries stay in memory (the last 20 frames); nothing goes to disk unless
//! debug recording is on, which also shows a red dot in the minibar.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use pointhand_agent::observe::parse_tree;
use pointhand_stream::encode::long_edge_setting;
use pointhand_stream::metrics::MetricsSnapshot;
use pointhand_stream::summary::{UiElement, UiSnapshot};
use pointhand_stream::{Captured, Config, Rect, Source, StreamHandle};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::Emitter;

/// Frontend event when the settings change.
pub const STREAM_EVENT: &str = "pointhand://live-stream";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamSettings {
    pub enabled: bool,
    pub long_edge: u32,
    pub debug_recording: bool,
}

impl StreamSettings {
    pub const OFF: Self = Self {
        enabled: false,
        long_edge: pointhand_stream::encode::DEFAULT_LONG_EDGE,
        debug_recording: false,
    };

    /// From the saved settings; anything but "true" is off.
    pub fn from_config(
        enabled: Option<String>,
        long_edge: Option<String>,
        debug: Option<String>,
    ) -> Self {
        let on = |v: Option<String>| v.as_deref().map(str::trim) == Some("true");
        Self {
            enabled: on(enabled),
            long_edge: long_edge_setting(long_edge.as_deref()),
            debug_recording: on(debug),
        }
    }

    fn config(&self, debug_dir: Option<PathBuf>) -> Config {
        Config {
            long_edge: self.long_edge,
            debug_dir: if self.debug_recording {
                debug_dir
            } else {
                None
            },
            ..Config::default()
        }
    }
}

static SETTINGS: Mutex<StreamSettings> = Mutex::new(StreamSettings::OFF);
static DEBUG_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
static STREAM: Mutex<Option<StreamHandle>> = Mutex::new(None);
static ACTIONS: AtomicU64 = AtomicU64::new(0);

/// Applies new settings; a running stream restarts on the next tick.
pub fn configure(settings: StreamSettings, debug_dir: Option<PathBuf>) {
    if let Some(dir) = debug_dir {
        *DEBUG_DIR.lock().unwrap() = Some(dir);
    }
    let changed = {
        let mut s = SETTINGS.lock().unwrap();
        let changed = *s != settings;
        *s = settings;
        changed
    };
    if changed {
        stop();
    }
}

pub fn settings() -> StreamSettings {
    SETTINGS.lock().unwrap().clone()
}

/// What the control loop should do with the stream.
#[derive(Debug, PartialEq, Eq)]
pub enum Tick {
    Start,
    Stop,
    Keep,
}

pub fn decide(enabled: bool, tasks_running: bool, streaming: bool) -> Tick {
    match (enabled && tasks_running, streaming) {
        (true, false) => Tick::Start,
        (false, true) => Tick::Stop,
        _ => Tick::Keep,
    }
}

/// Called by the task control loop (every 100 ms).
pub fn tick(tasks_running: bool) {
    let enabled = SETTINGS.lock().unwrap().enabled;
    let streaming = STREAM
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(StreamHandle::is_running);
    match decide(enabled, tasks_running, streaming) {
        Tick::Start => start(),
        Tick::Stop => stop(),
        Tick::Keep => {}
    }
}

fn start() {
    let cfg = settings().config(DEBUG_DIR.lock().unwrap().clone());
    let (handle, mut rx) = StreamHandle::start(ScreenSource, cfg);
    // Frames go to the realtime voice session when one is on (the sidecar
    // drops frames above the provider's rate); everything else stays in the
    // in-memory ring. Draining keeps the stream from counting drops.
    let _ = std::thread::Builder::new()
        .name("pointhand-stream-drain".into())
        .spawn(move || {
            while let Some(event) = rx.blocking_recv() {
                if let pointhand_stream::PerceptionEvent::Frame {
                    jpeg,
                    width,
                    height,
                    ..
                } = &event
                {
                    crate::voice::forward_frame(jpeg, *width, *height);
                }
            }
        });
    *STREAM.lock().unwrap() = Some(handle);
}

pub fn stop() {
    let handle = STREAM.lock().unwrap().take();
    if let Some(h) = handle {
        h.stop();
    }
}

/// An input action ran: the stream takes its after-action frames.
pub fn mark_action() {
    if let Some(h) = STREAM.lock().unwrap().as_ref() {
        h.mark_action(ACTIONS.fetch_add(1, Ordering::Relaxed) + 1);
    }
}

pub fn metrics() -> Option<MetricsSnapshot> {
    STREAM.lock().unwrap().as_ref().map(StreamHandle::metrics)
}

#[derive(Serialize)]
pub struct StreamStatus {
    pub settings: StreamSettings,
    pub running: bool,
    pub metrics: Option<MetricsSnapshot>,
}

#[tauri::command]
pub fn get_live_stream() -> StreamStatus {
    let metrics = metrics();
    StreamStatus {
        settings: settings(),
        running: metrics.is_some(),
        metrics,
    }
}

/// Applies settings the frontend already saved with set_setting.
#[tauri::command]
pub fn set_live_stream(app: tauri::AppHandle, settings: StreamSettings) -> StreamSettings {
    let settings = StreamSettings {
        long_edge: long_edge_setting(Some(&settings.long_edge.to_string())),
        ..settings
    };
    configure(settings.clone(), None);
    let _ = app.emit(STREAM_EVENT, &settings);
    settings
}

// ─── Screen source ──────────────────────────────────────────────────────────

/// Side of the square ignored around the pointer.
const CURSOR_BOX: i32 = 48;

/// The pointer's box in frame pixels.
pub fn cursor_mask(cursor: (i32, i32), region: Rect) -> Rect {
    Rect::new(
        cursor.0 - region.x - CURSOR_BOX / 4,
        cursor.1 - region.y - CURSOR_BOX / 4,
        CURSOR_BOX,
        CURSOR_BOX,
    )
}

/// Agent element list → stream UI elements (password values dropped here
/// already; the summary hides them again).
pub fn ui_snapshot(title: &str, process: &str, tree: &str) -> UiSnapshot {
    let table = parse_tree(tree, 0);
    UiSnapshot {
        title: title.to_string(),
        process: process.to_string(),
        focused: None,
        elements: table
            .elements
            .into_iter()
            .map(|e| UiElement {
                index: e.index,
                role: e.role,
                name: e.name,
                value: if e.is_password { None } else { e.value },
                is_password: e.is_password,
            })
            .collect(),
    }
}

struct ScreenSource;

fn monitor_under_foreground() -> Option<Rect> {
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    // SAFETY: plain Win32 queries with a correctly sized MONITORINFO.
    unsafe {
        let hwnd = GetForegroundWindow();
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut info).as_bool() {
            return None;
        }
        let r = info.rcMonitor;
        (r.right > r.left && r.bottom > r.top)
            .then(|| Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
}

fn cursor_pos() -> Option<(i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT::default();
    // SAFETY: writes one POINT.
    unsafe { GetCursorPos(&mut p) }.ok().map(|_| (p.x, p.y))
}

impl Source for ScreenSource {
    fn grab(&mut self) -> Result<Captured, String> {
        let region = monitor_under_foreground().unwrap_or_else(|| {
            let (x, y, w, h) = pointhand_core::virtual_screen();
            Rect::new(x, y, w, h)
        });
        let img = pointhand_core::capture_screen(
            region.x,
            region.y,
            region.x + region.w,
            region.y + region.h,
        )?;
        let masks = cursor_pos()
            .map(|c| vec![cursor_mask(c, region)])
            .unwrap_or_default();
        Ok(Captured {
            rgba: img.rgba,
            width: img.width,
            height: img.height,
            region,
            masks,
        })
    }

    fn ui(&mut self) -> Option<UiSnapshot> {
        let list = crate::pointhand_bridge::call("list_windows", json!({})).ok()?;
        let win = crate::tasks::foreground(&list)?;
        let id = win.get("id").and_then(Value::as_i64)?;
        let state = crate::pointhand_bridge::call(
            "get_window_state",
            json!({ "window_id": id, "include_screenshot": false, "include_text": true }),
        )
        .ok()?;
        let w = state.get("window").unwrap_or(win);
        let field = |k: &str| w.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        Some(ui_snapshot(
            &field("title"),
            &field("app"),
            &crate::tasks::tree_text(&state),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_unless_turned_on() {
        assert_eq!(
            StreamSettings::from_config(None, None, None),
            StreamSettings::OFF
        );
        let s = StreamSettings::from_config(
            Some("true".into()),
            Some("768".into()),
            Some(" true ".into()),
        );
        assert!(s.enabled && s.debug_recording);
        assert_eq!(s.long_edge, 768);
        assert_eq!(
            StreamSettings::from_config(Some("yes".into()), Some("5".into()), None).long_edge,
            1280
        );
    }

    #[test]
    fn debug_dir_only_with_debug_recording() {
        let dir = Some(PathBuf::from("C:/x"));
        let on = StreamSettings {
            enabled: true,
            long_edge: 1024,
            debug_recording: false,
        };
        assert!(on.config(dir.clone()).debug_dir.is_none());
        assert_eq!(on.config(dir.clone()).long_edge, 1024);
        let rec = StreamSettings {
            debug_recording: true,
            ..on
        };
        assert_eq!(rec.config(dir.clone()).debug_dir, dir);
    }

    #[test]
    fn streams_only_while_tasks_run_and_it_is_on() {
        assert_eq!(decide(true, true, false), Tick::Start);
        assert_eq!(decide(true, true, true), Tick::Keep);
        assert_eq!(decide(true, false, true), Tick::Stop);
        assert_eq!(decide(false, true, true), Tick::Stop);
        assert_eq!(decide(false, true, false), Tick::Keep);
    }

    #[test]
    fn cursor_box_is_in_frame_pixels() {
        let m = cursor_mask((2000, 300), Rect::new(1920, 0, 1920, 1080));
        assert_eq!((m.x, m.y, m.w, m.h), (68, 288, 48, 48));
    }

    #[test]
    fn password_values_never_reach_the_summary() {
        let tree = "[1] edit \"Password\" value=\"hunter2\" password\n[2] button \"Sign in\"";
        let snap = ui_snapshot("Login", "app.exe", tree);
        let text = pointhand_stream::summary::summarize(&snap);
        assert!(!text.contains("hunter2"), "{text}");
    }
}

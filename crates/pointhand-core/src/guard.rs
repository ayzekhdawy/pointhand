// SPDX-License-Identifier: Apache-2.0
//! Physical-input activity only: no key text, button history, or coordinates are logged.
use crate::control::{self, Decision, UserInput};
use serde_json::{json, Value};
use std::cell::Cell;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc, Arc,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HANDLE, HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::SystemInformation::{GetTickCount, GetTickCount64};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::*;

/// A whole batch owns the desktop input lane. Different MCP processes cannot
/// interleave mouse-down/key-down sequences. The OS releases abandoned leases.
pub struct InputLock(HANDLE);
impl InputLock {
    pub fn for_request(method: &str, params: &Value) -> Result<Option<Self>, String> {
        let input = match method {
            "list_apps"
            | "list_windows"
            | "get_window"
            | "get_system_info"
            | "screenshot"
            | "clipboard_read"
            | "overlay_status"
            | "guard_status"
            | "find_elements"
            | "quick_items"
            | "read_text"
            | "get_element"
            | "wait_for"
            | "ping"
            | "close"
            | "start_audio_recording"
            | "stop_audio_recording"
            | "annotate"
            | "clear_annotations"
            // Native system tools never send mouse or keyboard input.
            | "fs_list"
            | "fs_stat"
            | "fs_read"
            | "fs_search"
            | "fs_write"
            | "fs_append"
            | "fs_mkdir"
            | "fs_copy"
            | "fs_move"
            | "fs_delete"
            | "process_list"
            | "process_stop"
            | "open_path"
            | "open_url"
            | "registry_read"
            | "env_read"
            | "system_info" => false,
            "get_window_state" => params
                .get("include_screenshot")
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
            _ => true,
        };
        if !input {
            return Ok(None);
        }
        unsafe {
            let handle = CreateMutexW(None, false, windows::core::w!("Local\\PointHand.Input"))
                .map_err(|e| e.to_string())?;
            let result = WaitForSingleObject(handle, 5000);
            if result != WAIT_OBJECT_0 && result != WAIT_ABANDONED {
                let _ = windows::Win32::Foundation::CloseHandle(handle);
                return Err(
                    "input_busy: another PointHand process owns the desktop input lane".into(),
                );
            }
            Ok(Some(Self(handle)))
        }
    }
}
impl Drop for InputLock {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

static READY: AtomicBool = AtomicBool::new(false);
static LAST_PHYSICAL: AtomicU64 = AtomicU64::new(0);
static EPOCH: AtomicU64 = AtomicU64::new(0);
thread_local! {static ACTION_EPOCH:Cell<Option<u64>>=const {Cell::new(None)};}
thread_local! {static ACTION_TAKEOVERS:Cell<Option<u64>>=const {Cell::new(None)};}
static ESCAPE_HELD: AtomicBool = AtomicBool::new(false);
thread_local! {static NEXT_DESKTOP_CHECK:Cell<Option<Instant>>=const {Cell::new(None)};}
pub fn status() -> Value {
    let stop_mode = match control::stop_mode() {
        control::StopMode::Single => "single",
        control::StopMode::Double => "double",
    };
    json!({"ready":READY.load(Ordering::Acquire),"stopped":crate::STOPPED.load(Ordering::Acquire),"physical_idle_ms":idle_ms(),"physical_events":EPOCH.load(Ordering::Relaxed),"desktop_available":desktop_available().is_ok(),"desktop_check_interval_ms":50,"logs_input_content":false,"stop_mode":stop_mode,"takeover":control::takeover_enabled(),"takeovers":control::takeovers()})
}
pub fn idle_ms() -> u64 {
    unsafe { GetTickCount64().saturating_sub(LAST_PHYSICAL.load(Ordering::Relaxed)) }
}
pub fn begin_action() {
    if ACTION_TAKEOVERS.with(Cell::get).is_none() {
        ACTION_TAKEOVERS.with(|slot| slot.set(Some(control::takeovers())));
        control::action_started();
    }
    ACTION_EPOCH.with(|slot| slot.set(Some(EPOCH.load(Ordering::Acquire))));
    NEXT_DESKTOP_CHECK.with(|slot| slot.set(None));
}
pub fn end_action() {
    if ACTION_TAKEOVERS.with(|slot| slot.take()).is_some() {
        control::action_ended();
    }
    ACTION_EPOCH.with(|slot| slot.set(None));
    NEXT_DESKTOP_CHECK.with(|slot| slot.set(None));
}
pub fn check_action() -> Result<(), String> {
    if ACTION_EPOCH.with(Cell::get).is_none() {
        return Ok(());
    }
    // Mouse movement, clicks, and keys other than Escape update the idle clock
    // only. They must not abandon a stroke that has already started.
    check_monitor(READY.load(Ordering::Acquire))?;
    // Takeover (app mode, or POINTHAND_TAKEOVER=1): the user's own input
    // ends this action at the next step; held input is released on error.
    check_takeover(ACTION_TAKEOVERS.with(Cell::get), control::takeovers())?;
    NEXT_DESKTOP_CHECK.with(|slot| {
        let now = Instant::now();
        if slot.get().is_none_or(|next| now >= next) {
            desktop_available()?;
            slot.set(Some(now + Duration::from_millis(50)));
        }
        Ok(())
    })
}
fn check_takeover(at_start: Option<u64>, now: u64) -> Result<(), String> {
    match at_start {
        Some(start) if start != now => Err(
            "user_takeover: you used the mouse or keyboard, so PointHand paused and released its input"
                .into(),
        ),
        _ => Ok(()),
    }
}
fn check_monitor(ready: bool) -> Result<(), String> {
    if !ready {
        return Err(
            "input_guard_unavailable: physical-input monitoring stopped during this action".into(),
        );
    }
    Ok(())
}

/// Escape is the only physical input that cancels work already in progress.
fn cancels_started_work(keyboard: bool, virtual_key: u32) -> bool {
    keyboard && virtual_key == VK_ESCAPE.0 as u32
}
pub fn prepare() -> Result<(), String> {
    if !READY.load(Ordering::Acquire) {
        return Err("input_guard_unavailable: physical-input monitoring is not ready".into());
    }
    desktop_available()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while idle_ms() < 400 {
        crate::check_running()?;
        if Instant::now() >= deadline {
            return Err("user_active: the keyboard or mouse is in use".into());
        }
        thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}
pub fn desktop_available() -> Result<(), String> {
    unsafe {
        let desktop = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS)
            .map_err(|_| "desktop_unavailable: unlock the desktop or close the secure prompt")?;
        let mut name = [0u16; 256];
        let result = GetUserObjectInformationW(
            HANDLE(desktop.0),
            UOI_NAME,
            Some(name.as_mut_ptr().cast()),
            (name.len() * 2) as u32,
            None,
        );
        let _ = CloseDesktop(desktop);
        result.map_err(|_| "desktop_unavailable: cannot inspect the input desktop")?;
        let end = name.iter().position(|v| *v == 0).unwrap_or(name.len());
        if !String::from_utf16_lossy(&name[..end]).eq_ignore_ascii_case("default") {
            return Err(
                "desktop_unavailable: input on a secure or non-default desktop is refused".into(),
            );
        }
        Ok(())
    }
}

/// What a physical keyboard event means for the control model. Holding
/// Escape auto-repeats; only the first press counts.
fn key_input(virtual_key: u32, down: bool, escape_was_held: bool) -> Option<UserInput> {
    if cancels_started_work(true, virtual_key) {
        match (down, escape_was_held) {
            (true, false) => Some(UserInput::EscapeDown),
            (true, true) => None,
            (false, _) => Some(UserInput::KeyUp),
        }
    } else if down {
        Some(UserInput::KeyDown)
    } else {
        Some(UserInput::KeyUp)
    }
}
fn mouse_input(message: u32) -> Option<UserInput> {
    Some(match message {
        WM_MOUSEMOVE => UserInput::MouseMove,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => UserInput::MouseDown,
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP => UserInput::MouseUp,
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => UserInput::Scroll,
        _ => return None,
    })
}
fn feed(input: UserInput) {
    let now = unsafe { GetTickCount64() };
    if control::physical(input, now) == Decision::Stop {
        crate::STOPPED.store(true, Ordering::Release);
    }
}
fn physical(flags: u32, keyboard: bool) -> bool {
    flags
        & if keyboard {
            LLKHF_INJECTED.0
        } else {
            LLMHF_INJECTED
        }
        == 0
}
fn record() {
    unsafe {
        LAST_PHYSICAL.store(GetTickCount64(), Ordering::Relaxed);
    }
    EPOCH.fetch_add(1, Ordering::Release);
}
unsafe extern "system" fn mouse_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && lp.0 != 0 {
        let data = &*(lp.0 as *const MSLLHOOKSTRUCT);
        if physical(data.flags, false) {
            record();
            if let Some(input) = mouse_input(wp.0 as u32) {
                feed(input);
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}
unsafe extern "system" fn key_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && lp.0 != 0 {
        let data = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        if physical(data.flags.0, true) {
            record();
            let down = [WM_KEYDOWN as usize, WM_SYSKEYDOWN as usize].contains(&wp.0);
            let held =
                cancels_started_work(true, data.vkCode) && ESCAPE_HELD.swap(down, Ordering::AcqRel);
            if let Some(input) = key_input(data.vkCode, down, held) {
                feed(input);
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}
struct Hook(HHOOK);
impl Drop for Hook {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWindowsHookEx(self.0);
        }
    }
}
pub struct InputGuard {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}
impl InputGuard {
    pub fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        let thread = thread::spawn(move || {
            let result = (|| -> Result<(), String> {
                unsafe {
                    let instance = HINSTANCE(GetModuleHandleW(None).map_err(|e| e.to_string())?.0);
                    let _mouse = Hook(
                        SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), Some(instance), 0)
                            .map_err(|e| e.to_string())?,
                    );
                    let _keyboard = Hook(
                        SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), Some(instance), 0)
                            .map_err(|e| e.to_string())?,
                    );
                    let mut last = LASTINPUTINFO {
                        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
                        dwTime: 0,
                    };
                    let _ = GetLastInputInfo(&mut last);
                    LAST_PHYSICAL.store(
                        GetTickCount64()
                            .saturating_sub(GetTickCount().wrapping_sub(last.dwTime) as u64),
                        Ordering::Relaxed,
                    );
                    READY.store(true, Ordering::Release);
                    let _ = tx.send(());
                    while !stopped.load(Ordering::Relaxed) {
                        let mut msg = MSG::default();
                        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                        thread::sleep(Duration::from_millis(4));
                    }
                    Ok(())
                }
            })();
            if let Err(error) = result {
                eprintln!("PointHand physical-input guard unavailable: {error}");
            }
            READY.store(false, Ordering::Release);
        });
        let _ = rx.recv_timeout(Duration::from_secs(2));
        Self {
            stop,
            thread: Some(thread),
        }
    }
}
impl Drop for InputGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn active_action_fails_closed_when_monitoring_stops() {
        assert!(check_monitor(true).is_ok());
        assert!(check_monitor(false)
            .unwrap_err()
            .contains("input_guard_unavailable"));
    }
    #[test]
    fn only_escape_cancels_work_that_has_started() {
        assert!(!cancels_started_work(false, 0x01));
        assert!(!cancels_started_work(true, 0x41));
        assert!(cancels_started_work(true, 0x1B));
    }
    #[test]
    fn held_escape_counts_once_and_other_keys_map() {
        assert_eq!(key_input(0x1B, true, false), Some(UserInput::EscapeDown));
        assert_eq!(key_input(0x1B, true, true), None);
        assert_eq!(key_input(0x1B, false, true), Some(UserInput::KeyUp));
        assert_eq!(key_input(0x41, true, false), Some(UserInput::KeyDown));
        assert_eq!(key_input(0x41, false, false), Some(UserInput::KeyUp));
    }
    #[test]
    fn mouse_messages_map_to_inputs() {
        assert_eq!(mouse_input(WM_MOUSEMOVE), Some(UserInput::MouseMove));
        assert_eq!(mouse_input(WM_RBUTTONDOWN), Some(UserInput::MouseDown));
        assert_eq!(mouse_input(WM_XBUTTONUP), Some(UserInput::MouseUp));
        assert_eq!(mouse_input(WM_MOUSEHWHEEL), Some(UserInput::Scroll));
        assert_eq!(mouse_input(0), None);
    }
    #[test]
    fn takeover_ends_only_an_action_it_interrupted() {
        assert!(check_takeover(None, 5).is_ok());
        assert!(check_takeover(Some(5), 5).is_ok());
        assert!(check_takeover(Some(4), 5)
            .unwrap_err()
            .starts_with("user_takeover"));
    }
    #[test]
    fn synthetic_events_do_not_look_like_human_input() {
        assert!(!physical(LLMHF_INJECTED, false));
        assert!(!physical(LLKHF_INJECTED.0, true));
        assert!(physical(0, false));
        assert!(physical(0, true));
    }
    #[test]
    fn modifier_flags_alone_are_still_physical() {
        assert!(physical(LLKHF_ALTDOWN.0, true));
        assert!(!physical(LLKHF_ALTDOWN.0 | LLKHF_INJECTED.0, true));
    }
}

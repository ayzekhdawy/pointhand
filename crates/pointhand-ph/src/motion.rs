// SPDX-License-Identifier: Apache-2.0
//! Motions that keep going: a scroll runs until it is changed or stopped.
//! "faster" and "slower" only change a number the running loop reads, so
//! they take effect within one frame (16 ms) with no new command to the PC.
//! The user's own mouse, or another window coming to the front, ends it.

use std::sync::Mutex;
use std::thread;
use std::time::Duration;

/// Wheel units sent every 16 ms for speed 1..=6 (120 units = one notch).
const SPEEDS: [i32; 6] = [6, 12, 20, 32, 50, 80];
const FRAME: Duration = Duration::from_millis(16);
/// How far the pointer may move before we take it as the user's hand.
const HAND_PX: i32 = 25;

#[derive(Clone, Copy)]
struct Scroll {
    hwnd: isize,
    /// The program that owns the window: its own pop-ups do not end the scroll.
    pid: u32,
    /// When it started; physical input after this is the user's hand.
    since: std::time::Instant,
    down: bool,
    speed: usize,
    anchor: (i32, i32),
}

#[derive(Default)]
struct State {
    scroll: Option<Scroll>,
    ended: Option<&'static str>,
}

static STATE: Mutex<State> = Mutex::new(State {
    scroll: None,
    ended: None,
});

pub fn clamp_speed(speed: usize) -> usize {
    speed.clamp(1, SPEEDS.len())
}

fn describe(s: &Scroll) -> String {
    format!(
        "scrolling {} at speed {}/{}",
        if s.down { "down" } else { "up" },
        s.speed,
        SPEEDS.len()
    )
}

/// Starts (or redirects) a scroll in window `hwnd` with the pointer at `at`.
pub fn start(hwnd: isize, at: (i32, i32), down: bool, speed: Option<usize>) -> String {
    let mut st = STATE.lock().unwrap();
    let speed = clamp_speed(speed.or(st.scroll.map(|s| s.speed)).unwrap_or(2));
    os::put_pointer(at);
    let s = Scroll {
        hwnd,
        pid: os::pid_of(hwnd),
        since: std::time::Instant::now(),
        down,
        speed,
        anchor: at,
    };
    st.scroll = Some(s);
    st.ended = None;
    describe(&s)
}

/// One speed step up (+1) or down (-1). Starts nothing when idle.
pub fn step(delta: i32) -> Result<String, String> {
    let mut st = STATE.lock().unwrap();
    let Some(s) = st.scroll.as_mut() else {
        return Err("nothing is moving; start with `ph scroll`".into());
    };
    let next = (s.speed as i32 + delta).clamp(1, SPEEDS.len() as i32) as usize;
    s.speed = next;
    Ok(describe(s))
}

/// Stops any motion. Returns what was stopped.
pub fn stop() -> Option<String> {
    let mut st = STATE.lock().unwrap();
    st.scroll
        .take()
        .map(|s| format!("stopped {}", describe(&s)))
}

/// What is moving now, or why the last motion ended.
pub fn status() -> String {
    let st = STATE.lock().unwrap();
    match (&st.scroll, st.ended) {
        (Some(s), _) => describe(s),
        (None, Some(why)) => format!("no motion (last scroll ended: {why})"),
        (None, None) => "no motion".into(),
    }
}

fn end(st: &mut State, why: &'static str) {
    st.scroll = None;
    st.ended = Some(why);
}

/// The motion loop (one thread for the core's lifetime).
pub fn run() {
    loop {
        thread::sleep(FRAME);
        let mut st = STATE.lock().unwrap();
        let Some(s) = st.scroll else { continue };
        let front = os::front();
        if front != s.hwnd && os::pid_of(front) != s.pid {
            end(&mut st, "another program came to the front");
            continue;
        }
        // Only a real (physical) mouse move ends it, not one a page or
        // another program made.
        let touched =
            u128::from(pointhand_core::physical_idle_ms()) < s.since.elapsed().as_millis();
        let (x, y) = os::pointer();
        if touched && ((x - s.anchor.0).abs() > HAND_PX || (y - s.anchor.1).abs() > HAND_PX) {
            end(&mut st, "the user moved the mouse");
            continue;
        }
        let units = SPEEDS[s.speed - 1];
        drop(st);
        os::wheel(if s.down { -units } else { units });
    }
}

#[cfg(windows)]
mod os {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_WHEEL, MOUSEINPUT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, SetCursorPos,
    };

    pub fn pid_of(hwnd: isize) -> u32 {
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(HWND(hwnd as *mut std::ffi::c_void), Some(&mut pid));
        }
        pid
    }

    pub fn front() -> isize {
        unsafe { GetForegroundWindow().0 as isize }
    }

    pub fn pointer() -> (i32, i32) {
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        (p.x, p.y)
    }

    pub fn put_pointer(at: (i32, i32)) {
        unsafe {
            let _ = SetCursorPos(at.0, at.1);
        }
    }

    pub fn wheel(units: i32) {
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: units as u32,
                    dwFlags: MOUSEEVENTF_WHEEL,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        unsafe {
            SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
        }
    }
}

#[cfg(not(windows))]
mod os {
    pub fn pid_of(_: isize) -> u32 {
        0
    }
    pub fn front() -> isize {
        0
    }
    pub fn pointer() -> (i32, i32) {
        (0, 0)
    }
    pub fn put_pointer(_: (i32, i32)) {}
    pub fn wheel(_: i32) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_steps_stay_in_range() {
        assert_eq!(clamp_speed(0), 1);
        assert_eq!(clamp_speed(9), SPEEDS.len());
        assert!(step(1).is_err());
        let s = Scroll {
            hwnd: 1,
            pid: 0,
            since: std::time::Instant::now(),
            down: true,
            speed: 6,
            anchor: (0, 0),
        };
        STATE.lock().unwrap().scroll = Some(s);
        assert!(step(1).unwrap().contains("6/6"));
        assert!(step(-1).unwrap().contains("5/6"));
        assert!(stop().unwrap().starts_with("stopped scrolling down"));
        assert_eq!(status(), "no motion");
    }
}

// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! The add-on's own double-Escape kill switch (a low-level keyboard hook).
//! Only Escape key-downs from a physical keyboard count; no key is recorded.

use std::sync::Mutex;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, SetWindowsHookExW, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
    MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
};

use crate::escape::DoublePress;

static PRESSES: Mutex<DoublePress> = Mutex::new(DoublePress::new());

unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32
        && (wparam.0 as u32 == WM_KEYDOWN || wparam.0 as u32 == WM_SYSKEYDOWN)
    {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if kb.vkCode == VK_ESCAPE.0 as u32 && (kb.flags.0 & LLKHF_INJECTED.0) == 0 {
            let fire = PRESSES
                .lock()
                .map(|mut p| p.press(GetTickCount64()))
                .unwrap_or(false);
            if fire {
                pointhand_shell_host::runner::kill_all();
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// Installs the hook and pumps messages; run on its own thread.
pub fn run_double_escape() {
    // SAFETY: standard low-level hook with a message loop on this thread.
    unsafe {
        let module = GetModuleHandleW(None).ok();
        let Ok(_hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), module.map(|m| m.into()), 0)
        else {
            eprintln!("PointHand Full Access: double-Escape hook unavailable");
            return;
        };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
    }
}

// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! PointHandFullAccess.exe: the Full Access add-on process.
//!
//! Runs as the signed-in user, never elevated. Serves the pipe
//! \\.\pipe\PointHand.FullAccess.<SID>, kills every command on the shared
//! PointHand stop and on its own double Escape, and shows the pairing code.

#[cfg(windows)]
fn main() {
    use pointhand_fullaccess::{audit, hook, proto, server, win};
    use pointhand_shell_host::runner;
    use std::sync::{Arc, Mutex};

    let sid = match win::current_sid() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("PointHand Full Access: {e}");
            std::process::exit(1);
        }
    };
    std::thread::spawn(runner::watch_shared_stop);
    std::thread::spawn(hook::run_double_escape);
    let cfg = Arc::new(server::Config {
        pipe: proto::pipe_name(&sid),
        dev: win::dev_mode(),
        store: pointhand_agent::secrets::system_store(),
        audit: audit::default_path(),
        show_code: Arc::new(code_window::show),
        used: Mutex::new(proto::UsedNonces::default()),
    });
    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    if let Err(e) = rt.block_on(server::serve(cfg)) {
        eprintln!("PointHand Full Access: {e}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod code_window {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, MessageBoxW, PostMessageW, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND,
        MB_TOPMOST, WM_CLOSE,
    };

    const TITLE: &str = "PointHand Full Access: pairing code";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// Shows the code (Some) in a window of its own, or closes it (None).
    pub fn show(code: Option<&str>) {
        let title = wide(TITLE);
        match code {
            Some(c) => {
                let text = wide(&format!(
                    "Pairing code: {c}\n\nPointHand shows a code too. Click Connect in PointHand only if both codes are the same.\n\nEşleştirme kodu: {c}\nPointHand'deki kod aynıysa orada Bağla'ya bas."
                ));
                std::thread::spawn(move || {
                    // SAFETY: strings live for the call.
                    unsafe {
                        MessageBoxW(
                            None,
                            PCWSTR(text.as_ptr()),
                            PCWSTR(title.as_ptr()),
                            MB_OK | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND,
                        );
                    }
                });
            }
            None => {
                // SAFETY: lookup by our own title, then a posted close.
                unsafe {
                    if let Ok(h) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) {
                        let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("PointHand Full Access runs on Windows only.");
    std::process::exit(1);
}

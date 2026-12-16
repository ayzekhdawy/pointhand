// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Settings → Agent → Shortcut: how you call PointHand. Double-tap Ctrl is
//! on by default; one extra shortcut can be added. The keyboard hook in
//! windows_activator reads the current choice from here on every key, so a
//! change applies at once without restarting.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

const KEY: &str = "activation.hotkeys";

/// The extra shortcuts on offer. Ctrl+Space switches input languages on
/// some keyboards (Chinese, Japanese, Korean IMEs), so the UI warns.
pub const SHORTCUTS: [&str; 3] = ["win+shift+space", "ctrl+shift+space", "ctrl+space"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkeys {
    #[serde(default = "yes")]
    pub double_ctrl: bool,
    /// One of SHORTCUTS, or None.
    #[serde(default)]
    pub shortcut: Option<String>,
}

fn yes() -> bool {
    true
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            double_ctrl: true,
            shortcut: None,
        }
    }
}

impl Hotkeys {
    pub fn validated(self) -> Result<Self, String> {
        let shortcut = match self.shortcut.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(s) => {
                let s = s.to_ascii_lowercase();
                if !SHORTCUTS.contains(&s.as_str()) {
                    return Err(format!("{s} is not one of the offered shortcuts"));
                }
                Some(s)
            }
        };
        if !self.double_ctrl && shortcut.is_none() {
            return Err("Keep at least one way to call PointHand".into());
        }
        Ok(Self {
            double_ctrl: self.double_ctrl,
            shortcut,
        })
    }

    /// 0 = none, else 1 + the index in SHORTCUTS.
    fn code(&self) -> u8 {
        self.shortcut
            .as_deref()
            .and_then(|s| SHORTCUTS.iter().position(|x| *x == s))
            .map(|i| i as u8 + 1)
            .unwrap_or(0)
    }
}

/// The modifier keys held when a key goes down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub win: bool,
}

const VK_SPACE: u32 = 0x20;

/// Whether this key press is the chosen extra shortcut. The modifiers must
/// match exactly, so Ctrl+Shift+Space does not also fire Ctrl+Space.
pub fn chord_matches(code: u8, vk: u32, m: Mods) -> bool {
    if vk != VK_SPACE {
        return false;
    }
    let want = match code {
        1 => Mods {
            win: true,
            shift: true,
            ..Mods::default()
        },
        2 => Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        },
        3 => Mods {
            ctrl: true,
            ..Mods::default()
        },
        _ => return false,
    };
    m == want
}

static DOUBLE_CTRL: AtomicBool = AtomicBool::new(true);
static SHORTCUT: AtomicU8 = AtomicU8::new(0);
static DB: OnceLock<Mutex<Connection>> = OnceLock::new();

fn publish(h: &Hotkeys) {
    DOUBLE_CTRL.store(h.double_ctrl, Ordering::SeqCst);
    SHORTCUT.store(h.code(), Ordering::SeqCst);
}

pub fn double_ctrl() -> bool {
    DOUBLE_CTRL.load(Ordering::SeqCst)
}

pub fn shortcut_code() -> u8 {
    SHORTCUT.load(Ordering::SeqCst)
}

pub fn current() -> Hotkeys {
    Hotkeys {
        double_ctrl: double_ctrl(),
        shortcut: match shortcut_code() {
            0 => None,
            c => SHORTCUTS.get(c as usize - 1).map(|s| s.to_string()),
        },
    }
}

/// The stored choice, validated; double-tap Ctrl when missing or invalid.
pub fn parse_stored(text: Option<&str>) -> Hotkeys {
    text.and_then(|s| serde_json::from_str::<Hotkeys>(s).ok())
        .and_then(|h| h.validated().ok())
        .unwrap_or_default()
}

pub fn init(conn: Connection) {
    let stored = crate::database::get_config(&conn, KEY).ok().flatten();
    publish(&parse_stored(stored.as_deref()));
    let _ = DB.set(Mutex::new(conn));
}

#[tauri::command]
pub fn get_hotkeys() -> Hotkeys {
    current()
}

#[tauri::command]
pub fn set_hotkeys(hotkeys: Hotkeys) -> Result<Hotkeys, String> {
    let h = hotkeys.validated()?;
    let db = DB.get().ok_or("settings are not open")?;
    let conn = db.lock().map_err(|_| "settings are busy")?;
    let json = serde_json::to_string(&h).map_err(|e| e.to_string())?;
    crate::database::set_config(&conn, KEY, &json).map_err(|e| e.to_string())?;
    publish(&h);
    Ok(h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(ctrl: bool, shift: bool, alt: bool, win: bool) -> Mods {
        Mods {
            ctrl,
            shift,
            alt,
            win,
        }
    }

    #[test]
    fn defaults_to_double_ctrl_only() {
        assert_eq!(parse_stored(None), Hotkeys::default());
        assert_eq!(parse_stored(Some("garbage")), Hotkeys::default());
        assert!(Hotkeys::default().double_ctrl);
    }

    #[test]
    fn validation_keeps_one_way_in_and_known_shortcuts() {
        let none = Hotkeys {
            double_ctrl: false,
            shortcut: None,
        };
        assert!(none.validated().is_err());
        let odd = Hotkeys {
            double_ctrl: true,
            shortcut: Some("alt+f4".into()),
        };
        assert!(odd.validated().is_err());
        let ok = Hotkeys {
            double_ctrl: false,
            shortcut: Some(" Win+Shift+Space ".into()),
        }
        .validated()
        .unwrap();
        assert_eq!(ok.shortcut.as_deref(), Some("win+shift+space"));
        assert_eq!(ok.code(), 1);
        let blank = Hotkeys {
            double_ctrl: true,
            shortcut: Some(String::new()),
        };
        assert_eq!(blank.validated().unwrap().shortcut, None);
    }

    #[test]
    fn chords_need_exact_modifiers() {
        assert!(chord_matches(1, VK_SPACE, m(false, true, false, true)));
        assert!(!chord_matches(1, VK_SPACE, m(true, true, false, true)));
        assert!(chord_matches(2, VK_SPACE, m(true, true, false, false)));
        assert!(chord_matches(3, VK_SPACE, m(true, false, false, false)));
        assert!(!chord_matches(3, VK_SPACE, m(true, true, false, false)));
        assert!(!chord_matches(3, 0x41, m(true, false, false, false)));
        assert!(!chord_matches(0, VK_SPACE, m(true, false, false, false)));
    }
}

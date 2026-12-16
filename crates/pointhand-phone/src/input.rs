// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Arguments for `input` on the phone, quoted for the phone's shell.

use regex::Regex;
use std::sync::OnceLock;

use crate::{PhoneError, Result};

/// Key names phone_key accepts, with their Android key codes.
pub const KEY_NAMES: &[(&str, u32)] = &[
    ("back", 4),
    ("home", 3),
    ("recents", 187),
    ("enter", 66),
    ("backspace", 67),
    ("delete", 112),
    ("tab", 61),
    ("escape", 111),
    ("space", 62),
    ("up", 19),
    ("down", 20),
    ("left", 21),
    ("right", 22),
    ("search", 84),
    ("menu", 82),
    ("volume_up", 24),
    ("volume_down", 25),
    ("mute", 164),
    ("wakeup", 224),
    ("sleep", 223),
    ("notifications", 83),
];

pub fn key_code(name: &str) -> Option<u32> {
    let n = name.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    let n = match n.as_str() {
        "return" => "enter",
        "app_switch" | "overview" => "recents",
        "del" => "backspace",
        "esc" => "escape",
        other => other,
    };
    KEY_NAMES.iter().find(|(k, _)| *k == n).map(|(_, c)| *c)
}

/// Quotes one word for the phone's /system/bin/sh.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// A device serial adb may get; refuses anything that could be read as an option.
pub fn check_serial(serial: &str) -> Result<()> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._:\-\[\]]{0,127}$").unwrap());
    if re.is_match(serial) {
        Ok(())
    } else {
        Err(PhoneError::InvalidArgument(format!(
            "not a device serial: {serial:?}"
        )))
    }
}

/// An Android package name such as com.android.settings.
pub fn check_package(pkg: &str) -> Result<()> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z0-9_]+)+$").unwrap());
    if pkg.len() <= 255 && re.is_match(pkg) {
        Ok(())
    } else {
        Err(PhoneError::InvalidArgument(format!(
            "not an Android package name: {pkg:?} (for example com.android.settings)"
        )))
    }
}

/// host:port for Wireless debugging.
pub fn check_host_port(hp: &str) -> Result<()> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re =
        RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9.\-\[\]:]{0,252}:\d{1,5}$").unwrap());
    if re.is_match(hp) {
        Ok(())
    } else {
        Err(PhoneError::InvalidArgument(format!(
            "not host:port: {hp:?} (from Wireless debugging, for example 192.168.1.20:37099)"
        )))
    }
}

/// An input method id such as com.google.android.inputmethod.latin/.LatinIME.
pub fn check_ime(id: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^[A-Za-z][A-Za-z0-9_.]*/[A-Za-z0-9_.$]+$").unwrap());
    re.is_match(id)
}

/// A screen coordinate.
pub fn check_point(x: i64, y: i64) -> Result<()> {
    if (0..=20_000).contains(&x) && (0..=20_000).contains(&y) {
        Ok(())
    } else {
        Err(PhoneError::InvalidArgument(format!(
            "point {x},{y} is off the screen"
        )))
    }
}

/// One piece of typing: text for `input text`, or Enter for a line break.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Text(String),
    Enter,
}

/// Splits text into `input text` commands and Enter presses. `input text`
/// takes ASCII only and reads %s as a space, so spaces become %s and a
/// literal "%s" or non-ASCII text needs the ADB keyboard (see Phone::type_text).
pub fn ascii_pieces(text: &str) -> Option<Vec<Piece>> {
    if !text.is_ascii() || text.contains("%s") {
        return None;
    }
    let mut out = Vec::new();
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    for (i, line) in normalized.split('\n').enumerate() {
        if i > 0 {
            out.push(Piece::Enter);
        }
        if line.chars().any(|c| c.is_control() && c != '\t') {
            return None;
        }
        let mut chunk = String::new();
        for c in line.chars() {
            chunk.push(c);
            if chunk.len() >= 120 {
                out.push(Piece::Text(std::mem::take(&mut chunk)));
            }
        }
        if !chunk.is_empty() {
            out.push(Piece::Text(chunk));
        }
    }
    Some(out)
}

/// The shell command that types one ASCII chunk.
pub fn input_text_command(chunk: &str) -> String {
    let encoded = chunk.replace([' ', '\t'], "%s");
    format!("input text {}", sh_quote(&encoded))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_for_sh() {
        assert_eq!(sh_quote("a b"), "'a b'");
        assert_eq!(sh_quote("it's"), "'it'\\''s'");
        assert_eq!(
            input_text_command("rm -rf /; echo hi"),
            "input text 'rm%s-rf%s/;%secho%shi'"
        );
        assert_eq!(input_text_command("$(reboot)"), "input text '$(reboot)'");
    }

    #[test]
    fn keys() {
        assert_eq!(key_code("Back"), Some(4));
        assert_eq!(key_code("return"), Some(66));
        assert_eq!(key_code("app switch"), Some(187));
        assert_eq!(key_code("power"), None);
    }

    #[test]
    fn serials_packages_hosts_points() {
        assert!(check_serial("R58M12ABCDE").is_ok());
        assert!(check_serial("192.168.1.20:5555").is_ok());
        assert!(check_serial("adb-2B0A-x._adb-tls-connect._tcp").is_ok());
        assert!(check_serial("-s").is_err());
        assert!(check_serial("a b").is_err());
        assert!(check_serial("x;reboot").is_err());
        assert!(check_package("com.whatsapp").is_ok());
        assert!(check_package("whatsapp").is_err());
        assert!(check_package("com.x; reboot").is_err());
        assert!(check_host_port("192.168.1.20:37099").is_ok());
        assert!(check_host_port("192.168.1.20").is_err());
        assert!(check_point(10, 20).is_ok());
        assert!(check_point(-1, 20).is_err());
    }

    #[test]
    fn pieces_split_lines_and_refuse_non_ascii() {
        assert_eq!(
            ascii_pieces("hi there\nbye"),
            Some(vec![
                Piece::Text("hi there".into()),
                Piece::Enter,
                Piece::Text("bye".into())
            ])
        );
        assert_eq!(ascii_pieces("merhaba dünya"), None);
        assert_eq!(ascii_pieces("100%s"), None);
        assert_eq!(ascii_pieces("a\u{7}b"), None);
        let long = "x".repeat(250);
        assert_eq!(ascii_pieces(&long).unwrap().len(), 3);
    }
}

// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! What PointHand does on an Android phone, over adb.

use std::time::Duration;

use base64::Engine;
use serde::Serialize;

use crate::input::{self, Piece};
use crate::ui::{self, Target, UiNode};
use crate::{parse_devices, AdbOutput, AdbRunner, Device, PhoneError, Result};

const SHORT: Duration = Duration::from_secs(15);
const LONG: Duration = Duration::from_secs(30);
/// The ADB Keyboard IME, used for non-ASCII typing when the user installed it.
pub const ADB_KEYBOARD: &str = "com.android.adbkeyboard/.AdbIME";

/// A PNG of the phone's screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screenshot {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl Screenshot {
    pub fn base64(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(&self.png)
    }
}

/// The app in front, and whether the lock screen is up.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Foreground {
    pub package: String,
    pub activity: String,
    /// The lock screen (PIN, pattern, password) is showing.
    pub keyguard: bool,
}

fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    const MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";
    if png.len() < 24 || &png[..8] != MAGIC || &png[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(png[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(png[20..24].try_into().ok()?);
    Some((w, h))
}

/// Parses `dumpsys window` for the focused app and the lock screen.
pub fn parse_foreground(text: &str) -> Foreground {
    let mut fg = Foreground::default();
    for key in ["mCurrentFocus=", "mFocusedApp="] {
        if !fg.package.is_empty() {
            break;
        }
        for line in text.lines().filter(|l| l.contains(key)) {
            let after = &line[line.find(key).unwrap() + key.len()..];
            if let Some(tok) = after
                .split(|c: char| c.is_whitespace() || c == '}')
                .find(|t| t.contains('/'))
            {
                let (p, a) = tok.split_once('/').unwrap_or((tok, ""));
                if input::check_package(p).is_ok() {
                    fg.package = p.to_string();
                    fg.activity = a.to_string();
                    break;
                }
            }
        }
    }
    let t = text.replace(' ', "");
    fg.keyguard = [
        "mShowingLockscreen=true",
        "mDreamingLockscreen=true",
        "isStatusBarKeyguard=true",
        "mKeyguardShowing=true",
    ]
    .iter()
    .any(|k| t.contains(k));
    if fg.package.is_empty()
        && t.contains("mCurrentFocus=Window{")
        && t.contains("NotificationShade")
        && fg.keyguard
    {
        fg.package = "com.android.systemui".into();
    }
    fg
}

/// Parses `wm size`: an override size wins over the physical one.
pub fn parse_wm_size(text: &str) -> Option<(i64, i64)> {
    let pick = |key: &str| {
        text.lines().find_map(|l| {
            let rest = l.trim().strip_prefix(key)?;
            let (w, h) = rest.trim().split_once('x')?;
            Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
        })
    };
    pick("Override size:").or_else(|| pick("Physical size:"))
}

/// An Android phone (or several) reached through one adb.
pub struct Phone<R: AdbRunner> {
    pub adb: R,
}

impl<R: AdbRunner> Phone<R> {
    pub fn new(adb: R) -> Self {
        Self { adb }
    }

    fn run(&self, args: &[&str], timeout: Duration) -> Result<AdbOutput> {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let out = self.adb.run(&args, timeout)?;
        let err = out.stderr.to_ascii_lowercase();
        if err.contains("unauthorized") {
            let serial = args.get(1).cloned().unwrap_or_default();
            return Err(PhoneError::Unauthorized(serial));
        }
        if err.contains("not found") && err.contains("device") {
            return Err(PhoneError::NotConnected(
                args.get(1).cloned().unwrap_or_default(),
            ));
        }
        if out.status != 0 {
            let msg = if out.stderr.is_empty() {
                out.text()
            } else {
                out.stderr.clone()
            };
            return Err(PhoneError::Failed(msg.trim().chars().take(400).collect()));
        }
        Ok(out)
    }

    /// Runs one command line in the phone's shell.
    fn shell(&self, serial: &str, command: &str, timeout: Duration) -> Result<String> {
        input::check_serial(serial)?;
        Ok(self.run(&["-s", serial, "shell", command], timeout)?.text())
    }

    /// Every phone adb sees, in any state.
    pub fn devices(&self) -> Result<Vec<Device>> {
        Ok(parse_devices(&self.run(&["devices", "-l"], SHORT)?.text()))
    }

    /// The phone to use: the one asked for, or the only ready one.
    pub fn resolve(&self, serial: Option<&str>) -> Result<String> {
        let all = self.devices()?;
        if let Some(s) = serial.map(str::trim).filter(|s| !s.is_empty()) {
            input::check_serial(s)?;
            return match all.iter().find(|d| d.serial == s) {
                Some(d) if d.ready() => Ok(s.to_string()),
                Some(d) if d.state == "unauthorized" => Err(PhoneError::Unauthorized(s.into())),
                _ => Err(PhoneError::NotConnected(s.into())),
            };
        }
        let ready: Vec<&Device> = all.iter().filter(|d| d.ready()).collect();
        match ready.len() {
            1 => Ok(ready[0].serial.clone()),
            0 => match all.iter().find(|d| d.state == "unauthorized") {
                Some(d) => Err(PhoneError::Unauthorized(d.serial.clone())),
                None => Err(PhoneError::NoDevice),
            },
            _ => Err(PhoneError::ManyDevices(
                ready.iter().map(|d| d.serial.clone()).collect(),
            )),
        }
    }

    pub fn screenshot(&self, serial: &str) -> Result<Screenshot> {
        input::check_serial(serial)?;
        let out = self.run(&["-s", serial, "exec-out", "screencap", "-p"], LONG)?;
        let (width, height) = png_size(&out.stdout).ok_or_else(|| {
            PhoneError::Failed(
                "the phone sent no screenshot (is the screen on and unlocked?)".into(),
            )
        })?;
        Ok(Screenshot {
            png: out.stdout,
            width,
            height,
        })
    }

    /// The UI tree. Some phones cannot dump to /dev/tty, so fall back to a file.
    pub fn ui_tree(&self, serial: &str) -> Result<Vec<UiNode>> {
        input::check_serial(serial)?;
        let first = self.run(
            &["-s", serial, "exec-out", "uiautomator", "dump", "/dev/tty"],
            LONG,
        )?;
        if let Some(nodes) = ui::parse_ui_dump(&first.text()) {
            return Ok(nodes);
        }
        let path = "/sdcard/pointhand_ui.xml";
        self.shell(serial, &format!("uiautomator dump {path}"), LONG)?;
        let xml = self
            .run(&["-s", serial, "exec-out", "cat", path], LONG)?
            .text();
        let _ = self.shell(serial, &format!("rm -f {path}"), SHORT);
        ui::parse_ui_dump(&xml).ok_or_else(|| {
            PhoneError::Failed("could not read the phone's screen elements (an animation or a secure screen can block it)".into())
        })
    }

    /// The screen size in pixels, as the phone draws it now (`wm size`).
    pub fn screen_size(&self, serial: &str) -> Result<(i64, i64)> {
        parse_wm_size(&self.shell(serial, "wm size", SHORT)?)
            .ok_or_else(|| PhoneError::Failed("could not read the screen size".into()))
    }

    pub fn foreground(&self, serial: &str) -> Result<Foreground> {
        Ok(parse_foreground(&self.shell(
            serial,
            "dumpsys window",
            SHORT,
        )?))
    }

    /// The element under a point, if the UI tree can be read.
    pub fn target_at(&self, serial: &str, x: i64, y: i64) -> Option<Target> {
        self.ui_tree(serial)
            .ok()
            .and_then(|n| ui::target_at(&n, x, y))
    }

    /// The focused element, if the UI tree can be read.
    pub fn focused(&self, serial: &str) -> Option<Target> {
        self.ui_tree(serial)
            .ok()
            .and_then(|n| ui::focused_target(&n))
    }

    pub fn tap(&self, serial: &str, x: i64, y: i64) -> Result<()> {
        input::check_point(x, y)?;
        self.shell(serial, &format!("input tap {x} {y}"), SHORT)
            .map(|_| ())
    }

    pub fn long_press(&self, serial: &str, x: i64, y: i64, ms: u32) -> Result<()> {
        input::check_point(x, y)?;
        let ms = ms.clamp(300, 5_000);
        self.shell(serial, &format!("input swipe {x} {y} {x} {y} {ms}"), SHORT)
            .map(|_| ())
    }

    pub fn swipe(&self, serial: &str, from: (i64, i64), to: (i64, i64), ms: u32) -> Result<()> {
        input::check_point(from.0, from.1)?;
        input::check_point(to.0, to.1)?;
        let ms = ms.clamp(50, 5_000);
        self.shell(
            serial,
            &format!("input swipe {} {} {} {} {ms}", from.0, from.1, to.0, to.1),
            SHORT,
        )
        .map(|_| ())
    }

    /// A swipe by direction across the middle of the screen.
    pub fn swipe_direction(
        &self,
        serial: &str,
        direction: &str,
        width: i64,
        height: i64,
    ) -> Result<()> {
        let (cx, cy) = (width / 2, height / 2);
        let (dx, dy) = (width * 3 / 10, height * 3 / 10);
        let (from, to) = match direction {
            // "up" moves the content up: the finger goes from low to high.
            "up" => ((cx, cy + dy), (cx, cy - dy)),
            "down" => ((cx, cy - dy), (cx, cy + dy)),
            "left" => ((cx + dx, cy), (cx - dx, cy)),
            "right" => ((cx - dx, cy), (cx + dx, cy)),
            other => {
                return Err(PhoneError::InvalidArgument(format!(
                    "direction must be up, down, left or right, not {other:?}"
                )))
            }
        };
        self.swipe(serial, from, to, 300)
    }

    pub fn key(&self, serial: &str, name: &str) -> Result<()> {
        let code = input::key_code(name).ok_or_else(|| {
            let names: Vec<&str> = input::KEY_NAMES.iter().map(|(k, _)| *k).collect();
            PhoneError::InvalidArgument(format!(
                "unknown key {name:?}; one of {}",
                names.join(", ")
            ))
        })?;
        self.shell(serial, &format!("input keyevent {code}"), SHORT)
            .map(|_| ())
    }

    /// Types text into the focused field. ASCII goes through `input text`;
    /// other text (Turkish letters, emoji) needs the ADB Keyboard app, which is
    /// switched on for the typing and switched back after.
    pub fn type_text(&self, serial: &str, text: &str) -> Result<()> {
        if text.chars().count() > 4_000 {
            return Err(PhoneError::InvalidArgument(
                "text is longer than 4000 characters".into(),
            ));
        }
        if let Some(pieces) = input::ascii_pieces(text) {
            for p in pieces {
                match p {
                    Piece::Text(t) => self.shell(serial, &input::input_text_command(&t), SHORT)?,
                    Piece::Enter => self.shell(serial, "input keyevent 66", SHORT)?,
                };
            }
            return Ok(());
        }
        let imes = self.shell(serial, "ime list -s", SHORT)?;
        if !imes.lines().any(|l| l.trim() == ADB_KEYBOARD) {
            return Err(PhoneError::InvalidArgument(
                "this text has letters adb cannot type (for example ç, ğ, ş, emoji): install the free ADB Keyboard app on the phone (com.android.adbkeyboard), or type plain ASCII".into(),
            ));
        }
        let before = self.shell(serial, "settings get secure default_input_method", SHORT)?;
        let before = before.trim().to_string();
        self.shell(serial, &format!("ime set {ADB_KEYBOARD}"), SHORT)?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
        let typed = self.shell(
            serial,
            &format!(
                "am broadcast -a ADB_INPUT_B64 --es msg {}",
                input::sh_quote(&b64)
            ),
            SHORT,
        );
        if !before.is_empty()
            && before != "null"
            && before != ADB_KEYBOARD
            && input::check_ime(&before)
        {
            let _ = self.shell(
                serial,
                &format!("ime set {}", input::sh_quote(&before)),
                SHORT,
            );
        }
        typed.map(|_| ())
    }

    /// Opens an app by package name.
    pub fn launch(&self, serial: &str, package: &str) -> Result<()> {
        input::check_package(package)?;
        let out = self.shell(
            serial,
            &format!("monkey -p {package} -c android.intent.category.LAUNCHER 1"),
            SHORT,
        )?;
        if out.contains("No activities found") || out.contains("monkey aborted") {
            return Err(PhoneError::Failed(format!(
                "{package} is not installed or has no launcher screen"
            )));
        }
        Ok(())
    }

    /// Installed apps' package names (third-party only, unless all).
    pub fn packages(&self, serial: &str, all: bool) -> Result<Vec<String>> {
        let cmd = if all {
            "pm list packages"
        } else {
            "pm list packages -3"
        };
        let mut v: Vec<String> = self
            .shell(serial, cmd, SHORT)?
            .lines()
            .filter_map(|l| l.trim().strip_prefix("package:").map(str::to_string))
            .collect();
        v.sort();
        Ok(v)
    }

    /// Wireless debugging: pair with the six-digit code shown on the phone.
    pub fn pair(&self, host_port: &str, code: &str) -> Result<String> {
        input::check_host_port(host_port)?;
        if !(code.len() == 6 && code.chars().all(|c| c.is_ascii_digit())) {
            return Err(PhoneError::InvalidArgument(
                "the pairing code has six digits".into(),
            ));
        }
        let out = self.run(&["pair", host_port, code], LONG)?.text();
        if out.to_ascii_lowercase().contains("successfully paired") {
            Ok(out.trim().to_string())
        } else {
            Err(PhoneError::Failed(out.trim().to_string()))
        }
    }

    /// Wireless debugging: connect to host:port after pairing.
    pub fn connect(&self, host_port: &str) -> Result<String> {
        input::check_host_port(host_port)?;
        let out = self.run(&["connect", host_port], LONG)?.text();
        let low = out.to_ascii_lowercase();
        if low.contains("connected to") && !low.contains("cannot") && !low.contains("failed") {
            Ok(out.trim().to_string())
        } else {
            Err(PhoneError::Failed(out.trim().to_string()))
        }
    }

    pub fn disconnect(&self, host_port: &str) -> Result<()> {
        input::check_host_port(host_port)?;
        self.run(&["disconnect", host_port], SHORT).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{FakeAdb, SERIAL};

    fn phone() -> Phone<FakeAdb> {
        Phone::new(FakeAdb::one_phone())
    }

    #[test]
    fn resolves_the_only_ready_phone_and_explains_others() {
        let p = phone();
        assert_eq!(p.resolve(None).unwrap(), SERIAL);
        assert_eq!(p.resolve(Some(SERIAL)).unwrap(), SERIAL);
        assert_eq!(
            p.resolve(Some("nope")),
            Err(PhoneError::NotConnected("nope".into()))
        );
        let none = Phone::new(FakeAdb::new().respond("devices -l", "List of devices attached\n\n"));
        assert_eq!(none.resolve(None), Err(PhoneError::NoDevice));
        let unauth = Phone::new(FakeAdb::new().respond(
            "devices -l",
            "List of devices attached\nABC unauthorized transport_id:1\n",
        ));
        assert_eq!(
            unauth.resolve(None),
            Err(PhoneError::Unauthorized("ABC".into()))
        );
        let two = Phone::new(FakeAdb::new().respond(
            "devices -l",
            "List of devices attached\nA device\nB device\n",
        ));
        assert!(matches!(two.resolve(None), Err(PhoneError::ManyDevices(v)) if v.len() == 2));
    }

    #[test]
    fn screenshot_reads_png_size() {
        let s = phone().screenshot(SERIAL).unwrap();
        assert_eq!(
            (s.width, s.height),
            (crate::fake::WIDTH, crate::fake::HEIGHT)
        );
        assert!(!s.base64().is_empty());
    }

    #[test]
    fn input_commands_reach_the_phone_quoted() {
        let p = phone();
        p.tap(SERIAL, 10, 20).unwrap();
        p.swipe_direction(SERIAL, "up", 1080, 2400).unwrap();
        p.key(SERIAL, "back").unwrap();
        p.type_text(SERIAL, "hi; reboot\nok").unwrap();
        p.launch(SERIAL, "com.android.settings").unwrap();
        let calls = p.adb.shell_calls();
        assert_eq!(
            calls,
            vec![
                "input tap 10 20",
                "input swipe 540 1920 540 480 300",
                "input keyevent 4",
                "input text 'hi;%sreboot'",
                "input keyevent 66",
                "input text 'ok'",
                "monkey -p com.android.settings -c android.intent.category.LAUNCHER 1",
            ]
        );
        assert!(p.tap(SERIAL, -5, 0).is_err());
        assert!(p.key(SERIAL, "power").is_err());
        assert!(p.launch(SERIAL, "x; reboot").is_err());
        assert!(
            p.adb.shell_calls().len() == 7,
            "refused calls never reach adb"
        );
    }

    #[test]
    fn non_ascii_needs_adb_keyboard_and_restores_the_keyboard() {
        let p = phone();
        assert!(matches!(
            p.type_text(SERIAL, "şifre değil"),
            Err(PhoneError::InvalidArgument(_))
        ));
        let k = Phone::new(
            FakeAdb::one_phone()
                .respond("ime list -s", "com.google.android.inputmethod.latin/.LatinIME\ncom.android.adbkeyboard/.AdbIME\n")
                .respond("settings get secure default_input_method", "com.google.android.inputmethod.latin/.LatinIME\n"),
        );
        k.type_text(SERIAL, "Günaydın").unwrap();
        let calls = k.adb.shell_calls();
        assert!(calls.contains(&format!("ime set {ADB_KEYBOARD}")));
        assert!(calls
            .iter()
            .any(|c| c.starts_with("am broadcast -a ADB_INPUT_B64 --es msg '")));
        assert_eq!(
            calls.last().unwrap(),
            "ime set 'com.google.android.inputmethod.latin/.LatinIME'"
        );
    }

    #[test]
    fn foreground_and_lock_screen() {
        let fg = phone().foreground(SERIAL).unwrap();
        assert_eq!(fg.package, "com.whatsapp");
        assert!(!fg.keyguard);
        let locked = parse_foreground("  mCurrentFocus=Window{1 u0 NotificationShade}\n  mShowingLockscreen=true mShowingDream=false\n");
        assert!(locked.keyguard);
        assert_eq!(locked.package, "com.android.systemui");
        let focused_app = parse_foreground(
            "mFocusedApp=ActivityRecord{abc u0 com.akbank.android.apps.akbank_direkt/.ui.Main t12}",
        );
        assert_eq!(focused_app.package, "com.akbank.android.apps.akbank_direkt");
    }

    #[test]
    fn ui_tree_falls_back_to_a_file() {
        let p = Phone::new(FakeAdb::one_phone().respond(
            "uiautomator dump /dev/tty",
            "ERROR: null root node returned by UiTestAutomationBridge.",
        ));
        let p = Phone::new(
            p.adb
                .respond("cat /sdcard/pointhand_ui.xml", crate::fake::CHAT_UI),
        );
        assert!(!p.ui_tree(SERIAL).unwrap().is_empty());
        assert!(p
            .target_at(SERIAL, 1000, 2210)
            .unwrap()
            .name
            .contains("Gönder"));
    }

    #[test]
    fn wm_size() {
        assert_eq!(
            parse_wm_size("Physical size: 1080x2400\n"),
            Some((1080, 2400))
        );
        assert_eq!(
            parse_wm_size("Physical size: 1440x3200\nOverride size: 1080x2400\n"),
            Some((1080, 2400))
        );
        assert_eq!(parse_wm_size("nope"), None);
        assert_eq!(phone().screen_size(SERIAL).unwrap(), (1080, 2400));
    }

    #[test]
    fn wireless_pairing_and_connect() {
        let p = Phone::new(
            FakeAdb::new()
                .respond(
                    "pair 192.168.1.20:37099 123456",
                    "Successfully paired to 192.168.1.20:37099 [guid=adb-x]\n",
                )
                .respond(
                    "connect 192.168.1.20:5555",
                    "connected to 192.168.1.20:5555\n",
                )
                .respond(
                    "connect 10.0.0.9:5555",
                    "failed to connect to '10.0.0.9:5555': Connection refused\n",
                ),
        );
        assert!(p.pair("192.168.1.20:37099", "123456").is_ok());
        assert!(p.pair("192.168.1.20:37099", "12345").is_err());
        assert!(p.connect("192.168.1.20:5555").is_ok());
        assert!(p.connect("10.0.0.9:5555").is_err());
    }

    #[test]
    fn unauthorized_stderr_is_explained() {
        let p = Phone::new(FakeAdb::one_phone().fail(
            "screencap",
            "error: device unauthorized.\nThis adb server's $ADB_VENDOR_KEYS is not set",
        ));
        assert_eq!(
            p.screenshot(SERIAL),
            Err(PhoneError::Unauthorized(SERIAL.into()))
        );
    }
}

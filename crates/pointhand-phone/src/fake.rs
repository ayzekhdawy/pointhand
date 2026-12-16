// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Fake phones for tests: no device, no adb, no network.

use std::sync::Mutex;
use std::time::Duration;

use crate::{AdbOutput, AdbRunner, Result};

pub const SERIAL: &str = "FAKE0001";
pub const WIDTH: u32 = 108;
pub const HEIGHT: u32 = 240;

/// A chat screen: a title, a password field, a focused message box and a
/// send button whose icon has no text (its button's label says "Gönder").
pub const CHAT_UI: &str = r#"<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation="0"><node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="com.whatsapp" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[0,0][1080,2400]"><node index="0" text="Ayşe &amp; Co &lt;3" resource-id="com.whatsapp:id/conversation_contact_name" class="android.widget.TextView" package="com.whatsapp" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[200,100][800,200]" /><node index="1" text="" resource-id="com.whatsapp:id/pin" class="android.widget.EditText" package="com.whatsapp" content-desc="" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="false" scrollable="false" long-clickable="false" password="true" selected="false" bounds="[100,1400][1000,1600]" /><node index="2" text="" hint="Mesaj" resource-id="com.whatsapp:id/entry" class="android.widget.EditText" package="com.whatsapp" content-desc="" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="true" scrollable="false" long-clickable="true" password="false" selected="false" bounds="[40,2150][900,2270]" /><node index="3" text="" resource-id="com.whatsapp:id/send_container" class="android.widget.LinearLayout" package="com.whatsapp" content-desc="" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[920,2150][1080,2270]"><node index="0" text="" resource-id="com.whatsapp:id/send_icon" class="android.widget.ImageView" package="com.whatsapp" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[960,2180][1040,2240]" /><node index="1" text="Gönder" resource-id="com.whatsapp:id/send_label" class="android.widget.TextView" package="com.whatsapp" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[920,2240][1080,2270]" /></node></node></hierarchy>
UI hierchary dumped to: /dev/tty"#;

/// The `dumpsys window` lines for WhatsApp in front, unlocked.
pub const WHATSAPP_FOCUS: &str = "  mCurrentFocus=Window{4e1c0a u0 com.whatsapp/com.whatsapp.Conversation}\n  mFocusedApp=ActivityRecord{9a1 u0 com.whatsapp/.Conversation t41}\n  mShowingLockscreen=false mShowingDream=false\n";

/// A valid PNG of the given size.
pub fn png(width: u32, height: u32) -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut buf, width, height);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().expect("png header");
        let data = vec![0x33u8; (width * height * 3) as usize];
        w.write_image_data(&data).expect("png data");
    }
    buf
}

struct Rule {
    key: String,
    out: AdbOutput,
}

/// An adb that answers from rules: the last rule whose key appears in the
/// joined arguments wins; anything else succeeds with no output. Every call
/// is recorded.
#[derive(Default)]
pub struct FakeAdb {
    rules: Vec<Rule>,
    calls: Mutex<Vec<Vec<String>>>,
}

impl FakeAdb {
    pub fn new() -> Self {
        Self::default()
    }

    /// One ready phone (SERIAL) with WhatsApp's chat screen in front.
    pub fn one_phone() -> Self {
        Self::new()
            .respond(
                "devices -l",
                &format!("List of devices attached\n{SERIAL}  device usb:1-1 product:fake model:Fake_Phone device:fake transport_id:1\n\n"),
            )
            .respond_bytes("screencap -p", png(WIDTH, HEIGHT))
            .respond("dumpsys window", WHATSAPP_FOCUS)
            .respond("uiautomator dump /dev/tty", CHAT_UI)
            .respond("ime list -s", "com.google.android.inputmethod.latin/.LatinIME\n")
            .respond("monkey -p", "Events injected: 1\n")
            .respond("wm size", "Physical size: 1080x2400\n")
            .respond(
                "pm list packages",
                "package:com.whatsapp\npackage:com.garanti.cepsubesi\npackage:com.android.settings\n",
            )
    }

    pub fn respond(self, key: &str, stdout: &str) -> Self {
        self.respond_bytes(key, stdout.as_bytes().to_vec())
    }

    pub fn respond_bytes(mut self, key: &str, stdout: Vec<u8>) -> Self {
        self.rules.push(Rule {
            key: key.into(),
            out: AdbOutput {
                status: 0,
                stdout,
                stderr: String::new(),
            },
        });
        self
    }

    pub fn fail(mut self, key: &str, stderr: &str) -> Self {
        self.rules.push(Rule {
            key: key.into(),
            out: AdbOutput {
                status: 1,
                stdout: Vec::new(),
                stderr: stderr.into(),
            },
        });
        self
    }

    /// Every call so far, as argument lists.
    pub fn calls(&self) -> Vec<Vec<String>> {
        self.calls.lock().map(|c| c.clone()).unwrap_or_default()
    }

    /// The commands sent to the phone's shell that change something (reads
    /// such as dumpsys, ime list and settings get are left out).
    pub fn shell_calls(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter(|c| c.len() >= 4 && c[2] == "shell")
            .map(|c| c[3].clone())
            .filter(|c| {
                !c.starts_with("dumpsys")
                    && !c.starts_with("uiautomator")
                    && !c.starts_with("rm -f")
                    && !c.starts_with("wm size")
                    && !c.starts_with("pm list")
            })
            .collect()
    }
}

impl AdbRunner for FakeAdb {
    fn run(&self, args: &[String], _timeout: Duration) -> Result<AdbOutput> {
        if let Ok(mut c) = self.calls.lock() {
            c.push(args.to_vec());
        }
        let joined = args.join(" ");
        Ok(self
            .rules
            .iter()
            .rev()
            .find(|r| joined.contains(&r.key))
            .map(|r| r.out.clone())
            .unwrap_or_default())
    }
}

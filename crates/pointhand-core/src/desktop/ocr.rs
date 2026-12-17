// SPDX-License-Identifier: Apache-2.0
//! Read the words a window shows, on this PC, without sending the picture anywhere:
//! the window's own pixels go to Windows' built-in text recognition (Windows.Media.Ocr).
//! For what UI Automation cannot name: text inside a video, a picture, a canvas.
use std::time::Instant;

use serde_json::{json, Value};
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

use super::windows_ops::window_param;
use super::{describe, Session};

impl Session {
    /// `{window_id}` -> `{lines: [{text, x, y, w, h}], ms}`; x/y are the line's
    /// center relative to the window, ready for `click {window_id, x, y}`.
    pub fn read_text(&mut self, params: &Value) -> Result<Value, String> {
        let window_id = window_param(params)?;
        self.ensure_allowed(window_id)?;
        crate::check_running()?;
        let started = Instant::now();
        let info = describe(window_id as isize).ok_or("window is not open")?;
        let image = crate::window_capture::capture_window(window_id as isize)?;
        let captured = started.elapsed().as_millis() as u64;
        let bitmap = to_bitmap(&image.rgba, image.width, image.height)?;
        let engine = engine()?;
        let result = engine
            .RecognizeAsync(&bitmap)
            .and_then(|op| op.join())
            .map_err(|e| e.to_string())?;
        let mut lines = Vec::new();
        for line in result.Lines().map_err(|e| e.to_string())? {
            let text = line.Text().map(|t| t.to_string()).unwrap_or_default();
            let (mut l, mut t, mut r, mut b) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for word in line.Words().map_err(|e| e.to_string())? {
                let Ok(rect) = word.BoundingRect() else {
                    continue;
                };
                l = l.min(rect.X);
                t = t.min(rect.Y);
                r = r.max(rect.X + rect.Width);
                b = b.max(rect.Y + rect.Height);
            }
            if text.trim().is_empty() || l > r {
                continue;
            }
            // image pixels -> window-relative: the capture may start inside the frame
            let dx = image.left - info.left;
            let dy = image.top - info.top;
            lines.push(json!({
                "text": text,
                "x": dx + ((l + r) / 2.0) as i32,
                "y": dy + ((t + b) / 2.0) as i32,
                "w": (r - l) as i32,
                "h": (b - t) as i32,
            }));
        }
        Ok(json!({
            "window_id": window_id,
            "lines": lines,
            "capture_ms": captured,
            "ms": started.elapsed().as_millis() as u64,
        }))
    }
}

/// The user's own language when Windows has its text recognition, else any installed one.
fn engine() -> Result<OcrEngine, String> {
    if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
        return Ok(engine);
    }
    for tag in ["tr-TR", "en-US"] {
        let Ok(language) = Language::CreateLanguage(&tag.into()) else {
            continue;
        };
        if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&language) {
            return Ok(engine);
        }
    }
    Err("Windows text recognition is not installed for any language on this PC".into())
}

fn to_bitmap(rgba: &[u8], width: u32, height: u32) -> Result<SoftwareBitmap, String> {
    let mut bgra = rgba.to_vec();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let writer = DataWriter::new().map_err(|e| e.to_string())?;
    writer.WriteBytes(&bgra).map_err(|e| e.to_string())?;
    let buffer = writer.DetachBuffer().map_err(|e| e.to_string())?;
    SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        width as i32,
        height as i32,
        BitmapAlphaMode::Premultiplied,
    )
    .map_err(|e| e.to_string())
}

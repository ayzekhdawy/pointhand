// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! The tray shows when the microphone is on, even with PointHand hidden: a
//! red dot on the icon and the voice state in the tooltip.

use pointhand_agent::voice::VoiceState;
use tauri::image::Image;
use tauri::AppHandle;

pub const TRAY_ID: &str = "pointhand-tray";
pub const TRAY_PNG: &[u8] = include_bytes!("../icons/128x128.png");

/// The tooltip for a voice state; None when the microphone is off.
pub fn tooltip(state: &VoiceState, dictation: bool) -> Option<String> {
    let what = match state {
        VoiceState::Off => return None,
        VoiceState::Error { .. } => return Some("PointHand — voice stopped (error)".into()),
        VoiceState::Paused => "microphone paused",
        VoiceState::Connecting => "starting the microphone",
        _ if dictation => "dictating (microphone on)",
        VoiceState::Listening => "listening (microphone on)",
        VoiceState::Thinking => "thinking (microphone on)",
        VoiceState::Acting => "working (microphone on)",
    };
    Some(format!("PointHand — {what}"))
}

/// The microphone is open in this state (paused and error count as off).
pub fn mic_on(state: &VoiceState) -> bool {
    !matches!(
        state,
        VoiceState::Off | VoiceState::Paused | VoiceState::Error { .. }
    )
}

/// Paints a red dot with a white ring in the bottom-right corner of an
/// RGBA image (a quarter of its width), the usual "recording" sign.
pub fn with_dot(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut out = rgba.to_vec();
    let size = width.min(height) as f32;
    let r = size * 0.18;
    let ring = r + size * 0.04;
    let (cx, cy) = (width as f32 - ring - 1.0, height as f32 - ring - 1.0);
    for y in 0..height {
        for x in 0..width {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let color = if d <= r {
                [220, 38, 38, 255]
            } else if d <= ring {
                [255, 255, 255, 255]
            } else {
                continue;
            };
            let i = ((y * width + x) * 4) as usize;
            out[i..i + 4].copy_from_slice(&color);
        }
    }
    out
}

pub fn update(app: &AppHandle, state: &VoiceState, dictation: bool) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let Ok(base) = Image::from_bytes(TRAY_PNG) else {
        return;
    };
    let tip = tooltip(state, dictation).unwrap_or_else(|| "PointHand".into());
    let _ = tray.set_tooltip(Some(tip));
    let icon = if mic_on(state) {
        Image::new_owned(
            with_dot(base.rgba(), base.width(), base.height()),
            base.width(),
            base.height(),
        )
    } else {
        base
    };
    let _ = tray.set_icon(Some(icon));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_says_when_the_mic_is_on() {
        assert_eq!(tooltip(&VoiceState::Off, false), None);
        assert!(tooltip(&VoiceState::Listening, false)
            .unwrap()
            .contains("microphone on"));
        assert!(tooltip(&VoiceState::Listening, true)
            .unwrap()
            .contains("dictating"));
        assert!(tooltip(&VoiceState::Paused, false)
            .unwrap()
            .contains("paused"));
        assert!(mic_on(&VoiceState::Thinking));
        assert!(!mic_on(&VoiceState::Paused));
        assert!(!mic_on(&VoiceState::Error {
            message: "x".into(),
            code: None
        }));
    }

    #[test]
    fn the_dot_is_red_in_the_corner_and_leaves_the_rest() {
        let (w, h) = (32u32, 32u32);
        let base = vec![0u8; (w * h * 4) as usize];
        let out = with_dot(&base, w, h);
        let px = |x: u32, y: u32| {
            let i = ((y * w + x) * 4) as usize;
            [out[i], out[i + 1], out[i + 2], out[i + 3]]
        };
        assert_eq!(px(0, 0), [0, 0, 0, 0]);
        assert_eq!(px(w - 8, h - 8), [220, 38, 38, 255]);
        assert_eq!(out.len(), base.len());
    }
}

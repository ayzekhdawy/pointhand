// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Scaling and JPEG encoding of selected frames. No metadata is written
//! beyond the baseline JFIF header (no EXIF, no location, no names).

use jpeg_encoder::{ColorType, Encoder};

/// Long-edge choices offered in Settings.
pub const LONG_EDGES: [u32; 4] = [768, 1024, 1280, 1600];
pub const DEFAULT_LONG_EDGE: u32 = 1280;
pub const DEFAULT_QUALITY: u8 = 70;

/// The nearest offered long edge (unknown values fall back to the default).
pub fn long_edge_setting(value: Option<&str>) -> u32 {
    value
        .and_then(|v| v.trim().parse::<u32>().ok())
        .filter(|v| LONG_EDGES.contains(v))
        .unwrap_or(DEFAULT_LONG_EDGE)
}

/// Output size with the long edge at most max (never upscales).
pub fn fit(width: u32, height: u32, max: u32) -> (u32, u32) {
    let long = width.max(height);
    if long <= max || long == 0 {
        return (width, height);
    }
    let s = max as f64 / long as f64;
    (
        ((width as f64 * s).round() as u32).max(1),
        ((height as f64 * s).round() as u32).max(1),
    )
}

/// Box-filter downscale of an RGBA frame so its long edge is at most max.
pub fn scale_rgba(rgba: &[u8], width: u32, height: u32, max: u32) -> (Vec<u8>, u32, u32) {
    let (ow, oh) = fit(width, height, max);
    if (ow, oh) == (width, height) {
        return (rgba.to_vec(), width, height);
    }
    let (w, h) = (width as usize, height as usize);
    let (ow_, oh_) = (ow as usize, oh as usize);
    let mut out = vec![0u8; ow_ * oh_ * 4];
    for oy in 0..oh_ {
        let y0 = oy * h / oh_;
        let y1 = ((oy + 1) * h / oh_).max(y0 + 1).min(h);
        for ox in 0..ow_ {
            let x0 = ox * w / ow_;
            let x1 = ((ox + 1) * w / ow_).max(x0 + 1).min(w);
            let mut acc = [0u32; 4];
            for y in y0..y1 {
                let row = &rgba[(y * w + x0) * 4..(y * w + x1) * 4];
                for px in row.as_chunks::<4>().0 {
                    for c in 0..4 {
                        acc[c] += px[c] as u32;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            let o = (oy * ow_ + ox) * 4;
            for c in 0..4 {
                out[o + c] = (acc[c] / n) as u8;
            }
        }
    }
    (out, ow, oh)
}

/// Baseline JPEG of an RGBA frame.
pub fn encode_jpeg(rgba: &[u8], width: u32, height: u32, quality: u8) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 || width > u16::MAX as u32 || height > u16::MAX as u32 {
        return Err("frame size is out of range".into());
    }
    if rgba.len() != width as usize * height as usize * 4 {
        return Err("frame buffer has the wrong size".into());
    }
    let mut out = Vec::with_capacity(rgba.len() / 10);
    Encoder::new(&mut out, quality.clamp(1, 100))
        .encode(rgba, width as u16, height as u16, ColorType::Rgba)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_without_upscaling() {
        assert_eq!(fit(1920, 1080, 1280), (1280, 720));
        assert_eq!(fit(1080, 1920, 768), (432, 768));
        assert_eq!(fit(800, 600, 1280), (800, 600));
        assert_eq!(long_edge_setting(Some("1024")), 1024);
        assert_eq!(long_edge_setting(Some("999")), 1280);
        assert_eq!(long_edge_setting(None), 1280);
    }

    #[test]
    fn scales_by_averaging() {
        // 4x2 frame, left half black, right half white -> 2x1.
        let mut f = Vec::new();
        for _ in 0..2 {
            for x in 0..4 {
                let v = if x < 2 { 0 } else { 255 };
                f.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let (out, w, h) = scale_rgba(&f, 4, 2, 2);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out, vec![0, 0, 0, 255, 255, 255, 255, 255]);
    }

    #[test]
    fn jpeg_has_no_exif() {
        let f = vec![128u8; 64 * 32 * 4];
        let j = encode_jpeg(&f, 64, 32, 70).unwrap();
        assert_eq!(&j[..2], &[0xFF, 0xD8]);
        assert_eq!(&j[j.len() - 2..], &[0xFF, 0xD9]);
        assert!(
            !j.windows(2).any(|w| w == [0xFF, 0xE1]),
            "APP1/EXIF segment"
        );
        assert!(encode_jpeg(&f, 64, 31, 70).is_err());
    }
}

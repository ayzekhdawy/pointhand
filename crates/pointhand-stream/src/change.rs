// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Change detection on a 64x36 luminance thumbnail.
//!
//! Each frame is reduced to 64x36 average-luminance cells and compared with
//! the last frame that was sent. Cells under the cursor (now and in the sent
//! frame) and under other masked areas are ignored, so a moving pointer alone
//! never sends a frame. One cell is about 30x30 px on a 1080p screen, so a
//! single typed character still changes it.

use crate::Rect;

pub const GRID_W: usize = 64;
pub const GRID_H: usize = 36;
pub const CELLS: usize = GRID_W * GRID_H;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChangeConfig {
    /// Smallest luminance difference (0-255) that counts for a cell.
    pub cell_delta: u8,
    /// Cells that must change before a frame counts as changed.
    pub min_cells: usize,
}

impl Default for ChangeConfig {
    fn default() -> Self {
        Self {
            cell_delta: 6,
            min_cells: 1,
        }
    }
}

/// Average luminance per cell of an RGBA frame (row-major, 4 bytes a pixel).
/// Samples a few pixels per cell row and column, so a 4K frame stays cheap.
pub fn downscale(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut out = vec![0u8; CELLS];
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return out;
    }
    for gy in 0..GRID_H {
        let y0 = gy * h / GRID_H;
        let y1 = ((gy + 1) * h / GRID_H).max(y0 + 1).min(h);
        let sy = ((y1 - y0) / 8).max(1);
        for gx in 0..GRID_W {
            let x0 = gx * w / GRID_W;
            let x1 = ((gx + 1) * w / GRID_W).max(x0 + 1).min(w);
            let sx = ((x1 - x0) / 8).max(1);
            let (mut sum, mut n) = (0u32, 0u32);
            let mut y = y0;
            while y < y1 {
                let mut x = x0;
                while x < x1 {
                    let i = (y * w + x) * 4;
                    let (r, g, b) = (rgba[i] as u32, rgba[i + 1] as u32, rgba[i + 2] as u32);
                    sum += (54 * r + 183 * g + 19 * b) >> 8;
                    n += 1;
                    x += sx;
                }
                y += sy;
            }
            out[gy * GRID_W + gx] = (sum / n.max(1)) as u8;
        }
    }
    out
}

/// Cells touched by any of the rectangles (frame pixels).
pub fn mask_cells(rects: &[Rect], width: u32, height: u32) -> Vec<bool> {
    let mut mask = vec![false; CELLS];
    if width == 0 || height == 0 {
        return mask;
    }
    let (w, h) = (width as i64, height as i64);
    for r in rects {
        if r.w <= 0 || r.h <= 0 {
            continue;
        }
        let x0 = (r.x as i64).clamp(0, w - 1);
        let y0 = (r.y as i64).clamp(0, h - 1);
        let x1 = (r.x as i64 + r.w as i64 - 1).clamp(0, w - 1);
        let y1 = (r.y as i64 + r.h as i64 - 1).clamp(0, h - 1);
        if r.x as i64 >= w
            || r.y as i64 >= h
            || (r.x as i64 + r.w as i64) <= 0
            || (r.y as i64 + r.h as i64) <= 0
        {
            continue;
        }
        let (gx0, gx1) = (
            (x0 * GRID_W as i64 / w) as usize,
            (x1 * GRID_W as i64 / w) as usize,
        );
        let (gy0, gy1) = (
            (y0 * GRID_H as i64 / h) as usize,
            (y1 * GRID_H as i64 / h) as usize,
        );
        for gy in gy0..=gy1 {
            for gx in gx0..=gx1 {
                mask[gy * GRID_W + gx] = true;
            }
        }
    }
    mask
}

/// Cells that differ by at least delta and are not masked.
pub fn changed_cells(a: &[u8], b: &[u8], mask: &[bool], delta: u8) -> usize {
    a.iter()
        .zip(b)
        .enumerate()
        .filter(|(i, (x, y))| !mask.get(*i).copied().unwrap_or(false) && x.abs_diff(**y) >= delta)
        .count()
}

/// Compares new thumbnails with the last sent one.
#[derive(Debug, Default)]
pub struct ChangeDetector {
    pub config: ChangeConfig,
    sent: Option<(Vec<u8>, Vec<bool>)>,
}

impl ChangeDetector {
    pub fn new(config: ChangeConfig) -> Self {
        Self { config, sent: None }
    }

    /// True when the frame differs from the last sent frame outside the masks
    /// (or nothing was sent yet).
    pub fn changed(&self, luma: &[u8], mask: &[bool]) -> bool {
        let Some((last, last_mask)) = &self.sent else {
            return true;
        };
        let both: Vec<bool> = mask.iter().zip(last_mask).map(|(a, b)| *a || *b).collect();
        changed_cells(last, luma, &both, self.config.cell_delta) >= self.config.min_cells.max(1)
    }

    /// Remembers the frame that was just sent.
    pub fn accept(&mut self, luma: Vec<u8>, mask: Vec<bool>) {
        self.sent = Some((luma, mask));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn frame(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
        let mut v = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..w * h {
            v.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
        v
    }

    pub fn fill(f: &mut [u8], w: u32, r: Rect, rgb: [u8; 3]) {
        for y in r.y..r.y + r.h {
            for x in r.x..r.x + r.w {
                let i = ((y as u32 * w + x as u32) * 4) as usize;
                f[i..i + 3].copy_from_slice(&rgb);
            }
        }
    }

    const W: u32 = 1920;
    const H: u32 = 1080;

    fn sent(det: &mut ChangeDetector, f: &[u8], mask: &[Rect]) {
        det.accept(downscale(f, W, H), mask_cells(mask, W, H));
    }

    #[test]
    fn identical_frames_are_not_sent() {
        let f = frame(W, H, [240, 240, 240]);
        let mut d = ChangeDetector::default();
        assert!(d.changed(&downscale(&f, W, H), &mask_cells(&[], W, H)));
        sent(&mut d, &f, &[]);
        assert!(!d.changed(&downscale(&f, W, H), &mask_cells(&[], W, H)));
    }

    #[test]
    fn cursor_wiggle_is_not_sent() {
        let bg = frame(W, H, [240, 240, 240]);
        let c1 = Rect::new(500, 400, 32, 32);
        let c2 = Rect::new(560, 430, 32, 32);
        let mut f1 = bg.clone();
        fill(&mut f1, W, Rect::new(504, 404, 12, 20), [0, 0, 0]);
        let mut f2 = bg.clone();
        fill(&mut f2, W, Rect::new(564, 434, 12, 20), [0, 0, 0]);
        let mut d = ChangeDetector::default();
        sent(&mut d, &f1, &[c1]);
        assert!(!d.changed(&downscale(&f2, W, H), &mask_cells(&[c2], W, H)));
        // Without the masks the same frames would count.
        let mut raw = ChangeDetector::default();
        sent(&mut raw, &f1, &[]);
        assert!(raw.changed(&downscale(&f2, W, H), &mask_cells(&[], W, H)));
    }

    #[test]
    fn a_dialog_is_sent() {
        let bg = frame(W, H, [240, 240, 240]);
        let mut f = bg.clone();
        fill(&mut f, W, Rect::new(760, 440, 400, 200), [40, 40, 60]);
        let mut d = ChangeDetector::default();
        sent(&mut d, &bg, &[]);
        assert!(d.changed(&downscale(&f, W, H), &mask_cells(&[], W, H)));
    }

    #[test]
    fn one_typed_character_is_seen() {
        let bg = frame(W, H, [255, 255, 255]);
        let mut f = bg.clone();
        fill(&mut f, W, Rect::new(301, 201, 8, 16), [0, 0, 0]);
        let mut d = ChangeDetector::default();
        sent(&mut d, &bg, &[]);
        assert!(d.changed(&downscale(&f, W, H), &mask_cells(&[], W, H)));
    }

    #[test]
    fn masks_clip_to_the_frame() {
        let m = mask_cells(
            &[Rect::new(-50, -50, 60, 60), Rect::new(5000, 10, 5, 5)],
            W,
            H,
        );
        assert!(m[0]);
        assert_eq!(m.iter().filter(|x| **x).count(), 1);
        assert!(!mask_cells(&[Rect::new(10, 10, 0, 5)], W, H)
            .iter()
            .any(|x| *x));
    }
}

// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy.
//! On-screen annotations: text bubbles, arrows, circles, rectangles,
//! element highlights, freehand paths and a spotlight.
//!
//! Everything here is plain Rust so it can be tested anywhere: the model and
//! store, coordinate conversion, and an anti-aliased software rasteriser
//! into premultiplied BGRA. The overlay thread draws text with GDI on top
//! and presents the result in a click-through window that is excluded from
//! screen capture.

use serde_json::{json, Value};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Brand colours (RGB).
pub const INDIGO: [u8; 3] = [0x3B, 0x2B, 0xE0];
pub const CYAN: [u8; 3] = [0x19, 0xD3, 0xF0];
pub const AMBER: [u8; 3] = [0xFF, 0xB0, 0x20];
pub const CORAL: [u8; 3] = [0xFF, 0x4D, 0x5E];
pub const BUBBLE: [u8; 3] = [0x0E, 0x0F, 0x1A];

/// Most annotations kept at once.
pub const MAX_ANNOTATIONS: usize = 64;
/// Longest text kept per annotation.
pub const MAX_TEXT: usize = 500;
/// Longest time an annotation stays up.
pub const MAX_TTL_MS: u64 = 10 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Arrow,
    Circle,
    Rect,
    Highlight,
    Path,
    Spotlight,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "text" => Kind::Text,
            "arrow" => Kind::Arrow,
            "circle" => Kind::Circle,
            "rect" => Kind::Rect,
            "highlight" => Kind::Highlight,
            "path" => Kind::Path,
            "spotlight" => Kind::Spotlight,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::Arrow => "arrow",
            Kind::Circle => "circle",
            Kind::Rect => "rect",
            Kind::Highlight => "highlight",
            Kind::Path => "path",
            Kind::Spotlight => "spotlight",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub stroke: [u8; 3],
    pub fill: Option<[u8; 3]>,
    pub text_color: [u8; 3],
    pub background: [u8; 3],
    pub width: f32,
    pub font_size: i32,
}

impl Style {
    fn default_for(kind: Kind) -> Self {
        let stroke = match kind {
            Kind::Highlight => CYAN,
            Kind::Arrow | Kind::Path => AMBER,
            Kind::Circle | Kind::Rect => INDIGO,
            Kind::Text | Kind::Spotlight => INDIGO,
        };
        Self {
            stroke,
            fill: None,
            text_color: [255, 255, 255],
            background: BUBBLE,
            width: 4.0,
            font_size: 18,
        }
    }
}

/// One annotation in physical screen pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Annotation {
    pub id: String,
    pub kind: Kind,
    /// Box for text, circle, rect, highlight and the spotlight hole.
    pub rect: (f32, f32, f32, f32),
    /// Points for arrow (from, to) and path.
    pub points: Vec<(f32, f32)>,
    pub style: Style,
    pub text: String,
    pub ttl: Option<Duration>,
    pub z: i32,
    pub created: Instant,
}

impl Annotation {
    pub fn expired(&self, now: Instant) -> bool {
        self.ttl
            .is_some_and(|t| now.duration_since(self.created) >= t)
    }

    /// Screen area this annotation paints, padded for strokes and glow.
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        let pad = self.style.width * 2.0 + 12.0;
        let (mut l, mut t, mut r, mut b) = if self.points.is_empty() {
            (
                self.rect.0,
                self.rect.1,
                self.rect.0 + self.rect.2,
                self.rect.1 + self.rect.3,
            )
        } else {
            self.points.iter().fold(
                (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
                |(l, t, r, b), &(x, y)| (l.min(x), t.min(y), r.max(x), b.max(y)),
            )
        };
        if self.kind == Kind::Arrow {
            // Room for the head.
            l -= 24.0;
            t -= 24.0;
            r += 24.0;
            b += 24.0;
        }
        (l - pad, t - pad, r + pad, b + pad)
    }
}

/// Where request coordinates come from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Space {
    /// Screen position of pixel (0, 0).
    pub origin: (f32, f32),
    /// Request pixels per physical pixel (a 0.5 screenshot means 0.5).
    pub scale: f32,
}

impl Space {
    pub const SCREEN: Space = Space {
        origin: (0.0, 0.0),
        scale: 1.0,
    };

    pub fn to_screen(&self, x: f32, y: f32) -> (f32, f32) {
        let s = if self.scale > 0.0 { self.scale } else { 1.0 };
        (self.origin.0 + x / s, self.origin.1 + y / s)
    }

    pub fn len_to_screen(&self, v: f32) -> f32 {
        let s = if self.scale > 0.0 { self.scale } else { 1.0 };
        v / s
    }
}

fn color(v: Option<&Value>) -> Option<[u8; 3]> {
    let s = v?.as_str()?.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(s, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

fn num(v: &Value, key: &str) -> Option<f32> {
    v.get(key)
        .and_then(Value::as_f64)
        .map(|f| f as f32)
        .filter(|f| f.is_finite())
}

fn point(v: &Value) -> Option<(f32, f32)> {
    let a = v.as_array()?;
    let x = a.first()?.as_f64()? as f32;
    let y = a.get(1)?.as_f64()? as f32;
    (x.is_finite() && y.is_finite()).then_some((x, y))
}

/// Builds an annotation from one request object. `element_rect` is the
/// target element's screen rectangle (left, top, right, bottom) when the
/// request named an element.
pub fn parse(
    v: &Value,
    space: Space,
    element_rect: Option<(f32, f32, f32, f32)>,
    now: Instant,
) -> Result<Annotation, String> {
    let kind_name = v.get("kind").and_then(Value::as_str).unwrap_or("");
    let kind =
        Kind::parse(kind_name).ok_or_else(|| format!("unknown annotation kind {kind_name:?}"))?;
    let mut style = Style::default_for(kind);
    if let Some(c) = color(v.get("color")) {
        style.stroke = c;
    }
    style.fill = color(v.get("fill"));
    if let Some(c) = color(v.get("text_color")) {
        style.text_color = c;
    }
    if let Some(c) = color(v.get("background")) {
        style.background = c;
    }
    if let Some(w) = num(v, "stroke_width") {
        style.width = w.clamp(1.0, 24.0);
    }
    if let Some(f) = num(v, "font_size") {
        style.font_size = (f as i32).clamp(10, 72);
    }
    let text: String = v
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .take(MAX_TEXT)
        .collect();
    let ttl = v
        .get("ttl_ms")
        .and_then(Value::as_u64)
        .map(|ms| Duration::from_millis(ms.clamp(100, MAX_TTL_MS)));
    let z = v
        .get("z")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .clamp(-100, 100) as i32;

    let mut rect = (0.0, 0.0, 0.0, 0.0);
    let mut points = Vec::new();
    match kind {
        Kind::Arrow => {
            let from = v
                .get("from")
                .and_then(point)
                .ok_or("arrow needs from: [x, y]")?;
            let to = match (v.get("to").and_then(point), element_rect) {
                (Some(p), _) => space.to_screen(p.0, p.1),
                (None, Some((l, t, r, b))) => ((l + r) / 2.0, (t + b) / 2.0),
                _ => return Err("arrow needs to: [x, y] or an element".into()),
            };
            points = vec![space.to_screen(from.0, from.1), to];
        }
        Kind::Path => {
            let pts = v
                .get("points")
                .and_then(Value::as_array)
                .ok_or("path needs points")?;
            points = pts
                .iter()
                .filter_map(point)
                .take(2000)
                .map(|(x, y)| space.to_screen(x, y))
                .collect();
            if points.len() < 2 {
                return Err("path needs at least 2 points".into());
            }
        }
        _ => {
            rect = match element_rect {
                Some((l, t, r, b)) => (l, t, (r - l).max(1.0), (b - t).max(1.0)),
                None => {
                    let x = num(v, "x").ok_or_else(|| format!("{} needs x and y", kind.name()))?;
                    let y = num(v, "y").ok_or_else(|| format!("{} needs x and y", kind.name()))?;
                    let (sx, sy) = space.to_screen(x, y);
                    let w = space.len_to_screen(num(v, "width").unwrap_or(0.0).max(0.0));
                    let h = space.len_to_screen(num(v, "height").unwrap_or(0.0).max(0.0));
                    (sx, sy, w, h)
                }
            };
            if kind == Kind::Text {
                if text.is_empty() {
                    return Err("text needs text".into());
                }
                let (w, h) = bubble_size(&text, style.font_size);
                if let Some((l, _, _, b)) = element_rect {
                    // A bubble for an element sits just below it.
                    rect = (l, b + 10.0, w, h);
                }
                if rect.2 < 1.0 {
                    rect.2 = w;
                }
                if rect.3 < 1.0 {
                    rect.3 = h;
                }
            } else if rect.2 < 1.0 || rect.3 < 1.0 {
                return Err(format!("{} needs width and height", kind.name()));
            }
        }
    }
    Ok(Annotation {
        id: v
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .take(64)
            .collect(),
        kind,
        rect,
        points,
        style,
        text,
        ttl,
        z,
        created: now,
    })
}

/// Estimated bubble size for one or more lines of text.
pub fn bubble_size(text: &str, font_size: i32) -> (f32, f32) {
    let lines: Vec<&str> = text.lines().collect();
    let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f32;
    let f = font_size as f32;
    let w = (longest * f * 0.56 + 28.0).min(640.0);
    let h = lines.len().max(1) as f32 * f * 1.35 + 18.0;
    (w, h)
}

/// The live annotations. `generation` changes whenever they do.
#[derive(Default)]
pub struct Store {
    items: Vec<Annotation>,
    next: u64,
    pub generation: u64,
}

impl Store {
    /// Adds an annotation, or replaces the one with the same id. Returns its id.
    pub fn upsert(&mut self, mut a: Annotation) -> Result<String, String> {
        if a.id.is_empty() {
            self.next += 1;
            a.id = format!("a{}", self.next);
        }
        let id = a.id.clone();
        if let Some(slot) = self.items.iter_mut().find(|x| x.id == id) {
            *slot = a;
        } else {
            if self.items.len() >= MAX_ANNOTATIONS {
                return Err(format!(
                    "at most {MAX_ANNOTATIONS} annotations; clear some first"
                ));
            }
            self.items.push(a);
        }
        self.generation += 1;
        Ok(id)
    }

    /// Removes these ids, or everything when `ids` is None. Returns how many.
    pub fn clear(&mut self, ids: Option<&[String]>) -> usize {
        let before = self.items.len();
        match ids {
            Some(ids) => self.items.retain(|a| !ids.contains(&a.id)),
            None => self.items.clear(),
        }
        let removed = before - self.items.len();
        if removed > 0 {
            self.generation += 1;
        }
        removed
    }

    /// Drops expired annotations; true when something changed.
    pub fn expire(&mut self, now: Instant) -> bool {
        let before = self.items.len();
        self.items.retain(|a| !a.expired(now));
        let changed = self.items.len() != before;
        if changed {
            self.generation += 1;
        }
        changed
    }

    /// Annotations in paint order (z, then age).
    pub fn ordered(&self) -> Vec<Annotation> {
        let mut v = self.items.clone();
        v.sort_by_key(|a| a.z);
        v
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn summary(&self) -> Value {
        json!(self
            .items
            .iter()
            .map(|a| json!({ "id": a.id, "kind": a.kind.name() }))
            .collect::<Vec<_>>())
    }
}

pub static STORE: LazyLock<Mutex<Store>> = LazyLock::new(|| Mutex::new(Store::default()));

// ─── Rasteriser ─────────────────────────────────────────────────────────────

/// Premultiplied BGRA canvas positioned at `origin` on the screen.
pub struct Canvas {
    pub origin: (i32, i32),
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}

/// Text the overlay draws with GDI after the shapes.
#[derive(Clone, Debug, PartialEq)]
pub struct TextJob {
    /// Canvas-relative box.
    pub rect: (i32, i32, i32, i32),
    pub text: String,
    pub font_size: i32,
    pub color: [u8; 3],
}

fn over(p: &mut [u8], i: usize, rgb: [u8; 3], alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let inv = 1.0 - a;
    // BGRA, premultiplied.
    p[i] = (rgb[2] as f32 * a + p[i] as f32 * inv).round() as u8;
    p[i + 1] = (rgb[1] as f32 * a + p[i + 1] as f32 * inv).round() as u8;
    p[i + 2] = (rgb[0] as f32 * a + p[i + 2] as f32 * inv).round() as u8;
    p[i + 3] = (255.0 * a + p[i + 3] as f32 * inv).round() as u8;
}

fn coverage(signed_distance: f32) -> f32 {
    (0.5 - signed_distance).clamp(0.0, 1.0)
}

/// Signed distance to a rounded rectangle (negative inside).
fn rounded_rect_sd(x: f32, y: f32, r: (f32, f32, f32, f32), radius: f32) -> f32 {
    let cx = r.0 + r.2 / 2.0;
    let cy = r.1 + r.3 / 2.0;
    let hx = r.2 / 2.0 - radius;
    let hy = r.3 / 2.0 - radius;
    let dx = (x - cx).abs() - hx.max(0.0);
    let dy = (y - cy).abs() - hy.max(0.0);
    let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
    outside + dx.max(dy).min(0.0) - radius
}

fn ellipse_sd(x: f32, y: f32, r: (f32, f32, f32, f32)) -> f32 {
    let rx = (r.2 / 2.0).max(0.5);
    let ry = (r.3 / 2.0).max(0.5);
    let nx = (x - r.0 - rx) / rx;
    let ny = (y - r.1 - ry) / ry;
    let k = (nx * nx + ny * ny).sqrt();
    (k - 1.0) * rx.min(ry)
}

fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let len2 = vx * vx + vy * vy;
    let t = if len2 > 0.0 {
        (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (qx, qy) = (a.0 + t * vx, a.1 + t * vy);
    ((p.0 - qx).powi(2) + (p.1 - qy).powi(2)).sqrt()
}

fn triangle_sd(p: (f32, f32), t: [(f32, f32); 3]) -> f32 {
    let inside = {
        let s =
            |a: (f32, f32), b: (f32, f32)| (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
        let (d1, d2, d3) = (s(t[0], t[1]), s(t[1], t[2]), s(t[2], t[0]));
        !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
    };
    let d = segment_distance(p, t[0], t[1])
        .min(segment_distance(p, t[1], t[2]))
        .min(segment_distance(p, t[2], t[0]));
    if inside {
        -d
    } else {
        d
    }
}

impl Canvas {
    pub fn new(origin: (i32, i32), width: i32, height: i32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        Self {
            origin,
            width: w,
            height: h,
            pixels: vec![0; (w * h * 4) as usize],
        }
    }

    /// Paints `f(x, y)` → (colour, alpha) over a screen-space box.
    fn shade(
        &mut self,
        b: (f32, f32, f32, f32),
        mut f: impl FnMut(f32, f32) -> Option<([u8; 3], f32)>,
    ) {
        let x0 = ((b.0.floor() as i32) - self.origin.0).clamp(0, self.width);
        let y0 = ((b.1.floor() as i32) - self.origin.1).clamp(0, self.height);
        let x1 = ((b.2.ceil() as i32) - self.origin.0).clamp(0, self.width);
        let y1 = ((b.3.ceil() as i32) - self.origin.1).clamp(0, self.height);
        for py in y0..y1 {
            for px in x0..x1 {
                let sx = (px + self.origin.0) as f32 + 0.5;
                let sy = (py + self.origin.1) as f32 + 0.5;
                if let Some((rgb, a)) = f(sx, sy) {
                    let i = ((py * self.width + px) * 4) as usize;
                    over(&mut self.pixels, i, rgb, a);
                }
            }
        }
    }

    pub fn alpha_at(&self, x: i32, y: i32) -> u8 {
        let (px, py) = (x - self.origin.0, y - self.origin.1);
        if px < 0 || py < 0 || px >= self.width || py >= self.height {
            return 0;
        }
        self.pixels[((py * self.width + px) * 4 + 3) as usize]
    }

    /// Paints one annotation; returns the text it still needs.
    pub fn paint(&mut self, a: &Annotation) -> Option<TextJob> {
        let s = &a.style;
        let w = s.width;
        let b = a.bounds();
        match a.kind {
            Kind::Rect | Kind::Highlight => {
                let radius = if a.kind == Kind::Highlight { 8.0 } else { 2.0 };
                let r = a.rect;
                let fill = s.fill.or((a.kind == Kind::Highlight).then_some(s.stroke));
                let fill_alpha = if s.fill.is_some() { 0.35 } else { 0.12 };
                let glow = a.kind == Kind::Highlight;
                self.shade(b, |x, y| {
                    let d = rounded_rect_sd(x, y, r, radius);
                    let stroke = coverage(d.abs() - w / 2.0);
                    if stroke > 0.0 {
                        return Some((s.stroke, stroke));
                    }
                    if d < 0.0 {
                        return fill.map(|c| (c, fill_alpha));
                    }
                    if glow && d < w * 2.0 + 8.0 {
                        return Some((s.stroke, 0.25 * (1.0 - d / (w * 2.0 + 8.0))));
                    }
                    None
                });
            }
            Kind::Circle => {
                let r = a.rect;
                self.shade(b, |x, y| {
                    let d = ellipse_sd(x, y, r);
                    let stroke = coverage(d.abs() - w / 2.0);
                    if stroke > 0.0 {
                        Some((s.stroke, stroke))
                    } else if d < 0.0 {
                        s.fill.map(|c| (c, 0.35))
                    } else {
                        None
                    }
                });
            }
            Kind::Arrow | Kind::Path => {
                let pts = a.points.clone();
                let head = if a.kind == Kind::Arrow && pts.len() >= 2 {
                    let (from, to) = (pts[0], pts[1]);
                    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
                    let len = (dx * dx + dy * dy).sqrt().max(1.0);
                    let (ux, uy) = (dx / len, dy / len);
                    let size = (w * 4.0 + 8.0).min(len * 0.6).max(8.0);
                    let base = (to.0 - ux * size, to.1 - uy * size);
                    Some([
                        to,
                        (base.0 - uy * size * 0.55, base.1 + ux * size * 0.55),
                        (base.0 + uy * size * 0.55, base.1 - ux * size * 0.55),
                    ])
                } else {
                    None
                };
                // The shaft stops at the head's base so the tip stays sharp.
                let mut shaft = pts.clone();
                if let (Some(h), true) = (head, shaft.len() >= 2) {
                    shaft[1] = ((h[1].0 + h[2].0) / 2.0, (h[1].1 + h[2].1) / 2.0);
                }
                self.shade(b, |x, y| {
                    let mut d = f32::MAX;
                    for seg in shaft.windows(2) {
                        d = d.min(segment_distance((x, y), seg[0], seg[1]));
                    }
                    let mut cov = coverage(d - w / 2.0);
                    if let Some(t) = head {
                        cov = cov.max(coverage(triangle_sd((x, y), t)));
                    }
                    (cov > 0.0).then_some((s.stroke, cov))
                });
            }
            Kind::Spotlight => {
                let r = a.rect;
                let all = (
                    self.origin.0 as f32,
                    self.origin.1 as f32,
                    (self.origin.0 + self.width) as f32,
                    (self.origin.1 + self.height) as f32,
                );
                self.shade(all, |x, y| {
                    let d = rounded_rect_sd(x, y, r, 10.0);
                    // Soft 6 px edge around the bright hole.
                    let dim = ((d + 3.0) / 6.0).clamp(0.0, 1.0) * 0.55;
                    (dim > 0.0).then_some(([0, 0, 0], dim))
                });
            }
            Kind::Text => {
                let r = a.rect;
                let bg = s.background;
                self.shade(b, |x, y| {
                    let d = rounded_rect_sd(x, y, r, 10.0);
                    let edge = coverage(d.abs() - 0.75);
                    if edge > 0.0 && d >= -1.0 {
                        return Some((s.stroke, edge * 0.9));
                    }
                    (d < 0.0).then_some((bg, 0.9))
                });
                return Some(TextJob {
                    rect: (
                        r.0 as i32 - self.origin.0 + 14,
                        r.1 as i32 - self.origin.1 + 9,
                        (r.0 + r.2) as i32 - self.origin.0 - 14,
                        (r.1 + r.3) as i32 - self.origin.1 - 9,
                    ),
                    text: a.text.clone(),
                    font_size: s.font_size,
                    color: s.text_color,
                });
            }
        }
        None
    }
}

/// Screen box covering every annotation, clamped to `screen` (x, y, w, h).
/// A spotlight covers the whole screen.
pub fn layout(items: &[Annotation], screen: (i32, i32, i32, i32)) -> Option<(i32, i32, i32, i32)> {
    if items.is_empty() {
        return None;
    }
    let (sx, sy, sw, sh) = screen;
    if items.iter().any(|a| a.kind == Kind::Spotlight) {
        return Some(screen);
    }
    let (l, t, r, b) = items.iter().map(Annotation::bounds).fold(
        (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
        |acc, b| {
            (
                acc.0.min(b.0),
                acc.1.min(b.1),
                acc.2.max(b.2),
                acc.3.max(b.3),
            )
        },
    );
    let l = (l.floor() as i32).max(sx);
    let t = (t.floor() as i32).max(sy);
    let r = (r.ceil() as i32).min(sx + sw);
    let b = (b.ceil() as i32).min(sy + sh);
    (r > l && b > t).then_some((l, t, r - l, b - t))
}

/// Paints all annotations into one canvas.
pub fn render(
    items: &[Annotation],
    screen: (i32, i32, i32, i32),
) -> Option<(Canvas, Vec<TextJob>)> {
    let (x, y, w, h) = layout(items, screen)?;
    let mut canvas = Canvas::new((x, y), w, h);
    let jobs = items.iter().filter_map(|a| canvas.paint(a)).collect();
    Some((canvas, jobs))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ann(v: Value) -> Annotation {
        parse(&v, Space::SCREEN, None, Instant::now()).unwrap()
    }

    #[test]
    fn converts_window_pixels_on_mixed_dpi_and_negative_monitors() {
        // A half-scale screenshot of a window on a secondary monitor left of the primary.
        let s = Space {
            origin: (-1920.0, 100.0),
            scale: 0.5,
        };
        assert_eq!(s.to_screen(100.0, 50.0), (-1720.0, 200.0));
        assert_eq!(s.len_to_screen(40.0), 80.0);
        // A 125% monitor reports physical pixels; scale 1 maps one to one.
        let s = Space {
            origin: (2400.0, -200.0),
            scale: 1.0,
        };
        assert_eq!(s.to_screen(10.0, 10.0), (2410.0, -190.0));
        assert_eq!(
            Space {
                origin: (0.0, 0.0),
                scale: 0.0
            }
            .to_screen(5.0, 5.0),
            (5.0, 5.0)
        );
        let a = parse(
            &json!({ "kind": "rect", "x": 100, "y": 50, "width": 40, "height": 20 }),
            Space {
                origin: (-1920.0, 100.0),
                scale: 0.5,
            },
            None,
            Instant::now(),
        )
        .unwrap();
        assert_eq!(a.rect, (-1720.0, 200.0, 80.0, 40.0));
    }

    #[test]
    fn parses_every_kind_and_rejects_bad_input() {
        for v in [
            json!({ "kind": "text", "x": 1, "y": 1, "text": "Fırçalar burada" }),
            json!({ "kind": "arrow", "from": [0, 0], "to": [100, 100] }),
            json!({ "kind": "circle", "x": 1, "y": 1, "width": 10, "height": 10, "fill": "#FF4D5E" }),
            json!({ "kind": "rect", "x": 1, "y": 1, "width": 10, "height": 10 }),
            json!({ "kind": "path", "points": [[0, 0], [5, 5], [9, 2]] }),
            json!({ "kind": "spotlight", "x": 1, "y": 1, "width": 10, "height": 10 }),
        ] {
            ann(v);
        }
        let h = parse(
            &json!({ "kind": "highlight" }),
            Space::SCREEN,
            Some((10.0, 20.0, 50.0, 60.0)),
            Instant::now(),
        )
        .unwrap();
        assert_eq!(h.rect, (10.0, 20.0, 40.0, 40.0));
        assert_eq!(h.style.stroke, CYAN);
        let a = parse(
            &json!({ "kind": "arrow", "from": [0, 0] }),
            Space::SCREEN,
            Some((10.0, 10.0, 30.0, 30.0)),
            Instant::now(),
        )
        .unwrap();
        assert_eq!(a.points[1], (20.0, 20.0));
        let bubble = parse(
            &json!({ "kind": "text", "text": "Gönder" }),
            Space::SCREEN,
            Some((10.0, 20.0, 50.0, 60.0)),
            Instant::now(),
        )
        .unwrap();
        assert_eq!((bubble.rect.0, bubble.rect.1), (10.0, 70.0));
        for bad in [
            json!({ "kind": "laser" }),
            json!({ "kind": "rect", "x": 1, "y": 1 }),
            json!({ "kind": "text", "x": 1, "y": 1 }),
            json!({ "kind": "arrow", "to": [1, 1] }),
            json!({ "kind": "path", "points": [[1, 1]] }),
            json!({ "kind": "circle", "y": 1, "width": 3, "height": 3 }),
        ] {
            assert!(
                parse(&bad, Space::SCREEN, None, Instant::now()).is_err(),
                "{bad}"
            );
        }
        let styled = ann(
            json!({ "kind": "text", "x": 0, "y": 0, "text": "a\nbb", "text_color": "#000000", "background": "#FFFFFF", "font_size": 200, "stroke_width": 0.1, "color": "zz" }),
        );
        assert_eq!(styled.style.text_color, [0, 0, 0]);
        assert_eq!(styled.style.background, [255, 255, 255]);
        assert_eq!(styled.style.font_size, 72);
        assert_eq!(styled.style.width, 1.0);
        assert_eq!(styled.style.stroke, INDIGO);
        assert!(styled.rect.3 > styled.style.font_size as f32 * 2.0);
    }

    #[test]
    fn ttl_expiry_and_id_update_semantics() {
        let mut store = Store::default();
        let t0 = Instant::now();
        let mut a = parse(
            &json!({ "kind": "rect", "x": 0, "y": 0, "width": 5, "height": 5, "ttl_ms": 1000 }),
            Space::SCREEN,
            None,
            t0,
        )
        .unwrap();
        let id = store.upsert(a.clone()).unwrap();
        assert_eq!(id, "a1");
        let g = store.generation;
        // Same id replaces, no duplicate.
        a.id = id.clone();
        a.rect = (1.0, 1.0, 9.0, 9.0);
        assert_eq!(store.upsert(a).unwrap(), "a1");
        assert_eq!(store.len(), 1);
        assert!(store.generation > g);
        let named = parse(
            &json!({ "id": "tip", "kind": "text", "x": 0, "y": 0, "text": "hi", "z": 5 }),
            Space::SCREEN,
            None,
            t0,
        )
        .unwrap();
        assert_eq!(store.upsert(named).unwrap(), "tip");
        assert_eq!(store.ordered().last().unwrap().id, "tip");
        assert!(!store.expire(t0 + Duration::from_millis(999)));
        assert!(store.expire(t0 + Duration::from_millis(1000)));
        assert_eq!(store.len(), 1);
        assert_eq!(store.summary()[0]["id"], "tip");
        assert_eq!(store.clear(Some(&["nope".to_string()])), 0);
        assert_eq!(store.clear(None), 1);
        assert!(store.is_empty());
        let a = ann(json!({ "kind": "rect", "x": 0, "y": 0, "width": 5, "height": 5 }));
        for _ in 0..MAX_ANNOTATIONS {
            store.upsert(a.clone()).unwrap();
        }
        assert!(store.upsert(a).is_err());
        let ttl = ann(
            json!({ "kind": "rect", "x": 0, "y": 0, "width": 5, "height": 5, "ttl_ms": 999999999 }),
        );
        assert_eq!(ttl.ttl, Some(Duration::from_millis(MAX_TTL_MS)));
    }

    #[test]
    fn rasterises_shapes_with_clear_insides_and_soft_edges() {
        let screen = (0, 0, 400, 300);
        let rect = ann(
            json!({ "kind": "rect", "x": 50, "y": 50, "width": 100, "height": 60, "stroke_width": 4 }),
        );
        let (c, jobs) = render(std::slice::from_ref(&rect), screen).unwrap();
        assert!(jobs.is_empty());
        assert_eq!(c.alpha_at(50, 80), 255);
        assert_eq!(c.alpha_at(100, 80), 0);
        // Premultiplied: colour never exceeds alpha.
        for p in c.pixels.as_chunks::<4>().0 {
            assert!(p[..3].iter().all(|v| *v <= p[3]));
        }
        let arrow = ann(json!({ "kind": "arrow", "from": [20, 20], "to": [200, 120] }));
        let (c, _) = render(std::slice::from_ref(&arrow), screen).unwrap();
        assert!(c.alpha_at(110, 70) > 200);
        assert!(c.alpha_at(196, 118) > 100);
        assert_eq!(c.alpha_at(20, 120), 0);
        let spot =
            ann(json!({ "kind": "spotlight", "x": 100, "y": 100, "width": 100, "height": 50 }));
        let (c, _) = render(std::slice::from_ref(&spot), screen).unwrap();
        assert_eq!((c.width, c.height), (400, 300));
        assert_eq!(c.alpha_at(150, 125), 0);
        assert!(c.alpha_at(10, 10) > 100);
        let text = ann(json!({ "kind": "text", "x": 10, "y": 10, "text": "Şimdi tıkla" }));
        let (c, jobs) = render(std::slice::from_ref(&text), screen).unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].text, "Şimdi tıkla");
        assert!(c.alpha_at(30, 25) > 200);
        let circle = ann(json!({ "kind": "circle", "x": 0, "y": 0, "width": 100, "height": 100 }));
        let (c, _) = render(std::slice::from_ref(&circle), screen).unwrap();
        assert!(c.alpha_at(50, 1) > 100);
        assert_eq!(c.alpha_at(50, 50), 0);
        let path = ann(json!({ "kind": "path", "points": [[10, 10], [60, 10], [60, 60]] }));
        let (c, _) = render(std::slice::from_ref(&path), screen).unwrap();
        assert!(c.alpha_at(35, 10) > 200 && c.alpha_at(60, 35) > 200 && c.alpha_at(35, 35) == 0);
    }

    #[test]
    fn layout_clamps_to_the_screen() {
        assert!(layout(&[], (0, 0, 10, 10)).is_none());
        let a = ann(json!({ "kind": "rect", "x": -50, "y": -50, "width": 20, "height": 20 }));
        assert!(layout(std::slice::from_ref(&a), (0, 0, 100, 100)).is_none());
        let b = ann(json!({ "kind": "rect", "x": 10, "y": 10, "width": 20, "height": 20 }));
        let (x, y, w, h) = layout(&[b], (-100, 0, 300, 100)).unwrap();
        assert!(x < 10 && y == 0 && w > 20 && h > 20);
    }
}

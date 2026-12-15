// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Live screen stream.
//!
//! Instead of taking a screenshot when asked, PointHand can watch the screen
//! cheaply and send a frame only when something changed, plus a forced pair of
//! frames right after each action and a slow heartbeat when nothing happens.
//! A short text summary of the foreground window's UI (title, focused element,
//! up to 30 numbered controls) goes along as a low-cost "semantic video".
//!
//! Privacy: frames and summaries live in a bounded in-memory ring; nothing is
//! written to disk unless debug recording is turned on, and password fields
//! are never summarised.
//!
//! The engine ([pump::Pump]) is pure and synchronous over a [pump::Source],
//! so it is tested with synthetic frames; the desktop app supplies the source
//! that captures the screen.

pub mod change;
pub mod encode;
pub mod metrics;
pub mod pump;
pub mod rate;
pub mod ring;
pub mod summary;

pub use pump::{Captured, Config, PerceptionEvent, Pump, Source, StreamHandle};

/// A rectangle in pixels: frame pixels for masks, screen pixels for regions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
}

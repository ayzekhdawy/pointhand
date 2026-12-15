// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Stream metrics for Settings → Performance: frames and bytes per minute
//! and capture-to-encoded latency.

use std::collections::VecDeque;

use serde::Serialize;

const WINDOW_MS: u64 = 60_000;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MetricsSnapshot {
    pub frames_per_min: usize,
    pub bytes_per_min: usize,
    /// Median capture-to-encoded time of the last minute's frames.
    pub median_latency_ms: u32,
    pub last_encode_ms: u32,
    pub frames_total: u64,
    pub samples_total: u64,
    pub summaries_total: u64,
    /// Events dropped because nobody read them in time.
    pub dropped_total: u64,
}

#[derive(Debug, Default)]
pub struct Metrics {
    recent: VecDeque<(u64, usize, u32)>,
    last_encode_ms: u32,
    frames_total: u64,
    samples_total: u64,
    summaries_total: u64,
    dropped_total: u64,
}

impl Metrics {
    pub fn sample(&mut self) {
        self.samples_total += 1;
    }

    pub fn summary(&mut self) {
        self.summaries_total += 1;
    }

    pub fn dropped(&mut self) {
        self.dropped_total += 1;
    }

    pub fn frame(&mut self, now: u64, bytes: usize, latency_ms: u32, encode_ms: u32) {
        self.recent.push_back((now, bytes, latency_ms));
        self.last_encode_ms = encode_ms;
        self.frames_total += 1;
        self.trim(now);
    }

    fn trim(&mut self, now: u64) {
        while self
            .recent
            .front()
            .is_some_and(|(t, _, _)| now.saturating_sub(*t) > WINDOW_MS)
        {
            self.recent.pop_front();
        }
    }

    pub fn snapshot(&mut self, now: u64) -> MetricsSnapshot {
        self.trim(now);
        let mut lat: Vec<u32> = self.recent.iter().map(|r| r.2).collect();
        lat.sort_unstable();
        MetricsSnapshot {
            frames_per_min: self.recent.len(),
            bytes_per_min: self.recent.iter().map(|r| r.1).sum(),
            median_latency_ms: lat.get(lat.len() / 2).copied().unwrap_or(0),
            last_encode_ms: self.last_encode_ms,
            frames_total: self.frames_total,
            samples_total: self.samples_total,
            summaries_total: self.summaries_total,
            dropped_total: self.dropped_total,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_the_last_minute() {
        let mut m = Metrics::default();
        m.frame(0, 100, 50, 10);
        m.frame(30_000, 200, 90, 12);
        m.frame(61_000, 300, 70, 14);
        let s = m.snapshot(61_000);
        assert_eq!((s.frames_per_min, s.bytes_per_min), (2, 500));
        assert_eq!(s.median_latency_ms, 90);
        assert_eq!(s.last_encode_ms, 14);
        assert_eq!(s.frames_total, 3);
    }
}

// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! When to send a frame: on change at most max_fps, a forced pair after each
//! action (+150 ms and +600 ms), and a heartbeat at idle_fps.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RateConfig {
    /// Most changed frames per second (the provider's limit; 1.0 by default).
    pub max_fps: f32,
    /// Heartbeat frames per second when nothing changes (0 turns it off).
    pub idle_fps: f32,
    /// Forced frames after an action, in ms.
    pub burst_ms: [u64; 2],
}

impl Default for RateConfig {
    fn default() -> Self {
        Self {
            max_fps: 1.0,
            idle_fps: 0.2,
            burst_ms: [150, 600],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    First,
    Changed,
    AfterAction,
    Heartbeat,
}

#[derive(Debug, Default)]
pub struct RateLimiter {
    pub config: RateConfig,
    last_sent: Option<u64>,
    due: Vec<u64>,
}

fn interval_ms(fps: f32) -> Option<u64> {
    (fps > 0.0 && fps.is_finite()).then(|| (1000.0 / fps).round().max(1.0) as u64)
}

impl RateLimiter {
    pub fn new(config: RateConfig) -> Self {
        Self {
            config,
            last_sent: None,
            due: Vec::new(),
        }
    }

    /// An action ran at now: schedule the forced frames (replacing older ones).
    pub fn mark_action(&mut self, now: u64) {
        self.due = self.config.burst_ms.iter().map(|d| now + d).collect();
    }

    /// Whether to send a frame now, and why.
    pub fn decide(&mut self, now: u64, changed: bool) -> Option<Why> {
        let Some(last) = self.last_sent else {
            return Some(Why::First);
        };
        if self.due.first().is_some_and(|t| *t <= now) {
            self.due.retain(|t| *t > now);
            return Some(Why::AfterAction);
        }
        let since = now.saturating_sub(last);
        if changed && interval_ms(self.config.max_fps).is_some_and(|i| since >= i) {
            return Some(Why::Changed);
        }
        if interval_ms(self.config.idle_fps).is_some_and(|i| since >= i) {
            return Some(Why::Heartbeat);
        }
        None
    }

    pub fn sent(&mut self, now: u64) {
        self.last_sent = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(r: &mut RateLimiter, from: u64, to: u64, step: u64, changed: bool) -> Vec<(u64, Why)> {
        let mut out = Vec::new();
        let mut t = from;
        while t <= to {
            if let Some(w) = r.decide(t, changed) {
                r.sent(t);
                out.push((t, w));
            }
            t += step;
        }
        out
    }

    #[test]
    fn constant_change_is_capped_at_max_fps() {
        let mut r = RateLimiter::default();
        let sent = run(&mut r, 0, 10_000, 50, true);
        assert_eq!(sent[0].1, Why::First);
        assert_eq!(sent.len(), 11, "{sent:?}");
        assert!(sent.windows(2).all(|w| w[1].0 - w[0].0 >= 1000));
    }

    #[test]
    fn idle_screen_gets_a_heartbeat() {
        let mut r = RateLimiter::default();
        let sent = run(&mut r, 0, 20_000, 250, false);
        assert_eq!(
            sent.iter().map(|s| s.0).collect::<Vec<_>>(),
            vec![0, 5000, 10_000, 15_000, 20_000]
        );
        let mut off = RateLimiter::new(RateConfig {
            idle_fps: 0.0,
            ..Default::default()
        });
        assert_eq!(run(&mut off, 0, 20_000, 250, false).len(), 1);
    }

    #[test]
    fn an_action_forces_two_frames() {
        let mut r = RateLimiter::default();
        r.decide(0, false);
        r.sent(0);
        r.mark_action(1000);
        let sent = run(&mut r, 1000, 2000, 50, false);
        assert_eq!(
            sent,
            vec![(1150, Why::AfterAction), (1600, Why::AfterAction)]
        );
    }
}

// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Two physical Escape presses within one second stop every command.

pub const WINDOW_MS: u64 = 1_000;

#[derive(Default, Debug)]
pub struct DoublePress {
    last: Option<u64>,
}

impl DoublePress {
    pub const fn new() -> Self {
        Self { last: None }
    }

    /// True on the second press inside the window.
    pub fn press(&mut self, now_ms: u64) -> bool {
        match self.last {
            Some(t) if now_ms.saturating_sub(t) <= WINDOW_MS => {
                self.last = None;
                true
            }
            _ => {
                self.last = Some(now_ms);
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_presses_within_a_second() {
        let mut d = DoublePress::default();
        assert!(!d.press(100));
        assert!(d.press(900));
        assert!(!d.press(1_000), "a third press starts over");
        assert!(!d.press(2_500), "too slow");
        assert!(d.press(3_400));
    }
}

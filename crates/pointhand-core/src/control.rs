// SPDX-License-Identifier: Apache-2.0 AND MIT
// Copyright 2026 ayzekhdawy.
// Double-Escape kill switch and the user-input arbiter are adapted from
// freefall (clients/core/src/safety.rs, clients/windows/src/hooks.rs),
// Copyright (c) 2026 Freefall contributors, MIT License (see THIRD_PARTY_LICENSES).
//! Who is in control: the stop mode (one or two Escapes), takeover (the
//! user's own mouse or keyboard pauses the agent), and the resume timer.
//!
//! Pure state machines here; the low-level hooks in `guard.rs` feed them
//! with physical events only (injected input carries the INJECTED flag and
//! never counts). No coordinates or key text are kept.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;

/// How a physical Escape stops work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopMode {
    /// One Escape stops every later action until restart (MCP default).
    Single,
    /// Two Escapes within a second stop everything; one Escape only
    /// cancels a pending confirmation (app default).
    Double,
}

impl StopMode {
    /// `POINTHAND_STOP_MODE=single|double`; anything else is Single.
    pub fn from_env_value(v: Option<&str>) -> Self {
        match v.map(|s| s.trim().to_ascii_lowercase()) {
            Some(s) if s == "double" => StopMode::Double,
            _ => StopMode::Single,
        }
    }
}

/// Window for two Escapes to count as one stop.
pub const DOUBLE_ESCAPE_MS: u64 = 1000;
/// Default idle time before the agent resumes after a takeover.
pub const RESUME_AFTER_MS: u64 = 1500;
/// Mouse moves needed within `MOVE_WINDOW_MS` to count as a takeover, so a
/// bumped desk does not pause the agent.
pub const MOVES_FOR_TAKEOVER: usize = 3;
pub const MOVE_WINDOW_MS: u64 = 250;

/// Two physical Escapes within the window.
#[derive(Debug, Default)]
pub struct KillSwitch {
    last_escape: Option<u64>,
}

impl KillSwitch {
    /// Returns true when this Escape (at `t` ms) is the second within the window.
    pub fn on_escape(&mut self, t: u64) -> bool {
        if let Some(last) = self.last_escape {
            if t >= last && t - last <= DOUBLE_ESCAPE_MS {
                self.last_escape = None;
                return true;
            }
        }
        self.last_escape = Some(t);
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserInput {
    EscapeDown,
    KeyDown,
    KeyUp,
    MouseDown,
    MouseUp,
    MouseMove,
    Scroll,
}

/// What one physical event means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Ignore,
    /// One Escape in double mode: cancel a pending confirmation.
    EscapeOnce,
    /// The user took over: stop the current action at the next safe point.
    Takeover,
    /// Stop everything.
    Stop,
}

#[derive(Debug, Default)]
pub struct Arbiter {
    kill: KillSwitch,
    moves: Vec<u64>,
}

impl Arbiter {
    /// `busy`: an agent action is running. `takeover`: takeover is on.
    pub fn observe(
        &mut self,
        input: UserInput,
        t: u64,
        mode: StopMode,
        busy: bool,
        takeover: bool,
    ) -> Decision {
        if input == UserInput::EscapeDown {
            return match mode {
                StopMode::Single => Decision::Stop,
                StopMode::Double if self.kill.on_escape(t) => Decision::Stop,
                StopMode::Double if busy && takeover => Decision::Takeover,
                StopMode::Double => Decision::EscapeOnce,
            };
        }
        if !(busy && takeover) {
            return Decision::Ignore;
        }
        match input {
            UserInput::KeyDown | UserInput::MouseDown | UserInput::Scroll => Decision::Takeover,
            UserInput::MouseMove => {
                self.moves
                    .retain(|m| t.saturating_sub(*m) <= MOVE_WINDOW_MS);
                self.moves.push(t);
                if self.moves.len() >= MOVES_FOR_TAKEOVER {
                    self.moves.clear();
                    Decision::Takeover
                } else {
                    Decision::Ignore
                }
            }
            _ => Decision::Ignore,
        }
    }
}

/// The agent's control state as the user sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlState {
    Running,
    /// The user has control; `since` is when they took it (ms).
    Paused {
        since: u64,
    },
    Stopped,
}

impl ControlState {
    pub fn on_takeover(self, t: u64) -> Self {
        match self {
            ControlState::Running => ControlState::Paused { since: t },
            other => other,
        }
    }
    pub fn on_stop(self) -> Self {
        ControlState::Stopped
    }
    /// Resume once the user has been idle long enough (auto resume).
    pub fn on_idle(self, idle_ms: u64, resume_after_ms: u64, auto_resume: bool) -> Self {
        match self {
            ControlState::Paused { .. } if auto_resume && idle_ms >= resume_after_ms => {
                ControlState::Running
            }
            other => other,
        }
    }
    pub fn on_resume(self) -> Self {
        match self {
            ControlState::Paused { .. } => ControlState::Running,
            other => other,
        }
    }
}

// ─── Process-wide settings and counters ─────────────────────────────────────

static MODE: AtomicU8 = AtomicU8::new(0); // 0 = unset (read env), 1 single, 2 double
static TAKEOVER: AtomicU8 = AtomicU8::new(0); // 0 = unset (read env), 1 off, 2 on
static TAKEOVERS: AtomicU64 = AtomicU64::new(0);
static ESCAPES: AtomicU64 = AtomicU64::new(0);
static ACTIONS: AtomicU64 = AtomicU64::new(0);
static AGENT_ACTIVE: AtomicBool = AtomicBool::new(false);
static ARBITER: Mutex<Option<Arbiter>> = Mutex::new(None);

pub fn stop_mode() -> StopMode {
    match MODE.load(Ordering::Relaxed) {
        1 => StopMode::Single,
        2 => StopMode::Double,
        _ => {
            // Read the environment once; the hook thread calls this often.
            let mode =
                StopMode::from_env_value(std::env::var("POINTHAND_STOP_MODE").ok().as_deref());
            set_stop_mode(mode);
            mode
        }
    }
}

/// In-process callers (the app) pick their stop mode. The MCP host keeps
/// `POINTHAND_STOP_MODE` (default single).
pub fn set_stop_mode(mode: StopMode) {
    MODE.store(
        if mode == StopMode::Single { 1 } else { 2 },
        Ordering::Relaxed,
    );
}

/// Takeover is on in the app and opt-in for MCP (`POINTHAND_TAKEOVER=1`).
pub fn takeover_enabled() -> bool {
    match TAKEOVER.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let on = std::env::var("POINTHAND_TAKEOVER").as_deref() == Ok("1");
            set_takeover(on);
            on
        }
    }
}

pub fn set_takeover(on: bool) {
    TAKEOVER.store(if on { 2 } else { 1 }, Ordering::Relaxed);
}

/// The app marks while its agent has work in progress, so the user's input
/// between two actions also counts as a takeover.
pub fn set_agent_active(active: bool) {
    AGENT_ACTIVE.store(active, Ordering::Release);
}

/// An input action started or ended (called by the guard).
pub(crate) fn action_started() {
    ACTIONS.fetch_add(1, Ordering::AcqRel);
}
pub(crate) fn action_ended() {
    let mut n = ACTIONS.load(Ordering::Acquire);
    while n > 0 {
        match ACTIONS.compare_exchange_weak(n, n - 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(now) => n = now,
        }
    }
}

fn busy() -> bool {
    AGENT_ACTIVE.load(Ordering::Acquire) || ACTIONS.load(Ordering::Acquire) > 0
}

/// How many takeovers so far; an action checks this did not change.
pub fn takeovers() -> u64 {
    TAKEOVERS.load(Ordering::Acquire)
}

/// How many single Escapes (double mode) so far.
pub fn escapes() -> u64 {
    ESCAPES.load(Ordering::Acquire)
}

/// Feeds one physical event (called from the hook thread). Returns the
/// decision; the guard acts on `Stop`.
pub fn physical(input: UserInput, t: u64) -> Decision {
    let decision = match ARBITER.lock() {
        Ok(mut slot) => slot.get_or_insert_with(Arbiter::default).observe(
            input,
            t,
            stop_mode(),
            busy(),
            takeover_enabled(),
        ),
        // Fail safe: a broken arbiter stops on Escape.
        Err(_) if input == UserInput::EscapeDown => Decision::Stop,
        Err(_) => Decision::Ignore,
    };
    match decision {
        Decision::Takeover => {
            TAKEOVERS.fetch_add(1, Ordering::AcqRel);
        }
        Decision::EscapeOnce => {
            ESCAPES.fetch_add(1, Ordering::AcqRel);
        }
        _ => {}
    }
    decision
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_escape_timer() {
        let mut a = Arbiter::default();
        assert_eq!(
            a.observe(UserInput::EscapeDown, 0, StopMode::Double, false, true),
            Decision::EscapeOnce
        );
        assert_eq!(
            a.observe(UserInput::EscapeDown, 950, StopMode::Double, false, true),
            Decision::Stop
        );
        let mut a = Arbiter::default();
        a.observe(UserInput::EscapeDown, 0, StopMode::Double, false, true);
        assert_eq!(
            a.observe(UserInput::EscapeDown, 1050, StopMode::Double, false, true),
            Decision::EscapeOnce
        );
        // The 1050 ms press starts a new window.
        assert_eq!(
            a.observe(UserInput::EscapeDown, 1500, StopMode::Double, false, true),
            Decision::Stop
        );
    }

    #[test]
    fn single_mode_keeps_one_escape_stop() {
        let mut a = Arbiter::default();
        assert_eq!(
            a.observe(UserInput::EscapeDown, 0, StopMode::Single, false, false),
            Decision::Stop
        );
        assert_eq!(StopMode::from_env_value(None), StopMode::Single);
        assert_eq!(StopMode::from_env_value(Some(" Double ")), StopMode::Double);
        assert_eq!(StopMode::from_env_value(Some("triple")), StopMode::Single);
    }

    #[test]
    fn takeover_needs_busy_agent_and_takeover_on() {
        let mut a = Arbiter::default();
        assert_eq!(
            a.observe(UserInput::MouseDown, 0, StopMode::Double, false, true),
            Decision::Ignore
        );
        assert_eq!(
            a.observe(UserInput::MouseDown, 0, StopMode::Double, true, false),
            Decision::Ignore
        );
        assert_eq!(
            a.observe(UserInput::MouseDown, 0, StopMode::Double, true, true),
            Decision::Takeover
        );
        assert_eq!(
            a.observe(UserInput::KeyDown, 0, StopMode::Single, true, true),
            Decision::Takeover
        );
        assert_eq!(
            a.observe(UserInput::Scroll, 0, StopMode::Double, true, true),
            Decision::Takeover
        );
        assert_eq!(
            a.observe(UserInput::KeyUp, 0, StopMode::Double, true, true),
            Decision::Ignore
        );
        // An Escape while working in double mode also hands control back.
        assert_eq!(
            a.observe(UserInput::EscapeDown, 10, StopMode::Double, true, true),
            Decision::Takeover
        );
    }

    #[test]
    fn small_mouse_jitter_does_not_take_over() {
        let mut a = Arbiter::default();
        assert_eq!(
            a.observe(UserInput::MouseMove, 0, StopMode::Double, true, true),
            Decision::Ignore
        );
        assert_eq!(
            a.observe(UserInput::MouseMove, 300, StopMode::Double, true, true),
            Decision::Ignore
        );
        assert_eq!(
            a.observe(UserInput::MouseMove, 600, StopMode::Double, true, true),
            Decision::Ignore
        );
        assert_eq!(
            a.observe(UserInput::MouseMove, 650, StopMode::Double, true, true),
            Decision::Ignore
        );
        assert_eq!(
            a.observe(UserInput::MouseMove, 700, StopMode::Double, true, true),
            Decision::Takeover
        );
    }

    #[test]
    fn state_machine_transitions() {
        let s = ControlState::Running.on_takeover(100);
        assert_eq!(s, ControlState::Paused { since: 100 });
        assert_eq!(s.on_idle(1499, RESUME_AFTER_MS, true), s);
        assert_eq!(
            s.on_idle(1500, RESUME_AFTER_MS, true),
            ControlState::Running
        );
        assert_eq!(s.on_idle(5000, RESUME_AFTER_MS, false), s);
        assert_eq!(s.on_resume(), ControlState::Running);
        assert_eq!(ControlState::Running.on_stop(), ControlState::Stopped);
        assert_eq!(s.on_stop(), ControlState::Stopped);
        assert_eq!(ControlState::Stopped.on_takeover(1), ControlState::Stopped);
        assert_eq!(ControlState::Stopped.on_resume(), ControlState::Stopped);
        assert_eq!(
            ControlState::Running.on_idle(9999, 0, true),
            ControlState::Running
        );
    }

    #[test]
    fn process_settings_and_counters() {
        set_stop_mode(StopMode::Double);
        assert_eq!(stop_mode(), StopMode::Double);
        set_takeover(true);
        assert!(takeover_enabled());
        set_agent_active(true);
        let before = takeovers();
        assert_eq!(physical(UserInput::MouseDown, 1), Decision::Takeover);
        assert_eq!(takeovers(), before + 1);
        set_agent_active(false);
        action_started();
        assert!(busy());
        action_ended();
        action_ended(); // never underflows
        assert!(!busy());
        let e = escapes();
        assert_eq!(
            physical(UserInput::EscapeDown, 10_000),
            Decision::EscapeOnce
        );
        assert_eq!(escapes(), e + 1);
        assert_eq!(physical(UserInput::EscapeDown, 10_500), Decision::Stop);
        set_takeover(false);
        assert!(!takeover_enabled());
        set_stop_mode(StopMode::Single);
    }
}

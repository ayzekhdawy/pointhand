// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Shell runner for PointHand Full Access.
//!
//! Runs one approved command line in cmd, Windows PowerShell or PowerShell 7:
//! - through a pseudo console (ConPTY), so the terminal pane gets real
//!   terminal output, with plain pipes as a fallback;
//! - inside a Job Object that kills the whole process tree when the command
//!   ends, times out, or is stopped (Stop, double Escape, emergency_stop);
//! - with a cleaned environment: no PointHand or provider keys, no
//!   secret-looking variables;
//! - with capped plain-text output for the model (ANSI stripped, 64 KB head
//!   and 16 KB tail) while the raw stream goes to the pane;
//! - never elevated, never typing into a prompt: a command that waits for
//!   input is stopped and reported, so the user can answer or run it.
//!
//! Classification (which commands may run) is not here; the app decides with
//! pointhand_agent::shell before a command reaches the runner.

pub mod env;
pub mod output;
#[cfg(windows)]
pub mod runner;
pub mod shells;

/// The session-wide stop event every PointHand process listens to.
pub const SHARED_STOP_EVENT: &str = r"Local\PointHand.StopAll";

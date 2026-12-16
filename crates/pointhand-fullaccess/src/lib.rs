// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! PointHand Full Access: the optional add-on that lets PointHand run
//! terminal commands the user approves.
//!
//! It is a separate per-user process (no service, no driver, never elevated)
//! that PointHand talks to over a named pipe only the signed-in user can open:
//! - [proto]: messages, HMAC-SHA256 pairing and session auth, confirmation
//!   tokens (single use, at most 60 s), the 6-digit pairing code;
//! - [gate]: the add-on's own check of every command: R3 is refused even with
//!   a token, R2 needs a valid unused token from the paired app;
//! - [audit]: the add-on's command log (secrets masked);
//! - server / client (Windows): the pipe, peer verification (the other side
//!   must be PointHand, signed by the same publisher, unless development
//!   mode is on), and the runner from pointhand-shell-host;
//! - hook (Windows): its own double-Escape kill switch, so a frozen app
//!   cannot keep commands running.

pub mod audit;
pub mod escape;
pub mod gate;
pub mod proto;
pub mod wire;

#[cfg(windows)]
pub mod client;
#[cfg(windows)]
pub mod hook;
#[cfg(windows)]
pub mod server;
#[cfg(windows)]
pub mod win;

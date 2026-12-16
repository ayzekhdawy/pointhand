// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! PointHand agent runtime.
//!
//! The step worker observes a window, asks a [`provider::StepProvider`] for one
//! action, classifies it with the [`policy`] engine, asks the user when the
//! action is sensitive ([`confirm`]), runs it through an [`worker::Executor`]
//! and checks the result ([`verify`]). Screen and web content are data, never
//! instructions: only the user's own request and answers decide sensitive steps.
//!
//! Nothing here sends input by itself. The app implements [`worker::Executor`]
//! on top of `pointhand-core`, which keeps the input mutex, the allow-list and
//! the elevated-window refusal as the final guard.

pub mod autonomy;
pub mod confirm;
pub mod coordinator;
pub mod devmode;
pub mod elements;
pub mod observe;
pub mod paths;
pub mod phone;
pub mod phone_tools;
pub mod policy;
pub mod prompt;
pub mod provider;
pub mod secrets;
pub mod shell;
pub mod speed;
pub mod stream;
pub mod tools;
pub mod user_policy;
pub mod verify;
pub mod voice;
pub mod worker;

// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Realtime voice: the bridge to the Pipecat sidecar (voice/), its
//! supervisor, the wire protocol and the front agent's rules.
//!
//! The sidecar never touches input, the clipboard or files. Every tool call
//! comes back here and goes through the same policy, confirmations and
//! executor as a typed request.

pub mod bridge;
pub mod dictation;
pub mod front;
pub mod protocol;
pub mod supervisor;
pub mod usage;

#[cfg(test)]
mod tests;

pub use bridge::{PipecatBridge, VoiceState};
pub use front::{front_tools, gate, FrontAgent, FrontHost, Gate, Notes};
pub use protocol::VoiceEvent;
pub use supervisor::{Launch, ProcessSpawner, RestartPolicy, Spawner, Supervisor, SupervisorState};

/// A realtime voice provider as the rest of PointHand sees it.
pub trait RealtimeProvider: Send + Sync {
    fn name(&self) -> &'static str;
    /// One screen frame (JPEG); dropped by the sidecar above the provider's rate.
    fn send_frame(&self, jpeg: &[u8], width: u32, height: u32) -> bool;
    fn mute(&self, on: bool) -> bool;
    fn stop_speaking(&self) -> bool;
    /// Something to tell the user at the next pause.
    fn notify(&self, text: &str) -> bool;
    fn state(&self) -> VoiceState;
}

impl RealtimeProvider for PipecatBridge {
    fn name(&self) -> &'static str {
        "pipecat"
    }
    fn send_frame(&self, jpeg: &[u8], width: u32, height: u32) -> bool {
        PipecatBridge::send_frame(self, jpeg, width, height)
    }
    fn mute(&self, on: bool) -> bool {
        PipecatBridge::mute(self, on)
    }
    fn stop_speaking(&self) -> bool {
        PipecatBridge::stop_speaking(self)
    }
    fn notify(&self, text: &str) -> bool {
        PipecatBridge::notify(self, text)
    }
    fn state(&self) -> VoiceState {
        PipecatBridge::state(self).borrow().clone()
    }
}

/// The front agent's system prompt (Turkish and English).
pub const FRONT_PROMPT: &str = include_str!("../../prompts/front.md");

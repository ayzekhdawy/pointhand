// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Wire protocol between PointHand and the voice sidecar (version 1).
//!
//! Text messages are JSON objects with "type" and "v". A "frame" message
//! announces one binary message that follows it and carries a JPEG.
//! The Python side is voice/src/pointhand_voice/protocol.py.

use serde::Deserialize;
use serde_json::{json, Map, Value};
use subtle::ConstantTimeEq;

pub const VERSION: u64 = 1;
pub const MAX_TEXT_BYTES: usize = 1 << 20;
pub const MAX_FRAME_BYTES: usize = 4 << 20;
const MAX_ID: usize = 64;

#[derive(Debug, Clone, PartialEq)]
pub enum ProtocolError {
    TooLarge,
    Invalid(String),
    Version(Option<u64>),
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => write!(f, "message too large"),
            Self::Invalid(why) => write!(f, "invalid message: {why}"),
            Self::Version(v) => write!(f, "unsupported protocol version {v:?}"),
        }
    }
}

/// Messages the sidecar sends.
#[derive(Debug, Clone, PartialEq)]
pub enum FromSidecar {
    Hello {
        token: String,
        role: String,
    },
    ToolCall {
        call_id: String,
        name: String,
        args: Value,
    },
    Event(VoiceEvent),
}

/// Events the sidecar reports.
#[derive(Debug, Clone, PartialEq)]
pub enum VoiceEvent {
    ListeningStarted,
    ListeningStopped,
    UserSpeaking(bool),
    TranscriptPartial(String),
    TranscriptFinal(String),
    AssistantSpeaking(bool),
    Interrupted,
    /// "Hey Point" was heard on this PC; the model hears the user again.
    Wake,
    /// The wake word is on and nobody has addressed PointHand for a while:
    /// the model hears silence until the next "Hey Point".
    Sleeping,
    /// A short stop phrase ("dur", "tamam dur", "stop") was heard on this PC.
    /// PointHand stops the action in flight at once, without the model.
    StopRequested,
    /// A new spoken request (not a stop phrase) finished.
    UserCommand,
    SessionExpiring,
    /// code: a short machine-readable reason (e.g. "ollama_not_running")
    /// the UI can translate; message is the English text.
    Error {
        message: String,
        fatal: bool,
        code: Option<String>,
    },
    Usage(Value),
}

#[derive(Deserialize)]
struct Raw {
    #[serde(rename = "type")]
    kind: String,
    v: Option<u64>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

fn text(rest: &Map<String, Value>, key: &str) -> Option<String> {
    rest.get(key).and_then(Value::as_str).map(str::to_string)
}

fn id(rest: &Map<String, Value>, key: &str) -> Result<String, ProtocolError> {
    match text(rest, key) {
        Some(s) if !s.is_empty() && s.len() <= MAX_ID => Ok(s),
        _ => Err(ProtocolError::Invalid(format!("{key} missing or too long"))),
    }
}

pub fn parse(raw: &str) -> Result<FromSidecar, ProtocolError> {
    if raw.len() > MAX_TEXT_BYTES {
        return Err(ProtocolError::TooLarge);
    }
    let msg: Raw = serde_json::from_str(raw).map_err(|e| ProtocolError::Invalid(e.to_string()))?;
    if msg.v != Some(VERSION) {
        return Err(ProtocolError::Version(msg.v));
    }
    let rest = &msg.rest;
    match msg.kind.as_str() {
        "hello" => Ok(FromSidecar::Hello {
            token: text(rest, "token").unwrap_or_default(),
            role: text(rest, "role").unwrap_or_default(),
        }),
        "tool_call" => {
            let args = rest.get("args").cloned().unwrap_or_else(|| json!({}));
            if !args.is_object() {
                return Err(ProtocolError::Invalid("args must be an object".into()));
            }
            Ok(FromSidecar::ToolCall {
                call_id: id(rest, "call_id")?,
                name: id(rest, "name")?,
                args,
            })
        }
        "event" => {
            let name = text(rest, "name").unwrap_or_default();
            let data = rest.get("data").cloned().unwrap_or_else(|| json!({}));
            event(&name, &data).map(FromSidecar::Event)
        }
        other => Err(ProtocolError::Invalid(format!("unknown type {other:?}"))),
    }
}

fn event(name: &str, data: &Value) -> Result<VoiceEvent, ProtocolError> {
    let flag = || {
        data.get("speaking")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    let s = |k: &str| {
        data.get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    Ok(match name {
        "listening_started" => VoiceEvent::ListeningStarted,
        "listening_stopped" => VoiceEvent::ListeningStopped,
        "user_speaking" => VoiceEvent::UserSpeaking(flag()),
        "transcript_partial" => VoiceEvent::TranscriptPartial(s("text")),
        "transcript_final" => VoiceEvent::TranscriptFinal(s("text")),
        "assistant_speaking" => VoiceEvent::AssistantSpeaking(flag()),
        "interrupted" => VoiceEvent::Interrupted,
        "wake" => VoiceEvent::Wake,
        "sleeping" => VoiceEvent::Sleeping,
        "stop_requested" => VoiceEvent::StopRequested,
        "user_command" => VoiceEvent::UserCommand,
        "session_expiring" => VoiceEvent::SessionExpiring,
        "error" => VoiceEvent::Error {
            message: s("message"),
            fatal: data.get("fatal").and_then(Value::as_bool).unwrap_or(false),
            code: data
                .get("code")
                .and_then(Value::as_str)
                .filter(|c| {
                    c.len() <= 40 && c.chars().all(|ch| ch.is_ascii_lowercase() || ch == '_')
                })
                .map(String::from),
        },
        "usage" => VoiceEvent::Usage(data.clone()),
        other => return Err(ProtocolError::Invalid(format!("unknown event {other:?}"))),
    })
}

fn encode(kind: &str, fields: Value) -> String {
    let mut map = match fields {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    map.insert("type".into(), kind.into());
    map.insert("v".into(), VERSION.into());
    Value::Object(map).to_string()
}

pub fn config(session: &Value) -> String {
    encode("config", json!({ "session": session }))
}

pub fn tool_result(call_id: &str, result: &Value) -> String {
    encode(
        "tool_result",
        json!({ "call_id": call_id, "result": result }),
    )
}

pub fn frame_header(width: u32, height: u32, bytes: usize) -> String {
    encode(
        "frame",
        json!({ "width": width, "height": height, "format": "jpeg", "bytes": bytes }),
    )
}

/// mute, unmute, stop_speaking, shutdown, or notify with a text to voice.
pub fn control(action: &str, text: Option<&str>) -> String {
    match text {
        Some(t) => encode("control", json!({ "action": action, "text": t })),
        None => encode("control", json!({ "action": action })),
    }
}

pub fn error(message: &str, fatal: bool) -> String {
    encode("error", json!({ "message": message, "fatal": fatal }))
}

/// Compares tokens in constant time.
pub fn token_matches(expected: &str, given: &str) -> bool {
    !expected.is_empty()
        && expected.len() == given.len()
        && bool::from(expected.as_bytes().ct_eq(given.as_bytes()))
}

/// A fresh one-time token (32 random bytes, hex).
pub fn new_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).expect("the OS random generator works");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sidecar_messages() {
        let hello = parse(r#"{"type":"hello","v":1,"token":"t","role":"voice"}"#).unwrap();
        assert_eq!(
            hello,
            FromSidecar::Hello {
                token: "t".into(),
                role: "voice".into()
            }
        );
        let call =
            parse(r#"{"type":"tool_call","v":1,"call_id":"a1","name":"click","args":{"x":1}}"#)
                .unwrap();
        assert!(matches!(call, FromSidecar::ToolCall { ref name, .. } if name == "click"));
        let ev = parse(r#"{"type":"event","v":1,"name":"user_speaking","data":{"speaking":true}}"#)
            .unwrap();
        assert_eq!(ev, FromSidecar::Event(VoiceEvent::UserSpeaking(true)));
    }

    #[test]
    fn rejects_bad_messages() {
        for raw in [
            r#"{"type":"hello","v":2,"token":"t"}"#,
            r#"{"type":"hello","token":"t"}"#,
            r#"{"type":"nope","v":1}"#,
            r#"{"type":"tool_call","v":1,"name":"click"}"#,
            r#"{"type":"tool_call","v":1,"call_id":"a","name":"click","args":[1]}"#,
            r#"{"type":"event","v":1,"name":"made_up"}"#,
            "not json",
        ] {
            assert!(parse(raw).is_err(), "{raw}");
        }
        assert_eq!(
            parse(&"x".repeat(MAX_TEXT_BYTES + 1)),
            Err(ProtocolError::TooLarge)
        );
    }

    #[test]
    fn encodes_with_version() {
        let v: Value = serde_json::from_str(&tool_result("a", &json!({"ok": true}))).unwrap();
        assert_eq!(v["type"], "tool_result");
        assert_eq!(v["v"], 1);
        let v: Value = serde_json::from_str(&control("notify", Some("Done"))).unwrap();
        assert_eq!(
            (v["action"].as_str(), v["text"].as_str()),
            (Some("notify"), Some("Done"))
        );
        let v: Value = serde_json::from_str(&frame_header(640, 360, 10)).unwrap();
        assert_eq!(v["format"], "jpeg");
    }

    #[test]
    fn tokens() {
        let t = new_token();
        assert_eq!(t.len(), 64);
        assert_ne!(t, new_token());
        assert!(token_matches(&t, &t.clone()));
        assert!(!token_matches(&t, "wrong"));
        assert!(!token_matches("", ""));
    }
}

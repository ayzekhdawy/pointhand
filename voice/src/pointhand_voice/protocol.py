# SPDX-License-Identifier: Apache-2.0
"""Bridge protocol between PointHand (Rust) and the voice sidecar.

Text messages are JSON objects with "type" and "v" fields. A "frame" message
announces exactly one binary WebSocket message that follows it and carries a
JPEG image.
"""

from __future__ import annotations

import json
from typing import Any

PROTOCOL_VERSION = 1
MAX_TEXT_BYTES = 1 << 20
MAX_FRAME_BYTES = 4 << 20
MAX_FRAME_SIDE = 16384

OUTBOUND = frozenset({"hello", "tool_call", "event"})
INBOUND = frozenset({"config", "tool_result", "frame", "control", "error"})

EVENTS = frozenset(
    {
        "listening_started",
        "listening_stopped",
        "user_speaking",
        "transcript_partial",
        "transcript_final",
        "assistant_speaking",
        "interrupted",
        "session_expiring",
        "error",
        "usage",
        "wake",
        "sleeping",
        "stop_requested",
        "user_command",
    }
)
CONTROLS = frozenset({"mute", "unmute", "stop_speaking", "shutdown", "notify"})
MAX_NOTIFY_CHARS = 4000


class ProtocolError(ValueError):
    """A message that does not follow the protocol."""


def encode(kind: str, **fields: Any) -> str:
    if kind not in OUTBOUND:
        raise ProtocolError(f"the sidecar does not send {kind!r} messages")
    msg = {"type": kind, "v": PROTOCOL_VERSION, **fields}
    return json.dumps(msg, separators=(",", ":"), ensure_ascii=False)


def hello(token: str) -> str:
    return encode("hello", token=token, role="voice")


def tool_call(call_id: str, name: str, args: dict[str, Any]) -> str:
    return encode("tool_call", call_id=call_id, name=name, args=args)


def event(name: str, **data: Any) -> str:
    if name not in EVENTS:
        raise ProtocolError(f"unknown event {name!r}")
    return encode("event", name=name, data=data)


def decode(raw: str | bytes) -> dict[str, Any]:
    """Parse and validate one text message from PointHand."""
    if isinstance(raw, (bytes, bytearray)):
        raise ProtocolError("binary message without a frame header")
    if len(raw.encode("utf-8")) > MAX_TEXT_BYTES:
        raise ProtocolError("message too large")
    try:
        msg = json.loads(raw)
    except json.JSONDecodeError as exc:
        raise ProtocolError("invalid JSON") from exc
    if not isinstance(msg, dict):
        raise ProtocolError("message is not an object")
    kind = msg.get("type")
    if kind not in INBOUND:
        raise ProtocolError(f"unknown message type {kind!r}")
    if msg.get("v") != PROTOCOL_VERSION:
        raise ProtocolError(f"unsupported protocol version {msg.get('v')!r}")
    _validate(kind, msg)
    return msg


def _int_in(msg: dict[str, Any], key: str, low: int, high: int) -> None:
    value = msg.get(key)
    if not isinstance(value, int) or isinstance(value, bool) or not low <= value <= high:
        raise ProtocolError(f"{key} must be an integer in {low}..{high}")


def _validate(kind: str, msg: dict[str, Any]) -> None:
    if kind == "tool_result":
        if not isinstance(msg.get("call_id"), str) or not msg["call_id"]:
            raise ProtocolError("tool_result needs a call_id")
    elif kind == "frame":
        if msg.get("format") != "jpeg":
            raise ProtocolError("frames must be jpeg")
        _int_in(msg, "width", 1, MAX_FRAME_SIDE)
        _int_in(msg, "height", 1, MAX_FRAME_SIDE)
        _int_in(msg, "bytes", 1, MAX_FRAME_BYTES)
    elif kind == "control":
        if msg.get("action") not in CONTROLS:
            raise ProtocolError(f"unknown control {msg.get('action')!r}")
        if msg["action"] == "notify":
            text = msg.get("text")
            if not isinstance(text, str) or not text or len(text) > MAX_NOTIFY_CHARS:
                raise ProtocolError("notify needs a short text")
    elif kind == "config":
        if not isinstance(msg.get("session"), dict):
            raise ProtocolError("config needs a session object")
    elif kind == "error":
        if not isinstance(msg.get("message"), str):
            raise ProtocolError("error needs a message")

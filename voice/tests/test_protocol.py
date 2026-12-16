# SPDX-License-Identifier: Apache-2.0
import json

import pytest

from pointhand_voice import protocol
from pointhand_voice.protocol import ProtocolError, decode


def msg(**fields):
    return json.dumps({"v": 1, **fields})


def test_hello_carries_token_role_and_version():
    hello = json.loads(protocol.hello("abc"))
    assert hello == {"type": "hello", "v": 1, "token": "abc", "role": "voice"}


def test_event_names_are_checked():
    assert json.loads(protocol.event("interrupted"))["name"] == "interrupted"
    with pytest.raises(ProtocolError):
        protocol.event("made_up")


def test_sidecar_cannot_send_inbound_types():
    with pytest.raises(ProtocolError):
        protocol.encode("config", session={})


@pytest.mark.parametrize(
    "raw",
    [
        b"\x00binary",
        "not json",
        "[1,2]",
        msg(type="nope"),
        json.dumps({"type": "control", "v": 2, "action": "mute"}),
        msg(type="control", action="format_disk"),
        msg(type="tool_result"),
        msg(type="frame", format="png", width=10, height=10, bytes=5),
        msg(type="frame", format="jpeg", width=0, height=10, bytes=5),
        msg(type="frame", format="jpeg", width=10, height=10, bytes=protocol.MAX_FRAME_BYTES + 1),
        msg(type="config"),
        msg(type="error"),
        msg(type="control", action="notify"),
        msg(type="control", action="notify", text="x" * 5000),
    ],
)
def test_invalid_messages_are_rejected(raw):
    with pytest.raises(ProtocolError):
        decode(raw)


def test_valid_messages_decode():
    assert decode(msg(type="tool_result", call_id="a", result={"ok": True}))["result"] == {"ok": True}
    assert decode(msg(type="frame", format="jpeg", width=640, height=360, bytes=1000))["bytes"] == 1000
    assert decode(msg(type="control", action="stop_speaking"))["action"] == "stop_speaking"
    assert decode(msg(type="control", action="notify", text="Task #1 finished"))["text"]


def test_oversized_text_is_rejected():
    with pytest.raises(ProtocolError):
        decode(msg(type="error", message="x" * protocol.MAX_TEXT_BYTES))

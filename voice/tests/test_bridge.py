# SPDX-License-Identifier: Apache-2.0
import asyncio
import json

import pytest

from pointhand_voice.bridge import Bridge, BridgeRejected

from .fakes import TOKEN, FakeRust, no_sleep


async def started(rust: FakeRust, **kwargs):
    bridge = Bridge(rust.connect, kwargs.pop("token", TOKEN), sleep=no_sleep, **kwargs)
    config = await bridge.start()
    return bridge, config


async def test_hello_then_config():
    rust = FakeRust()
    bridge, config = await started(rust)
    assert config["session"]["provider"] == "gemini_live"
    assert bridge.connected
    await bridge.close()


async def test_bad_token_is_rejected():
    rust = FakeRust()
    with pytest.raises(BridgeRejected, match="unknown token"):
        await started(rust, token="wrong")
    assert rust.sockets[0].closed


async def test_tool_round_trip():
    rust = FakeRust()
    bridge, _ = await started(rust)
    sock = rust.sockets[0]
    call = asyncio.create_task(bridge.call_tool("click", {"x": 1, "y": 2}))
    sent = await sock.next_msg()
    assert sent["type"] == "tool_call" and sent["name"] == "click" and sent["args"] == {"x": 1, "y": 2}
    assert bridge.pending_calls() == [sent["call_id"]]
    sock.push("tool_result", call_id="someone-else", result="ignored")
    sock.push("tool_result", call_id=sent["call_id"], result={"ok": True})
    assert await call == {"ok": True}
    assert bridge.pending_calls() == []
    await bridge.close()


async def test_tool_timeout_returns_error_result():
    rust = FakeRust()
    bridge, _ = await started(rust, tool_timeout=0.05)
    result = await bridge.call_tool("click", {})
    assert "timeout" in result["error"]
    assert bridge.pending_calls() == []
    await bridge.close()


async def test_frames_controls_and_bad_messages():
    rust = FakeRust()
    frames, controls = [], []

    async def on_frame(header, data):
        frames.append((header["width"], data))

    async def on_control(msg):
        controls.append(msg["action"])

    bridge, _ = await started(rust, on_frame=on_frame, on_control=on_control)
    sock = rust.sockets[0]
    sock.push("frame", format="jpeg", width=4, height=2, bytes=3)
    sock.to_sidecar.put_nowait(b"abc")
    sock.to_sidecar.put_nowait(b"orphan")
    sock.push("frame", format="jpeg", width=4, height=2, bytes=99)
    sock.to_sidecar.put_nowait(b"short")
    sock.to_sidecar.put_nowait("garbage")
    sock.push("control", action="mute")
    for _ in range(50):
        if controls:
            break
        await asyncio.sleep(0.01)
    assert frames == [(4, b"abc")]
    assert controls == ["mute"]
    assert bridge.dropped_messages == 3
    await bridge.close()


async def test_events_are_sent():
    rust = FakeRust()
    bridge, _ = await started(rust)
    assert await bridge.send_event("user_speaking", speaking=True)
    msg = await rust.sockets[0].next_msg()
    assert msg == {"type": "event", "v": 1, "name": "user_speaking", "data": {"speaking": True}}
    await bridge.close()


async def test_reconnects_and_fails_calls_in_flight():
    rust = FakeRust(sockets=2)
    rust_configs = []

    async def on_config(msg):
        rust_configs.append(msg)

    bridge, _ = await started(rust, on_config=on_config)
    first = rust.sockets[0]
    call = asyncio.create_task(bridge.call_tool("click", {}))
    await first.next_msg()
    rust.refuse_connect = 1
    first.drop()
    result = await call
    assert "disconnected" in result["error"]
    for _ in range(100):
        if bridge.reconnects:
            break
        await asyncio.sleep(0.01)
    assert bridge.reconnects == 1 and rust.connects == 2
    assert len(rust_configs) == 1
    assert await bridge.send_event("interrupted")
    assert (await rust.sockets[1].next_msg())["name"] == "interrupted"
    await bridge.close()


async def test_gives_up_after_max_reconnects():
    rust = FakeRust()
    bridge, _ = await started(rust, max_reconnects=2)
    rust.refuse_connect = 5
    rust.sockets[0].drop()
    await asyncio.wait_for(bridge.closed.wait(), 2)
    assert not bridge.connected
    assert not await bridge.send_event("interrupted")
    assert bridge.dropped_events == 1


async def test_fatal_error_message_stops_the_bridge():
    rust = FakeRust()
    bridge, _ = await started(rust)
    rust.sockets[0].push("error", message="revoked", fatal=True)
    await asyncio.wait_for(bridge.closed.wait(), 2)
    assert isinstance(bridge.failure, BridgeRejected)


def test_hello_has_no_extra_fields():
    from pointhand_voice import protocol

    assert set(json.loads(protocol.hello("x"))) == {"type", "v", "token", "role"}

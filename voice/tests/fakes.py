# SPDX-License-Identifier: Apache-2.0
"""Fake PointHand peer, fake bridge, fake audio transport and fake realtime service."""

from __future__ import annotations

import asyncio
import json
from typing import Any

from pipecat.frames.frames import Frame, StartFrame
from pipecat.processors.frame_processor import FrameDirection, FrameProcessor

from pointhand_voice.bridge import TransportClosed

TOKEN = "t0k3n"


class FakeSocket:
    """One end of a fake WebSocket. The test plays PointHand on the other end."""

    def __init__(self) -> None:
        self.to_sidecar: asyncio.Queue[Any] = asyncio.Queue()
        self.from_sidecar: asyncio.Queue[Any] = asyncio.Queue()
        self.closed = False

    async def send(self, data: str | bytes) -> None:
        if self.closed:
            raise TransportClosed()
        await self.from_sidecar.put(data)

    async def recv(self) -> str | bytes:
        item = await self.to_sidecar.get()
        if item is TransportClosed:
            self.closed = True
            raise TransportClosed()
        return item

    async def close(self) -> None:
        self.closed = True

    def drop(self) -> None:
        self.to_sidecar.put_nowait(TransportClosed)

    # PointHand side helpers
    def push(self, kind: str, **fields: Any) -> None:
        self.to_sidecar.put_nowait(json.dumps({"type": kind, "v": 1, **fields}))

    async def next_msg(self, timeout: float = 2.0) -> dict[str, Any]:
        raw = await asyncio.wait_for(self.from_sidecar.get(), timeout)
        return json.loads(raw)


class FakeRust:
    """Accepts the right token, answers hello with config, records traffic."""

    def __init__(self, sockets: int = 1, token: str = TOKEN) -> None:
        self.sockets = [FakeSocket() for _ in range(sockets)]
        self.token = token
        self.connects = 0
        self.refuse_connect = 0

    async def connect(self) -> FakeSocket:
        if self.refuse_connect:
            self.refuse_connect -= 1
            raise ConnectionRefusedError()
        sock = self.sockets[self.connects]
        self.connects += 1
        asyncio.get_running_loop().create_task(self._answer_hello(sock))
        return sock

    async def _answer_hello(self, sock: FakeSocket) -> None:
        hello = await sock.next_msg()
        assert hello["type"] == "hello" and hello["role"] == "voice"
        if hello["token"] != self.token:
            sock.push("error", message="unknown token", fatal=True)
            return
        sock.push("config", session=session())


def session(**overrides: Any) -> dict[str, Any]:
    base = {
        "provider": "gemini_live",
        "api_key": "test-key-not-real",
        "system_prompt": "You are PointHand.",
        "tools": [
            {
                "name": "click",
                "description": "Click a point",
                "parameters": {
                    "type": "object",
                    "properties": {"x": {"type": "integer"}, "y": {"type": "integer"}},
                    "required": ["x", "y"],
                },
            },
            {"name": "delegate_task", "description": "Start a background task"},
        ],
    }
    base.update(overrides)
    return base


async def no_sleep(_secs: float) -> None:
    await asyncio.sleep(0)


class FakeBridge:
    def __init__(self) -> None:
        self.events: list[tuple[str, dict[str, Any]]] = []
        self.calls: list[tuple[str, dict[str, Any]]] = []
        self.closed = asyncio.Event()

    async def send_event(self, name: str, **data: Any) -> bool:
        self.events.append((name, data))
        return True

    async def call_tool(self, name: str, args: dict[str, Any]) -> Any:
        self.calls.append((name, args))
        return {"ok": True, "name": name}

    def names(self) -> list[str]:
        return [n for n, _ in self.events]


class Passthrough(FrameProcessor):
    async def process_frame(self, frame: Frame, direction: FrameDirection) -> None:
        await super().process_frame(frame, direction)
        await self.push_frame(frame, direction)


class FakeTransport:
    def __init__(self, _cfg: Any = None) -> None:
        self._in = Passthrough()
        self._out = Passthrough()

    def input(self) -> FrameProcessor:
        return self._in

    def output(self) -> FrameProcessor:
        return self._out


class FakeRealtimeService(Passthrough):
    """Stands in for a realtime model. Optionally fails right after start."""

    def __init__(self, fail_on_start: bool = False) -> None:
        super().__init__()
        self.functions: dict[str, Any] = {}
        self.fail_on_start = fail_on_start

    def register_function(self, name: str, handler: Any, **kwargs: Any) -> None:
        self.functions[name] = (handler, kwargs)

    async def process_frame(self, frame: Frame, direction: FrameDirection) -> None:
        await super().process_frame(frame, direction)
        if isinstance(frame, StartFrame) and self.fail_on_start:
            await self.push_error("session dropped", force_treat_as_permanent=True)

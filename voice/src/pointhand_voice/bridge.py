# SPDX-License-Identifier: Apache-2.0
"""WebSocket bridge to PointHand on 127.0.0.1.

The bridge sends hello with the one-time token, waits for config, forwards
tool calls and events, receives frames and controls, and reconnects with
backoff when the socket drops. A rejected token is fatal. After a few failed
reconnects the bridge gives up so an orphaned sidecar exits.
"""

from __future__ import annotations

import asyncio
import uuid
from collections.abc import Awaitable, Callable, Sequence
from typing import Any, Protocol

from loguru import logger

from . import protocol
from .protocol import ProtocolError

TOOL_TIMEOUT_SECS = 30.0
HANDSHAKE_TIMEOUT_SECS = 10.0


class TransportClosed(Exception):
    """The socket to PointHand is gone."""


class BridgeRejected(Exception):
    """PointHand refused this sidecar (for example a bad token)."""


class Transport(Protocol):
    async def send(self, data: str | bytes) -> None: ...

    async def recv(self) -> str | bytes: ...

    async def close(self) -> None: ...


Connector = Callable[[], Awaitable[Transport]]
Handler = Callable[[dict[str, Any]], Awaitable[None]]
FrameHandler = Callable[[dict[str, Any], bytes], Awaitable[None]]


class _WebSocketTransport:
    def __init__(self, ws: Any):
        self._ws = ws

    async def send(self, data: str | bytes) -> None:
        from websockets.exceptions import ConnectionClosed

        try:
            await self._ws.send(data)
        except ConnectionClosed as exc:
            raise TransportClosed() from exc

    async def recv(self) -> str | bytes:
        from websockets.exceptions import ConnectionClosed

        try:
            return await self._ws.recv()
        except ConnectionClosed as exc:
            raise TransportClosed() from exc

    async def close(self) -> None:
        await self._ws.close()


def websocket_connector(port: int) -> Connector:
    """Connects to PointHand on the loopback interface only."""
    if not 1 <= port <= 65535:
        raise ValueError("invalid port")

    async def connect() -> Transport:
        from websockets.asyncio.client import connect as ws_connect

        ws = await ws_connect(
            f"ws://127.0.0.1:{port}",
            max_size=protocol.MAX_FRAME_BYTES + 1024,
            open_timeout=5,
            compression=None,
        )
        return _WebSocketTransport(ws)

    return connect


class Bridge:
    def __init__(
        self,
        connect: Connector,
        token: str,
        *,
        tool_timeout: float = TOOL_TIMEOUT_SECS,
        handshake_timeout: float = HANDSHAKE_TIMEOUT_SECS,
        backoff: Sequence[float] = (0.25, 0.5, 1.0, 2.0, 4.0),
        max_reconnects: int = 5,
        on_config: Handler | None = None,
        on_frame: FrameHandler | None = None,
        on_control: Handler | None = None,
        sleep: Callable[[float], Awaitable[None]] = asyncio.sleep,
    ):
        self._connect = connect
        self._token = token
        self._tool_timeout = tool_timeout
        self._handshake_timeout = handshake_timeout
        self._backoff = tuple(backoff) or (1.0,)
        self._max_reconnects = max_reconnects
        self.on_config = on_config
        self.on_frame = on_frame
        self.on_control = on_control
        self._sleep = sleep
        self._transport: Transport | None = None
        self._pending: dict[str, asyncio.Future[Any]] = {}
        self._send_lock = asyncio.Lock()
        self._reader: asyncio.Task[None] | None = None
        self._closing = False
        self.closed = asyncio.Event()
        self.reconnects = 0
        self.dropped_messages = 0
        self.dropped_events = 0
        self.failure: BaseException | None = None

    @property
    def connected(self) -> bool:
        return self._transport is not None

    def pending_calls(self) -> list[str]:
        return list(self._pending)

    async def start(self) -> dict[str, Any]:
        """Connects, says hello and returns the config message."""
        self._transport, config = await self._handshake()
        self._reader = asyncio.create_task(self._read_loop(), name="voice-bridge-reader")
        return config

    async def _handshake(self) -> tuple[Transport, dict[str, Any]]:
        transport = await self._connect()
        try:
            await transport.send(protocol.hello(self._token))
            raw = await asyncio.wait_for(transport.recv(), self._handshake_timeout)
            msg = protocol.decode(raw)
        except BaseException:
            await _quiet_close(transport)
            raise
        if msg["type"] == "error":
            await _quiet_close(transport)
            raise BridgeRejected(msg["message"])
        if msg["type"] != "config":
            await _quiet_close(transport)
            raise ProtocolError("expected config after hello")
        return transport, msg

    async def call_tool(self, name: str, args: dict[str, Any]) -> Any:
        """Forwards a tool call to PointHand and waits for its result."""
        call_id = uuid.uuid4().hex
        future: asyncio.Future[Any] = asyncio.get_running_loop().create_future()
        self._pending[call_id] = future
        try:
            try:
                await self._send(protocol.tool_call(call_id, name, args))
            except TransportClosed:
                return {"error": "PointHand is not connected; the action did not run."}
            try:
                return await asyncio.wait_for(future, self._tool_timeout)
            except TimeoutError:
                return {
                    "error": f"timeout: {name} returned no result within "
                    f"{self._tool_timeout:g} s"
                }
        finally:
            self._pending.pop(call_id, None)

    async def send_event(self, name: str, **data: Any) -> bool:
        """Sends an event; events are dropped while disconnected."""
        msg = protocol.event(name, **data)
        try:
            await self._send(msg)
            return True
        except TransportClosed:
            self.dropped_events += 1
            return False

    async def _send(self, msg: str) -> None:
        async with self._send_lock:
            transport = self._transport
            if transport is None:
                raise TransportClosed()
            await transport.send(msg)

    async def close(self) -> None:
        self._closing = True
        transport, self._transport = self._transport, None
        if transport is not None:
            await _quiet_close(transport)
        if self._reader is not None and self._reader is not asyncio.current_task():
            self._reader.cancel()
            try:
                await self._reader
            except (asyncio.CancelledError, Exception):
                pass
        self._fail_pending("the voice session ended")
        self.closed.set()

    def _fail_pending(self, reason: str) -> None:
        for future in self._pending.values():
            if not future.done():
                future.set_result({"error": f"{reason}; the result is unknown"})

    async def _read_loop(self) -> None:
        try:
            while not self._closing:
                transport = self._transport
                if transport is None:
                    return
                try:
                    await self._pump(transport)
                except TransportClosed:
                    self._transport = None
                    self._fail_pending("PointHand disconnected")
                    if self._closing or not await self._reconnect():
                        return
        except BridgeRejected as exc:
            self.failure = exc
            logger.error("voice bridge rejected: {}", exc)
        finally:
            if not self._closing:
                self._transport = None
                self._fail_pending("PointHand disconnected")
                self.closed.set()

    async def _reconnect(self) -> bool:
        for attempt in range(self._max_reconnects):
            await self._sleep(self._backoff[min(attempt, len(self._backoff) - 1)])
            if self._closing:
                return False
            try:
                transport, config = await self._handshake()
            except BridgeRejected:
                raise
            except (OSError, TransportClosed, TimeoutError, ProtocolError) as exc:
                logger.warning("voice bridge reconnect {} failed: {}", attempt + 1, type(exc).__name__)
                continue
            self._transport = transport
            self.reconnects += 1
            if self.on_config is not None:
                await self.on_config(config)
            return True
        self.failure = TransportClosed("PointHand did not come back")
        return False

    async def _pump(self, transport: Transport) -> None:
        frame_header: dict[str, Any] | None = None
        while True:
            raw = await transport.recv()
            if isinstance(raw, (bytes, bytearray)):
                header, frame_header = frame_header, None
                if header is None or len(raw) != header["bytes"]:
                    self.dropped_messages += 1
                    continue
                if self.on_frame is not None:
                    await self.on_frame(header, bytes(raw))
                continue
            try:
                msg = protocol.decode(raw)
            except ProtocolError as exc:
                self.dropped_messages += 1
                logger.warning("voice bridge dropped a message: {}", exc)
                continue
            frame_header = None
            kind = msg["type"]
            if kind == "frame":
                frame_header = msg
            elif kind == "tool_result":
                future = self._pending.get(msg["call_id"])
                if future is not None and not future.done():
                    future.set_result(msg.get("result"))
            elif kind == "control":
                if self.on_control is not None:
                    await self.on_control(msg)
            elif kind == "config":
                if self.on_config is not None:
                    await self.on_config(msg)
            elif kind == "error":
                if msg.get("fatal"):
                    raise BridgeRejected(msg["message"])
                logger.warning("PointHand reported: {}", msg["message"])


async def _quiet_close(transport: Transport) -> None:
    try:
        await transport.close()
    except Exception:
        pass

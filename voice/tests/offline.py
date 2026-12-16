# SPDX-License-Identifier: Apache-2.0
"""Helpers for the local-mode tests: a network block, a fake Ollama server
(OpenAI-compatible, on 127.0.0.1) and a fake Piper program."""

from __future__ import annotations

import ipaddress
import json
import socket
import sys
import threading
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

LOOPBACK_NAMES = {"localhost", "127.0.0.1", "::1", ""}


class NetworkBlocked(OSError):
    pass


def _is_loopback(host: Any) -> bool:
    if not isinstance(host, str):
        return False
    if host in LOOPBACK_NAMES:
        return True
    try:
        return ipaddress.ip_address(host.split("%")[0]).is_loopback
    except ValueError:
        return False


@contextmanager
def network_blocked():
    """Only loopback connections and lookups work inside this block."""
    real_connect = socket.socket.connect
    real_connect_ex = socket.socket.connect_ex
    real_getaddrinfo = socket.getaddrinfo
    attempts: list[Any] = []

    def check(sock: socket.socket, address: Any) -> None:
        if sock.family in (socket.AF_INET, socket.AF_INET6) and not _is_loopback(address[0]):
            attempts.append(address)
            raise NetworkBlocked(f"network blocked by test: {address[0]}")

    def connect(self: socket.socket, address: Any) -> Any:
        check(self, address)
        return real_connect(self, address)

    def connect_ex(self: socket.socket, address: Any) -> Any:
        check(self, address)
        return real_connect_ex(self, address)

    def getaddrinfo(host: Any, *args: Any, **kwargs: Any) -> Any:
        name = host.decode() if isinstance(host, bytes) else host
        if name is not None and not _is_loopback(name):
            attempts.append(name)
            raise socket.gaierror(socket.EAI_NONAME, f"network blocked by test: {name}")
        return real_getaddrinfo(host, *args, **kwargs)

    socket.socket.connect = connect  # type: ignore[method-assign]
    socket.socket.connect_ex = connect_ex  # type: ignore[method-assign]
    socket.getaddrinfo = getaddrinfo  # type: ignore[assignment]
    try:
        yield attempts
    finally:
        socket.socket.connect = real_connect  # type: ignore[method-assign]
        socket.socket.connect_ex = real_connect_ex  # type: ignore[method-assign]
        socket.getaddrinfo = real_getaddrinfo  # type: ignore[assignment]


class FakeOllama:
    """/api/tags plus a streaming /v1/chat/completions that first calls the
    click tool, then answers in words once the tool result is in."""

    def __init__(self, models: tuple[str, ...] = ("qwen2.5:3b",)) -> None:
        self.models = models
        self.requests: list[dict[str, Any]] = []
        owner = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_args: Any) -> None:
                pass

            def do_GET(self) -> None:  # noqa: N802
                if self.path == "/api/tags":
                    body = json.dumps({"models": [{"name": m} for m in owner.models]}).encode()
                    self.send_response(200)
                    self.send_header("Content-Type", "application/json")
                    self.send_header("Content-Length", str(len(body)))
                    self.end_headers()
                    self.wfile.write(body)
                else:
                    self.send_error(404)

            def do_POST(self) -> None:  # noqa: N802
                length = int(self.headers.get("Content-Length", "0"))
                req = json.loads(self.rfile.read(length) or b"{}")
                owner.requests.append(req)
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.end_headers()
                for chunk in owner.reply(req):
                    self.wfile.write(b"data: " + json.dumps(chunk).encode() + b"\n\n")
                    self.wfile.flush()
                self.wfile.write(b"data: [DONE]\n\n")
                self.wfile.flush()

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)

    @property
    def url(self) -> str:
        return f"http://127.0.0.1:{self.server.server_address[1]}"

    def __enter__(self) -> FakeOllama:
        self.thread.start()
        return self

    def __exit__(self, *_exc: Any) -> None:
        self.server.shutdown()
        self.server.server_close()

    @staticmethod
    def _chunk(delta: dict[str, Any], finish: str | None = None) -> dict[str, Any]:
        return {
            "id": "c1",
            "object": "chat.completion.chunk",
            "created": 0,
            "model": "fake",
            "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
        }

    def reply(self, req: dict[str, Any]) -> list[dict[str, Any]]:
        messages = req.get("messages", [])
        if messages and messages[-1].get("role") == "tool":
            return [
                self._chunk({"role": "assistant", "content": "Tamam, tıkladım."}),
                self._chunk({}, "stop"),
            ]
        call = {
            "index": 0,
            "id": "call_1",
            "type": "function",
            "function": {"name": "click", "arguments": json.dumps({"x": 10, "y": 20})},
        }
        return [
            self._chunk({"role": "assistant", "tool_calls": [call]}),
            self._chunk({}, "tool_calls"),
        ]


FAKE_PIPER = r"""
import sys
text = sys.stdin.buffer.read().decode("utf-8").strip()
# 10 ms of a quiet tone per character, 16-bit mono at 22050 Hz.
n = 220 * max(len(text), 1)
sys.stdout.buffer.write((1000).to_bytes(2, "little", signed=True) * n)
"""


def fake_piper(dir_: Path) -> list[str]:
    """A stand-in for the Piper program (same arguments, raw PCM on stdout)."""
    script = dir_ / "fake_piper.py"
    script.write_text(FAKE_PIPER, encoding="utf-8")
    return [sys.executable, str(script)]

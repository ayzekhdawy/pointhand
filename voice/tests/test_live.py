# SPDX-License-Identifier: Apache-2.0
"""Opt-in checks against real providers. Never run in CI.

    POINTHAND_VOICE_LIVE=1 GOOGLE_API_KEY=... uv run pytest tests/test_live.py
    POINTHAND_VOICE_LIVE=1 OPENAI_API_KEY=... uv run pytest tests/test_live.py
"""

import asyncio
import os

import pytest

from pointhand_voice.app import Controller, run_sessions
from pointhand_voice.config import parse_config
from pointhand_voice.services import build_service

from .fakes import FakeBridge, FakeTransport, session

LIVE = os.environ.get("POINTHAND_VOICE_LIVE") == "1"
KEYS = {"gemini_live": "GOOGLE_API_KEY", "openai_realtime": "OPENAI_API_KEY"}

pytestmark = pytest.mark.skipif(not LIVE, reason="set POINTHAND_VOICE_LIVE=1 to call real providers")


@pytest.mark.parametrize("provider", sorted(KEYS))
async def test_session_connects_without_errors(provider):
    key = os.environ.get(KEYS[provider])
    if not key:
        pytest.skip(f"{KEYS[provider]} is not set")
    bridge = FakeBridge()
    controller = Controller()
    cfg = parse_config({"session": session(provider=provider, api_key=key)})

    async def stop_later():
        await asyncio.sleep(5)
        await controller.on_control({"action": "shutdown"})

    stopper = asyncio.create_task(stop_later())
    code = await run_sessions(
        cfg, bridge, controller, transport_factory=FakeTransport, service_factory=build_service
    )
    await stopper
    assert code == 0
    assert "error" not in bridge.names()

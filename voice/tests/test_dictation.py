# SPDX-License-Identifier: Apache-2.0
"""Dictation: microphone -> VAD -> local Whisper, transcripts only."""

import socket

import pytest

from pointhand_voice.app import Controller, build_dictation_session, local_preflight
from pointhand_voice.config import parse_config
from pointhand_voice.local import LocalUnavailable
from pointhand_voice.protocol import ProtocolError

from .fakes import FakeBridge, FakeTransport, Passthrough, session
from .offline import network_blocked
from .test_local import install_fake_models


def dictation(models_dir, **extra):
    return parse_config(
        {
            "session": session(
                provider="local",
                api_key="",
                tools=[],
                mode="dictation",
                local={"models_dir": str(models_dir), "language": "tr"},
                **extra,
            )
        }
    )


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def test_dictation_parses_and_only_runs_locally(tmp_path):
    assert dictation(tmp_path).mode == "dictation"
    assert parse_config({"session": session()}).mode == "assistant"
    with pytest.raises(ProtocolError):
        parse_config({"session": session(mode="dictation")})
    with pytest.raises(ProtocolError):
        parse_config({"session": session(mode="karaoke")})


def test_dictation_needs_only_whisper_and_no_ollama(tmp_path):
    cfg = parse_config(
        {
            "session": session(
                provider="local",
                api_key="",
                mode="dictation",
                local={
                    "models_dir": str(tmp_path),
                    "ollama_url": f"http://127.0.0.1:{free_port()}",
                },
            )
        }
    )
    with pytest.raises(LocalUnavailable) as err:
        local_preflight(cfg)
    assert err.value.code == "models_missing" and "Whisper" in err.value.message
    install_fake_models(tmp_path, "whisper-small")
    with network_blocked():
        local_preflight(cfg)  # no Piper, no voice, Ollama not running: fine


async def test_dictation_session_has_no_model_tools_or_speaker(tmp_path):
    bridge = FakeBridge()
    s = build_dictation_session(
        dictation(tmp_path),
        bridge,
        transport_factory=FakeTransport,
        stack_factory=lambda _cfg, vad: [Passthrough()],
    )
    order = [type(p).__name__ for p in s.parts]
    assert order[1:] == ["MicGate", "Passthrough"]
    assert s.llm is None
    controller = Controller()
    controller.session = s
    await controller.on_control({"action": "notify", "text": "Task #1 finished"})
    await controller.on_control({"action": "mute"})
    assert s.mic.muted

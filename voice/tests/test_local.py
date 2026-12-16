# SPDX-License-Identifier: Apache-2.0
"""The local voice mode (Whisper -> Ollama -> Piper) without internet or keys.

These run in CI. The cascade test blocks every non-loopback connection and
talks to a fake Ollama on 127.0.0.1 through the real Ollama service, and to
a stand-in Piper program through the real Piper service.
"""

import asyncio
import json
import socket
from pathlib import Path

import pytest
from pipecat.frames.frames import (
    Frame,
    TranscriptionFrame,
    TTSAudioRawFrame,
    VADUserStartedSpeakingFrame,
    VADUserStoppedSpeakingFrame,
)
from pipecat.processors.frame_processor import FrameDirection
from pipecat.services.ollama.llm import OLLamaLLMService
from pipecat.workers.runner import WorkerRunner

from pointhand_voice import models
from pointhand_voice.app import EXIT_LOCAL_UNAVAILABLE, Controller, build_session, run_sessions
from pointhand_voice.config import parse_config
from pointhand_voice.local import (
    LocalConfig,
    LocalUnavailable,
    PiperProcessTTSService,
    check_loopback,
    check_models,
    check_ollama,
)
from pointhand_voice.protocol import ProtocolError
from pointhand_voice.services import ProviderStack, frame_rate

from .fakes import FakeBridge, FakeTransport, Passthrough, session
from .offline import FakeOllama, NetworkBlocked, fake_piper, network_blocked


def local_session(models_dir: Path, **local) -> dict:
    return session(provider="local", api_key="", local={"models_dir": str(models_dir), **local})


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def install_fake_models(root: Path, *ids: str) -> None:
    for cid in ids:
        entry = models.entry_path(root, cid)
        entry.parent.mkdir(parents=True, exist_ok=True)
        entry.write_bytes(b"x")
        (models.component_dir(root, cid) / ".verified").write_text("{}")


def test_local_needs_no_api_key(tmp_path):
    cfg = parse_config({"session": local_session(tmp_path)})
    assert cfg.provider == "local" and cfg.api_key == ""
    assert cfg.local == LocalConfig(models_dir=str(tmp_path))


def test_local_settings_are_checked(tmp_path):
    with pytest.raises(ProtocolError):
        parse_config({"session": session(provider="local", api_key="")})
    with pytest.raises(ProtocolError):
        parse_config({"session": local_session(tmp_path, stt_model="whisper-huge")})
    with pytest.raises(ProtocolError):
        parse_config({"session": local_session(tmp_path, language="de")})


def test_local_sends_no_frames_unless_a_vision_model_is_set(tmp_path):
    assert frame_rate(parse_config({"session": local_session(tmp_path)})) == 0
    vision = parse_config({"session": local_session(tmp_path, vision_model="qwen2.5vl:3b")})
    assert frame_rate(vision) == 1.0
    assert vision.local.llm_model == "qwen2.5vl:3b"


def test_ollama_must_be_on_this_pc():
    for url in ("http://192.168.1.5:11434", "https://127.0.0.1:11434", "http://example.com"):
        with pytest.raises(LocalUnavailable) as err:
            check_loopback(url)
        assert err.value.code == "ollama_url"
    assert check_loopback("http://localhost:11434/") == "http://localhost:11434"


def test_a_stopped_ollama_gives_a_clear_error():
    with pytest.raises(LocalUnavailable) as err:
        check_ollama(f"http://127.0.0.1:{free_port()}", "qwen2.5:3b", timeout=1)
    assert err.value.code == "ollama_not_running"
    assert "Ollama is not running" in err.value.message


def test_a_missing_ollama_model_says_how_to_get_it():
    with FakeOllama(models=("llama3.2:latest",)) as fake:
        check_ollama(fake.url, "llama3.2")
        with pytest.raises(LocalUnavailable) as err:
            check_ollama(fake.url, "qwen2.5:3b")
    assert err.value.code == "ollama_model_missing"
    assert "ollama pull qwen2.5:3b" in err.value.message


def test_missing_models_point_to_settings(tmp_path):
    install_fake_models(tmp_path, "whisper-small")
    with pytest.raises(LocalUnavailable) as err:
        check_models(LocalConfig(models_dir=str(tmp_path)))
    assert err.value.code == "models_missing"
    assert "Piper" in err.value.message and "Turkish voice" in err.value.message
    assert "Whisper" not in err.value.message


async def test_session_refuses_to_start_when_ollama_is_not_running(tmp_path):
    install_fake_models(tmp_path, "whisper-small", "piper-runtime", "voice-tr")
    cfg = parse_config(
        {"session": local_session(tmp_path, ollama_url=f"http://127.0.0.1:{free_port()}")}
    )
    bridge = FakeBridge()
    with network_blocked():
        code = await run_sessions(cfg, bridge, Controller(), transport_factory=FakeTransport)
    assert code == EXIT_LOCAL_UNAVAILABLE
    name, data = bridge.events[-1]
    assert name == "error" and data["fatal"] is True
    assert data["code"] == "ollama_not_running"
    assert "Ollama is not running" in data["message"]
    assert "listening_started" not in bridge.names()


def test_the_network_block_works():
    with network_blocked() as attempts:
        with pytest.raises(OSError):
            socket.create_connection(("1.1.1.1", 443), timeout=1)
        with pytest.raises(OSError):
            socket.getaddrinfo("huggingface.co", 443)
        with pytest.raises(NetworkBlocked):
            socket.socket().connect(("8.8.8.8", 53))
    assert len(attempts) == 3


def voice_files(d: Path) -> Path:
    (d / "voice.onnx").write_bytes(b"x")
    (d / "voice.onnx.json").write_text(json.dumps({"audio": {"sample_rate": 22050}}))
    return d / "voice.onnx"


async def test_piper_audio_comes_from_its_stdout(tmp_path):
    tts = PiperProcessTTSService(
        piper_bin=tmp_path / "piper", voice_path=voice_files(tmp_path), command_prefix=fake_piper(tmp_path)
    )
    assert tts.command()[-4:] == ["--model", str(tmp_path / "voice.onnx"), "--output-raw", "--quiet"]
    pcm = b"".join([c async for c in tts._pcm("Merhaba dünya")])
    assert len(pcm) == 220 * len("Merhaba dünya") * 2
    assert not [p for p in tmp_path.iterdir() if p.suffix in (".wav", ".raw", ".pcm")]


class Collector(Passthrough):
    def __init__(self) -> None:
        super().__init__()
        self.audio = 0

    async def process_frame(self, frame: Frame, direction: FrameDirection) -> None:
        if isinstance(frame, TTSAudioRawFrame):
            self.audio += len(frame.audio)
        await super().process_frame(frame, direction)


class CollectingTransport(FakeTransport):
    def __init__(self, _cfg=None) -> None:
        super().__init__()
        self._out = Collector()


async def test_local_cascade_runs_offline_without_a_key(tmp_path):
    """Speech-to-text output -> Ollama (tool call, then words) -> Piper audio,
    with every non-loopback connection blocked and no API key anywhere."""
    voice = voice_files(tmp_path)
    with FakeOllama() as fake, network_blocked() as attempts:
        cfg = parse_config({"session": local_session(tmp_path, ollama_url=fake.url)})
        assert cfg.api_key == ""

        def stack(c, vad):
            return ProviderStack(
                llm=OLLamaLLMService(
                    base_url=fake.url + "/v1",
                    settings=OLLamaLLMService.Settings(model=c.local.ollama_model),
                ),
                post=[
                    PiperProcessTTSService(
                        piper_bin=tmp_path / "piper", voice_path=voice, command_prefix=fake_piper(tmp_path)
                    )
                ],
                user_vad=False,
            )

        bridge = FakeBridge()
        transport = CollectingTransport()
        s = build_session(cfg, bridge, transport_factory=lambda _c: transport, stack_factory=stack)
        runner = WorkerRunner(handle_sigint=False)
        await runner.add_workers(s.task)
        run = asyncio.create_task(runner.run())
        await asyncio.sleep(0.3)
        await s.task.queue_frame(VADUserStartedSpeakingFrame())
        await s.task.queue_frame(TranscriptionFrame("Bir yere tıkla", "user", "now", finalized=True))
        await s.task.queue_frame(VADUserStoppedSpeakingFrame())
        for _ in range(300):
            if bridge.calls and transport._out.audio and len(fake.requests) >= 2:
                break
            await asyncio.sleep(0.05)
        await s.task.cancel()
        await run
    assert bridge.calls == [("click", {"x": 10, "y": 20})]
    assert len(fake.requests) == 2
    assert fake.requests[0]["tools"][0]["function"]["name"] == "click"
    assert fake.requests[0]["messages"][-1] == {"role": "user", "content": "Bir yere tıkla"}
    assert transport._out.audio > 0
    assert attempts == []

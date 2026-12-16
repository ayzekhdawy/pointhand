# SPDX-License-Identifier: Apache-2.0
"""Opt-in end-to-end check of the local mode with the real models, the real
Piper program and a real Ollama, with every non-loopback connection blocked
and no API key. Never runs in CI (it needs ~2.5 GB of models and Ollama).

    POINTHAND_VOICE_LOCAL_E2E=1 POINTHAND_VOICE_MODELS=<dir> \
        uv run pytest tests/test_local_e2e.py -s

<dir> holds whisper-small (or set POINTHAND_VOICE_STT=whisper-base), piper-runtime, voice-tr and voice-en (download them
with "pointhand-voice models download ID --dir <dir>"); Ollama must be
running with qwen2.5:3b (or set POINTHAND_VOICE_OLLAMA_MODEL).
"""

import asyncio
import os
import time
from pathlib import Path

import pytest
from pipecat.audio.utils import create_file_resampler
from pipecat.frames.frames import Frame, InputAudioRawFrame, StartFrame, TTSAudioRawFrame
from pipecat.processors.frame_processor import FrameDirection, FrameProcessor
from pipecat.workers.runner import WorkerRunner

from pointhand_voice import models
from pointhand_voice.app import build_session, local_preflight
from pointhand_voice.config import parse_config
from pointhand_voice.local import PiperProcessTTSService

from .fakes import FakeBridge, Passthrough, session
from .offline import network_blocked

E2E = os.environ.get("POINTHAND_VOICE_LOCAL_E2E") == "1"
pytestmark = pytest.mark.skipif(not E2E, reason="set POINTHAND_VOICE_LOCAL_E2E=1 (needs local models and Ollama)")

TOOLS = [
    {
        "name": "open_app",
        "description": "Open an application on the user's PC by name.",
        "parameters": {
            "type": "object",
            "properties": {"name": {"type": "string", "description": "Application name"}},
            "required": ["name"],
        },
    }
]
PROMPT = (
    "You are PointHand, a voice assistant that controls the user's Windows PC. "
    "When the user asks to open an application, call open_app. Answer in one short sentence, "
    "in the user's language."
)
CASES = {
    "en": ("voice-en", "Please open Notepad.", ("notepad", "pad")),
    "tr": ("voice-tr", "Hesap makinesini aç.", ("hesap", "makine")),
}


async def speak(root: Path, voice: str, text: str) -> bytes:
    """The user's request as 16 kHz PCM, spoken by Piper (kept in memory)."""
    tts = PiperProcessTTSService(
        piper_bin=models.entry_path(root, "piper-runtime"),
        voice_path=models.component_dir(root, voice) / "voice.onnx",
        speaker=0 if voice == "voice-en" else None,
    )
    pcm = b"".join([c async for c in tts._pcm(text)])
    return await create_file_resampler().resample(pcm, tts._voice_rate, 16000)


class MicFromMemory(FrameProcessor):
    """Plays PCM into the pipeline in real time, like a microphone."""

    def __init__(self, pcm: bytes) -> None:
        super().__init__()
        silence = b"\0" * 16000  # 0.5 s
        self._pcm = silence + pcm + silence * 6
        self._speech_end = len(silence) + len(pcm)
        self.speech_ended: float | None = None
        self.done = asyncio.Event()

    async def process_frame(self, frame: Frame, direction: FrameDirection) -> None:
        await super().process_frame(frame, direction)
        await self.push_frame(frame, direction)
        if isinstance(frame, StartFrame):
            self.create_task(self._play())

    async def _play(self) -> None:
        step = 640  # 20 ms at 16 kHz, 16-bit mono
        for i in range(0, len(self._pcm), step):
            await self.push_frame(InputAudioRawFrame(self._pcm[i : i + step], 16000, 1))
            if self.speech_ended is None and i + step >= self._speech_end:
                self.speech_ended = time.monotonic()
            await asyncio.sleep(0.02)
        self.done.set()


class Speaker(Passthrough):
    def __init__(self) -> None:
        super().__init__()
        self.audio = 0
        self.first_audio: float | None = None

    async def process_frame(self, frame: Frame, direction: FrameDirection) -> None:
        if isinstance(frame, TTSAudioRawFrame):
            self.audio += len(frame.audio)
            self.first_audio = self.first_audio or time.monotonic()
        await super().process_frame(frame, direction)


class MemoryTransport:
    def __init__(self, pcm: bytes) -> None:
        self.mic = MicFromMemory(pcm)
        self.speaker = Speaker()

    def input(self):
        return self.mic

    def output(self):
        return self.speaker


@pytest.mark.parametrize("lang", sorted(CASES))
async def test_local_voice_works_offline_without_a_key(lang):
    root = Path(os.environ["POINTHAND_VOICE_MODELS"])
    voice, text, words = CASES[lang]
    model = os.environ.get("POINTHAND_VOICE_OLLAMA_MODEL", "qwen2.5:3b")
    stt = os.environ.get("POINTHAND_VOICE_STT", "whisper-small")
    with network_blocked() as attempts:
        pcm = await speak(root, voice, text)
        cfg = parse_config(
            {
                "session": session(
                    provider="local",
                    api_key="",
                    system_prompt=PROMPT,
                    tools=TOOLS,
                    local={
                        "models_dir": str(root),
                        "stt_model": stt,
                        "voice": voice,
                        "language": lang,
                        "ollama_model": model,
                    },
                )
            }
        )
        local_preflight(cfg)
        bridge = FakeBridge()
        transport = MemoryTransport(pcm)
        s = build_session(cfg, bridge, transport_factory=lambda _c: transport)
        runner = WorkerRunner(handle_sigint=False)
        await runner.add_workers(s.task)
        run = asyncio.create_task(runner.run())
        await transport.mic.done.wait()
        for _ in range(1200):
            if bridge.calls and transport.speaker.audio:
                break
            await asyncio.sleep(0.1)
        await asyncio.sleep(1)
        await s.task.cancel()
        await run
    transcripts = [d.get("text", "") for n, d in bridge.events if n == "transcript_final"]
    print(f"\n[{lang}] {stt} + {model} + Piper {voice}")
    print(f"[{lang}] said: {text!r}")
    print(f"[{lang}] heard: {transcripts!r}")
    print(f"[{lang}] tool calls: {bridge.calls!r}")
    print(f"[{lang}] reply audio: {transport.speaker.audio} bytes")
    if transport.speaker.first_audio and transport.mic.speech_ended:
        delay = transport.speaker.first_audio - transport.mic.speech_ended
        print(f"[{lang}] spoken reply started {delay:.1f} s after the user stopped speaking")
    print(f"[{lang}] blocked network attempts: {attempts!r}")
    assert attempts == []
    assert any(any(w in t.lower() for w in words) for t in transcripts)
    assert transport.speaker.audio > 0
    assert any(name == "open_app" for name, _ in bridge.calls)

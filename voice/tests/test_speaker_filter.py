# SPDX-License-Identifier: Apache-2.0
"""Speaker filter: distant, quiet voices become silence; the user at the PC passes."""

import math
import struct

from pipecat.frames.frames import InputAudioRawFrame
from pipecat.tests.utils import run_test

from pointhand_voice.app import build_dictation_session, build_session
from pointhand_voice.config import parse_config
from pointhand_voice.processors import SPEAKER_FILTERS, SpeakerGate, level_dbfs

from .fakes import FakeBridge, FakeRealtimeService, FakeTransport, Passthrough, session

RATE = 16000
FRAME = 320  # 20 ms


def tone(dbfs: float) -> InputAudioRawFrame:
    amp = 32767 * 10 ** (dbfs / 20) * math.sqrt(2)
    pcm = b"".join(
        struct.pack("<h", int(amp * math.sin(2 * math.pi * 440 * i / RATE))) for i in range(FRAME)
    )
    return InputAudioRawFrame(audio=pcm, sample_rate=RATE, num_channels=1)


def silent(frame) -> bool:
    return not any(frame.audio)


def test_level_is_measured_in_dbfs():
    assert abs(level_dbfs(tone(-20).audio) + 20) < 0.5
    assert level_dbfs(bytes(640)) == -120.0
    assert level_dbfs(b"") == -120.0


async def test_distant_voice_is_silenced_and_timing_is_kept():
    gate = SpeakerGate(SPEAKER_FILTERS["normal"])
    frames = [tone(-60) for _ in range(30)]  # 600 ms of a TV in the next room
    down, _ = await run_test(gate, frames_to_send=frames, expected_down_frames=None)
    audio = [f for f in down if isinstance(f, InputAudioRawFrame)]
    # All but the 200 ms pre-roll still held went out, as silence.
    assert len(audio) == 30 - 10
    assert all(silent(f) for f in audio)


async def test_near_voice_passes_with_its_first_syllable_and_ending():
    gate = SpeakerGate(SPEAKER_FILTERS["normal"])
    quiet_start = [tone(-55) for _ in range(5)]  # soft onset, 100 ms
    speech = [tone(-25) for _ in range(10)]
    tail = [tone(-55) for _ in range(20)]  # 400 ms tail: inside the 600 ms hold
    frames = quiet_start + speech + tail
    down, _ = await run_test(gate, frames_to_send=frames, expected_down_frames=None)
    audio = [f for f in down if isinstance(f, InputAudioRawFrame)]
    assert len(audio) == len(frames)
    assert not any(silent(f) for f in audio), "onset or ending was cut"
    assert [f.audio for f in audio] == [f.audio for f in frames]


async def test_strict_drops_what_normal_lets_through():
    frames = [tone(-42) for _ in range(20)]
    normal, _ = await run_test(
        SpeakerGate(SPEAKER_FILTERS["normal"]), frames_to_send=frames, expected_down_frames=None
    )
    strict, _ = await run_test(
        SpeakerGate(SPEAKER_FILTERS["strict"]), frames_to_send=frames, expected_down_frames=None
    )
    assert not any(silent(f) for f in normal if isinstance(f, InputAudioRawFrame))
    assert all(silent(f) for f in strict if isinstance(f, InputAudioRawFrame))


def test_the_filter_sits_right_after_the_mic_gate(tmp_path):
    cfg = parse_config({"session": session(speaker_filter="normal")})
    s = build_session(
        cfg, FakeBridge(), transport_factory=FakeTransport, service_factory=lambda _c: FakeRealtimeService()
    )
    order = [type(p).__name__ for p in s.parts]
    assert order.index("SpeakerGate") == order.index("MicGate") + 1
    off = build_session(
        parse_config({"session": session()}),
        FakeBridge(),
        transport_factory=FakeTransport,
        service_factory=lambda _c: FakeRealtimeService(),
    )
    assert "SpeakerGate" not in [type(p).__name__ for p in off.parts]
    d = build_dictation_session(
        parse_config(
            {
                "session": session(
                    provider="local",
                    api_key="",
                    tools=[],
                    mode="dictation",
                    speaker_filter="strict",
                    local={"models_dir": str(tmp_path)},
                )
            }
        ),
        FakeBridge(),
        transport_factory=FakeTransport,
        stack_factory=lambda _c, vad: [Passthrough()],
    )
    assert [type(p).__name__ for p in d.parts][1:] == ["MicGate", "SpeakerGate", "Passthrough"]

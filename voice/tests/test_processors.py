# SPDX-License-Identifier: Apache-2.0
import io

import pytest
from PIL import Image
from pipecat.frames.frames import (
    BotStartedSpeakingFrame,
    BotStoppedSpeakingFrame,
    ErrorFrame,
    InputAudioRawFrame,
    InputImageRawFrame,
    InterimTranscriptionFrame,
    InterruptionFrame,
    OutputAudioRawFrame,
    TranscriptionFrame,
    UserStartedSpeakingFrame,
    UserStoppedSpeakingFrame,
)
from pipecat.tests.utils import run_test

from pointhand_voice.processors import (
    AudioGate,
    EventObserver,
    FrameInjector,
    MicGate,
    decode_jpeg,
    event_for,
)
from pointhand_voice.ratelimit import FrameRateLimiter

from .fakes import FakeBridge


def out_audio(n=480):
    return OutputAudioRawFrame(audio=b"\x00\x00" * n, sample_rate=24000, num_channels=1)


def in_audio(n=160):
    return InputAudioRawFrame(audio=b"\x00\x00" * n, sample_rate=16000, num_channels=1)


def jpeg(size=(8, 4), fmt="JPEG"):
    buf = io.BytesIO()
    Image.new("RGB", size, (200, 10, 10)).save(buf, format=fmt)
    return buf.getvalue()


def test_event_mapping():
    assert event_for(UserStartedSpeakingFrame()) == ("user_speaking", {"speaking": True})
    assert event_for(UserStoppedSpeakingFrame()) == ("user_speaking", {"speaking": False})
    assert event_for(InterimTranscriptionFrame("mer", "u", "t"))[0] == "transcript_partial"
    assert event_for(TranscriptionFrame("merhaba", "u", "t")) == (
        "transcript_final",
        {"text": "merhaba"},
    )
    assert event_for(BotStartedSpeakingFrame())[0] == "assistant_speaking"
    assert event_for(InterruptionFrame()) == ("interrupted", {})
    assert event_for(ErrorFrame("boom")) == ("error", {"message": "boom", "fatal": False})
    assert event_for(in_audio()) is None


async def test_observer_reports_once_and_only_on_change():
    bridge = FakeBridge()
    observer = EventObserver(bridge.send_event)
    started = UserStartedSpeakingFrame()
    await observer.observe(started)
    await observer.observe(started)
    await observer.observe(UserStartedSpeakingFrame())
    await observer.observe(UserStoppedSpeakingFrame())
    assert bridge.events == [
        ("user_speaking", {"speaking": True}),
        ("user_speaking", {"speaking": False}),
    ]


async def test_observer_counts_usage_and_reports_it_after_speech():
    bridge = FakeBridge()
    observer = EventObserver(bridge.send_event)
    await observer.observe(in_audio(16000))
    await observer.observe(out_audio(12000))
    await observer.observe(InputImageRawFrame(image=b"\x00" * 3, size=(1, 1), format="RGB"))
    await observer.observe(BotStartedSpeakingFrame())
    await observer.observe(BotStoppedSpeakingFrame())
    name, usage = bridge.events[-1]
    assert name == "usage"
    assert usage["audio_in_secs"] == 1.0
    assert usage["audio_out_secs"] == 0.5
    assert usage["frames"] == 1


async def test_barge_in_clears_queued_assistant_audio():
    gate = AudioGate()
    frames = [
        out_audio(),
        UserStartedSpeakingFrame(),
        out_audio(),
        out_audio(),
        UserStoppedSpeakingFrame(),
        out_audio(),
    ]
    down, _ = await run_test(
        gate,
        frames_to_send=frames,
        expected_down_frames=[
            UserStartedSpeakingFrame,
            UserStoppedSpeakingFrame,
            OutputAudioRawFrame,
        ],
    )
    # The reply that was playing and everything queued during the user's turn
    # is gone; only audio of the new reply plays.
    assert gate.dropped == 3
    assert down[-1] is frames[-1]
    assert not gate.closed


async def test_stop_speaking_drops_only_older_audio():
    gate = AudioGate()
    queued = out_audio()
    frames = [queued, InterruptionFrame(), out_audio()]
    down, _ = await run_test(
        gate,
        frames_to_send=frames,
        expected_down_frames=[InterruptionFrame, OutputAudioRawFrame],
    )
    assert gate.dropped == 1
    assert down[-1] is frames[-1]


async def test_mic_gate_drops_audio_while_muted():
    mic = MicGate()
    mic.muted = True
    await run_test(
        mic,
        frames_to_send=[in_audio(), UserStartedSpeakingFrame()],
        expected_down_frames=[UserStartedSpeakingFrame],
    )


def test_decode_jpeg_gives_rgb_frame():
    frame = decode_jpeg(jpeg((8, 4)))
    assert frame.size == (8, 4) and frame.format == "RGB"
    assert len(frame.image) == 8 * 4 * 3


@pytest.mark.parametrize("data", [b"not an image", jpeg(fmt="PNG")])
def test_decode_rejects_non_jpeg(data):
    with pytest.raises(ValueError):
        decode_jpeg(data)


async def test_injector_waits_for_start_and_limits_rate():
    pushed = []
    injector = FrameInjector(FrameRateLimiter(1.0))

    async def capture(frame, direction=None):
        pushed.append(frame)

    injector.push_frame = capture
    assert not await injector.inject(jpeg(), now=0.0)
    injector.started = True
    assert await injector.inject(jpeg(), now=0.0)
    assert not await injector.inject(jpeg(), now=0.5)
    assert not await injector.inject(b"junk", now=1.0)
    assert injector.rejected == 1
    assert await injector.inject(jpeg(), now=2.0)
    assert len(pushed) == 2 and all(isinstance(f, InputImageRawFrame) for f in pushed)

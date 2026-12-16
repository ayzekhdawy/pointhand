# SPDX-License-Identifier: Apache-2.0
"""Wake word ("Hey Point") and spoken stop, with a scripted detector and reader."""

import pytest
from pipecat.audio.vad.vad_analyzer import VADState
from pipecat.frames.frames import InputAudioRawFrame
from pipecat.tests.utils import run_test

from pointhand_voice.app import build_session
from pointhand_voice.config import parse_config
from pointhand_voice.keywords import KeywordSpotter, find_wake, is_stop, words
from pointhand_voice.protocol import EVENTS, ProtocolError

from .fakes import FakeBridge, FakeRealtimeService, FakeTransport, session

RATE = 16000
FRAME_BYTES = 640  # 20 ms


class FakeVAD:
    """Speaking while the audio is not silent; no hysteresis."""

    async def analyze_audio(self, buffer: bytes) -> VADState:
        return VADState.SPEAKING if any(buffer) else VADState.QUIET

    def set_sample_rate(self, _rate: int) -> None:
        pass


def speech(marker: int, frames: int) -> list[InputAudioRawFrame]:
    return [
        InputAudioRawFrame(audio=bytes([marker]) * FRAME_BYTES, sample_rate=RATE, num_channels=1)
        for _ in range(frames)
    ]


def quiet(frames: int) -> list[InputAudioRawFrame]:
    return [
        InputAudioRawFrame(audio=bytes(FRAME_BYTES), sample_rate=RATE, num_channels=1)
        for _ in range(frames)
    ]


class Reader:
    def __init__(self, texts: dict[int, str]) -> None:
        self.texts = texts
        self.calls = 0

    async def __call__(self, pcm: bytes, _rate: int) -> str:
        self.calls += 1
        marker = next((b for b in pcm if b), 0)
        if marker == 99:
            raise RuntimeError("model broke")
        return self.texts.get(marker, "")


class Clock:
    def __init__(self) -> None:
        self.t = 0.0

    def __call__(self) -> float:
        return self.t


def spotter(texts, *, wake=True, stop=True, clock=None, **kw):
    events: list[str] = []

    async def emit(name: str, **_data):
        events.append(name)

    reader = Reader(texts)
    s = KeywordSpotter(
        vad=FakeVAD(),
        transcribe=reader,
        emit=emit,
        wake=wake,
        stop=stop,
        clock=clock or Clock(),
        **kw,
    )
    return s, events, reader


async def run(s, frames):
    down, _ = await run_test(s, frames_to_send=frames, expected_down_frames=None)
    await s.drain()
    return [f for f in down if isinstance(f, InputAudioRawFrame)]


def real(frames):
    return [f for f in frames if any(f.audio)]


# --- phrases -------------------------------------------------------------


@pytest.mark.parametrize(
    "text",
    ["Hey Point, Not Defteri'ni aç", "hey poynt", "Hey point.", "Ey Point ne var", "heypoint", "Hey PointHand"],
)
def test_wake_phrases(text):
    assert find_wake(words(text)) is not None


@pytest.mark.parametrize("text", ["point the cursor", "hey", "pointer", "Not defterini aç", "hey dostum"])
def test_not_wake_phrases(text):
    assert find_wake(words(text)) is None


@pytest.mark.parametrize(
    "text", ["Dur.", "tamam dur", "Hemen dur!", "STOP", "dur dur", "Hey Point dur", "iptal", "bekle lütfen", "DUR"]
)
def test_stop_phrases(text):
    assert is_stop(words(text))


@pytest.mark.parametrize(
    "text",
    ["durumu söyle", "durağa git", "dur ve sonra kaydet", "", "tamam", "stop the music and play jazz now please"],
)
def test_not_stop_phrases(text):
    assert not is_stop(words(text))


def test_turkish_letters_fold():
    assert words("İPTAL, DURDUR") == ["iptal", "durdur"]


# --- the spotter ---------------------------------------------------------


async def test_asleep_the_model_hears_silence_until_hey_point():
    s, events, _ = spotter({5: "hey point not defterini aç", 6: "bunu duymamalı"})
    frames = speech(6, 10) + quiet(20) + speech(5, 10) + quiet(20) + speech(6, 5) + quiet(5)
    down = await run(s, frames)
    assert events[0] == "sleeping"
    assert "wake" in events
    # The first, unaddressed utterance never reached the model.
    assert not any(f.audio[0] == 6 for f in real(down[: len(down) // 2]))
    # The wake utterance went out whole, and later speech passes as it is.
    assert sum(1 for f in down if f.audio[0] == 5) == 10
    assert sum(1 for f in down if f.audio[0] == 6) == 5
    assert s.awake


async def test_unaddressed_speech_stays_local():
    s, events, _ = spotter({6: "bugün hava güzel"})
    down = await run(s, speech(6, 10) + quiet(20))
    assert not real(down)
    assert events == ["sleeping"]


async def test_a_long_request_wakes_on_its_opening():
    s, events, reader = spotter({5: "hey point bir rapor yaz"}, wake_window_secs=0.4)
    down = await run(s, speech(5, 200) + quiet(10))
    assert "wake" in events
    assert sum(1 for f in down if f.audio[0] == 5) >= 200
    assert reader.calls == 1


async def test_stop_is_heard_awake_or_asleep():
    s, events, _ = spotter({7: "tamam dur"})
    await run(s, speech(7, 10) + quiet(20))
    assert "stop_requested" in events
    assert "wake" not in events

    s, events, _ = spotter({7: "dur"}, wake=False)
    await run(s, speech(7, 10) + quiet(20))
    assert events == ["stop_requested"]


async def test_awake_requests_are_reported_and_long_ones_are_not_read():
    s, events, reader = spotter({8: "durumu söyle"}, wake=False)
    await run(s, speech(8, 10) + quiet(10) + speech(9, 200) + quiet(10))
    assert events == ["user_command", "user_command"]
    assert reader.calls == 1


async def test_stop_off_reads_stop_as_a_request():
    s, events, _ = spotter({7: "dur"}, wake=False, stop=False)
    await run(s, speech(7, 10) + quiet(10))
    assert events == ["user_command"]


async def test_falls_asleep_after_a_quiet_spell():
    clock = Clock()
    s, events, _ = spotter({5: "hey point"}, clock=clock, idle_secs=10)
    await run(s, speech(5, 10) + quiet(10))
    assert s.awake
    clock.t = 30.0
    await run(s, quiet(3))
    assert not s.awake
    assert events.count("sleeping") >= 2


async def test_a_broken_reader_never_stops_the_session():
    s, events, _ = spotter({}, wake=False)
    down = await run(s, speech(99, 10) + quiet(10))
    assert len(real(down)) == 10
    assert events == ["user_command"]


# --- config and pipeline -------------------------------------------------


KW = {"wake": True, "stop": True, "models_dir": "C:/models", "stt_model": "whisper-base"}


def test_events_are_part_of_the_protocol():
    assert {"wake", "sleeping", "stop_requested", "user_command"} <= EVENTS


def test_keywords_config():
    cfg = parse_config({"session": session(keywords=KW)})
    assert cfg.keywords is not None and cfg.keywords.wake and cfg.keywords.stop
    assert parse_config({"session": session()}).keywords is None
    assert parse_config({"session": session(keywords={"wake": False, "stop": False})}).keywords is None
    for bad in (
        {"wake": "yes"},
        {"wake": True},
        {**KW, "stt_model": "whisper-huge"},
        {**KW, "idle_secs": 1},
        [],
    ):
        with pytest.raises(ProtocolError):
            parse_config({"session": session(keywords=bad)})


def test_spotter_sits_after_the_mic_gates():
    cfg = parse_config({"session": session(keywords=KW, speaker_filter="normal")})
    s = build_session(
        cfg,
        FakeBridge(),
        transport_factory=FakeTransport,
        service_factory=lambda _c: FakeRealtimeService(),
        keyword_factory=lambda kw, emit: spotter({}, wake=kw.wake)[0],
    )
    order = [type(p).__name__ for p in s.parts]
    assert order.index("KeywordSpotter") == order.index("SpeakerGate") + 1
    assert order.index("KeywordSpotter") < order.index("FrameInjector")
    assert not s.keywords_unavailable


def test_a_missing_model_leaves_voice_working():
    def broken(_kw, _emit):
        raise FileNotFoundError("model.bin")

    cfg = parse_config({"session": session(keywords=KW)})
    s = build_session(
        cfg,
        FakeBridge(),
        transport_factory=FakeTransport,
        service_factory=lambda _c: FakeRealtimeService(),
        keyword_factory=broken,
    )
    assert "KeywordSpotter" not in [type(p).__name__ for p in s.parts]
    assert s.keywords_unavailable

# SPDX-License-Identifier: Apache-2.0
"""Wake word ("Hey Point") and spoken stop ("dur", "stop"), heard on this PC.

The spotter sits right after the microphone gates. It finds short speech
segments with its own voice detector and reads them with the local Whisper
model, so nothing leaves the computer for this:

* Asleep (wake word on): the model hears silence. Speech is held back until
  the start of a segment reads "Hey Point"; then the held audio and
  everything after it go to the model, so "Hey Point, open Notepad" works in
  one breath. After a quiet spell the spotter falls asleep again.
* Stop: a short segment that is only a stop phrase ("dur", "tamam dur",
  "hemen dur", "stop", "bekle", "iptal") reports stop_requested at once,
  awake or asleep, so PointHand stops the action in flight without waiting
  for the model. Any other finished segment while awake reports
  user_command, which tells PointHand a new request has started.
"""

from __future__ import annotations

import asyncio
import re
import time
from collections import deque
from collections.abc import Awaitable, Callable
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from pipecat.audio.vad.vad_analyzer import VADState
from pipecat.frames.frames import (
    BotStartedSpeakingFrame,
    BotStoppedSpeakingFrame,
    Frame,
    InputAudioRawFrame,
    StartFrame,
)
from pipecat.processors.frame_processor import FrameDirection, FrameProcessor

Emit = Callable[..., Awaitable[Any]]
Transcribe = Callable[[bytes, int], Awaitable[str]]

_TR = str.maketrans(
    {"ı": "i", "ş": "s", "ğ": "g", "ü": "u", "ö": "o", "ç": "c", "â": "a", "î": "i", "û": "u"}
)
_NON_WORD = re.compile(r"[^a-z0-9]+")

WAKE_LEADS = frozenset({"hey", "hei", "hay", "hej", "ey", "hi", "he", "ei"})
POINT_FORMS = frozenset({"point", "poynt", "poin", "pont", "poind", "poynd", "boynt", "pointhand"})
STOP_WORDS = frozenset(
    {"dur", "durdur", "stop", "bekle", "yeter", "iptal", "cancel", "halt", "wait", "enough"}
)
# Words that may come with a stop phrase without making it a request.
FILLERS = frozenset(
    {"tamam", "hemen", "lutfen", "simdi", "ok", "okay", "okey", "please", "now", "ya", "artik", "bi", "bir"}
)
MAX_STOP_WORDS = 5


def words(text: str) -> list[str]:
    """Lower-cased ASCII words; Turkish letters folded (İ/ı -> i, ş -> s, ...)."""
    text = text.replace("İ", "i").replace("I", "ı").lower().translate(_TR)
    return [w for w in _NON_WORD.split(text) if w]


def _distance(a: str, b: str) -> int:
    prev = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        cur = [i]
        for j, cb in enumerate(b, 1):
            cur.append(min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (ca != cb)))
        prev = cur
    return prev[-1]


def _is_point(word: str) -> bool:
    if word in POINT_FORMS or word.startswith("pointhand"):
        return True
    return len(word) >= 4 and min(_distance(word, "point"), _distance(word, "poynt")) <= 1


def find_wake(ws: list[str]) -> int | None:
    """Index of the first word after "Hey Point" at the start, or None."""
    for i, w in enumerate(ws[:3]):
        if w in WAKE_LEADS and i + 1 < len(ws) and _is_point(ws[i + 1]):
            return i + 2
        # Joined: "heypoint", "eypoint".
        for lead in WAKE_LEADS:
            if w.startswith(lead) and len(w) > len(lead) and _is_point(w[len(lead):]):
                return i + 1
    return None


def is_stop(ws: list[str]) -> bool:
    """True when the whole utterance is a stop phrase ("tamam dur", "hey point stop")."""
    if not ws or len(ws) > MAX_STOP_WORDS:
        return False
    core = [w for w in ws if w not in FILLERS and w not in WAKE_LEADS and not _is_point(w)]
    return bool(core) and all(w in STOP_WORDS for w in core)


@dataclass(frozen=True)
class KeywordConfig:
    wake: bool
    stop: bool
    models_dir: str
    stt_model: str
    language: str | None = None
    idle_secs: float = 12.0

    @property
    def model_dir(self) -> Path:
        from . import models

        return models.component_dir(Path(self.models_dir), self.stt_model)


def _silent(frame: InputAudioRawFrame) -> InputAudioRawFrame:
    return InputAudioRawFrame(
        audio=bytes(len(frame.audio)), sample_rate=frame.sample_rate, num_channels=frame.num_channels
    )


def _secs(frame: InputAudioRawFrame) -> float:
    rate = frame.sample_rate or 16000
    return len(frame.audio) / (2 * max(1, frame.num_channels) * rate)


class KeywordSpotter(FrameProcessor):
    """See the module docstring. Never logs or reports what was said."""

    def __init__(
        self,
        *,
        vad: Any,
        transcribe: Transcribe,
        emit: Emit,
        wake: bool,
        stop: bool,
        idle_secs: float = 12.0,
        wake_window_secs: float = 1.6,
        stop_max_secs: float = 2.5,
        max_hold_secs: float = 8.0,
        pre_roll_secs: float = 0.3,
        clock: Callable[[], float] = time.monotonic,
        **kwargs: Any,
    ):
        super().__init__(**kwargs)
        self.vad = vad
        self.transcribe = transcribe
        self.emit = emit
        self.wake_enabled = wake
        self.stop_enabled = stop
        self.idle_secs = idle_secs
        self.wake_window = wake_window_secs
        self.stop_max = stop_max_secs
        self.max_hold = max_hold_secs
        self.pre_roll = pre_roll_secs
        self.clock = clock
        self.awake = not wake
        self.assistant_speaking = False
        self._pre: deque[InputAudioRawFrame] = deque()
        self._segment: list[InputAudioRawFrame] = []
        self._segment_secs = 0.0
        self._in_speech = False
        self._wake_checked = False
        self._last_activity = clock()
        self._tasks: set[asyncio.Task[None]] = set()
        self._lock = asyncio.Lock()
        # While asleep: real audio since the start of the oldest segment whose
        # check is still open, numbered, so a "Hey Point" read late still
        # hands the model everything said since (nothing is lost while reading).
        self._held: deque[tuple[int, InputAudioRawFrame]] = deque()
        self._held_secs = 0.0
        self._seq = 0
        self._segment_start = 0

    async def drain(self) -> None:
        """Waits for pending segment checks (tests)."""
        while self._tasks:
            await asyncio.gather(*list(self._tasks))

    def _spawn(self, coro: Awaitable[None]) -> None:
        task = asyncio.ensure_future(coro)
        self._tasks.add(task)
        task.add_done_callback(self._tasks.discard)

    async def setup(self, setup: Any) -> None:
        await super().setup(setup)
        rate = getattr(setup, "audio_in_sample_rate", None)
        if rate and hasattr(self.vad, "set_sample_rate"):
            self.vad.set_sample_rate(rate)

    async def process_frame(self, frame: Frame, direction: FrameDirection) -> None:
        await super().process_frame(frame, direction)
        if isinstance(frame, StartFrame) and not self.awake:
            await self.emit("sleeping")
        elif isinstance(frame, BotStartedSpeakingFrame):
            self.assistant_speaking = True
            self._last_activity = self.clock()
        elif isinstance(frame, BotStoppedSpeakingFrame):
            self.assistant_speaking = False
            self._last_activity = self.clock()
        if direction != FrameDirection.DOWNSTREAM or not isinstance(frame, InputAudioRawFrame):
            await self.push_frame(frame, direction)
            return
        await self._audio(frame)

    def _hold(self, frame: InputAudioRawFrame) -> None:
        self._held.append((self._seq, frame))
        self._held_secs += _secs(frame)
        while self._held and self._held_secs > self.max_hold:
            self._held_secs -= _secs(self._held.popleft()[1])

    def _release(self, upto: int) -> None:
        """Forgets held audio up to frame number upto (that speech was not for us)."""
        while self._held and self._held[0][0] <= upto:
            self._held_secs -= _secs(self._held.popleft()[1])

    async def _audio(self, frame: InputAudioRawFrame) -> None:
        self._seq += 1
        state = await self.vad.analyze_audio(frame.audio)
        speaking = state != VADState.QUIET
        if speaking and not self._in_speech:
            self._in_speech = True
            self._wake_checked = False
            self._segment = list(self._pre)
            self._segment_secs = sum(_secs(f) for f in self._segment)
            self._segment_start = self._seq - len(self._pre)
            if not self.awake:
                for i, f in enumerate(self._pre):
                    self._held.append((self._segment_start + i, f))
                    self._held_secs += _secs(f)
            self._pre.clear()
            self._last_activity = self.clock()
        if self._in_speech:
            self._segment.append(frame)
            self._segment_secs += _secs(frame)
        else:
            self._pre.append(frame)
            while self._pre and sum(_secs(f) for f in self._pre) > self.pre_roll:
                self._pre.popleft()
        if self.awake:
            await self.push_frame(frame)
        else:
            if self._in_speech or self._tasks:
                self._hold(frame)
            await self.push_frame(_silent(frame))

        if self._in_speech and not speaking:
            self._in_speech = False
            self._last_activity = self.clock()
            segment, secs = self._segment, self._segment_secs
            self._segment, self._segment_secs = [], 0.0
            self._spawn(self._finished(segment, secs, self._wake_checked, self._seq))
        elif self._in_speech and not self.awake and not self._wake_checked:
            if self._segment_secs >= self.wake_window:
                # A long utterance: look for the wake word in its opening.
                self._wake_checked = True
                self._spawn(self._opening(list(self._segment)))
        elif self.awake and self.wake_enabled and not self._in_speech:
            idle = self.clock() - self._last_activity
            if idle >= self.idle_secs and not self.assistant_speaking:
                self.awake = False
                await self.emit("sleeping")

    async def _read(self, segment: list[InputAudioRawFrame]) -> list[str]:
        if not segment:
            return []
        rate = segment[0].sample_rate or 16000
        async with self._lock:
            try:
                text = await self.transcribe(b"".join(f.audio for f in segment), rate)
            except Exception:  # noqa: BLE001 - a failed read must never stop the session
                return []
        return words(text)

    async def _opening(self, segment: list[InputAudioRawFrame]) -> None:
        if self.awake:
            return
        if find_wake(await self._read(segment)) is not None:
            await self._wake_up()

    async def _wake_up(self) -> None:
        if self.awake:
            return
        self.awake = True
        self._last_activity = self.clock()
        await self.emit("wake")
        # The model hears everything since the wake phrase began, held audio first.
        held = [f for _, f in self._held]
        self._held.clear()
        self._held_secs = 0.0
        for f in held:
            await self.push_frame(f)

    async def _finished(
        self, segment: list[InputAudioRawFrame], secs: float, opened: bool, end: int
    ) -> None:
        was_awake = self.awake
        short = secs <= self.stop_max
        if not short and (was_awake or opened):
            if was_awake:
                await self.emit("user_command")
            elif not self.awake:
                self._release(end)
            return
        ws = await self._read(segment)
        if self.stop_enabled and short and is_stop(ws):
            if not self.awake:
                self._release(end)
            await self.emit("stop_requested")
            self._last_activity = self.clock()
            return
        if not was_awake:
            if not opened and find_wake(ws) is not None:
                await self._wake_up()
            elif not self.awake:
                self._release(end)
            return
        await self.emit("user_command")


class WhisperKeywords:
    """Reads short segments with the local faster-whisper model (CPU, int8)."""

    PROMPT = "Hey Point. Dur. Tamam dur. Stop."

    def __init__(self, cfg: KeywordConfig) -> None:
        self.cfg = cfg
        self._model: Any = None

    def _load(self) -> Any:
        if self._model is None:
            from faster_whisper import WhisperModel

            self._model = WhisperModel(
                str(self.cfg.model_dir), device="cpu", compute_type="int8", cpu_threads=2
            )
        return self._model

    def _run(self, pcm: bytes, rate: int) -> str:
        import numpy as np

        audio = np.frombuffer(pcm[: len(pcm) - len(pcm) % 2], dtype="<i2").astype(np.float32)
        audio /= 32768.0
        if rate != 16000 and audio.size:
            n = int(audio.size * 16000 / rate)
            audio = np.interp(np.linspace(0, audio.size - 1, n), np.arange(audio.size), audio)
            audio = audio.astype(np.float32)
        segments, _ = self._load().transcribe(
            audio,
            language=self.cfg.language or "tr",
            beam_size=1,
            without_timestamps=True,
            condition_on_previous_text=False,
            vad_filter=False,
            initial_prompt=self.PROMPT,
        )
        return " ".join(s.text for s in segments)

    async def __call__(self, pcm: bytes, rate: int) -> str:
        return await asyncio.to_thread(self._run, pcm, rate)

    def warm_up(self) -> None:
        self._load()

# SPDX-License-Identifier: Apache-2.0
"""Pipeline pieces: event reporting, barge-in audio gate, mic gate, image input."""

from __future__ import annotations

import io
import math
from collections import deque
from collections.abc import Awaitable, Callable
from dataclasses import dataclass
from typing import Any

from pipecat.frames.frames import (
    BotStartedSpeakingFrame,
    BotStoppedSpeakingFrame,
    ErrorFrame,
    Frame,
    InputAudioRawFrame,
    InputImageRawFrame,
    InterimTranscriptionFrame,
    InterruptionFrame,
    MetricsFrame,
    OutputAudioRawFrame,
    StartFrame,
    TranscriptionFrame,
    UserStartedSpeakingFrame,
    UserStoppedSpeakingFrame,
)
from pipecat.metrics.metrics import LLMUsageMetricsData
from pipecat.observers.base_observer import BaseObserver, FramePushed
from pipecat.processors.frame_processor import FrameDirection, FrameProcessor

from .ratelimit import FrameRateLimiter

Emit = Callable[..., Awaitable[Any]]

MAX_IMAGE_PIXELS = 40_000_000


def event_for(frame: Frame) -> tuple[str, dict[str, Any]] | None:
    """Maps a pipeline frame to a bridge event, or None."""
    if isinstance(frame, UserStartedSpeakingFrame):
        return "user_speaking", {"speaking": True}
    if isinstance(frame, UserStoppedSpeakingFrame):
        return "user_speaking", {"speaking": False}
    if isinstance(frame, InterimTranscriptionFrame):
        return "transcript_partial", {"text": frame.text}
    if isinstance(frame, TranscriptionFrame):
        return "transcript_final", {"text": frame.text}
    if isinstance(frame, BotStartedSpeakingFrame):
        return "assistant_speaking", {"speaking": True}
    if isinstance(frame, BotStoppedSpeakingFrame):
        return "assistant_speaking", {"speaking": False}
    if isinstance(frame, InterruptionFrame):
        return "interrupted", {}
    if isinstance(frame, ErrorFrame):
        return "error", {"message": frame.error, "fatal": bool(frame.fatal)}
    return None


@dataclass
class Usage:
    audio_in_secs: float = 0.0
    audio_out_secs: float = 0.0
    frames: int = 0
    prompt_tokens: int = 0
    completion_tokens: int = 0

    def add_frame(self, frame: Frame) -> None:
        if isinstance(frame, InputAudioRawFrame):
            self.audio_in_secs += _audio_secs(frame)
        elif isinstance(frame, OutputAudioRawFrame):
            self.audio_out_secs += _audio_secs(frame)
        elif isinstance(frame, InputImageRawFrame):
            self.frames += 1
        elif isinstance(frame, MetricsFrame):
            for item in frame.data:
                if isinstance(item, LLMUsageMetricsData):
                    self.prompt_tokens += item.value.prompt_tokens or 0
                    self.completion_tokens += item.value.completion_tokens or 0

    def snapshot(self) -> dict[str, Any]:
        return {
            "audio_in_secs": round(self.audio_in_secs, 2),
            "audio_out_secs": round(self.audio_out_secs, 2),
            "frames": self.frames,
            "prompt_tokens": self.prompt_tokens,
            "completion_tokens": self.completion_tokens,
        }


def _audio_secs(frame: InputAudioRawFrame | OutputAudioRawFrame) -> float:
    rate = frame.sample_rate * max(frame.num_channels, 1) * 2
    return len(frame.audio) / rate if rate else 0.0


class EventObserver(BaseObserver):
    """Reports pipeline state to PointHand. Never logs transcript text or audio.

    A frame passes through several processors; it is reported once, and the
    speaking flags are reported only when they change.
    """

    def __init__(self, emit: Emit, *, memory: int = 4096):
        super().__init__()
        self._emit = emit
        self._seen: set[int] = set()
        self._order: deque[int] = deque()
        self._memory = memory
        self._flags: dict[str, bool] = {}
        self.usage = Usage()

    def _first_time(self, frame: Frame) -> bool:
        if frame.id in self._seen:
            return False
        self._seen.add(frame.id)
        self._order.append(frame.id)
        if len(self._order) > self._memory:
            self._seen.discard(self._order.popleft())
        return True

    async def on_push_frame(self, data: FramePushed) -> None:
        await self.observe(data.frame)

    async def observe(self, frame: Frame) -> None:
        if not self._first_time(frame):
            return
        self.usage.add_frame(frame)
        mapped = event_for(frame)
        if mapped is None:
            return
        name, payload = mapped
        if "speaking" in payload:
            if self._flags.get(name) == payload["speaking"]:
                return
            self._flags[name] = payload["speaking"]
        await self._emit(name, **payload)
        if name == "assistant_speaking" and not payload["speaking"]:
            await self._emit("usage", **self.usage.snapshot())


class AudioGate(FrameProcessor):
    """Barge-in: drops assistant audio that belongs to the interrupted reply.

    System frames (user started/stopped speaking, interruptions) overtake queued
    audio, so the gate judges each audio frame by when it was created: frame ids
    increase monotonically. Audio created before an interruption, or while the
    user is speaking, is dropped; audio created after the user's turn ends plays.
    Pipecat's output transport also clears its own buffer on an interruption.
    """

    def __init__(self, **kwargs: Any):
        super().__init__(**kwargs)
        self._drop_before: float | None = None
        self.dropped = 0

    @property
    def closed(self) -> bool:
        return self._drop_before == float("inf")

    async def process_frame(self, frame: Frame, direction: FrameDirection) -> None:
        await super().process_frame(frame, direction)
        if isinstance(frame, UserStartedSpeakingFrame):
            self._drop_before = float("inf")
        elif isinstance(frame, UserStoppedSpeakingFrame):
            self._drop_before = frame.id
        elif isinstance(frame, InterruptionFrame) and not self.closed:
            self._drop_before = frame.id
        if (
            self._drop_before is not None
            and direction == FrameDirection.DOWNSTREAM
            and isinstance(frame, OutputAudioRawFrame)
            and frame.id < self._drop_before
        ):
            self.dropped += 1
            return
        await self.push_frame(frame, direction)


class MicGate(FrameProcessor):
    """Drops microphone audio while PointHand has muted the session."""

    def __init__(self, **kwargs: Any):
        super().__init__(**kwargs)
        self.muted = False

    async def process_frame(self, frame: Frame, direction: FrameDirection) -> None:
        await super().process_frame(frame, direction)
        if self.muted and isinstance(frame, InputAudioRawFrame):
            return
        await self.push_frame(frame, direction)


# Speaker filter levels (RMS, dBFS). Someone at the PC talking normally is
# around -30 to -20 dBFS; a TV or people across the room are usually quieter.
SPEAKER_FILTERS: dict[str, float | None] = {"off": None, "normal": -48.0, "strict": -38.0}


def level_dbfs(pcm: bytes) -> float:
    """RMS level of 16-bit PCM in dBFS (-120 for silence)."""
    import numpy as np

    samples = np.frombuffer(pcm[: len(pcm) - len(pcm) % 2], dtype="<i2")
    if samples.size == 0:
        return -120.0
    rms = float(np.sqrt(np.mean(samples.astype(np.float64) ** 2)))
    return -120.0 if rms <= 0 else max(-120.0, 20.0 * math.log10(rms / 32768.0))


class SpeakerGate(FrameProcessor):
    """Near-field filter: the model and the speech detector hear the
    microphone only while it is loud enough to be the person at the PC.
    Quieter, farther voices (a TV, people across the room) become silence,
    so they neither start a turn nor end up in a transcript.

    While closed, the last pre_roll_ms are held back so the first syllable
    survives when the gate opens; it stays open hold_ms after the level
    drops so word endings and short pauses pass. Frame count and timing are
    kept: held frames go out as silence once older than the pre-roll.
    """

    def __init__(
        self,
        threshold_dbfs: float,
        *,
        pre_roll_ms: int = 200,
        hold_ms: int = 600,
        **kwargs: Any,
    ):
        super().__init__(**kwargs)
        self.threshold = threshold_dbfs
        self.pre_roll = pre_roll_ms / 1000.0
        self.hold = hold_ms / 1000.0
        self._held: deque[InputAudioRawFrame] = deque()
        self._held_secs = 0.0
        self._open_left = 0.0

    @property
    def open(self) -> bool:
        return self._open_left > 0

    @staticmethod
    def _secs(frame: InputAudioRawFrame) -> float:
        rate = frame.sample_rate or 16000
        return len(frame.audio) / (2 * max(1, frame.num_channels) * rate)

    @staticmethod
    def _silent(frame: InputAudioRawFrame) -> InputAudioRawFrame:
        return InputAudioRawFrame(
            audio=bytes(len(frame.audio)),
            sample_rate=frame.sample_rate,
            num_channels=frame.num_channels,
        )

    async def process_frame(self, frame: Frame, direction: FrameDirection) -> None:
        await super().process_frame(frame, direction)
        if not isinstance(frame, InputAudioRawFrame):
            await self.push_frame(frame, direction)
            return
        secs = self._secs(frame)
        if level_dbfs(frame.audio) >= self.threshold:
            self._open_left = self.hold
            while self._held:
                await self.push_frame(self._held.popleft(), direction)
            self._held_secs = 0.0
            await self.push_frame(frame, direction)
            return
        if self.open:
            self._open_left -= secs
            await self.push_frame(frame, direction)
            return
        self._held.append(frame)
        self._held_secs += secs
        while self._held and self._held_secs > self.pre_roll:
            old = self._held.popleft()
            self._held_secs -= self._secs(old)
            await self.push_frame(self._silent(old), direction)


def decode_jpeg(data: bytes) -> InputImageRawFrame:
    """Decodes a JPEG from PointHand into an RGB image frame, in memory only."""
    from PIL import Image, UnidentifiedImageError

    try:
        with Image.open(io.BytesIO(data)) as image:
            if image.format != "JPEG":
                raise ValueError("not a JPEG")
            width, height = image.size
            if width * height > MAX_IMAGE_PIXELS:
                raise ValueError("image too large")
            rgb = image.convert("RGB")
    except (UnidentifiedImageError, OSError) as exc:
        raise ValueError("unreadable image") from exc
    return InputImageRawFrame(image=rgb.tobytes(), size=rgb.size, format="RGB")


class FrameInjector(FrameProcessor):
    """Injects screen frames from PointHand, limited to the provider's rate."""

    def __init__(self, limiter: FrameRateLimiter, **kwargs: Any):
        super().__init__(**kwargs)
        self.limiter = limiter
        self.started = False
        self.rejected = 0

    async def process_frame(self, frame: Frame, direction: FrameDirection) -> None:
        await super().process_frame(frame, direction)
        if isinstance(frame, StartFrame):
            self.started = True
        await self.push_frame(frame, direction)

    async def inject(self, jpeg: bytes, now: float | None = None) -> bool:
        if not self.started or not self.limiter.allow(now):
            return False
        try:
            image = decode_jpeg(jpeg)
        except ValueError:
            self.rejected += 1
            return False
        await self.push_frame(image)
        return True

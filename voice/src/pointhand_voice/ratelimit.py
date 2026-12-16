# SPDX-License-Identifier: Apache-2.0
"""Frame rate limiting for image input."""

from __future__ import annotations

import time
from collections.abc import Callable


class FrameRateLimiter:
    """Lets at most max_fps frames through per second; extra frames are dropped."""

    def __init__(self, max_fps: float, clock: Callable[[], float] = time.monotonic):
        if max_fps <= 0:
            raise ValueError("max_fps must be positive")
        self.interval = 1.0 / max_fps
        self._clock = clock
        self._next = float("-inf")
        self.sent = 0
        self.dropped = 0

    def allow(self, now: float | None = None) -> bool:
        now = self._clock() if now is None else now
        if now < self._next:
            self.dropped += 1
            return False
        self._next = now + self.interval
        self.sent += 1
        return True

# SPDX-License-Identifier: Apache-2.0
import pytest

from pointhand_voice.ratelimit import FrameRateLimiter


def test_one_fps_drops_frames_inside_the_second():
    limiter = FrameRateLimiter(1.0)
    times = [0.0, 0.2, 0.5, 0.99, 1.0, 1.5, 2.1, 2.2]
    allowed = [t for t in times if limiter.allow(t)]
    assert allowed == [0.0, 1.0, 2.1]
    assert limiter.sent == 3 and limiter.dropped == 5


def test_uses_clock_when_no_time_given():
    now = [10.0]
    limiter = FrameRateLimiter(2.0, clock=lambda: now[0])
    assert limiter.allow()
    assert not limiter.allow()
    now[0] = 10.5
    assert limiter.allow()


def test_rejects_non_positive_rate():
    with pytest.raises(ValueError):
        FrameRateLimiter(0)

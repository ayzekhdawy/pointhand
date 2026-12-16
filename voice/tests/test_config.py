# SPDX-License-Identifier: Apache-2.0
import pytest

from pointhand_voice.config import parse_config
from pointhand_voice.protocol import ProtocolError

from .fakes import session


def test_parses_session_and_tools():
    cfg = parse_config({"session": session(input_device=2, max_fps=0.5)})
    assert cfg.provider == "gemini_live"
    assert [t.name for t in cfg.tools] == ["click", "delegate_task"]
    assert cfg.tools[0].required == ["x", "y"]
    assert cfg.tools[1].properties == {}
    assert cfg.input_device == 2 and cfg.max_fps == 0.5


def test_key_and_prompt_stay_out_of_repr():
    text = repr(parse_config({"session": session()}))
    assert "test-key-not-real" not in text
    assert "You are PointHand" not in text


@pytest.mark.parametrize(
    "overrides",
    [
        {"provider": ""},
        {"api_key": 5},
        {"tools": [{"name": "bad name"}]},
        {"tools": [{"name": "a"}, {"name": "a"}]},
        {"tools": "click"},
        {"input_device": -1},
        {"input_device": True},
        {"max_fps": 0},
        {"model": 3},
    ],
)
def test_rejects_bad_sessions(overrides):
    with pytest.raises(ProtocolError):
        parse_config({"session": session(**overrides)})

# SPDX-License-Identifier: Apache-2.0
from types import SimpleNamespace

import pytest

from pointhand_voice.config import parse_config
from pointhand_voice.services import (
    UnknownProvider,
    build_service,
    frame_rate,
    make_tool_handler,
    register_tools,
    tools_schema,
)

from .fakes import FakeBridge, FakeRealtimeService, session


def cfg(**overrides):
    return parse_config({"session": session(**overrides)})


def test_frame_rate_never_exceeds_provider_maximum():
    assert frame_rate(cfg()) == 1.0
    assert frame_rate(cfg(max_fps=0.25)) == 0.25
    assert frame_rate(cfg(max_fps=5)) == 1.0


def test_tools_schema_keeps_names_and_required():
    schema = tools_schema(cfg().tools)
    names = [f.name for f in schema.standard_tools]
    assert names == ["click", "delegate_task"]
    assert schema.standard_tools[0].required == ["x", "y"]


@pytest.mark.parametrize("provider", ["gemini_live", "openai_realtime"])
def test_services_build_without_connecting(provider):
    service = build_service(cfg(provider=provider))
    assert hasattr(service, "register_function")


def test_unknown_provider_and_missing_key():
    with pytest.raises(UnknownProvider):
        build_service(cfg(provider="nope"))
    with pytest.raises(ValueError):
        build_service(cfg(api_key=""))


def test_register_tools_sets_backstop_timeout():
    llm = FakeRealtimeService()
    register_tools(llm, cfg().tools, FakeBridge())
    assert set(llm.functions) == {"click", "delegate_task"}
    _, kwargs = llm.functions["click"]
    assert kwargs["timeout_secs"] > 30 and kwargs["cancel_on_interruption"] is False


async def test_handler_forwards_call_and_returns_result():
    bridge = FakeBridge()
    results = []

    async def result_callback(result):
        results.append(result)

    params = SimpleNamespace(function_name="click", arguments={"x": 3, "y": 4}, result_callback=result_callback)
    await make_tool_handler(bridge)(params)
    assert bridge.calls == [("click", {"x": 3, "y": 4})]
    assert results == [{"ok": True, "name": "click"}]

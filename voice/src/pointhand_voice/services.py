# SPDX-License-Identifier: Apache-2.0
"""Realtime services and tool forwarding.

Each provider entry records the limits the pipeline must respect. Provider
profiles (Fast, Balanced, Local, Custom) build on this table in P7c.
"""

from __future__ import annotations

from collections.abc import Callable, Iterable
from dataclasses import dataclass
from typing import Any

from loguru import logger
from pipecat.adapters.llm.schemas.function_schema import FunctionSchema
from pipecat.adapters.llm.schemas.tools_schema import ToolsSchema

from .bridge import TOOL_TIMEOUT_SECS, Bridge
from .config import ToolSpec, VoiceConfig


@dataclass(frozen=True)
class ProviderInfo:
    name: str
    max_fps: float
    in_sample_rate: int
    out_sample_rate: int
    accepts_images: bool


PROVIDERS: dict[str, ProviderInfo] = {
    # Gemini Live accepts video at up to 1 frame per second.
    "gemini_live": ProviderInfo("gemini_live", 1.0, 16000, 24000, True),
    # OpenAI Realtime takes image input per turn; 1 fps keeps cost bounded.
    "openai_realtime": ProviderInfo("openai_realtime", 1.0, 24000, 24000, True),
}


class UnknownProvider(ValueError):
    pass


def provider_info(name: str) -> ProviderInfo:
    try:
        return PROVIDERS[name]
    except KeyError:
        raise UnknownProvider(f"unknown voice provider {name!r}") from None


def frame_rate(cfg: VoiceConfig) -> float:
    """The provider maximum, or a lower rate PointHand asked for."""
    limit = provider_info(cfg.provider).max_fps
    return min(limit, cfg.max_fps) if cfg.max_fps else limit


def tools_schema(tools: Iterable[ToolSpec]) -> ToolsSchema:
    return ToolsSchema(
        standard_tools=[
            FunctionSchema(
                name=t.name,
                description=t.description,
                properties=t.properties,
                required=t.required,
            )
            for t in tools
        ]
    )


def make_tool_handler(bridge: Bridge) -> Callable[[Any], Any]:
    """A Pipecat function handler that forwards the call to PointHand."""

    async def handler(params: Any) -> None:
        args = params.arguments if isinstance(params.arguments, dict) else {}
        # Only the tool name is logged; arguments can hold text the user typed.
        logger.debug("voice tool call {}", params.function_name)
        result = await bridge.call_tool(params.function_name, dict(args))
        await params.result_callback(result)

    return handler


def register_tools(llm: Any, tools: Iterable[ToolSpec], bridge: Bridge) -> None:
    handler = make_tool_handler(bridge)
    for tool in tools:
        # Pipecat's own timeout is a backstop; the bridge answers first.
        llm.register_function(
            tool.name,
            handler,
            cancel_on_interruption=False,
            timeout_secs=TOOL_TIMEOUT_SECS + 5,
        )


def build_service(cfg: VoiceConfig) -> Any:
    """Creates the realtime service. Nothing connects until the pipeline starts."""
    provider_info(cfg.provider)
    if not cfg.api_key:
        raise ValueError(f"{cfg.provider} needs an API key")
    if cfg.provider == "gemini_live":
        from pipecat.services.google.gemini_live.llm import (
            ContextWindowCompressionParams,
            GeminiLiveLLMService,
            GeminiLiveLLMSettings,
        )

        # Audio+video sessions are short; compression plus the service's
        # session resumption keep a long conversation going transparently.
        settings = GeminiLiveLLMSettings(
            system_instruction=cfg.system_prompt or None,
            voice=cfg.voice or "Charon",
            context_window_compression=ContextWindowCompressionParams(enabled=True),
        )
        if cfg.model:
            settings.model = cfg.model
        return GeminiLiveLLMService(api_key=cfg.api_key, settings=settings)
    if cfg.provider == "openai_realtime":
        from pipecat.services.openai.realtime.events import SessionProperties
        from pipecat.services.openai.realtime.llm import (
            OpenAIRealtimeLLMService,
            OpenAIRealtimeLLMSettings,
        )

        # truncation=auto lets the server drop the oldest turns instead of
        # failing when the conversation outgrows the context window.
        settings = OpenAIRealtimeLLMSettings(
            system_instruction=cfg.system_prompt or None,
            session_properties=SessionProperties(truncation="auto"),
        )
        if cfg.model:
            settings.model = cfg.model
        return OpenAIRealtimeLLMService(api_key=cfg.api_key, settings=settings)
    raise UnknownProvider(cfg.provider)

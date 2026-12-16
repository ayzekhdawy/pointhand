# SPDX-License-Identifier: Apache-2.0
"""Session configuration sent by PointHand in the config message."""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from typing import Any

from .keywords import KeywordConfig
from .local import DEFAULT_OLLAMA_MODEL, DEFAULT_OLLAMA_URL, LocalConfig
from .protocol import ProtocolError

TOOL_NAME = re.compile(r"^[A-Za-z_][A-Za-z0-9_]{0,63}$")
MAX_TOOLS = 128


@dataclass(frozen=True)
class ToolSpec:
    """One function the model may call. PointHand owns the tool table."""

    name: str
    description: str
    parameters: dict[str, Any]

    @property
    def properties(self) -> dict[str, Any]:
        props = self.parameters.get("properties", {})
        return props if isinstance(props, dict) else {}

    @property
    def required(self) -> list[str]:
        req = self.parameters.get("required", [])
        return [r for r in req if isinstance(r, str)] if isinstance(req, list) else []


@dataclass(frozen=True)
class VoiceConfig:
    provider: str
    api_key: str = field(repr=False)
    model: str | None = None
    voice: str | None = None
    system_prompt: str = field(default="", repr=False)
    tools: tuple[ToolSpec, ...] = ()
    input_device: int | None = None
    output_device: int | None = None
    max_fps: float | None = None
    local: LocalConfig | None = None
    # "assistant" (talk to PointHand) or "dictation" (speech -> text only,
    # local Whisper, no model, no speaker output).
    mode: str = "assistant"
    # Ignore distant voices: "off", "normal" or "strict" (see SpeakerGate).
    speaker_filter: str = "off"
    # Wake word and spoken stop, read on this PC (see keywords.py). None: off.
    keywords: KeywordConfig | None = None


LOCAL_STT = ("whisper-base", "whisper-small")
LOCAL_VOICES = ("voice-tr", "voice-en")


def parse_local(raw: Any) -> LocalConfig:
    if not isinstance(raw, dict):
        raise ProtocolError("local must be an object")
    models_dir = raw.get("models_dir")
    if not isinstance(models_dir, str) or not models_dir:
        raise ProtocolError("local.models_dir missing")
    stt = _opt_str(raw, "stt_model") or "whisper-small"
    voice = _opt_str(raw, "voice") or "voice-tr"
    language = _opt_str(raw, "language")
    if stt not in LOCAL_STT or voice not in LOCAL_VOICES or language not in (None, "tr", "en"):
        raise ProtocolError("unsupported local model")
    return LocalConfig(
        models_dir=models_dir,
        stt_model=stt,
        language=language,
        voice=voice,
        ollama_url=_opt_str(raw, "ollama_url") or DEFAULT_OLLAMA_URL,
        ollama_model=_opt_str(raw, "ollama_model") or DEFAULT_OLLAMA_MODEL,
        vision_model=_opt_str(raw, "vision_model"),
    )


def parse_keywords(raw: Any) -> KeywordConfig | None:
    if raw is None:
        return None
    if not isinstance(raw, dict):
        raise ProtocolError("keywords must be an object")
    wake = raw.get("wake", False)
    stop = raw.get("stop", False)
    if not isinstance(wake, bool) or not isinstance(stop, bool):
        raise ProtocolError("keywords.wake and keywords.stop must be booleans")
    if not wake and not stop:
        return None
    models_dir = raw.get("models_dir")
    if not isinstance(models_dir, str) or not models_dir:
        raise ProtocolError("keywords.models_dir missing")
    stt = _opt_str(raw, "stt_model") or "whisper-base"
    language = _opt_str(raw, "language")
    if stt not in LOCAL_STT or language not in (None, "tr", "en"):
        raise ProtocolError("unsupported keywords model")
    idle = raw.get("idle_secs", 12)
    if not isinstance(idle, (int, float)) or isinstance(idle, bool) or not 3 <= idle <= 300:
        raise ProtocolError("keywords.idle_secs must be 3-300")
    return KeywordConfig(
        wake=wake,
        stop=stop,
        models_dir=models_dir,
        stt_model=stt,
        language=language,
        idle_secs=float(idle),
    )


def _opt_str(session: dict[str, Any], key: str) -> str | None:
    value = session.get(key)
    if value is None:
        return None
    if not isinstance(value, str):
        raise ProtocolError(f"{key} must be a string")
    return value or None


def _opt_device(session: dict[str, Any], key: str) -> int | None:
    value = session.get(key)
    if value is None:
        return None
    if not isinstance(value, int) or isinstance(value, bool) or value < 0:
        raise ProtocolError(f"{key} must be a device index")
    return value


def parse_tool(raw: Any) -> ToolSpec:
    if not isinstance(raw, dict):
        raise ProtocolError("tool must be an object")
    name = raw.get("name")
    if not isinstance(name, str) or not TOOL_NAME.match(name):
        raise ProtocolError(f"invalid tool name {name!r}")
    description = raw.get("description", "")
    params = raw.get("parameters", {"type": "object", "properties": {}})
    if not isinstance(description, str) or not isinstance(params, dict):
        raise ProtocolError(f"invalid tool {name}")
    return ToolSpec(name=name, description=description, parameters=params)


def parse_config(msg: dict[str, Any]) -> VoiceConfig:
    session = msg.get("session")
    if not isinstance(session, dict):
        raise ProtocolError("config needs a session object")
    provider = session.get("provider")
    if not isinstance(provider, str) or not provider:
        raise ProtocolError("config needs a provider")
    if provider == "local" and "local" not in session:
        raise ProtocolError("the local provider needs a local section")
    mode = session.get("mode", "assistant")
    if mode not in ("assistant", "dictation"):
        raise ProtocolError("mode must be assistant or dictation")
    if mode == "dictation" and provider != "local":
        raise ProtocolError("dictation runs on the local provider")
    speaker_filter = session.get("speaker_filter", "off")
    if speaker_filter not in ("off", "normal", "strict"):
        raise ProtocolError("speaker_filter must be off, normal or strict")
    api_key = session.get("api_key", "")
    if not isinstance(api_key, str):
        raise ProtocolError("api_key must be a string")
    tools_raw = session.get("tools", [])
    if not isinstance(tools_raw, list) or len(tools_raw) > MAX_TOOLS:
        raise ProtocolError("tools must be a list")
    tools = tuple(parse_tool(t) for t in tools_raw)
    names = [t.name for t in tools]
    if len(set(names)) != len(names):
        raise ProtocolError("duplicate tool names")
    max_fps = session.get("max_fps")
    if max_fps is not None and (
        not isinstance(max_fps, (int, float)) or isinstance(max_fps, bool) or max_fps <= 0
    ):
        raise ProtocolError("max_fps must be positive")
    return VoiceConfig(
        provider=provider,
        api_key=api_key,
        model=_opt_str(session, "model"),
        voice=_opt_str(session, "voice"),
        system_prompt=_opt_str(session, "system_prompt") or "",
        tools=tools,
        input_device=_opt_device(session, "input_device"),
        output_device=_opt_device(session, "output_device"),
        max_fps=float(max_fps) if max_fps is not None else None,
        local=parse_local(session["local"]) if provider == "local" else None,
        mode=mode,
        speaker_filter=speaker_filter,
        keywords=None if mode == "dictation" else parse_keywords(session.get("keywords")),
    )

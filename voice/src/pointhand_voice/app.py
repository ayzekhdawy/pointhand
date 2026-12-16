# SPDX-License-Identifier: Apache-2.0
"""Builds and runs the voice pipeline and restarts it when a session drops."""

from __future__ import annotations

import asyncio
from collections.abc import Callable
from dataclasses import dataclass, field
from typing import Any

from loguru import logger
from pipecat.audio.vad.silero import SileroVADAnalyzer
from pipecat.frames.frames import InterruptionFrame, LLMMessagesAppendFrame
from pipecat.pipeline.pipeline import Pipeline
from pipecat.pipeline.worker import PipelineParams, PipelineWorker, ProcessorUnusablePolicy
from pipecat.processors.aggregators.llm_context import LLMContext
from pipecat.processors.aggregators.llm_response_universal import (
    LLMContextAggregatorPair,
    LLMUserAggregatorParams,
)

from pipecat.workers.runner import WorkerRunner

from .keywords import KeywordConfig, KeywordSpotter, WhisperKeywords
from .bridge import Bridge, BridgeRejected, websocket_connector
from .config import VoiceConfig, parse_config
from .processors import (
    SPEAKER_FILTERS,
    AudioGate,
    EventObserver,
    FrameInjector,
    MicGate,
    SpeakerGate,
)
from .ratelimit import FrameRateLimiter
from .local import LocalUnavailable, ScreenToContext, build_dictation_stack, preflight
from .services import (
    ProviderStack,
    build_stack,
    frame_rate,
    provider_info,
    register_tools,
    tools_schema,
)

MAX_RESTARTS = 3
RESTART_WINDOW_SECS = 60.0

ServiceFactory = Callable[[VoiceConfig], Any]
StackFactory = Callable[..., ProviderStack]
TransportFactory = Callable[[VoiceConfig], Any]
Preflight = Callable[[VoiceConfig], None]

# The local mode cannot start (Ollama not running, models missing). Not retried.
EXIT_LOCAL_UNAVAILABLE = 6


def local_preflight(cfg: VoiceConfig) -> None:
    if cfg.provider == "local" and cfg.local is not None:
        preflight(cfg.local, dictation=cfg.mode == "dictation")


def local_audio_transport(cfg: VoiceConfig) -> Any:
    """The Windows default (or chosen) microphone and speaker."""
    from pipecat.transports.local.audio import LocalAudioTransport, LocalAudioTransportParams

    info = provider_info(cfg.provider)
    return LocalAudioTransport(
        LocalAudioTransportParams(
            audio_in_enabled=True,
            audio_out_enabled=cfg.mode != "dictation",
            audio_in_sample_rate=info.in_sample_rate,
            audio_out_sample_rate=info.out_sample_rate,
            input_device_index=cfg.input_device,
            output_device_index=cfg.output_device,
        )
    )


@dataclass
class Session:
    cfg: VoiceConfig
    task: PipelineWorker
    observer: EventObserver
    injector: FrameInjector
    mic: MicGate
    gate: AudioGate
    llm: Any
    parts: list[Any] = field(default_factory=list)
    # The wake word / spoken stop was asked for but could not start.
    keywords_unavailable: bool = False


DictationFactory = Callable[..., list[Any]]
# Builds the wake word / spoken stop spotter, or raises when its model is unusable.
KeywordFactory = Callable[[KeywordConfig, Any], Any]


def whisper_spotter(kw: KeywordConfig, emit: Any) -> KeywordSpotter:
    from pipecat.audio.vad.vad_analyzer import VADParams

    reader = WhisperKeywords(kw)
    reader.warm_up()
    return KeywordSpotter(
        vad=SileroVADAnalyzer(params=VADParams(stop_secs=0.3, start_secs=0.1)),
        transcribe=reader,
        emit=emit,
        wake=kw.wake,
        stop=kw.stop,
        idle_secs=kw.idle_secs,
    )


def speaker_filter(cfg: VoiceConfig) -> list[Any]:
    threshold = SPEAKER_FILTERS.get(cfg.speaker_filter)
    return [] if threshold is None else [SpeakerGate(threshold)]


def _dictation_stack(cfg: VoiceConfig, *, vad: Any) -> list[Any]:
    assert cfg.local is not None
    return build_dictation_stack(cfg.local, vad=vad)


def build_dictation_session(
    cfg: VoiceConfig,
    bridge: Bridge,
    *,
    transport_factory: TransportFactory = local_audio_transport,
    stack_factory: DictationFactory = _dictation_stack,
    vad: Any | None = None,
) -> Session:
    """mic -> mic gate -> VAD -> Whisper. No model, no tools, no speaker:
    the transcript events are all PointHand needs to type the text."""
    transport = transport_factory(cfg)
    vad = vad or SileroVADAnalyzer()
    mic = MicGate()
    injector = FrameInjector(FrameRateLimiter(1.0))
    gate = AudioGate()
    parts = [transport.input(), mic, *speaker_filter(cfg), *stack_factory(cfg, vad=vad)]
    observer = EventObserver(bridge.send_event)
    task = PipelineWorker(
        Pipeline(parts),
        params=PipelineParams(enable_metrics=False),
        observers=[observer],
        idle_timeout_secs=None,
        processor_unusable_policy=ProcessorUnusablePolicy.CANCEL,
    )
    return Session(cfg, task, observer, injector, mic, gate, None, parts)


def build_session(
    cfg: VoiceConfig,
    bridge: Bridge,
    *,
    transport_factory: TransportFactory = local_audio_transport,
    service_factory: ServiceFactory | None = None,
    stack_factory: StackFactory | None = None,
    vad: Any | None = None,
    keyword_factory: KeywordFactory = whisper_spotter,
    spotter: Any | None = None,
) -> Session:
    """mic -> mic gate -> [speaker filter] -> [wake word / stop] -> frames -> [provider pre] -> user turn -> model ->
    [provider post] -> audio gate -> speaker.

    Realtime providers: the model hears audio itself and VAD runs in the user
    aggregator. Local: VAD -> Whisper before the aggregator, Piper after the
    model.
    """
    if cfg.mode == "dictation" and service_factory is None and stack_factory is None:
        return build_dictation_session(cfg, bridge, transport_factory=transport_factory, vad=vad)
    transport = transport_factory(cfg)
    vad = vad or SileroVADAnalyzer()
    if stack_factory is not None:
        stack = stack_factory(cfg, vad=vad)
    elif service_factory is not None:
        stack = ProviderStack(llm=service_factory(cfg))
    else:
        stack = build_stack(cfg, vad=vad)
    llm = stack.llm
    register_tools(llm, cfg.tools, bridge)
    context = LLMContext(messages=[], tools=tools_schema(cfg.tools))
    aggregators = LLMContextAggregatorPair(
        context,
        user_params=LLMUserAggregatorParams(vad_analyzer=vad if stack.user_vad else None),
    )
    mic = MicGate()
    rate = frame_rate(cfg)
    injector = FrameInjector(FrameRateLimiter(rate if rate > 0 else 1.0))
    gate = AudioGate()
    screen = [ScreenToContext(context)] if stack.screen_to_context else []
    keywords_unavailable = False
    if spotter is None and cfg.keywords is not None:
        try:
            spotter = keyword_factory(cfg.keywords, bridge.send_event)
        except Exception as exc:  # noqa: BLE001 - the session still runs without it
            logger.warning("wake word / spoken stop unavailable: {}", type(exc).__name__)
            keywords_unavailable = True
    parts = [
        transport.input(),
        mic,
        *speaker_filter(cfg),
        *([spotter] if spotter is not None else []),
        injector,
        *stack.pre,
        *screen,
        aggregators.user(),
        llm,
        *stack.post,
        gate,
        transport.output(),
        aggregators.assistant(),
    ]
    observer = EventObserver(bridge.send_event)
    task = PipelineWorker(
        Pipeline(parts),
        params=PipelineParams(enable_metrics=True, enable_usage_metrics=True),
        observers=[observer],
        idle_timeout_secs=None,
        # A service that can no longer work (session lost for good) ends the
        # session; run_sessions then starts a fresh one.
        processor_unusable_policy=ProcessorUnusablePolicy.CANCEL,
    )
    return Session(
        cfg, task, observer, injector, mic, gate, llm, parts, keywords_unavailable
    )


class Controller:
    """Routes frames and controls from PointHand to the running session."""

    def __init__(self) -> None:
        self.session: Session | None = None
        self.shutdown = asyncio.Event()
        self.config_updates: asyncio.Queue[dict[str, Any]] = asyncio.Queue()

    async def on_frame(self, header: dict[str, Any], jpeg: bytes) -> None:
        session = self.session
        if session is not None and frame_rate(session.cfg) > 0:
            await session.injector.inject(jpeg)

    async def on_control(self, msg: dict[str, Any]) -> None:
        action = msg["action"]
        session = self.session
        if action == "shutdown":
            self.shutdown.set()
            if session is not None:
                await session.task.cancel()
        elif session is None:
            return
        elif action == "mute":
            session.mic.muted = True
        elif action == "unmute":
            session.mic.muted = False
        elif action == "stop_speaking":
            await session.task.queue_frame(InterruptionFrame())
        elif action == "notify" and session.cfg.mode != "dictation":
            # PointHand's status report (marked as such in the text); the model
            # tells the user at this pause.
            await session.task.queue_frame(
                LLMMessagesAppendFrame(
                    messages=[{"role": "user", "content": msg["text"]}], run_llm=True
                )
            )

    async def on_config(self, msg: dict[str, Any]) -> None:
        await self.config_updates.put(msg)


async def run(
    port: int,
    token: str,
    *,
    transport_factory: TransportFactory = local_audio_transport,
    service_factory: ServiceFactory | None = None,
) -> int:
    controller = Controller()
    bridge = Bridge(
        websocket_connector(port),
        token,
        on_frame=controller.on_frame,
        on_control=controller.on_control,
        on_config=controller.on_config,
    )
    try:
        first = await bridge.start()
    except BridgeRejected as exc:
        logger.error("PointHand refused the voice sidecar: {}", exc)
        return 2
    except (OSError, TimeoutError) as exc:
        logger.error("could not reach PointHand: {}", type(exc).__name__)
        return 3
    try:
        return await run_sessions(
            parse_config(first),
            bridge,
            controller,
            transport_factory=transport_factory,
            service_factory=service_factory,
        )
    finally:
        await bridge.close()


async def run_sessions(
    cfg: VoiceConfig,
    bridge: Bridge,
    controller: Controller,
    *,
    transport_factory: TransportFactory,
    service_factory: ServiceFactory | None = None,
    stack_factory: StackFactory | None = None,
    check: Preflight = local_preflight,
    clock: Callable[[], float] | None = None,
) -> int:
    """Runs sessions until shutdown; restarts a dropped session up to 3 times a minute."""
    loop = asyncio.get_running_loop()
    now = clock or loop.time
    restarts: list[float] = []
    while not controller.shutdown.is_set() and not bridge.closed.is_set():
        while not controller.config_updates.empty():
            cfg = parse_config(controller.config_updates.get_nowait())
        try:
            await asyncio.to_thread(check, cfg)
        except LocalUnavailable as exc:
            # A clear, final answer (for example "Ollama is not running");
            # restarting would not help until the user fixes it.
            await bridge.send_event("error", message=exc.message, code=exc.code, fatal=True)
            return EXIT_LOCAL_UNAVAILABLE
        session = build_session(
            cfg,
            bridge,
            transport_factory=transport_factory,
            service_factory=service_factory,
            stack_factory=stack_factory,
        )
        controller.session = session
        if session.keywords_unavailable:
            await bridge.send_event(
                "error",
                message="The wake word and spoken stop could not start.",
                code="keywords_unavailable",
                fatal=False,
            )
        await bridge.send_event("listening_started")
        runner = WorkerRunner(handle_sigint=False)
        await runner.add_workers(session.task)
        run_task = asyncio.create_task(runner.run())
        stop_task = asyncio.create_task(_first_of(controller.shutdown, bridge.closed))
        await asyncio.wait({run_task, stop_task}, return_when=asyncio.FIRST_COMPLETED)
        if not run_task.done():
            await session.task.cancel()
        stop_task.cancel()
        try:
            await run_task
        except Exception as exc:
            logger.warning("voice session failed: {}", type(exc).__name__)
        controller.session = None
        await bridge.send_event("listening_stopped")
        if controller.shutdown.is_set() or bridge.closed.is_set():
            break
        t = now()
        restarts = [r for r in restarts if t - r < RESTART_WINDOW_SECS] + [t]
        if len(restarts) > MAX_RESTARTS:
            await bridge.send_event(
                "error", message="The voice session keeps dropping.", fatal=True
            )
            return 4
        await bridge.send_event("session_expiring", restarting=True)
    return 0 if controller.shutdown.is_set() else 5


async def _first_of(*events: asyncio.Event) -> None:
    waits = [asyncio.create_task(e.wait()) for e in events]
    try:
        await asyncio.wait(waits, return_when=asyncio.FIRST_COMPLETED)
    finally:
        for w in waits:
            w.cancel()

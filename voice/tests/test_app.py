# SPDX-License-Identifier: Apache-2.0
import asyncio

from pointhand_voice.app import Controller, build_session, run_sessions
from pointhand_voice.config import parse_config

from .fakes import FakeBridge, FakeRealtimeService, FakeTransport, session


def cfg(**overrides):
    return parse_config({"session": session(**overrides)})


def test_session_wires_gates_and_tools():
    bridge = FakeBridge()
    llm = FakeRealtimeService()
    s = build_session(cfg(), bridge, transport_factory=FakeTransport, service_factory=lambda _c: llm)
    assert set(llm.functions) == {"click", "delegate_task"}
    order = [type(p).__name__ for p in s.parts]
    assert order.index("MicGate") < order.index("FakeRealtimeService") < order.index("AudioGate")
    assert s.injector.limiter.interval == 1.0


async def test_controls_mute_and_unmute():
    bridge = FakeBridge()
    controller = Controller()
    controller.session = build_session(
        cfg(), bridge, transport_factory=FakeTransport, service_factory=lambda _c: FakeRealtimeService()
    )
    await controller.on_control({"action": "mute"})
    assert controller.session.mic.muted
    await controller.on_control({"action": "unmute"})
    assert not controller.session.mic.muted


async def test_notify_queues_a_message_for_the_model():
    from pipecat.frames.frames import LLMMessagesAppendFrame

    bridge = FakeBridge()
    controller = Controller()
    controller.session = build_session(
        cfg(), bridge, transport_factory=FakeTransport, service_factory=lambda _c: FakeRealtimeService()
    )
    queued = []

    async def capture(frame):
        queued.append(frame)

    controller.session.task.queue_frame = capture
    await controller.on_control({"action": "notify", "text": "Task #2 finished"})
    assert isinstance(queued[0], LLMMessagesAppendFrame)
    assert queued[0].messages[0]["content"] == "Task #2 finished"
    assert queued[0].run_llm is True


async def test_dropped_sessions_restart_then_give_up():
    bridge = FakeBridge()
    controller = Controller()
    code = await asyncio.wait_for(
        run_sessions(
            cfg(),
            bridge,
            controller,
            transport_factory=FakeTransport,
            service_factory=lambda _c: FakeRealtimeService(fail_on_start=True),
            clock=lambda: 0.0,
        ),
        30,
    )
    assert code == 4
    names = bridge.names()
    assert names.count("listening_started") == 4
    assert names.count("session_expiring") == 3
    assert names[-1] == "error"


async def test_shutdown_control_ends_the_session():
    bridge = FakeBridge()
    controller = Controller()

    async def stop_soon():
        while controller.session is None:
            await asyncio.sleep(0.01)
        await asyncio.sleep(0.2)
        await controller.on_control({"action": "shutdown"})

    stopper = asyncio.create_task(stop_soon())
    code = await asyncio.wait_for(
        run_sessions(
            cfg(),
            bridge,
            controller,
            transport_factory=FakeTransport,
            service_factory=lambda _c: FakeRealtimeService(),
        ),
        30,
    )
    await stopper
    assert code == 0
    assert bridge.names() == ["listening_started", "listening_stopped"]


def test_local_audio_transport_imports_where_pyaudio_is_installed():
    import pytest

    pytest.importorskip("pyaudio")
    from pipecat.transports.local.audio import LocalAudioTransport, LocalAudioTransportParams

    assert LocalAudioTransport and LocalAudioTransportParams

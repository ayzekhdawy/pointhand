# SPDX-License-Identifier: Apache-2.0
"""Smoke test for the built voice bundle (CI, after build_bundle.py).

    uv run --locked python scripts/smoke_bundle.py ../voice-bundle

1. python -I -m pointhand_voice --version answers.
2. Every provider module and the audio transport import with the bundled
   interpreter alone (-I: no user site, no PYTHONPATH).
3. "models list" answers with the pinned manifest.
4. Started like PointHand starts it (port and token in a cleaned
   environment), the sidecar connects to 127.0.0.1 and says hello with the
   token; refused with "unknown token" it exits with code 2.
No network beyond 127.0.0.1 and no audio device is needed.
"""

from __future__ import annotations

import asyncio
import json
import os
import secrets
import subprocess
import sys
import tempfile
import time
import tomllib
from pathlib import Path

import websockets

VOICE = Path(__file__).resolve().parents[1]
IMPORTS = [
    "pointhand_voice.app",
    "pointhand_voice.local",
    "pointhand_voice.models",
    "pipecat.services.google.gemini_live.llm",
    "pipecat.services.openai.realtime.llm",
    "pipecat.services.whisper.stt",
    "pipecat.services.ollama.llm",
    "pipecat.audio.vad.silero",
]
SAFE_ENV = ("SYSTEMROOT", "WINDIR", "TEMP", "TMP", "PATH", "LOCALAPPDATA", "APPDATA", "USERPROFILE", "HOME", "LANG")


def python(bundle: Path) -> Path:
    return bundle / "python" / ("python.exe" if sys.platform == "win32" else "bin/python3")


def check(cond: bool, what: str) -> None:
    print(("ok   " if cond else "FAIL ") + what, flush=True)
    if not cond:
        raise SystemExit(1)


async def hello(py: Path) -> tuple[int, float]:
    token = secrets.token_hex(32)
    got: dict = {}

    async def handler(ws):
        got.update(json.loads(await ws.recv()))
        got["at"] = time.monotonic()
        await ws.send(json.dumps({"type": "error", "v": 1, "message": "unknown token", "fatal": True}))
        await ws.wait_closed()

    async with websockets.serve(handler, "127.0.0.1", 0) as server:
        port = server.sockets[0].getsockname()[1]
        env = {k: v for k, v in os.environ.items() if k.upper() in SAFE_ENV}
        env.update({"POINTHAND_VOICE_PORT": str(port), "POINTHAND_VOICE_TOKEN": token})
        started = time.monotonic()
        proc = await asyncio.create_subprocess_exec(
            str(py), "-I", "-m", "pointhand_voice", env=env, cwd=str(py.parent),
            stdout=asyncio.subprocess.DEVNULL, stderr=asyncio.subprocess.PIPE,
        )
        try:
            code = await asyncio.wait_for(proc.wait(), 90)
        except TimeoutError:
            proc.kill()
            raise SystemExit("FAIL sidecar did not exit after being refused")
        err = (await proc.stderr.read()).decode(errors="replace")
    check(got.get("type") == "hello" and got.get("role") == "voice", "sidecar said hello")
    check(got.get("token") == token, "hello carried the token")
    check(token not in err, "token not printed")
    return code, got["at"] - started


def main(bundle_arg: str) -> int:
    bundle = Path(bundle_arg).resolve()
    py = python(bundle)
    check(py.is_file(), f"bundled interpreter at {py}")
    want = tomllib.loads((VOICE / "pyproject.toml").read_text(encoding="utf-8"))["project"]["version"]
    out = subprocess.run([str(py), "-I", "-m", "pointhand_voice", "--version"], capture_output=True, text=True, timeout=60)
    check(out.returncode == 0 and out.stdout.strip() == want, f"--version is {want}")
    t = time.monotonic()
    code = "import importlib\nfor m in %r: importlib.import_module(m)\n" % (IMPORTS,)
    if sys.platform == "win32":
        code += "import pyaudio\n"
    out = subprocess.run([str(py), "-I", "-c", code], capture_output=True, text=True, timeout=180)
    check(out.returncode == 0, f"provider modules import ({time.monotonic() - t:.1f} s)" + ("" if out.returncode == 0 else "\n" + out.stderr[-2000:]))
    with tempfile.TemporaryDirectory() as d:
        out = subprocess.run([str(py), "-I", "-m", "pointhand_voice", "models", "list", "--dir", d], capture_output=True, text=True, timeout=60)
        models = json.loads(out.stdout.splitlines()[-1])["models"] if out.returncode == 0 else []
        check({m["id"] for m in models} >= {"whisper-small", "piper-runtime", "voice-tr"}, "models list answers")
    code, secs = asyncio.run(hello(py))
    check(code == 2, f"refused sidecar exits with 2 (got {code})")
    print(f"hello arrived {secs:.1f} s after start")
    check((bundle / "THIRD_PARTY_LICENSES.txt").is_file(), "THIRD_PARTY_LICENSES.txt present")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1] if len(sys.argv) > 1 else str(VOICE.parent / "voice-bundle")))

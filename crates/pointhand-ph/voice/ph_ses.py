# SPDX-License-Identifier: Apache-2.0
"""PointHand voice loop: "Hey Point" -> speech to text -> the brain (Claude Code
on the user's own login) -> it acts with `ph` -> its reply is spoken.

Fast layer: "dur", "daha hızlı", "yavaş" go straight to `ph` (no model turn),
so they act within milliseconds. Everything else goes to the brain as said.

Run with PointHand's voice Python (it has faster-whisper and pyaudio):
  python ph_ses.py            listen on the microphone
  python ph_ses.py --text     type instead of speaking (for testing)
  --model sonnet|haiku|...    the brain's model (default haiku: fastest)
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path

PH_DIR = Path(__file__).resolve().parent.parent / "bin"
PH = shutil.which("ph") or str(Path(os.environ.get("PH_EXE", r"P:\home\PointHand\ph\ph.exe")))
HOME = Path(os.environ.get("LOCALAPPDATA", ".")) / "PointHand" / "ph"
MODELS = Path(os.environ.get("LOCALAPPDATA", ".")) / "com.pointhand.app" / "voice-models"

ROLE = """You are PointHand, the user's voice assistant on their Windows PC. You hear them through a microphone and your words are read aloud.
You control the PC only with the `ph` command (run it with the Bash tool). Every ph command prints what happened and what is in front now, so you do not need screenshots.
Rules:
- Act at once, do not explain how. Before a slow step say a few words first ("Chrome'u açıyorum."), then run it.
- Chain steps in one call when you can: ph do "open chrome; go youtube.com".
- For "scroll" start a motion (ph scroll down 2). "Daha hızlı" = ph faster, "yavaş" = ph slower, "dur" = ph stop. A motion keeps going by itself; do not wait for it.
- To pick something on screen use ph see [words] then ph click <number>.
- Reply in Turkish with ONE short sentence (max 8 words), no lists, no markdown, no emoji. It is spoken aloud. Never add tips like "durdurmak için dur deyin", never explain why something happened unless asked.
- Do not run `ph state` before acting; act directly.
ph help:
"""

STOP_WORDS = re.compile(r"^(dur|durdur|stop|tamam dur|kes|sus|bekle)\b")
FASTER = re.compile(r"(daha|bir tık|biraz) (daha )?hızl|hızlandır|hızlı kaydır")
SLOWER = re.compile(r"yavaş")
WAKE = re.compile(r"\b(hey|hay|hei|ey)?\s*(po[iy]n[td]|poynt|pointhand|point hand)\b[,.!?]*", re.I)


def ph(*args: str) -> str:
    out = subprocess.run([PH, *args], capture_output=True, text=True, encoding="utf-8",
                         creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    return (out.stdout or out.stderr).strip()


def say(text: str) -> None:
    text = text.strip()
    if text:
        threading.Thread(target=ph, args=("say", text), daemon=True).start()


class Brain:
    """One long-running Claude Code session; PointHand keeps its own folder,
    so `--continue` resumes the same conversation after a stop."""

    def __init__(self, model: str) -> None:
        self.model = model
        self.proc: subprocess.Popen | None = None
        self.busy = threading.Event()
        self.lock = threading.Lock()
        self.on_text = None
        self.t0 = 0.0

    def start(self) -> None:
        claude = shutil.which("claude")
        if not claude:
            sys.exit("Claude Code (claude) bulunamadı.")
        work = HOME / "beyin"
        work.mkdir(parents=True, exist_ok=True)
        env = dict(os.environ)
        env["PATH"] = str(Path(PH).parent) + os.pathsep + env.get("PATH", "")
        help_text = ph("help")
        cmd = [claude, "-p", "--continue", "--input-format", "stream-json", "--output-format", "stream-json",
               "--verbose", "--include-partial-messages", "--model", self.model,
               "--tools", "Bash", "--allowedTools", "Bash(ph:*)", "Bash(ph *)",
               "--strict-mcp-config", "--setting-sources", "project",
               "--append-system-prompt", ROLE + help_text]
        self.proc = subprocess.Popen(cmd, cwd=work, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                     stderr=subprocess.DEVNULL, text=True, encoding="utf-8",
                                     creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        threading.Thread(target=self._read, args=(self.proc,), daemon=True).start()

    def _read(self, proc: subprocess.Popen) -> None:
        buf = ""
        first = True
        for line in proc.stdout:
            try:
                e = json.loads(line)
            except ValueError:
                continue
            kind = e.get("type")
            if kind == "stream_event":
                ev = e.get("event", {})
                if ev.get("type") == "content_block_delta" and ev.get("delta", {}).get("type") == "text_delta":
                    if first:
                        print(f"  [ilk söz {time.time() - self.t0:.1f} sn]", flush=True)
                        first = False
                    buf += ev["delta"]["text"]
                    while (m := re.search(r"[.!?…\n]", buf)):
                        sentence, buf = buf[: m.end()], buf[m.end():]
                        self._speak(sentence)
                elif ev.get("type") == "content_block_start" and ev.get("content_block", {}).get("type") == "tool_use":
                    self._speak(buf)
                    buf = ""
            elif kind == "assistant":
                for block in e.get("message", {}).get("content", []):
                    if block.get("type") == "tool_use":
                        cmd = block.get("input", {}).get("command", "")
                        print(f"  > {cmd}", flush=True)
            elif kind == "user":
                for block in e.get("message", {}).get("content", []) or []:
                    if isinstance(block, dict) and block.get("type") == "tool_result":
                        c = block.get("content")
                        text = c if isinstance(c, str) else " ".join(x.get("text", "") for x in c or [])
                        print("    " + text.strip().replace("\n", "\n    ")[:400], flush=True)
            elif kind == "result":
                self._speak(buf)
                buf = ""
                first = True
                print(f"  [bitti {time.time() - self.t0:.1f} sn]", flush=True)
                self.busy.clear()

    def _speak(self, text: str) -> None:
        text = text.strip()
        if text:
            print(f"  PointHand: {text}", flush=True)
            if self.on_text:
                self.on_text(text)

    def ask(self, text: str) -> None:
        with self.lock:
            if not self.proc or self.proc.poll() is not None:
                self.start()
            self.t0 = time.time()
            self.busy.set()
            msg = {"type": "user", "message": {"role": "user", "content": text}}
            self.proc.stdin.write(json.dumps(msg, ensure_ascii=False) + "\n")
            self.proc.stdin.flush()

    def interrupt(self) -> None:
        """Stops the turn now; the next message resumes the conversation."""
        with self.lock:
            if self.proc and self.busy.is_set():
                self.proc.kill()
                self.proc = None
                self.busy.clear()


def fast(text: str) -> str | None:
    """Commands that adjust what is already running: no model turn."""
    t = text.lower().strip(" .,!?")
    if STOP_WORDS.match(t):
        return "stop"
    if FASTER.search(t):
        return "faster"
    if SLOWER.search(t):
        return "slower"
    return None


class Loop:
    def __init__(self, brain: Brain) -> None:
        self.brain = brain
        self.awake_until = 0.0
        self.quiet_until = 0.0  # our own voice is playing: only "dur" counts
        brain.on_text = self.spoken

    def spoken(self, text: str) -> None:
        say(text)
        self.quiet_until = max(self.quiet_until, time.time()) + 0.075 * len(text) + 0.4
        self.awake_until = self.quiet_until + 20

    def heard(self, text: str, need_wake: bool = True) -> None:
        text = text.strip()
        if not text:
            return
        now = time.time()
        woke = WAKE.search(text)
        command = WAKE.sub("", text, count=1).strip(" ,.!?") if woke else text
        speaking = now < self.quiet_until
        action = fast(command)
        if speaking and action != "stop":
            return
        if need_wake and not woke and now > self.awake_until and action is None:
            print(f"  (duydum ama uyandırılmadım: {text})", flush=True)
            return
        print(f"\nSen: {text}", flush=True)
        if action:
            if action == "stop":
                self.brain.interrupt()
                self.quiet_until = 0
            t = time.time()
            print(f"  [hızlı] ph {action} -> {ph(action)} ({(time.time() - t) * 1000:.0f} ms)", flush=True)
            self.awake_until = time.time() + 20
            return
        if not command:
            self.spoken("Efendim?")
            return
        self.awake_until = now + 30
        self.brain.ask(command)


def mic_loop(loop: Loop) -> None:
    import numpy as np
    import pyaudio
    from faster_whisper import WhisperModel

    print("Konuşma modeli yükleniyor...", flush=True)
    model = WhisperModel(str(MODELS / "whisper-small"), device="cpu", compute_type="int8")
    prompt = "Hey Point, Chrome'u aç. YouTube'a gir. Aşağı kaydır. Daha hızlı. Dur. Not Defteri'ni aç."
    rate, frame = 16000, 480  # 30 ms
    pa = pyaudio.PyAudio()
    stream = pa.open(format=pyaudio.paInt16, channels=1, rate=rate, input=True, frames_per_buffer=frame)
    print("Ortam sesi ölçülüyor (1 sn sessiz kal)...", flush=True)
    levels = [np.abs(np.frombuffer(stream.read(frame), np.int16)).mean() for _ in range(33)]
    floor = float(np.median(levels))
    threshold = max(floor * 3.0, 220.0)
    print(f"Hazır. \"Hey Point\" de. (eşik {threshold:.0f})", flush=True)
    voiced: list[bytes] = []
    silent = 0
    while True:
        chunk = stream.read(frame, exception_on_overflow=False)
        level = np.abs(np.frombuffer(chunk, np.int16)).mean()
        if level > threshold:
            voiced.append(chunk)
            silent = 0
        elif voiced:
            voiced.append(chunk)
            silent += 1
            if silent >= 18:  # 540 ms of quiet ends the sentence
                audio = np.frombuffer(b"".join(voiced), np.int16).astype(np.float32) / 32768.0
                voiced, silent = [], 0
                if len(audio) < rate * 0.3:
                    continue
                t = time.time()
                segments, _ = model.transcribe(audio, language="tr", beam_size=1, initial_prompt=prompt,
                                               condition_on_previous_text=False)
                text = " ".join(s.text for s in segments).strip()
                if text:
                    print(f"  [yazıya çevirme {time.time() - t:.1f} sn]", flush=True)
                    loop.heard(text)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--text", action="store_true", help="type instead of speaking")
    ap.add_argument("--model", default="haiku")
    ap.add_argument("--ask", help="send one message, wait for the reply, exit")
    a = ap.parse_args()
    brain = Brain(a.model)
    brain.start()
    loop = Loop(brain)
    print(ph("state"), flush=True)
    if a.ask:
        loop.heard(a.ask, need_wake=False)
        time.sleep(0.2)
        while brain.busy.is_set():
            time.sleep(0.1)
        time.sleep(4)
    elif a.text:
        print("Yaz (Hey Point gerekmez). Çıkış: Ctrl+C", flush=True)
        for line in sys.stdin:
            loop.heard(line, need_wake=False)
            time.sleep(0.2)
            while brain.busy.is_set():
                time.sleep(0.1)
    else:
        mic_loop(loop)


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        ph("stop")

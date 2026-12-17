# SPDX-License-Identifier: Apache-2.0
"""PointHand reflexes: short spoken words act at once, with no model turn.

A small local Turkish recognizer (Vosk) listens all the time, limited to a
few words, and sends them straight to the PointHand core:

  dur / durdur                  -> ph stop        (fires mid-word: fastest)
  kaydır / aşağı (kaydır)       -> ph scroll down
  yukarı (kaydır)               -> ph scroll up
  hızlı / daha hızlı / hızlan   -> ph faster
  yavaş / daha yavaş / yavaşla  -> ph slower
  atla / reklamı atla           -> ph when "Atla|Reklamı atla|Skip|..." click 20
  oynat / bekle / devam         -> ph key k       (play or pause a video)

Only a short utterance that is one of these as a whole counts: a second,
open recognizer hears the same audio, and anything longer than four words
is left to the AI. Runs fully on this PC.

It starts asleep and only acts while awake:
  "PointHand"          wakes it      (the small model hears "bu imtihan")
  "PointHand kapat"    puts it to sleep
  Ctrl twice quickly   toggles it (Ctrl alone, no other key)
  Ctrl+Alt+P           toggles it too
  refleks.py --ac / --kapat / --durum   the same from a script or an AI

  python refleks.py                 listen to the microphone
  python refleks.py --wav a.wav     read a 16 kHz mono file instead (testing)
  --dry                             print the decision, do not run ph
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import threading
import time
import wave
from pathlib import Path

PH = os.environ.get("PH_EXE") or shutil.which("ph") or "ph"
MODEL = Path(os.environ.get(
    "PH_REFLEKS_MODEL",
    str(Path(os.environ.get("LOCALAPPDATA", ".")) / "PointHand" / "ph" / "refleks" / "vosk-model-small-tr-0.3"),
))
STATE = Path(os.environ.get("LOCALAPPDATA", ".")) / "PointHand" / "ph" / "refleks.durum"
RATE = 16000
CHUNK = 800  # 50 ms

SKIP = "Atla|Reklamı atla|Reklamları atla|Skip|Skip ad|Skip ads"
STOP = ["stop"]
DOWN = ["scroll", "down"]
UP = ["scroll", "up"]
FASTER = ["faster"]
SLOWER = ["slower"]
SKIP_AD = ["when", SKIP, "click", "20"]
PLAY_PAUSE = ["key", "k"]

# What the user says, as the small model spells it -> ph arguments.
# The model has no "kaydır": it hears "kay dır" (or "kaydı").
COMMANDS: dict[str, list[str]] = {
    "dur": STOP,
    "durdur": STOP,
    "kay dır": DOWN,
    "kaydı": DOWN,
    "aşağı": DOWN,
    "aşağıya": DOWN,
    "aşağı kay dır": DOWN,
    "aşağı kaydı": DOWN,
    "yukarı": UP,
    "yukarıya": UP,
    "yukarı kay dır": UP,
    "yukarı kaydı": UP,
    "daha kay dır": DOWN,
    "daha kaydı": DOWN,
    "biraz kay dır": DOWN,
    "biraz daha kay dır": DOWN,
    "biraz daha kaydı": DOWN,
    "biraz aşağı": DOWN,
    "biraz daha aşağı": DOWN,
    "biraz yukarı": UP,
    "biraz daha yukarı": UP,
    "hızlı": FASTER,
    "daha hızlı": FASTER,
    "hızlan": FASTER,
    "yavaş": SLOWER,
    "daha yavaş": SLOWER,
    "yavaşla": SLOWER,
    "biraz yavaş": SLOWER,
    "biraz hızlı": FASTER,
    "atla": SKIP_AD,
    "reklamı atla": SKIP_AD,
    "oynat": PLAY_PAUSE,
    "bekle": PLAY_PAUSE,
    "devam": PLAY_PAUSE,
}
# Acted on from the partial result, before the word is even finished.
INSTANT = {"dur", "durdur"}
MAX_WORDS = 4  # "biraz daha kay dır" is four


# "PointHand" is not in the small model's words; these are what it hears instead.
WAKE_PHRASES = ["bu imtihan", "boy han", "bu imtihan kapat", "boy han kapat"]
WAKE_RE = re.compile(r"imtihan|tihan|point|poynt|poyn|pont|boy ?han")


def grammar() -> list[str]:
    """The command and wake phrases plus [unk], so other speech has somewhere to go."""
    return list(COMMANDS) + WAKE_PHRASES + ["[unk]"]


def wake_word(phrase: str, free: list[str]) -> str | None:
    """"wake" or "sleep" when the utterance is the wake word, alone or with "kapat"."""
    text = " ".join([phrase, *free])
    if not WAKE_RE.search(text) or len(free) > 4:
        return None
    return "sleep" if "kapat" in text.split() else "wake"


def is_awake() -> bool:
    try:
        return STATE.read_text(encoding="utf-8").strip() == "acik"
    except OSError:
        return False


def set_awake(on: bool) -> None:
    STATE.parent.mkdir(parents=True, exist_ok=True)
    STATE.write_text("acik" if on else "kapali", encoding="utf-8")


def double_ctrl_loop() -> None:
    """Two quick taps of Ctrl alone toggle listening. Only reads key state while Ctrl is down."""
    import ctypes

    key = ctypes.windll.user32.GetAsyncKeyState
    ctrl = (0x11, 0xA2, 0xA3)
    others = [k for k in range(0x08, 0xFF) if k not in ctrl and k not in (0x10, 0xA0, 0xA1)]
    last_tap = 0.0
    while True:
        time.sleep(0.02)
        if not key(0x11) & 0x8000:
            continue
        down, clean = time.perf_counter(), True
        while key(0x11) & 0x8000:
            if clean and any(key(k) & 0x8000 for k in others):
                clean = False  # Ctrl+C and the like are not taps
            time.sleep(0.01)
        now = time.perf_counter()
        if not clean or now - down > 0.3:
            last_tap = 0.0
            continue
        if now - last_tap < 0.45:
            set_awake(not is_awake())
            last_tap = 0.0
        else:
            last_tap = now


def hotkey_loop() -> None:
    """Ctrl+Alt+P toggles listening, from any program."""
    import ctypes
    from ctypes import wintypes

    user32 = ctypes.windll.user32
    if not user32.RegisterHotKey(None, 1, 0x0001 | 0x0002 | 0x4000, ord("P")):  # Alt|Ctrl|NoRepeat
        print("Ctrl+Alt+P başka bir programda kullanılıyor; kısayol yok.", flush=True)
        return
    msg = wintypes.MSG()
    while user32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
        if msg.message == 0x0312:  # WM_HOTKEY
            set_awake(not is_awake())


def decide(words: list[dict], free_words: int, threshold: float) -> str | None:
    """The command phrase, if the whole short utterance is one confident command.

    free_words is how many words the open recognizer heard over the same stretch.
    """
    heard = [w for w in words if w["word"] != "[unk]"]
    if not heard or len(heard) != len(words):
        return None
    phrase = " ".join(w["word"] for w in heard)
    if phrase not in COMMANDS:
        return None
    if any(w.get("conf", 0) < threshold for w in heard):
        return None
    if free_words > MAX_WORDS or free_words > len(heard) + 1:
        return None
    return phrase


def ph(args: list[str], dry: bool) -> str:
    if dry:
        return "(dry) ph " + " ".join(args)
    out = subprocess.run([PH, *args], capture_output=True, text=True, encoding="utf-8",
                         creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    text = (out.stdout or out.stderr or "").strip()
    return text.splitlines()[0] if text else ""


def chunks_from_mic():
    import pyaudio

    pa = pyaudio.PyAudio()
    stream = pa.open(format=pyaudio.paInt16, channels=1, rate=RATE, input=True, frames_per_buffer=CHUNK)
    while True:
        yield stream.read(CHUNK, exception_on_overflow=False)


def chunks_from_wav(path: str):
    with wave.open(path, "rb") as w:
        if w.getframerate() != RATE or w.getnchannels() != 1:
            raise SystemExit(f"{path}: needs 16 kHz mono")
        while data := w.readframes(CHUNK):
            yield data


class Listener:
    def __init__(self, model_dir: str, threshold: float, dry: bool):
        from vosk import KaldiRecognizer, Model, SetLogLevel

        SetLogLevel(-1)
        model = Model(model_dir)
        self.cmd = KaldiRecognizer(model, RATE, json.dumps(grammar(), ensure_ascii=False))
        self.cmd.SetWords(True)
        self.free = KaldiRecognizer(model, RATE)
        self.free.SetWords(True)
        self.threshold = threshold
        self.dry = dry
        self.fired = False  # "dur" already acted on in this utterance
        self.stop_seen = 0  # partial length at the last "dur" acted on
        self.awake = is_awake()
        self.checked = 0.0
        self.free_done: list[dict] = []  # finished words of the open recognizer
        self.pos = 0.0  # seconds of audio heard; timing follows the audio, not the clock

    def act(self, phrase: str, note: str = "") -> None:
        t = time.perf_counter()
        answer = ph(COMMANDS[phrase], self.dry)
        extra = f" / serbest: {self.free_heard(0.0)}" if os.environ.get("PH_REFLEKS_DEBUG") else ""
        print(f"[{time.strftime('%H:%M:%S')}] {phrase}{note} -> {answer} "
              f"({(time.perf_counter() - t) * 1000:.0f} ms){extra}", flush=True)

    def free_heard(self, since: float) -> list[str]:
        """Words the open recognizer heard after `since` (seconds into the audio)."""
        done = [w["word"] for w in self.free_done if w["end"] > since]
        partial = json.loads(self.free.PartialResult()).get("partial", "").split()
        return done + partial

    def watch_state(self) -> None:
        """Pick up a change from the hotkey, the wake word or another program."""
        if self.pos - self.checked < 0.25:
            return
        self.checked = self.pos
        now = is_awake()
        if now != self.awake:
            self.awake = now
            print(f"[{time.strftime('%H:%M:%S')}] {'DİNLİYORUM' if now else 'KAPALI'}", flush=True)
            ph(["live", "on" if now else "off"], self.dry)  # the frame shows live mode
            ph(["say", "dinliyorum" if now else "kapattım"], self.dry)

    def feed(self, chunk: bytes) -> None:
        self.pos += len(chunk) / 2 / RATE
        self.watch_state()
        if self.free.AcceptWaveform(chunk):
            self.free_done += json.loads(self.free.Result()).get("result", [])
            self.free_done = [w for w in self.free_done if w["end"] > self.pos - 15]
        if self.cmd.AcceptWaveform(chunk):
            self.finish(json.loads(self.cmd.Result()))
            return
        # Act on "dur" as soon as it is the newest word heard, even inside other
        # speech (a voice call or a video talking over the user): stopping is harmless.
        heard = json.loads(self.cmd.PartialResult()).get("partial", "").split()
        if self.awake and heard and heard[-1] in INSTANT and len(heard) > self.stop_seen:
            self.act(heard[-1], " (anında)")
            self.fired = True
        self.stop_seen = len(heard) if heard and heard[-1] in INSTANT else self.stop_seen

    def finish(self, result: dict) -> None:
        words = result.get("result", [])
        since = words[0]["start"] - 0.3 if words else self.pos
        free = self.free_heard(since)
        phrase = " ".join(w["word"] for w in words if w["word"] != "[unk]")
        wake = wake_word(phrase, free) if words or free else None
        if wake:
            set_awake(wake == "wake")
            self.watch_state()
            self.fired = False
            return
        said = decide(words, len(free), self.threshold) if self.awake else None
        if said and not (self.fired and COMMANDS[said] == STOP):
            self.act(said)
        elif (words or free) and os.environ.get("PH_REFLEKS_DEBUG"):
            print(f"  (geçildi: {[(w['word'], round(w.get('conf', 0), 2)) for w in words]}"
                  f" / serbest: {free}{'' if self.awake else ' / uyuyor'})", flush=True)
        self.fired = False
        self.stop_seen = 0

    def close(self) -> None:
        self.finish(json.loads(self.cmd.FinalResult()))


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--model", default=str(MODEL))
    ap.add_argument("--esik", type=float, default=0.6, help="word confidence needed (0-1)")
    ap.add_argument("--wav", help="read this 16 kHz mono file instead of the microphone")
    ap.add_argument("--dry", action="store_true", help="print decisions, do not run ph")
    ap.add_argument("--ac", action="store_true", help="start listening (a running listener picks it up)")
    ap.add_argument("--kapat", action="store_true", help="stop listening")
    ap.add_argument("--durum", action="store_true", help="print acik or kapali")
    a = ap.parse_args()
    if a.ac or a.kapat:
        set_awake(a.ac)
    if a.ac or a.kapat or a.durum:
        print("acik" if is_awake() else "kapali")
        return
    if not a.wav:
        set_awake(False)
        ph(["live", "off"], a.dry)
        threading.Thread(target=hotkey_loop, daemon=True).start()
        threading.Thread(target=double_ctrl_loop, daemon=True).start()

    listener = Listener(a.model, a.esik, a.dry)
    print("Refleks hazır (uyuyor). Uyandır: \"PointHand\", iki kez Ctrl ya da Ctrl+Alt+P. Kapat: \"PointHand kapat\".\n"
          "Sözler: dur, kaydır, aşağı, yukarı, daha hızlı, yavaş, atla, oynat, bekle, devam", flush=True)
    for chunk in chunks_from_wav(a.wav) if a.wav else chunks_from_mic():
        listener.feed(chunk)
    listener.close()


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        pass

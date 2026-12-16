# SPDX-License-Identifier: Apache-2.0
"""Local voice models: a pinned manifest and a SHA-256-checked downloader.

Every file is pinned to a fixed revision and checked against its SHA-256
before it is used; a file that does not match is deleted. Nothing here runs
unless the user asks for a download (size and licence are shown first), and
the local voice mode never downloads anything by itself.
"""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import sys
import tarfile
import urllib.request
import zipfile
from collections.abc import Callable, Iterator
from dataclasses import dataclass
from pathlib import Path, PurePosixPath
from typing import IO

CHUNK = 1 << 16
ALLOWED_HOSTS = ("https://huggingface.co/", "https://github.com/")

_WHISPER_BASE = (
    "https://huggingface.co/Systran/faster-whisper-base/resolve/"
    "ebe41f70d5b6dfa9166e2c581c45c9c0cfc57b66/"
)
_WHISPER_SMALL = (
    "https://huggingface.co/Systran/faster-whisper-small/resolve/"
    "536b0662742c02347bc0e980a01041f333bce120/"
)
# Voices from the v1.0.0 tag: the format the Piper program reads (later
# retrained voices need the newer, GPL-only Piper).
_VOICES = (
    "https://huggingface.co/rhasspy/piper-voices/resolve/"
    "375a0fe641dea077c2a47b4e9a056d6da521eed3/"
)
_PIPER = "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/"


class ModelError(RuntimeError):
    pass


@dataclass(frozen=True)
class RemoteFile:
    url: str
    sha256: str
    size: int
    # Path under the component folder. For an archive, the folder it unpacks to.
    dest: str
    archive: str | None = None  # "zip" or "tar.gz"


@dataclass(frozen=True)
class Component:
    id: str
    kind: str  # "stt", "tts_runtime" or "voice"
    title: str
    license: str
    files: tuple[RemoteFile, ...]
    # The file (relative to the component folder) that marks it installed.
    entry: str

    @property
    def size(self) -> int:
        return sum(f.size for f in self.files)


def _whisper(cid: str, title: str, base: str, model: tuple[str, int], cfg: tuple[str, int]) -> Component:
    files = (
        RemoteFile(base + "config.json", cfg[0], cfg[1], "config.json"),
        RemoteFile(base + "model.bin", model[0], model[1], "model.bin"),
        RemoteFile(
            base + "tokenizer.json",
            "fb7b63191e9bb045082c79fd742a3106a12c99513ab30df4a0d47fa6cb6fd0ab",
            2203239,
            "tokenizer.json",
        ),
        RemoteFile(
            base + "vocabulary.txt",
            "34ce3fe1c5041027b3f8d42912270993f986dbc4bb34cf27f951e34a1e453913",
            459861,
            "vocabulary.txt",
        ),
    )
    return Component(cid, "stt", title, "MIT", files, "model.bin")


def _piper_runtime() -> Component:
    if sys.platform == "win32":
        f = RemoteFile(
            _PIPER + "piper_windows_amd64.zip",
            "f3c58906402b24f3a96d92145f58acba6d86c9b5db896d207f78dc80811efcea",
            22477236,
            ".",
            "zip",
        )
        entry = "piper/piper.exe"
    else:
        # Linux build, used for the local end-to-end test on a dev machine.
        f = RemoteFile(
            _PIPER + "piper_linux_x86_64.tar.gz",
            "a50cb45f355b7af1f6d758c1b360717877ba0a398cc8cbe6d2a7a3a26e225992",
            26460462,
            ".",
            "tar.gz",
        )
        entry = "piper/piper"
    # The Piper program (MIT) runs as its own process; it ships espeak-ng
    # (GPL-3.0) as a separate library. PointHand does not bundle either.
    return Component(
        "piper-runtime", "tts_runtime", "Piper speech program", "MIT (espeak-ng: GPL-3.0)", (f,), entry
    )


def _voice(cid: str, title: str, lic: str, path: str, onnx: tuple[str, int], cfg: tuple[str, int]) -> Component:
    files = (
        RemoteFile(_VOICES + path + ".onnx", onnx[0], onnx[1], "voice.onnx"),
        RemoteFile(_VOICES + path + ".onnx.json", cfg[0], cfg[1], "voice.onnx.json"),
    )
    return Component(cid, "voice", title, lic, files, "voice.onnx")


def manifest() -> dict[str, Component]:
    comps = [
        _whisper(
            "whisper-base",
            "Speech recognition (Whisper base, faster)",
            _WHISPER_BASE,
            ("d01c3014881c9c6f3133c182f3d2887eb6ca1c789a7538c5c007196857a0a6a9", 145217532),
            ("56a6d8110d311f19c8f0471e562832c7527f146b567275bfca59fcf7c184da9a", 2309),
        ),
        _whisper(
            "whisper-small",
            "Speech recognition (Whisper small, more accurate)",
            _WHISPER_SMALL,
            ("3e305921506d8872816023e4c273e75d2419fb89b24da97b4fe7bce14170d671", 483546902),
            ("b55496ac7940a7ae47d2c01eab40edfd8701feec1229d9cce3b40014383fb828", 2370),
        ),
        _piper_runtime(),
        _voice(
            "voice-tr",
            "Turkish voice (dfki, medium)",
            "CC BY-NC-SA 4.0 (non-commercial)",
            "tr/tr_TR/dfki/medium/tr_TR-dfki-medium",
            ("2844717f524ab965d3fe86e60562cbb601d3e456836efcc2196cc3a14112a8fb", 63201294),
            ("13ebd7810f1b61b5027583cf3131a0a233b6ea81c38f2200ebc4ff41c3cca039", 4960),
        ),
        _voice(
            "voice-en",
            "English voice (LibriTTS-R, medium)",
            "CC BY 4.0",
            "en/en_US/libritts_r/medium/en_US-libritts_r-medium",
            ("10bb85e071d616fcf4071f369f1799d0491492ab3c5d552ec19fb548fac13195", 78580914),
            ("b471dc60d2d8335e819c393d196d6fbf792817f40051257b269878505bc9afb3", 20123),
        ),
    ]
    return {c.id: c for c in comps}


def component(cid: str) -> Component:
    try:
        return manifest()[cid]
    except KeyError:
        raise ModelError(f"unknown voice model {cid!r}") from None


def component_dir(root: Path, cid: str) -> Path:
    return root / cid


def entry_path(root: Path, cid: str) -> Path:
    return component_dir(root, cid) / component(cid).entry


def is_installed(root: Path, cid: str) -> bool:
    return entry_path(root, cid).is_file() and (component_dir(root, cid) / ".verified").is_file()


Opener = Callable[[str], IO[bytes]]
Progress = Callable[[int, int], None]


def _default_open(url: str) -> IO[bytes]:
    return urllib.request.urlopen(url, timeout=60)  # noqa: S310 - URL is from the pinned manifest


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(CHUNK), b""):
            h.update(chunk)
    return h.hexdigest()


def fetch_verified(
    f: RemoteFile, target: Path, *, opener: Opener = _default_open, progress: Progress | None = None, done_before: int = 0, total: int = 0
) -> None:
    """Downloads f to target through a .part file; keeps it only if size and SHA-256 match."""
    if not f.url.startswith(ALLOWED_HOSTS) and opener is _default_open:
        raise ModelError("download host not allowed")
    target.parent.mkdir(parents=True, exist_ok=True)
    part = target.with_name(target.name + ".part")
    h = hashlib.sha256()
    got = 0
    try:
        with opener(f.url) as src, part.open("wb") as out:
            for chunk in iter(lambda: src.read(CHUNK), b""):
                got += len(chunk)
                if got > f.size:
                    raise ModelError(f"{target.name}: larger than expected")
                h.update(chunk)
                out.write(chunk)
                if progress:
                    progress(done_before + got, total or f.size)
        if got != f.size:
            raise ModelError(f"{target.name}: size mismatch")
        if h.hexdigest() != f.sha256:
            raise ModelError(f"{target.name}: SHA-256 mismatch, file deleted")
        os.replace(part, target)
    finally:
        part.unlink(missing_ok=True)


def _safe_members(names: Iterator[str], dest: Path) -> None:
    root = dest.resolve()
    for name in names:
        p = PurePosixPath(name.replace("\\", "/"))
        if p.is_absolute() or ".." in p.parts:
            raise ModelError(f"unsafe path in archive: {name}")
        if not (root / Path(*p.parts)).resolve().is_relative_to(root):
            raise ModelError(f"unsafe path in archive: {name}")


def extract(archive: Path, kind: str, dest: Path) -> None:
    """Unpacks a verified archive, refusing paths and links that leave dest."""
    dest.mkdir(parents=True, exist_ok=True)
    if kind == "zip":
        with zipfile.ZipFile(archive) as z:
            _safe_members(iter(z.namelist()), dest)
            z.extractall(dest)
    elif kind == "tar.gz":
        with tarfile.open(archive, "r:gz") as t:
            members = t.getmembers()
            _safe_members(iter(m.name for m in members), dest)
            for m in members:
                if m.issym() or m.islnk():
                    _safe_members(iter([str(PurePosixPath(m.name).parent / m.linkname)]), dest)
                elif not (m.isfile() or m.isdir()):
                    raise ModelError(f"unsupported entry in archive: {m.name}")
            t.extractall(dest, filter="data")
    else:
        raise ModelError(f"unknown archive type {kind}")


# Room kept free beyond the download itself.
HEADROOM = 64 << 20


def needed_space(comp: Component) -> int:
    """Bytes a download needs: an archive briefly exists twice (packed and unpacked)."""
    return sum(f.size * (2 if f.archive else 1) for f in comp.files) + HEADROOM


def free_space(root: Path) -> int:
    """Free bytes on the disk that holds root (or its nearest existing parent)."""
    p = root
    while not p.exists() and p.parent != p:
        p = p.parent
    return shutil.disk_usage(p).free


def _mb(n: int) -> int:
    return max(1, round(n / 1e6))


def download(
    cid: str,
    root: Path,
    *,
    opener: Opener = _default_open,
    progress: Progress | None = None,
    free: Callable[[Path], int] = free_space,
) -> Path:
    """Downloads and verifies one component; safe to rerun after a failure."""
    comp = component(cid)
    final = component_dir(root, cid)
    if is_installed(root, cid):
        return final
    need, have = needed_space(comp), free(root)
    if have < need:
        raise ModelError(f"not enough disk space: {comp.title} needs {_mb(need)} MB, {_mb(have)} MB free")
    staging = root / (cid + ".staging")
    shutil.rmtree(staging, ignore_errors=True)
    staging.mkdir(parents=True)
    try:
        done = 0
        for f in comp.files:
            if f.archive:
                tmp = staging / ("download." + f.archive)
                fetch_verified(f, tmp, opener=opener, progress=progress, done_before=done, total=comp.size)
                extract(tmp, f.archive, staging / f.dest)
                tmp.unlink()
            else:
                fetch_verified(f, staging / f.dest, opener=opener, progress=progress, done_before=done, total=comp.size)
            done += f.size
        if not (staging / comp.entry).is_file():
            raise ModelError(f"{cid}: {comp.entry} missing after download")
        if sys.platform != "win32" and comp.kind == "tts_runtime":
            (staging / comp.entry).chmod(0o755)
        (staging / ".verified").write_text(json.dumps({"id": cid, "sha256": [f.sha256 for f in comp.files]}))
        shutil.rmtree(final, ignore_errors=True)
        os.replace(staging, final)
        return final
    finally:
        shutil.rmtree(staging, ignore_errors=True)


def status(root: Path) -> list[dict[str, object]]:
    return [
        {
            "id": c.id,
            "kind": c.kind,
            "title": c.title,
            "license": c.license,
            "size": c.size,
            "needs": needed_space(c),
            "installed": is_installed(root, c.id),
        }
        for c in manifest().values()
    ]


def cli(argv: list[str]) -> int:
    """pointhand-voice models list|download ID --dir DIR (JSON lines on stdout)."""
    args = list(argv)
    root: Path | None = None
    if "--dir" in args:
        i = args.index("--dir")
        if i + 1 >= len(args):
            print(json.dumps({"event": "error", "message": "--dir needs a path"}))
            return 64
        root = Path(args[i + 1])
        del args[i : i + 2]
    if root is None or not args:
        print(json.dumps({"event": "error", "message": "usage: models list|download ID --dir DIR"}))
        return 64

    def emit(**obj: object) -> None:
        print(json.dumps(obj), flush=True)

    if args[0] == "list":
        try:
            free: int | None = free_space(root)
        except OSError:
            free = None
        emit(event="status", models=status(root), free=free)
        return 0
    if args[0] == "download" and len(args) == 2:
        cid = args[1]
        last = [-1]

        def progress(done: int, total: int) -> None:
            pct = done * 100 // max(total, 1)
            if pct != last[0]:
                last[0] = pct
                emit(event="progress", id=cid, done=done, total=total)

        try:
            download(cid, root, progress=progress)
        except (ModelError, OSError) as exc:
            emit(event="error", id=cid, message=str(exc))
            return 1
        emit(event="done", id=cid)
        return 0
    emit(event="error", message="usage: models list|download ID --dir DIR")
    return 64

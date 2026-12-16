# SPDX-License-Identifier: Apache-2.0
"""Builds the voice sidecar bundle that the installer ships.

    uv run --locked python scripts/build_bundle.py --out ../voice-bundle

Layout (copied to <install dir>/voice by the installer):
    python/                    python-build-standalone CPython 3.12 (stripped)
      Lib/site-packages/       the locked dependencies and pointhand_voice
    THIRD_PARTY_LICENSES.txt   every bundled Python package and its licence
    bundle.json                versions, package list and size

Why python-build-standalone and not PyInstaller: the app starts the sidecar
as python.exe -I -m pointhand_voice, so there is no bootloader that unpacks
itself to %TEMP% on every start (a common antivirus false positive and a
startup cost), the dependencies install from the same hash-checked lock as
CI, and the size is about the same because the native libraries dominate.
Nothing is downloaded at run time; local models are separate, on request.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tarfile
import time
import urllib.request
from pathlib import Path

PBS_TAG = "20261215"
PBS = {
    "win32": (
        "cpython-3.12.16+20261215-x86_64-pc-windows-msvc-install_only_stripped.tar.gz",
        "51ce1061f62891598a63d3adefd55d4e6381ac82f2d2dbc7fe352511789831da",
    ),
    "linux": (
        "cpython-3.12.16+20261215-x86_64-unknown-linux-gnu-install_only_stripped.tar.gz",
        "482ab7e324d42b0701f9ae88a8a86e9591b84a9a89d69e91d760796474609aad",
    ),
}
BASE = "https://github.com/astral-sh/python-build-standalone/releases/download/" + PBS_TAG + "/"
VOICE = Path(__file__).resolve().parents[1]


def run(*cmd: str, **kw) -> None:
    print("+", " ".join(cmd), flush=True)
    subprocess.run(cmd, check=True, **kw)


def fetch(name: str, sha: str, cache: Path) -> Path:
    cache.mkdir(parents=True, exist_ok=True)
    path = cache / name
    if not path.exists() or hashlib.sha256(path.read_bytes()).hexdigest() != sha:
        url = BASE + name.replace("+", "%2B")
        print("download", url, flush=True)
        part = path.with_suffix(".part")
        with urllib.request.urlopen(url, timeout=120) as src, part.open("wb") as out:  # noqa: S310 - pinned URL
            shutil.copyfileobj(src, out)
        got = hashlib.sha256(part.read_bytes()).hexdigest()
        if got != sha:
            part.unlink()
            raise SystemExit(f"{name}: SHA-256 mismatch ({got})")
        part.replace(path)
    return path


def python_exe(root: Path) -> Path:
    return root / "python" / ("python.exe" if sys.platform == "win32" else "bin/python3")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=str(VOICE.parent / "voice-bundle"))
    ap.add_argument("--cache", default=str(VOICE.parent / ".cache" / "voice-bundle"))
    ap.add_argument("--no-local-audio", action="store_true", help="skip PyAudio (Linux test builds)")
    args = ap.parse_args()
    plat = "win32" if sys.platform == "win32" else "linux"
    out = Path(args.out).resolve()
    started = time.monotonic()
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    name, sha = PBS[plat]
    with tarfile.open(fetch(name, sha, Path(args.cache))) as t:
        t.extractall(out, filter="data")
    py = python_exe(out)
    reqs = out / "requirements.txt"
    export = ["uv", "export", "--quiet", "--locked", "--no-dev", "--no-emit-project", "--format", "requirements-txt", "-o", str(reqs)]
    if not args.no_local_audio:
        export[4:4] = ["--extra", "local"]
    run(*export, cwd=VOICE)
    # Same pins and hashes as uv.lock; nothing outside the lock gets in.
    run("uv", "pip", "install", "--python", str(py), "--require-hashes", "--no-deps", "--compile-bytecode", "-r", str(reqs))
    run("uv", "pip", "install", "--python", str(py), "--no-deps", "--compile-bytecode", str(VOICE))
    reqs.unlink()
    # pip itself is not needed at run time.
    site = next((out / "python").glob("**/site-packages"))
    for p in [site / "pip", *site.glob("pip-*.dist-info")]:
        shutil.rmtree(p, ignore_errors=True)
    run(str(py), "-I", str(VOICE / "scripts" / "third_party.py"), str(out / "THIRD_PARTY_LICENSES.txt"), str(out / "bundle.json"))
    info = json.loads((out / "bundle.json").read_text(encoding="utf-8"))
    size = sum(f.stat().st_size for f in out.rglob("*") if f.is_file())
    files = sum(1 for f in out.rglob("*") if f.is_file())
    info.update({"python_build": name, "python_build_sha256": sha, "size_bytes": size, "files": files})
    (out / "bundle.json").write_text(json.dumps(info, indent=2), encoding="utf-8")
    print(f"bundle ready: {out} ({size / 1e6:.0f} MB, {files} files, {time.monotonic() - started:.0f} s)")
    return 0


if __name__ == "__main__":
    os.environ.setdefault("UV_NO_PROGRESS", "1")
    raise SystemExit(main())

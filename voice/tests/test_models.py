# SPDX-License-Identifier: Apache-2.0
"""Local model manifest and the SHA-256-checked downloader (no network)."""

import hashlib
import io
import json
import re
import tarfile
import zipfile
from pathlib import Path

import pytest

from pointhand_voice import models
from pointhand_voice.models import Component, ModelError, RemoteFile

HEX64 = re.compile(r"^[0-9a-f]{64}$")
PINNED = re.compile(r"/resolve/[0-9a-f]{40}/|/releases/download/[0-9.\-]+/")


def test_manifest_is_pinned_and_hashed():
    comps = models.manifest()
    assert {"whisper-base", "whisper-small", "piper-runtime", "voice-tr", "voice-en"} <= set(comps)
    for comp in comps.values():
        assert comp.license and comp.title and comp.size > 0
        for f in comp.files:
            assert f.url.startswith(models.ALLOWED_HOSTS), f.url
            assert PINNED.search(f.url), f.url
            assert HEX64.match(f.sha256), f.url
            assert f.size > 0


def opener_for(blobs: dict[str, bytes], calls: list[str] | None = None):
    def open_(url: str):
        if calls is not None:
            calls.append(url)
        return io.BytesIO(blobs[url])

    return open_


def rf(url: str, data: bytes, dest: str, archive: str | None = None) -> RemoteFile:
    return RemoteFile(url, hashlib.sha256(data).hexdigest(), len(data), dest, archive)


def test_fetch_keeps_a_matching_file(tmp_path: Path):
    data = b"model bytes"
    target = tmp_path / "m.bin"
    seen: list[tuple[int, int]] = []
    models.fetch_verified(
        rf("u", data, "m.bin"), target, opener=opener_for({"u": data}), progress=lambda d, t: seen.append((d, t))
    )
    assert target.read_bytes() == data
    assert seen[-1] == (len(data), len(data))


def test_fetch_deletes_a_file_with_the_wrong_hash(tmp_path: Path):
    good = rf("u", b"expected", "m.bin")
    target = tmp_path / "m.bin"
    with pytest.raises(ModelError, match="SHA-256"):
        models.fetch_verified(good, target, opener=opener_for({"u": b"tampered"}))
    assert not target.exists()
    assert list(tmp_path.iterdir()) == []


def test_fetch_stops_a_file_larger_than_expected(tmp_path: Path):
    f = rf("u", b"abc", "m.bin")
    with pytest.raises(ModelError, match="larger"):
        models.fetch_verified(f, tmp_path / "m.bin", opener=opener_for({"u": b"abcdef"}))
    assert list(tmp_path.iterdir()) == []


def test_default_opener_refuses_hosts_outside_the_manifest(tmp_path: Path):
    f = rf("https://example.com/m.bin", b"x", "m.bin")
    with pytest.raises(ModelError, match="host"):
        models.fetch_verified(f, tmp_path / "m.bin")


def fake_component(monkeypatch, comp: Component) -> None:
    monkeypatch.setattr(models, "manifest", lambda: {comp.id: comp})


def test_download_installs_once_and_marks_it_verified(tmp_path: Path, monkeypatch):
    a, b = b"weights", b'{"x": 1}'
    comp = Component("m1", "stt", "Test", "MIT", (rf("ua", a, "model.bin"), rf("ub", b, "config.json")), "model.bin")
    fake_component(monkeypatch, comp)
    calls: list[str] = []
    models.download("m1", tmp_path, opener=opener_for({"ua": a, "ub": b}, calls))
    assert models.is_installed(tmp_path, "m1")
    assert json.loads((tmp_path / "m1" / ".verified").read_text())["id"] == "m1"
    models.download("m1", tmp_path, opener=opener_for({}, calls))
    assert calls == ["ua", "ub"]


def test_a_failed_download_leaves_nothing_installed(tmp_path: Path, monkeypatch):
    comp = Component("m1", "stt", "Test", "MIT", (rf("ua", b"good", "model.bin"),), "model.bin")
    fake_component(monkeypatch, comp)
    with pytest.raises(ModelError):
        models.download("m1", tmp_path, opener=opener_for({"ua": b"evil"}))
    assert not models.is_installed(tmp_path, "m1")
    assert list(tmp_path.iterdir()) == []


def zip_bytes(entries: dict[str, bytes]) -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        for name, data in entries.items():
            z.writestr(name, data)
    return buf.getvalue()


def test_archives_unpack_into_the_component(tmp_path: Path, monkeypatch):
    blob = zip_bytes({"piper/piper.exe": b"exe", "piper/espeak-ng-data/x": b"d"})
    comp = Component("rt", "tts_runtime", "Piper", "MIT", (rf("uz", blob, ".", "zip"),), "piper/piper.exe")
    fake_component(monkeypatch, comp)
    models.download("rt", tmp_path, opener=opener_for({"uz": blob}))
    assert (tmp_path / "rt" / "piper" / "piper.exe").read_bytes() == b"exe"
    assert not list((tmp_path / "rt").glob("download.*"))


def test_zip_paths_leaving_the_folder_are_refused(tmp_path: Path):
    archive = tmp_path / "a.zip"
    archive.write_bytes(zip_bytes({"../evil.txt": b"x"}))
    with pytest.raises(ModelError, match="unsafe"):
        models.extract(archive, "zip", tmp_path / "out")
    assert not (tmp_path / "evil.txt").exists()


def test_tar_links_leaving_the_folder_are_refused(tmp_path: Path):
    archive = tmp_path / "a.tar.gz"
    with tarfile.open(archive, "w:gz") as t:
        link = tarfile.TarInfo("piper/lib.so")
        link.type = tarfile.SYMTYPE
        link.linkname = "../../../etc/passwd"
        t.addfile(link)
    with pytest.raises(ModelError, match="unsafe"):
        models.extract(archive, "tar.gz", tmp_path / "out")


def test_cli_lists_models_as_json(tmp_path: Path, capsys):
    assert models.cli(["list", "--dir", str(tmp_path)]) == 0
    out = json.loads(capsys.readouterr().out)
    assert out["event"] == "status"
    assert {m["id"] for m in out["models"]} >= {"whisper-base", "voice-tr"}
    assert all(m["installed"] is False for m in out["models"])


def test_cli_reports_an_unknown_model(tmp_path: Path, capsys):
    assert models.cli(["download", "nope", "--dir", str(tmp_path)]) == 1
    assert json.loads(capsys.readouterr().out.splitlines()[-1])["event"] == "error"


def test_cli_list_reports_free_space_and_needs(tmp_path: Path, capsys):
    assert models.cli(["list", "--dir", str(tmp_path / "not-yet")]) == 0
    out = json.loads(capsys.readouterr().out)
    assert isinstance(out["free"], int) and out["free"] > 0
    assert all(m["needs"] > m["size"] for m in out["models"])


def test_download_refuses_when_the_disk_is_too_full(tmp_path: Path, monkeypatch):
    comp = Component("m1", "stt", "Test", "MIT", (rf("ua", b"weights", "model.bin"),), "model.bin")
    fake_component(monkeypatch, comp)
    calls: list[str] = []
    with pytest.raises(ModelError, match="not enough disk space"):
        models.download("m1", tmp_path, opener=opener_for({"ua": b"weights"}, calls), free=lambda _p: 1000)
    assert calls == []
    assert not models.is_installed(tmp_path, "m1")


def test_archives_need_room_for_both_copies():
    comp = Component("z", "tts_runtime", "Z", "MIT", (RemoteFile("u", "0" * 64, 100, "d", "zip"),), "d/x")
    assert models.needed_space(comp) == 200 + models.HEADROOM

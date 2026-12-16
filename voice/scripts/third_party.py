# SPDX-License-Identifier: Apache-2.0
"""Writes THIRD_PARTY_LICENSES for the Python packages in this interpreter.

Run by build_bundle.py with the bundled python.exe. Fails if a package is
under the GPL or AGPL (LGPL is allowed: nothing is statically linked), so a
copyleft dependency cannot slip into the installer unnoticed.

    python -I third_party.py OUT.txt BUNDLE.json
"""

from __future__ import annotations

import json
import re
import sys
import sysconfig
from importlib import metadata
from pathlib import Path

LICENSE_NAMES = re.compile(r"(^|/)(LICEN[CS]E|COPYING|NOTICE|AUTHORS)[^/]*$", re.I)
COPYLEFT = re.compile(r"(?<!L)(?<!Lesser )\b(A?GPL|GNU General Public)", re.I)


def license_of(dist: metadata.Distribution) -> str:
    md = dist.metadata
    expr = md.get("License-Expression")
    if expr:
        return expr.strip()
    classifiers = [c.split("::")[-1].strip() for c in md.get_all("Classifier") or [] if c.startswith("License ::")]
    if classifiers:
        return "; ".join(classifiers)
    text = (md.get("License") or "").strip()
    return text.splitlines()[0][:120] if text else "UNKNOWN"


def license_texts(dist: metadata.Distribution) -> list[tuple[str, str]]:
    out = []
    for f in dist.files or []:
        if LICENSE_NAMES.search(str(f)):
            try:
                out.append((str(f), Path(dist.locate_file(f)).read_text(encoding="utf-8", errors="replace")))
            except OSError:
                pass
    return out


def main(out_txt: str, out_json: str) -> int:
    dists = sorted(metadata.distributions(), key=lambda d: (d.metadata["Name"] or "").lower())
    rows, bad = [], []
    parts = [
        "Third-party licences for the PointHand voice sidecar bundle",
        "============================================================",
        "",
        "Python " + sys.version.split()[0] + " (python-build-standalone): Python Software Foundation License; see python/LICENSE.txt or",
        "https://docs.python.org/3/license.html. The build also includes OpenSSL, SQLite, zlib, libffi, XZ, bzip2",
        "and Tcl/Tk under their own permissive licences.",
        "",
    ]
    for d in dists:
        name = d.metadata["Name"] or "?"
        lic = license_of(d)
        rows.append({"name": name, "version": d.version, "license": lic})
        if COPYLEFT.search(lic) and "LGPL" not in lic.upper() and "Lesser" not in lic:
            bad.append(f"{name} {d.version}: {lic}")
        parts += [name + " " + d.version, "-" * (len(name) + len(d.version) + 1), "License: " + lic]
        home = d.metadata.get("Home-page") or ""
        if home:
            parts.append("Home: " + home)
        for path, text in license_texts(d):
            parts += ["", "[" + path + "]", text.strip()]
        parts.append("")
    Path(out_txt).write_text("\n".join(parts) + "\n", encoding="utf-8")
    Path(out_json).write_text(
        json.dumps({"python": sys.version.split()[0], "platform": sysconfig.get_platform(), "packages": rows}, indent=2),
        encoding="utf-8",
    )
    unknown = [r["name"] for r in rows if r["license"] == "UNKNOWN"]
    print(f"{len(rows)} packages; unknown licence: {unknown or 'none'}")
    if bad:
        print("copyleft packages are not allowed in the bundle:\n  " + "\n  ".join(bad), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1], sys.argv[2]))

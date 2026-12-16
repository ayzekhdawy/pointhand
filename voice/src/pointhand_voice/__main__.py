# SPDX-License-Identifier: Apache-2.0
"""Entry point. PointHand starts the sidecar with POINTHAND_VOICE_PORT and
POINTHAND_VOICE_TOKEN in its environment; the token is removed from the
environment as soon as it is read.

pointhand-voice models list|download ID --dir DIR manages the local-mode
models (SHA-256 checked); see models.py."""

from __future__ import annotations

import asyncio
import os
import sys

from . import __version__


def main(argv: list[str] | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    if "--version" in argv:
        print(__version__)
        return 0
    if argv[:1] == ["models"]:
        # Local voice model downloads (started by PointHand when the user asks).
        from .models import cli

        return cli(argv[1:])
    token = os.environ.pop("POINTHAND_VOICE_TOKEN", "")
    port_text = os.environ.get("POINTHAND_VOICE_PORT", "")
    if not token or not port_text.isdigit():
        print("pointhand-voice is started by PointHand.", file=sys.stderr)
        return 64
    from .app import run

    return asyncio.run(run(int(port_text), token))


if __name__ == "__main__":
    raise SystemExit(main())

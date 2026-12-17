# ph: control a Windows PC from any AI, with short commands

`ph` is PointHand as one command-line program. Any AI tool that can run a command
(Claude Code, Codex, Gemini CLI, Cursor, a script) can use it to open apps and sites,
see what is on screen, click, type, scroll and read. Everything runs on this PC: no
cloud service, no account, nothing to keep connected.

```text
> ph open chrome
ok 412ms · now: chrome.exe "New Tab - Google Chrome"
> ph go youtube.com
ok 2610ms · went to https://youtube.com (page loaded) · now: chrome.exe "YouTube - Google Chrome"
> ph see lofi
ok 210ms · now: chrome.exe "YouTube - Google Chrome" · 2 items (click with `ph click <number>`)
14 Hyperlink "lofi hip hop radio"
> ph click 14
ok 590ms · clicked 14 "lofi hip hop radio" · now: chrome.exe "lofi hip hop radio - YouTube - Google Chrome"
```

## Install

- winget (once published): `winget install PointHand.ph`
- or download `ph-<version>-windows-x64.zip` from the releases page and put `ph.exe` on your PATH.

Then tell your AI tool about it (shows the change first; `--yes` writes it):

```text
ph setup claude      # also: codex, gemini, cursor
```

Check what works on this PC: `ph doctor`. All commands: `ph help`.

## How it works

The first `ph` command starts a small background core (`ph serve`) that listens on
127.0.0.1 with a random token only this user can read. It finds buttons and links
through Windows UI Automation, reads words inside pictures and videos with Windows'
own on-device text recognition, and clicks without moving your mouse when the item
allows it. A newer `ph.exe` replaces an older running core on its own; a stuck core
restarts after 45 seconds.

## Safety

- An allow list (`%LOCALAPPDATA%\PointHand\ph\izin.txt`) limits which programs `ph` may act on.
- Moving your own mouse, or `ph stop`, stops any motion at once.
- `ph close` does not close an AI app or a terminal unless you add `--force`.

## Check it

`scripts/ph-uctan-uca.ps1` opens its own test window and runs every kind of command
against it, stopping at the first failure.

License: Apache-2.0.

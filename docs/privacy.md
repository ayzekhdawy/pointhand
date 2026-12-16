<!-- SPDX-License-Identifier: Apache-2.0 -->
# PointHand privacy

PointHand runs on your Windows PC. This page says what it handles and where that goes.

## What stays on your PC

- **Settings, history and memory** are stored in your user profile (%APPDATA%\PointHand).
- **API keys** are stored in Windows Credential Manager, never in files or logs.
- **Screen frames and microphone audio** are processed in memory and never written to disk.
- **Typed text, clipboard contents, screenshots and audio are never logged.**

## What leaves your PC, and only when you use it

- **Your chosen AI provider.** When you use a cloud model (OpenAI, Anthropic or Google) with your own key, your request, the relevant screen frames and, for voice, your audio go to that provider under its privacy terms. With a local model (Ollama) nothing leaves your PC.
- **Updates** (installer build only): PointHand checks GitHub Releases for a signed update. The Store build is updated by Microsoft Store.
- **Optional downloads** (local model, Turkish voice) come from their publishers when you choose them.

PointHand has no analytics or telemetry, and no account.

## Connected apps

When you connect PointHand to Claude, Cursor, VS Code, Windsurf or Grok, PointHand adds one entry to that app's MCP config (a backup of the old file is kept next to it). Those apps then decide what to send to their own services.

## Removing PointHand

Settings → About → Help → **Prepare to uninstall** removes your stored keys, start with Windows and PointHand's entries in connected apps. The installer's uninstaller does the same. Settings and history are kept unless you delete %APPDATA%\PointHand.

## Reporting a problem

Settings → About → Help → **Report a problem with an AI response** opens a public GitHub form in your browser. Nothing is sent until you submit it.

Contact: https://github.com/ayzekhdawy/pointhand/issues

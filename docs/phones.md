<!-- SPDX-License-Identifier: Apache-2.0 -->
# Phones (P10)

PointHand can see and use an Android phone the same way it uses the Windows desktop, and hand whole phone tasks to
[Manina](https://github.com/Manina-AI/manina) when the user has installed it.

## Pieces

| Piece | Where | What it does |
| :--- | :--- | :--- |
| Phone layer | `crates/pointhand-phone` | Finds adb, lists phones, screenshots, UI tree, tap, long press, swipe, type, keys, open apps, Wireless debugging pair/connect. Fake devices for tests. |
| Phone policy | `crates/pointhand-agent/src/phone.rs`, `policy/phone-rules.toml` | Maps each phone action onto the desktop R0–R3 rules, Fluid/Careful and Developer mode. |
| MCP tools | `client/`, `crates/pointhand-host` | `phone_*` tools in `pointhand-mcp.exe`. |
| Manina bridge | `client/src/manina.ts` | Optional `phone_task` (and iPhone) through the user's own `manina mcp`. |
| App | Settings → Phones | adb status and download, pairing, devices, Manina status, live phone view. |

## What is and is not shipped

- **adb** (Google's Android SDK Platform-Tools) is not bundled: its licence does not grant redistribution. PointHand uses
  an adb already on the computer (`POINTHAND_ADB`, PointHand's own copy in `%LOCALAPPDATA%\PointHand\platform-tools`,
  `ANDROID_HOME`/`ANDROID_SDK_ROOT`, the Android Studio SDK, then `PATH`), or downloads platform-tools from
  `dl.google.com` after the user has seen Google's terms.
- **Manina** is not bundled, copied or downloaded by PointHand. Manina later than 0.2.0 is under the Business Source
  License 1.1 and its AirPlay receiver under GPL-3.0; the user installs Manina themselves, under its own licence and
  account, and PointHand talks to it over its public MCP interface. Manina's model runs in Manina's cloud and is billed to
  the user's Manina account.

## Setting up an Android phone

1. On the phone: Settings → About phone → tap *Build number* seven times; then Settings → Developer options → *USB
   debugging* on.
2. Plug it in, unlock it and tap **Allow** on "Allow USB debugging?" (tick *Always allow from this computer*).
3. Or, on Android 11+, Developer options → *Wireless debugging* → *Pair device with pairing code*, and enter the
   address and six-digit code in Settings → Phones.
4. Typing Turkish letters or emoji needs the free *ADB Keyboard* app (`com.android.adbkeyboard`); plain ASCII works
   without it.

## Safety

The phone follows the desktop rules: reads are R0, taps and typing R1; a tap on a send/delete/pay button, typing a line
break in a messaging app, opening an app, or anything inside a banking or payment app is R2; password fields, the lock
screen and password managers are R3. In Fluid, R2 runs with a caption except money and permanent deletes, which still
ask. Text on the phone's screen can never lower a risk class.

# PointHand desktop-agent roadmap

> **Internal planning document.** It describes where the project is going, not what is shipped. User-facing docs are the README and `docs/technical-reference.md`. Product name is PointHand; reference products are named here only for planning.

## Goal

Turn PointHand from a computer-use MCP server into a Windows 10/11 desktop agent: the user double-taps Ctrl (or a hotkey), speaks or types a task, and PointHand watches the screen live, starts acting while the user is still talking, draws annotations to show what it is about to do, asks before risky actions, pauses the moment the user touches the mouse or keyboard, and stops on double Escape. The MCP server stays as a first-class interface for external AI clients. The user experience target is a best-in-class desktop agent on Windows: fast, visible, interruptible and safe by default.

The desktop app in `app/` is an Apache-2.0 Tauri app; every desktop action runs through PointHand's native core so one safety model covers both faces.

## Target layout

| Path | Responsibility |
| :--- | :--- |
| `crates/pointhand-core/` | Input, UI Automation, capture, overlay, guard, audio (library) |
| `crates/pointhand-host/` | `pointhand-computer-use.exe`, JSON-lines protocol for the MCP server |
| `crates/pointhand-agent/` | Agent runtime: providers, step loop, policy engine, memory |
| `crates/pointhand-stream/` | Live screen frames and microphone audio |
| `client/` | MCP server (public API: tool names, schemas, host protocol) |
| `app/` | Tauri v2 + React 19 desktop app |

## Risk classes

Every agent action is classified before it is sent.

| Class | Examples | Behaviour |
| :--- | :--- | :--- |
| **R0 read** | screenshot, window state, find elements, list windows | Runs immediately |
| **R1 reversible input** | focus or raise a window, scroll, click, type into a search box | Runs immediately, visible in the overlay |
| **R2 sensitive** | send/share/publish, Enter in a chat window, delete, close without saving, launch an app, terminal command, submit a form, any click on a payment page | Target is highlighted; a confirmation card with a 3 s countdown; Escape or mouse movement cancels; "always ask" setting |
| **R3 forbidden** | password managers, UAC/secure desktop, elevated windows, apps outside the allow-list, typing into a password field | Refused and explained to the user |

R2 detection starts rule-based: UI Automation name and role against a Turkish and English dictionary (Gönder/Send, Sil/Delete, Öde/Pay, Yayınla/Publish, Paylaş/Share …), key chords (Shift+Delete, Enter in a chat app), and app category. On-screen text is untrusted data; an R2 decision can rest only on the user's own words.

## Phases

Branches are named `ph/<phase>-<short-name>`; each phase is one PR or a small stack, and Windows CI must be green before the next phase starts.

**P0 · Preparation and relicensing.** Add `AGENTS.md`, `NOTICE` and this roadmap; move the whole repository from MIT to Apache-2.0 so the Apache-2.0 desktop app code can be merged under one license; add SPDX headers and a CI check. No behaviour change.

**P1 · Core library split.** Turn `host/` into a Cargo workspace with `crates/pointhand-core` (library) and `crates/pointhand-host` (thin binary, same exe name and protocol) so the desktop app can use the native core in-process. Zero behaviour change for the MCP server.

**P2 · Desktop app in `app/`.** Import the desktop app, rebrand it as PointHand (`com.pointhand.app`), add license headers, and replace its own SendInput and GDI capture with `pointhand-core` so the allow-list, idle wait, elevated-window refusal, overlay and Escape stop apply to the app too. Add an `app` CI job that produces the NSIS installer.

**P3 · Agent runtime and policy engine.** `crates/pointhand-agent`: a `StepProvider` trait (Anthropic, OpenAI-compatible, Ollama adapters), a tool schema matching the MCP tools, observation = screenshot + UI Automation summary, the R0–R3 policy engine with a confirmation card, an event log with action names and outcomes only, and API keys in Windows Credential Manager.

**P4 · Overlay annotations.** Text, arrow, circle, rectangle, highlight, path and spotlight in the native overlay; `annotate` and `clear_annotations` MCP tools; the agent frames the target before an R2 action. DPI-correct on mixed monitors and never visible in captures.

**P5 · Control model.** Takeover based on real versus injected input (pause, then resume when the user is idle), double Escape within 1 s in app mode, Stop in the minibar and tray, `POINTHAND_STOP_MODE` to keep the single-Escape MCP default. Held buttons and keys are always released.

**P6 · Live screen stream.** `crates/pointhand-stream`: Windows.Graphics.Capture frame pump, change detection, downscale and JPEG, a forced frame after each action, UI Automation event subscriptions and text summaries, own windows excluded. Frames stay in memory.

**P7 · Realtime voice.** WASAPI microphone, voice activity detection, a `RealtimeProvider` trait and the first adapter (provider decision pending), barge-in, spoken replies, R0/R1 actions while the user is still talking, and `delegate_task` to the careful step loop for longer work.

**P8 · Speed, settings and memory.** Model speed and pointer speed settings, custom instructions, a `memories` table with "reset memory", a latency indicator, a usage and cost counter, and a second realtime adapter.

**P9 · Release and brand.** New logo and icons, README rewrite, installer and signing preparation, updated `SECURITY.md` (risk classes, data flow, what goes to providers), demo script, and release `v0.3.0-alpha.1`.

## Open decisions

- Realtime provider for P7 (low-cost live video versus lowest latency).
- Logo direction for P9.

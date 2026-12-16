# Changes

## Unreleased

- Full Access add-on (`PointHandFullAccess.exe`, `crates/pointhand-fullaccess`): a separate per-user process (no service, no driver, never elevated) that runs the commands PointHand's app agent is allowed to run. The app talks to it over `\\.\pipe\PointHand.FullAccess.<your SID>`, which only you can open (remote clients refused). Each side checks the other is PointHand signed by the same publisher (or the PointHand Store package); `POINTHAND_FULLACCESS_DEV=1` allows unsigned development builds. First use pairs with a 6-digit code shown in both windows; the shared secret lives in Credential Manager and every connection proves it with HMAC-SHA256 both ways. The add-on classifies every command itself: refused commands never run, and commands that need approval run only with a single-use confirmation token (HMAC over the command, folder and task, valid at most 60 s) that the app mints after you approve. Stop, double Escape (its own keyboard hook) and a lost app connection kill its commands. It keeps its own masked log. Settings → Full access shows the explanation and consent screen in Turkish and English (unticked checkbox; the button stays disabled until ticked), the pairing screen, the on/off switch (off stops commands and forgets consent), status and disconnect. While it is connected and on, the app agent gets `run_command`; output streams to the terminal pane and the command log.
- New MCP tool `run_command` (38 tools): runs one cmd or PowerShell command and returns the exit code and plain-text output, judged by the command policy first. `POINTHAND_SHELL=readonly` (the default) runs reads only; `on` also runs changes inside the PointHand Workspace folder and asks in a Windows dialog for everything else that is not refused (No is the default; no answer within `POINTHAND_SHELL_CONFIRM_S`, default 60 s, means no); `off` hides the tool. Requests for administrator rights and the other refused commands never run. PointHand never sends input to its own confirmation dialogs, so an agent cannot answer them. `emergency_stop` and the app's Stop kill running commands with their child processes; `guard_status` reports the shell mode.
- Terminal pane and command log: shell commands get a pane above the ask bar with one tab per command, its risk class, live coloured output, Copy and Stop. It opens by itself on the first command that asked you, and can be kept open. The minibar shows how many commands are running. Settings → Shell has the command log: every shell command and every file delete or program stop, who asked, the risk class, your decision, exit code and time, with passwords and tokens masked. Refresh, export (JSON or CSV, formulas neutralised) and clear (second click). The newest 50,000 entries are kept, on this PC only.
- MCP `emergency_stop` now stops everything in the Windows session, like the app's Stop button: this server, other PointHand MCP servers, the app's tasks and running shell commands.
- Shell runner for the upcoming Full Access add-on (`crates/pointhand-shell-host`): runs an approved command in cmd or PowerShell (7 when installed, else 5.1) through a pseudo console (pipes as a fallback), inside a Job Object that kills the whole process tree when the command ends, times out (120 s default, 30 min max) or is stopped. The child gets a cleaned environment (no PointHand or provider keys, no secret-looking variables). The model gets plain text capped at 64 KB head plus 16 KB tail. A command that waits for input is stopped and reported; PointHand never answers prompts or types passwords. Nothing in the app runs it yet.

- Command policy for the upcoming shell tool (`crates/pointhand-agent/src/shell.rs`, rules in `policy/shell-rules.toml`): every cmd or PowerShell line gets a risk class before it runs. Reads run (R0); file changes inside the PointHand folders are R1, elsewhere R2; deletes, installs, registry, services, network, accounts, git push/reset, downloads and anything unrecognised, built at run time or encoded ask first (R2); turning off Defender, boot and disk tools, wiping, clearing logs, password dumping, turning off UAC, requesting administrator rights, stopping PointHand, and changing Windows or private data are refused (R3). Script blocks, pipelines and nested `powershell -Command` / `cmd /c` are judged inside. The user's deny list beats everything; the allow list only lifts an exact R2 command in one folder to R1. Secrets in commands are masked for logs. No shell runs yet.

- Live screen for running tasks (Settings → Agent → Live screen, off by default): PointHand samples the monitor under the foreground window and keeps a frame only when the screen changes (at most 1 per second), right after each action (+150 ms and +600 ms) and every 5 seconds as a heartbeat. Frames are scaled to 768–1600 px (1280 by default) and saved as JPEG quality 70 with no metadata. A short text list of the window's controls (title, focused element, up to 30 numbered controls) goes with them; password fields are never described. Everything stays in memory (the last 20 frames) unless the new debug recording is on, which shows a red dot on the minibar. Settings shows frames and bytes per minute and the capture-to-JPEG time. New crate `crates/pointhand-stream`.
- The confirmation card names the target ("Target: Button "Send" · Inbox") and has Show on screen, which spotlights the element for a moment. The highlight drawn when the card opens is unchanged.

- The app's agent can work with the whole PC without a shell, through native tools: list, read (text, up to 256 KB) and search files; write, append, create folders, copy and move; delete to the Recycle Bin; list running programs and ask one to close; open files, folders and web links; read the registry (HKCU/HKLM), environment variables and system facts. Secret-looking values are masked. Files in the new PointHand Workspace folder (Documents) change without asking; elsewhere PointHand asks first, every delete asks, and keys, browser profiles, password-manager data, Windows and Program Files are never changed (`crates/pointhand-agent/policy/sensitive-paths.toml`). Writes never go through junctions or links, and Windows' own processes are never stopped. These are host-protocol methods for the app; MCP tools follow in a later change.

- You stay in charge while the agent works: in the app, touching the mouse or keyboard pauses it at the next step, releases anything it was holding, and shows "Paused · you have control" on screen; it carries on 1.5 seconds after you stop, with a fresh look at the screen (or waits for Resume if you turn that off in Settings → Agent). Two Escapes within a second stop everything; one Escape rejects a pending confirmation. Stop and Pause/Resume are on the minibar and in the tray menu, and summoning PointHand while tasks run focuses Stop all. A stop in the app also stops PointHand MCP hosts in the same session. MCP behaviour is unchanged by default; `POINTHAND_TAKEOVER=1` and `POINTHAND_STOP_MODE=double` opt in, and `guard_status` reports both.

- New MCP tools `annotate` and `clear_annotations` (37 tools): text bubbles, arrows, circles, rectangles, element highlights, freehand paths and a spotlight drawn on a click-through overlay that never shows in screenshots. They take screen pixels, window-screenshot pixels, or a `window_id` + `element_index` target, ids update in place, `ttl_ms` removes them later, and a stop clears them. Before any step that needs your approval, the agent now frames the target element and shows the planned action next to it until you decide.
- Agent model replies stream (OpenAI and Anthropic server-sent events, Ollama NDJSON). The Tasks panel shows the model's text as it arrives, and Stop drops the connection mid-reply. The text is shown live and never stored. Transports that can't stream fall back to one request.
- Tasks panel above the ask bar: each running task shows its state and last note, with Pause/Resume and Stop for that task, Stop all, and inline answers to worker questions (options or free text). The confirmation card shows the action and the reason, and Allow only becomes clickable after a 3-second countdown, so a reflex click never approves anything. Deny keeps focus. Settings → Agent → Tasks sets how many tasks can run at once (1–4, default 2).
- Agent runs (`/do` and agent requests) are now background tasks run by a coordinator: a task board saved in the app database (goal, state and action names only; never typed text or screenshots), up to 2 workers at once, one foreground lease so only one worker drives the mouse and keyboard at a time (the user's own input and speech come first), per-window locks for background actions, and one queue for confirmations and worker questions. Stop ends every task and the action in flight. The old "learning" mode that stopped asking after three approvals is gone: risky steps always ask. Confirmed notes go to `MEMORY.md`. API keys for OpenAI and Anthropic now live in Windows Credential Manager; keys saved by older builds are moved there on first start and removed from the database, and Settings only shows whether a key is saved.
- New agent runtime crate `crates/pointhand-agent`: a step worker that observes a window, acts on numbered UI elements, checks each choice against your own words (and asks "A or B?" on ties), verifies that typing actually landed, and asks you before sensitive steps. Risk rules (R0–R3) cover sending, deleting, paying, sharing, signing and more in Turkish and English, card/IBAN/code fields, terminals, payment windows, password fields and managers, elevation prompts and destructive shell text. Confirmations ignore speech in the first 1.5 s, never treat Enter as consent, treat 12 s of silence as no, and re-check the target before acting. Provider API keys can live in Windows Credential Manager. Agent screenshots are no longer written to disk.
- Windows 11 surfaces: Mica behind Settings, Acrylic behind the ask bar and minibar (Windows 11, transparency effects on; solid fallback everywhere else, and a Settings switch to turn them off), rounded corners, Settings with a left navigation view and native title bar (snap layouts), Settings remembers its position per monitor. Remaining hard-coded colours in components now use the theme tokens.
- The app has a design system: Fluent UI React v9 controls and icons, PointHand brand colours, Segoe UI Variable type ramp, 4 px spacing, Windows radii, elevation and motion tokens in `app/src/theme`. Light, dark and high-contrast themes follow Windows and switch live; Settings → Display → Appearance can pin Light or Dark. Animations stop when Windows "Animation effects" is off. A Ladle catalogue (`bun run catalog`) shows every token and control in all three themes.
- New desktop app in `app/`: double-tap Ctrl, ask bar, selected-text quote, minibar, chat history, slash commands, Ollama/OpenAI/Anthropic providers, TTS. Agent mode (`/do`) and screen capture now run through `pointhand-core`, so the allow-list, idle wait, elevated-window refusal, overlay and Escape stop apply to the app too. Escape ends the current run; the next `/do` starts fresh.
- `pointhand-core` adds `capture_screen`, `virtual_screen`, `clear_stop` and `send_user_chord` for in-process callers. The MCP host does not use them; its behaviour is unchanged.
- The Rust host is now a Cargo workspace: `crates/pointhand-core` (library with a small public API) and `crates/pointhand-host` (the same `pointhand-computer-use.exe`, same protocol). No behaviour change.
- PointHand is now licensed under Apache-2.0 (previously MIT). See NOTICE. Releases up to and including v0.2.0-alpha.5 remain available under MIT.
- Every source file carries an `SPDX-License-Identifier: Apache-2.0` line; `scripts/check-spdx.mjs` enforces it in CI.
- `AGENTS.md` describes commands, layout and rules for coding agents; `docs/roadmap-skydive.md` is the internal plan for the desktop-agent roadmap.
- Ship `skills/pointhand/SKILL.md` and a Grok App / Grok CLI setup section in the README.
- `find_elements` searches a window's accessibility tree by name, role or automation id (up to 3000 elements) and returns only the matches with usable `element_index` values.
- `wait_for` waits for a window title or an element to appear or disappear (up to 30 seconds, Escape stops it).
- `set_window_state`, `move_window` and `close_window` manage windows under the same allow-list, idle and Escape rules. `close_window` refuses Windows session processes.
- `perform_secondary_action` runs `Toggle` and `Select`. Tree lines show `checked`, `unchecked` or `mixed`, and a disabled element is refused before anything is sent.
- A password field's value no longer appears in the accessibility tree.
- Input to a window running at a higher integrity level (administrator) is refused with `elevated_target` instead of being dropped silently by Windows.
- `click` accepts `click_count` 3; `batch` adds `triple_click`, `toggle`, `select`, `window_state`, `move_window` and `wait_for`.
- Background mode (`background: true`, or `POINTHAND_BACKGROUND=1`): the agent works in one window while the user keeps working in another. Accessibility actions run without moving focus; clicks, drags, drawing, scrolling, typing and single keys are posted to the target window, even when it is covered. The idle wait is skipped; the allow-list and Escape still apply. `paste` and modifier chords are refused in this mode.
- Update notices: PointHand checks GitHub for a newer release (at most every 12 hours, cached) and adds one notice with the release highlights to the first tool result, so any AI client can tell the user. `check_for_updates` checks on demand. Nothing installs itself; `POINTHAND_UPDATE_CHECK=0` turns it off.
- In background mode a single left click on an accessibility element uses its Invoke, Toggle or Select action first, because an inactive window drops posted button presses. WinUI 3 apps such as Windows 11 Paint ignore posted mouse input.
- `get_element` reads one element's live properties; `perform_secondary_action` accepts `Focus`.
- These ideas come from Vercel Labs' agent-desktop (Apache-2.0); PointHand reimplements them and copies no code.

## v0.2.0-alpha.5

- Accessibility lines list only the secondary actions that element can run. Scroll labels are omitted at the end of that axis.
- `start_audio_recording` and `stop_audio_recording` record speaker loopback as a 24 kHz stereo WAV. The default limit is 60 seconds and the maximum is 300 seconds. Other actions continue. Physical Escape ends capture early, and stop returns the partial file. A quiet stretch stays in the file as silence.

These changes are included in Alpha 5. The existing v0.2.0-alpha.4 download remains unchanged.

## v0.2.0-alpha.4

- When a pointer point stays under a different window, name that process and return a fresh screenshot of the target. No input is sent. Retry the action once with the new `screenshotId`. A batch stops and leaves the image for `get_window_state`.
- `paste` accepts `format` `text`, `md`, or `html`. Markdown and HTML also place the Windows HTML clipboard format. Plain text remains available. Links are limited to http, https, and mailto.
- After a recent action, `get_window_state` and `screenshot` wait about 1 second, and up to 5 seconds more while a progress indicator is visible or the layout is still changing. The result includes `waited_ms`. Escape still cancels the wait.

These changes are included in Alpha 4. The existing v0.2.0-alpha.3 download remains unchanged.

## v0.2.0-alpha.3

- Capture a covered window from its own pixels when Windows graphics capture is available. The shot is labeled `capture: window` and does not raise the window. Pointer actions bring that window forward and refuse a point that stays covered. If window capture is unavailable, the shot is labeled `capture: visible` and may raise the window.
- Bind `click`, `drag`, and `scroll` to the latest per-window `screenshotId`, and return screenshot id, origin, and accessibility text fields beside the existing PNG/scale result.
- A started action continues when the mouse moves or clicks. Physical Escape and `emergency_stop` still cancel it. A new action still waits until the pointer has been idle.
- Multi-monitor actions use bounded regions. A window that crosses displays, each monitor screenshot, and an owned popup has its own `screenshotId` and screen origin. `list_windows` reports the monitors a window touches.

These changes are included in Alpha 3. The existing v0.2.0-alpha.2 download remains unchanged.

## v0.2.0-alpha.2

- Open community contributions with bilingual guidance, issue/PR templates and a public launch kit.
- Refresh the README showcase with a looping GIF of the actual Paint drawing.

- Add a repeatable manual physical-mouse interruption test; verify active drawing cancellation and released button state on the secondary virtual display.

- Pace overlay frames with an independent waitable timer; input stops do not shut down the renderer.
- Report per-monitor bounds/effective DPI and per-window DPI; add an interactive mixed-DPI test for extended displays.
- Correct one-pixel pointer/stroke drift by targeting absolute-coordinate pixel centers, and confirm real foreground activation before injecting input.

- Add `emergency_stop` through the MCP server's out-of-band native event. Long drawings and queued mutations stop without waiting for stdin; guard status reports whether a restart is required.
- Re-check the active desktop periodically during input and fail closed if physical-input monitoring becomes unavailable.
- Verify cancellation during a real held-button stroke, including the released Windows button state and blocked queued input.
- Support Turkish/English Paint selector aliases, pixel units and explicit per-control name mappings for other languages. Ambiguous matches stop the example.
- Verify ZIP checksums, executable manifests and isolated MCP startup from an extracted package in Windows CI.

These changes are included in Alpha 2. The existing v0.2.0-alpha.1 download remains unchanged.

## v0.2.0-alpha.1

First public alpha published under @ayzekhdawy: native Rust overlay, 25 MCP tools, creative drawing examples, Windows tests and a portable ZIP with checksums. Public demo metadata and private builder paths were removed.

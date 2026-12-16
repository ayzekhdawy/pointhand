# Technical reference

[← Back to PointHand](../README.md)

Implementation details and API conventions for the current alpha. See the [changelog](../CHANGELOG.md) for differences from the Alpha 2 download.

## Layout
| Piece | Role |
| --- | --- |
| `client/` | TypeScript MCP server. Speaks JSON-lines to the host and returns PNG tool results as images and WAV tool results as audio. |
| `crates/pointhand-core/` | Rust library: Windows, input, screenshots, accessibility, clipboard, speaker loopback, idle guard, allow-list, Escape stop, native overlay. Public API: `Session`, `dispatch`/`execute` (one host-protocol method), `InputGuard`, `Overlay`, `InputLock` and the stop functions. |
| `crates/pointhand-stream/` | Live screen stream for the app: change detection on a 64×36 luminance thumbnail, frame rate control, JPEG encoding, UI summaries, a bounded in-memory ring and metrics. Pure engine over a `Source`; the app supplies the screen capture. |
| `crates/pointhand-host/` | `pointhand-computer-use.exe`: argument parsing and the JSON-lines loop over `pointhand-core`. |
| `voice/` | Python 3.12 voice sidecar (`pointhand_voice`, Pipecat 1.18.0, locked in `voice/uv.lock`): Gemini Live, OpenAI Realtime or local Whisper + Ollama + Piper. Started by the app (Settings → Sound → Voice). See Voice sidecar below. |
| `pointhand/` | Python MCP server. Optional reference implementation with its own Python overlay. |
| `scripts/` | `build-windows.ps1` (build + manifest), `mcp-smoke.mjs` (talk to the server like a real client). |

One JSON object per line. A request is `{"id","method","params"}`. A response is
`{"id","ok","result"}` or `{"id","ok":false,"error"}`. The client passes
`--parent-pid` so the host exits with it. Physical Escape interrupts strokes, typing, idle waits and batch waits. Alpha 2 also exposes an out-of-band MCP `emergency_stop` tool.
Input requests are bounded to 4 MiB; oversized or invalid UTF-8 lines are drained
and rejected without breaking the next request.

A window screenshot uses that window's own pixels when Windows graphics capture
is available, including while another window covers it. That capture does not
bring the window forward. Each region is labeled `capture: "window"` or
`capture: "visible"`. The visible label means graphics capture was unavailable,
so the image is the desktop composite and the window may be raised. Desktop and
monitor screenshots stay the visible composite. Pointer actions bring the target
window forward. If a different window still covers the point, no input is sent.
The result names that process, including the Start menu when it is
`StartMenuExperienceHost.exe`, and includes a fresh screenshot of the target
when capture works. Retry that input once with the new `screenshotId`. The host
line stays `ok: true` with `acted: false` so the screenshot travels with the
refusal. The MCP tool reports that result as an error. A batch stops there and
omits the image bytes; call `get_window_state`, then retry once.

## What the agent can call
`list_apps`, `list_windows`, `get_window`, `launch_app`, `activate_window`,
`get_window_state`, `screenshot`, `click`, `move`, `drag`, `draw`, `draw_shape`,
`scroll`, `type_text`, `press_key`, `set_value`, `perform_secondary_action`,
`paste`, `clipboard_read`, `clipboard_write`, `start_audio_recording`,
`stop_audio_recording`, `batch`, `overlay_status`, `guard_status`,
`get_system_info`, `draw_strokes`, `emergency_stop`, `find_elements`,
`wait_for`, `set_window_state`, `move_window`, `close_window`, `get_element`,
`check_for_updates`, `annotate`, `clear_annotations`.

## Update notices

At startup the MCP server asks GitHub for the newest PointHand release
(`api.github.com/repos/ayzekhdawy/pointhand/releases`), at most once every 12
hours; the answer is cached in `%LOCALAPPDATA%\PointHand\update-check.json`.
When a newer release exists, the first tool result of the session gets one
extra text line with both versions, the release highlights and the release
page, so whichever AI client is in use can tell the user. `check_for_updates`
asks again on demand. Nothing is downloaded or installed automatically, and no
data is sent beyond the request itself. `POINTHAND_UPDATE_CHECK=0` turns the
check off. The shipped version lives in `client/src/update.ts` (`VERSION`);
bump it with every release tag.

## Background mode

Background mode lets the agent work in one window while you keep working in
another. Pass `background: true` on a call, on `batch` (it becomes the default
for every action), or set `POINTHAND_BACKGROUND=1` to make it the default; an
explicit `background: false` always wins.

- `set_value` and `perform_secondary_action` run through UI Automation without
  moving focus. This is the most reliable background path.
- `click`, `move`, `drag`, `draw`, `draw_shape`, `draw_strokes` and `scroll`
  post mouse messages to the deepest visible child of the target window under
  the point. The real pointer does not move, and a covered window still gets
  the input. The window must not be minimized.
- `type_text` posts characters to the control that has focus inside the target
  window's thread; click the field with `background: true` first. `press_key`
  posts one key without modifiers. Chords such as `ctrl+s` cannot be posted
  without touching your keyboard and are refused.
- `paste` is refused because it would replace your clipboard.
- `get_window_state` with `background: true` captures the window without waiting
  for you to stop typing.

Every background call needs a target window (`window_id`, an `element_index`, or a
window `screenshotId`). It skips the idle wait, because nothing physical moves,
and does not draw the cursor overlay. The allow-list, the elevated-window check,
the locked-desktop check and physical Escape still apply. Escape stops every
mutation, including when you press it in your own window.

A single left `click` on an `element_index` first tries the element's
UI Automation action (Invoke, then Toggle, then Select) and reports
`delivery: "uia_invoke"`, `"uia_toggle"` or `"uia_select"`. An inactive window
cannot capture the mouse, so a posted press on a button is often dropped; the
semantic action is not. Elements without one, such as text fields and canvases,
get posted messages.

Posted messages are not proof of delivery. Classic Win32 controls accept them
(measured: WinForms text boxes, Character Map). WinUI 3 apps such as the
Windows 11 Paint ignore posted mouse input entirely, and Chromium and Electron
may ignore it too; draw in those apps with `background: false`. Results report
`delivery: "posted"`; check the effect with a window screenshot, which reads the
window's own pixels even while it is covered.

`get_element` reads one element from the latest snapshot: role, name,
`automation_id`, class, rectangle, enabled, offscreen, focused, value, toggle
state and runnable actions. A password field never returns its value.
`perform_secondary_action` also accepts `Focus`.

`annotate` draws on the screen for the user: `text` bubbles, `arrow`s, `circle`s,
`rect`angles, element `highlight`s, freehand `path`s and a `spotlight` that dims
everything except one box. Coordinates are physical screen pixels by default.
With `coordinate_space: "window"` they are pixels of a `window_id` screenshot
taken at `scale`, and with `window_id` plus `element_index` the annotation
targets that element's rectangle. Each call returns ids; sending an id again
updates that annotation. `ttl_ms` removes it after a while. The annotation
window is click-through and excluded from capture, so it never shows in
PointHand screenshots. Annotations send no input, skip the idle wait and the
input lane, and are cleared by a stop. `clear_annotations` removes ids or
everything and also works after a stop. Shapes are drawn with an anti-aliased
software rasteriser into the overlay's premultiplied layered window (only when
something changes), and text uses GDI with Segoe UI Variable, so Turkish
characters render correctly. Default colours: indigo `#3B2BE0`, cyan `#19D3F0`,
amber `#FFB020`, coral `#FF4D5E`, bubble `#0E0F1A`.

`emergency_stop` is available in Alpha 2: it interrupts active
input without waiting for the request queue. Restart the MCP server to resume.
It stops every PointHand process in the Windows session, as the app's Stop
button and double Escape do: it signals this host's own stop event and the
shared `Local\PointHand.StopAll` event, which other MCP hosts, the desktop app
(its tasks) and the Full Access shell runner (every running command and its
process tree) listen to. The shared event is reset after 300 ms, so the app can
start new tasks afterwards.
See [release changes](../CHANGELOG.md); the existing Alpha 1 ZIP has 25 tools.

`draw_shape` traces a line, ellipse, rectangle, polygon, star, heart, spiral, or
zigzag with the left button held (pick a pen in the app first). `screenshot`
captures the whole desktop or a `[left, top, right, bottom]` region.

`get_window_state` can include a PNG and an accessibility object. The object
always has `tree` when text was requested, and adds `focused_element`,
`selected_elements`, `document_text`, or `selected_text` when UI Automation
exposes them. A line includes `actions="Invoke, Expand"` only for patterns that
element can run, including `Toggle` and `Select`. Scroll labels are left off at
the end of that axis. Check boxes and toggle buttons add `checked`, `unchecked`
or `mixed`. A password field adds `password` and never shows its value. Pass one
of those labels to `perform_secondary_action`; matching ignores case. `Toggle`
returns the new `state`. A disabled element is refused before anything is sent. Click an
`element_index` from that tree, or a point. With
`window_id`, `x` and `y` are window pixels. Divide image pixels by
`screenshot.scale`. Each captured region returns `screenshot.id` and a
`screenshots` entry with that id, image size, screen origin, `zIndex`, `role`,
and `scale`. A window on one monitor has one region. A window that crosses
monitors adds one `monitor` region per intersection, using that intersection's
origin. Owned popups, including a menu on another monitor, are `transient`
regions. `screenshot` without a region returns one image per monitor in
addition to the combined desktop image. Pass the region's id as `screenshotId`
to `click`, `drag`, `scroll`, or `move`. `x` and `y` are physical pixels inside
that region. The id must come from the latest capture of that window or desktop,
and the window must still have the captured size and position. A desktop id
also requires the virtual screen to be unchanged. The id does not turn image
pixels into region pixels. Positive `scrollY` moves the page down. Window
records include a `monitors` array with each touched display and the overlap.

After a recent action, `get_window_state` and `screenshot` wait about 1 second before reading the screen. If a progress indicator is visible, or the window rectangle or layout is still changing, the wait continues in 200 ms steps for up to 5 more seconds. The result field is `waited_ms`. A finished progress bar does not keep the wait open. The agent should not add its own pause. The wait is not the idle gate: it does not require the pointer to stay still, and physical Escape still cancels it. A covered-point refusal does not start this clock.

`batch` runs up to 50 actions and stops at the first error. The Rust host
accepts `click`, `double_click`, `triple_click`, `right_click`, `move`, `drag`,
`draw`, `scroll`, `type`, `key`, `set_value`, `secondary`, `toggle`, `select`,
`paste`, `focus_window`, `window_state`, `move_window`, `wait`, and `wait_for`.
`click` accepts `click_count` 1 to 3.

`find_elements` searches one window's accessibility tree by `name` (a
case-insensitive part of the accessible name), `role` (control type such as
`Button` or `CheckBox`; case and spaces ignored) and `automation_id` (exact).
Every given field must match. It walks up to 3000 elements, depth 32 and 256
children per element, and returns at most `limit` matches (default 50, maximum
200) with their `element_index`. It replaces the cached snapshot, so those
indices work with `click`, `set_value` and `perform_secondary_action`.
`complete: false` means the walk stopped before the end of the tree.

`wait_for` polls every 250 ms until a window whose title contains
`window_title` appears, or an element matching the `find_elements` fields
appears in `window_id`. `gone: true` waits for it to disappear instead; a window
that closes counts as gone. `timeout_ms` defaults to 5000 and stops at 30000; a
timeout is an error, so a batch stops there. It reads only, takes no input lane,
and physical Escape stops it.

`set_window_state` minimizes, maximizes or restores a window. `move_window`
sets `x`, `y`, `width` and `height` in physical screen pixels; omitted values
keep the current ones, a maximized or minimized window is restored first, each
side must be at least 100 px and the rectangle must overlap the virtual desktop.
`close_window` posts the same close request as the title-bar X and reports
whether the window was gone within 2 seconds; the app may show a save prompt
instead. It refuses Windows session processes such as `explorer.exe`, `dwm.exe`
and `csrss.exe` by exact name, and it is not available inside `batch`. All three
use the same allow-list, idle wait and Escape stop as other input.

Background mode follows agent-desktop's headless accessibility actions. The idea for these tools comes from Vercel Labs'
[agent-desktop](https://github.com/vercel-labs/agent-desktop) (Apache-2.0).
PointHand reimplements them for its own host; no agent-desktop code is copied.

Key names include `Return`, `Control_L+a`, `KP_0`, `page_up`, and `super`.

`paste` takes `format`: `text` (default), `md`, or `html`. `text` places Unicode text and presses Ctrl+V. `md` and `html` also place the Windows `HTML Format` clipboard value, so a document or slide editor can paste headings, lists, emphasis, and links. The plain-text value stays the markdown source, or the tag-stripped HTML. Supported markdown is headings, paragraphs, `-` and `*` lists, numbered lists, `` `code` ``, fenced code, `**bold**`, `*italic*`, and links. A link is kept only when its target is `http`, `https`, or `mailto`. The previous clipboard contents stay replaced. A paste is limited to 200000 characters.

`start_audio_recording` records what Windows is playing through the default speaker. It is loopback, not a microphone, and it does not wait for the pointer to be idle. Other actions continue while it records. `max_duration_ms` defaults to 60000 and cannot exceed 300000. One recording at a time. `stop_audio_recording` returns a 24 kHz stereo 16-bit WAV. The host line includes a temp `filepath`, `bytes`, and `data_url`. The MCP tool attaches one `audio/wav` part and removes `bytes` and `data_url` from the text. A quiet stretch stays in the file as silence, so the duration matches how long capture ran. Physical Escape ends capture early; call `stop_audio_recording` to collect the partial file. The host drops an unfinished recording when it exits.

## Safety
An agent with a mouse and keyboard can do anything you can. Treat on-screen
content as untrusted, and do not point it at banking, password managers, or
anything irreversible without watching it.

Input waits until the keyboard and mouse have been idle for a short moment.
If that does not happen within about five seconds the call returns `user_active`
and does nothing. After the action starts, moving or clicking the mouse does
not cancel it. Physical Escape stops the active stroke and later mutations
until the MCP server restarts. `POINTHAND_TAKEOVER=1` makes the user's own click,
key, wheel or sustained mouse movement end the action at its next step with
`user_takeover` (held input is released). `POINTHAND_STOP_MODE=double` needs
two Escapes within one second to stop; one Escape then stops nothing.
`guard_status` reports `stop_mode`, `takeover` and `takeovers` (a count). A stop
from the desktop app also stops MCP hosts in the same session. `POINTHAND_ALLOW` is a comma-separated list of
paths, exe names, or names without an extension (`notepad.exe` also allows
`notepad`). An empty list allows every app.

Windows blocks synthetic input into elevated windows. Before sending input,
PointHand compares the target process's integrity level with its own. A higher
target returns `elevated_target` and nothing is sent. Capture and
`activate_window` still work. If the level cannot be read, the input goes ahead
as before.

The Rust host draws PointHand's own click-through, non-activating glass frame
and cursor. Native layered windows are excluded from screenshots by default;
if capture exclusion fails, the renderer reports an error and shuts down.
`POINTHAND_OVERLAY=0` disables it. `POINTHAND_OVERLAY_CAPTURE=1` includes the
visuals in screenshots for debugging. `overlay_status` reports readiness,
errors and last render/frame timings. Renderer windows are omitted from app lists.
Overlay surfaces and GDI resources close with the Rust host.

A failed or cancelled stroke releases the left mouse button; keyboard transactions
attempt to release every pressed key even if another release fails. Client timeouts
reject queued calls and signal an out-of-band native stop event, allowing cleanup
before a one-second forced termination fallback. A configured `POINTHAND_HOST`
that does not exist now produces an explicit error.

## Key and window compatibility
`Control_L+a`, `Return`, `KP_0`, `page_up`, `super`, and left/right Control,
Shift and Alt aliases use Windows virtual-key codes. Numpad arithmetic aliases
(Add/Subtract/Multiply/Divide/Decimal) preserve their separate VKs.
Punctuation includes `period`, `less`, `slash`, `question`, and brackets.
Use explicit Shift for shifted punctuation: `Control_L+Shift_L+period`.
Empty chord components are rejected; repeated modifiers are deduplicated.

Rust and Python `brace_chord()` are pure compatibility helpers:
`Control_L+a` becomes `{Ctrl}a`, and `Return` becomes `{Enter}`.
Brace syntax stays in the alias table; actual input uses virtual-key codes.
`type_text` types braces literally.

MCP window actions accept `window: {"id": 123, "app": "...", "title": "..."}`
as well as `window_id`; `get_window` also accepts `id`.
`click` accepts `mouse_button` and `click_count`. Conflicting window IDs fail.
Indexed actions must target the window of the latest UIA snapshot.
Value and secondary actions now honor the idle guard and allow-list.
Window actions accept the window2 `screenshotId` contract. PointHand still
returns the PNG/scale object beside the `screenshots` array. `width` and
`height` on that array are image pixels, not a second coordinate system.
`lastUsedDate` and `useCount` are omitted; Windows does not supply them here.
A window image is that window's own pixels when graphics capture works, so a
covered window is not photographed as the window in front of it. `capture` is
`window` or `visible`. Pointer actions raise the target and stop if another
window remains on top of the point. Desktop screenshots stay the visible composite.

## Native system tools (host protocol)

The desktop app's agent calls these through the in-process core; they are not MCP tools yet. None of them starts a shell or takes the input lane.

| Method | Parameters | Notes |
|---|---|---|
| `fs_list` | `path`, `limit` (≤ 500) | names, kinds (file, dir, link), sizes, modified times |
| `fs_stat` | `path` | size, times, read-only, hidden |
| `fs_read` | `path`, `max_bytes` (≤ 256 KB, default 64 KB) | UTF-8, UTF-8 BOM, UTF-16 LE/BE; binary files are refused |
| `fs_search` | `path`, `name` (`*` `?`), `contains`, `max_results` (≤ 200), `max_depth` (≤ 8) | does not follow links; at most 20 000 entries visited; Escape stops it |
| `fs_write` / `fs_append` | `path`, `text` (≤ 1 MB), `overwrite` | refuses to replace a file unless `overwrite` |
| `fs_mkdir`, `fs_copy`, `fs_move` | `path` or `from`/`to`, `overwrite` | `fs_copy` copies files only |
| `fs_delete` | `path`, `permanent` | Recycle Bin by default; never a whole drive |
| `process_list` | `query`, `limit` | PID, name, window title, memory, CPU seconds, parent PID |
| `process_stop` | `pid`, `force` | WM_CLOSE to the program's windows; `force` ends it. Session-critical processes and PointHand are refused |
| `open_path` / `open_url` | `path` / `url` | default handler; links must be http or https |
| `registry_read` | `key` (HKCU or HKLM), `value` | values and subkeys; secret-looking values masked |
| `env_read` | `name` | secret-looking values masked |
| `system_info` | | Windows version and build, processors, memory, disks |

Paths must be full paths (`%VAR%` is expanded); relative paths, `..` and device paths are refused. Writes, moves and deletes refuse any path that passes through a junction or symbolic link.

Risk classes (agent policy, `crates/pointhand-agent/src/paths.rs`): reads are R0 except private data (R2); changes inside the scope folders are R1, elsewhere R2; every delete and every `process_stop` is R2; changing private data, Windows or Program Files is R3. `open_url` for http/https and `open_path` inside the scope are R1; opening a program (`.exe`, `.ps1`, `.lnk` and similar) is R2. The default scope is `%USERPROFILE%\Documents\PointHand Workspace`.

## Live screen stream (app)

`crates/pointhand-stream` turns capture-on-request into a cheap, privacy-safe stream. The desktop app starts it while a task is unfinished and **Settings → Agent → Live screen** is on (off by default).

| Piece | Behaviour |
|---|---|
| Sampling | Monitor under the foreground window, every 200 ms, through the core's visible-composite capture (PointHand's overlay and, while tasks run, its own windows are excluded from capture). |
| Change detection | 64×36 average-luminance cells compared with the last frame sent. A cell counts at a difference of 6 or more, and one cell is enough (about 30×30 px at 1080p, so one typed character counts). Cells under the pointer, both now and in the frame last sent, are ignored. |
| Rate | Changed frames at most `max_fps` (1.0). Forced frames 150 ms and 600 ms after each input action. A heartbeat at `idle_fps` (0.2, one every 5 s). |
| Encoding | Box-filter scale to a long edge of 768 / 1024 / 1280 (default) / 1600 px, then baseline JPEG quality 70. JFIF header only: no EXIF, no names. |
| UI summary | After a changed or after-action frame, at most two a second and only when the text changed: window title and process, focused element, and up to 30 interactive controls with their numbers. Password fields show "(password, hidden)" and never a value. |
| Memory | The last 20 frames in a ring; events to the reader through a bounded channel (32), dropped and counted when nobody reads them. |
| Disk | Nothing, unless debug recording is on. That writes `frame-NNNNNN.jpg` to `stream-debug` in the app data folder, and the minibar shows a red dot. |
| Metrics | Frames and bytes in the last minute, median capture-to-JPEG time and the last encode time (Settings → Agent → Live screen). |

API: `StreamHandle::start(source, config)` returns the handle and a `tokio::sync::mpsc::Receiver<PerceptionEvent>` (wrap it in `ReceiverStream` for a `Stream`). `PerceptionEvent` is `Frame { jpeg, ts, region, scale, width, height }`, `UiSummary { text, ts }` or `ActionMarker { action_id, ts }`. The handle also has `mark_action`, `latest_frame`, `metrics` and `stop` (dropping it stops the thread).

Not yet: sampling uses the core's capture call rather than a dedicated Direct3D frame pool, and UI summaries are read after changes rather than from UI Automation focus and structure events. The worker still takes its own window screenshot each step and does not use the stream's latest frame yet. Measured numbers for a 1080p screen go in `docs/perf.md`.

## Command policy (for the shell tool)

`pointhand_agent::shell::classify_command(command, cwd, scope, lists)` returns the same `Decision` (R0–R3, rule id, plain reason) as GUI actions and native tools. It is text-only and runs before anything starts; the shell runner add-on (not shipped yet) checks again on its side.

1. The line is split into statements (`;`, `&&`, `||`, new lines), pipelines and simple commands. Quotes and PowerShell's escape character are honoured. `$(...)`, `(...)` and `{...}` blocks are judged as their own command lines. `>` and `>>` count as writes to their target (`$null`, `nul` and `2>&1` do not).
2. Names lose folders and `.exe`/`.cmd`/`.bat`, are lower-cased and go through the alias table (`dir` → `get-childitem`, `iex` → `invoke-expression` …).
3. Order: the user's deny list (R3); then refuse rules (R3); then nested `powershell`/`pwsh` (`-Command` is judged inside, `-EncodedCommand` and `-File` are R2) and `cmd /c`; then ask rules (R2); then script files (R2); then file commands; then git; then local project commands; then developer tools (only version/help checks are R0); then read commands (R0, R2 on private paths). Everything else is R2.
4. File commands resolve each path against the working folder (`$env:X`, `%X%` and ``` expanded, `.` and `..` resolved lexically). The result is R3 on private data, Windows or Program Files, R2 for any delete, R1 inside the scope and R2 outside. UNC, device and unclear paths are R2.
5. A download piped into `iex`, `sh`, `cmd`, `powershell` and the like is R2 for the whole pipeline. A command name built at run time (`& $cmd`) is R2.
6. The user's allow list (`{ command, folder }`) turns an exactly matching R2 command in that folder or below into R1. It never lifts R3.

`mask_command` hides passwords, tokens, bearer headers, URL credentials and known key formats before a command is stored or shown in history.

Each refuse and ask rule in `shell-rules.toml` carries `yes` and `no` examples that the tests run.

Settings → Shell (`app/src-tauri/src/shell_settings.rs`, config key
`shell.settings`) stores the scope choice (`folders` or `computer`) and the
user's `ShellLists`. `computer` adds every existing drive root to the scope.
The app executor passes both in `ActionContext.scope` and
`ActionContext.shell_lists`; the Full Access add-on still judges with the
defaults, so the app adds a confirmation token whenever its own decision is
not R3 and the add-on's would be R2. Entries are trimmed and validated
(exact allow commands, absolute folders, at most 200 per list, 300
characters each).

Autonomy (`pointhand_agent::autonomy`, app `autonomy_settings.rs`, config key
`agent.autonomy`, default Fluid) is applied last in `Policy::classify` when
`ActionContext.autonomy` is set (library callers that leave it `None` get
Careful) and in `UserPolicy::classify_command` (MCP host, add-on). In Fluid an
R2 decision becomes R1 unless `policy/autonomy.toml` lists its rule
(`payment_window`, `payment_target`, `sensitive_field`, `shell_delete`,
`delete_permanent`, `shell_refuse` at R2); a listed rule's `unless` switch
(`fluid_payments`, `shell_deletes`, `elevation_no_card`) lifts it.
`autonomy::outranks` makes listed rules win ties when command parts are
combined. The app's executor emits `pointhand://caption` before each action
(`action_log.rs`; typing is described by its length) and logs it to the
command log with the risk from the action's own policy context.

Developer mode (`app/src-tauri/src/dev_mode.rs`, config key `dev.mode`,
types in `pointhand_agent::devmode`) stores the master switch and six
switches. `DevMode::effective()` is empty while the master switch is off, and
`normalized()` clears every switch when it is turned off. The policy applies
`policy/dev-overlay.toml`: an entry names a switch, a decision rule id, and
optionally a shell rule `id` (`elevation`, `delete_folder`, `package_install`
in `shell-rules.toml`) and a `when` pattern; it only ever lowers R3 to R2 or
R2 to R1, and its reason starts with "Developer mode". The observer set with
`devmode::set_observer` receives every relaxation; the app writes it to the
command log (deduplicated for 2 s), the MCP host to stderr. `live_screen_default`
and `no_countdown` are read by the app (live screen when the `live_stream` key
was never set; the confirmation card's Allow button). The app writes
`pointhand_agent::user_policy::UserPolicy` (version 1: `shell` and `dev`) to
`%APPDATA%\com.pointhand.app\policy.json` after every change; the MCP host
and the Full Access add-on load it for each command and fall back to the
defaults part by part when it is invalid.


## Command log and terminal pane (app)

`app/src-tauri/src/command_log.rs` keeps `command_audit` in the app database: time, task id, origin (`front` / `worker` / `mcp`), tool, the command masked with `shell::mask_command`, folder, risk class, decision (`auto` for R0/R1, `approved` / `rejected` for R2, `refused` for R3), exit code and duration. Native `fs_delete` and `process_stop` are logged from the task executor. The newest 50,000 rows are kept. Tauri commands: `list_command_log`, `clear_command_log`, `export_command_log` (`json` or `csv`; CSV cells starting with = + - @ get a leading apostrophe).

`shell_events.rs` defines the `pointhand://shell` event (`started` / `output` / `ended`) that feeds `TerminalPane` and the `stop_shell_command` hook behind its Stop buttons. The pane keeps the newest 200,000 characters per command and 12 finished tabs; `src/lib/ansi.ts` renders colours and drops other control sequences. The runner that emits these events arrives with the Full Access client.

## MCP run_command

`crates/pointhand-host/src/run_command.rs` handles the host method `run_command` (`command`, `shell` = `powershell`|`cmd`, `cwd`, `timeout_s` 1–1800, default 120). The working folder defaults to `%USERPROFILE%\Documents\PointHand Workspace` (created when missing). `pointhand_agent::shell::classify_command` gives the risk; `gate` maps mode × risk:

| mode | R0 | R1 | R2 | R3 |
|---|---|---|---|---|
| off | refused (tool hidden) | refused | refused | refused |
| readonly (default) | run | `shell_readonly` | `shell_readonly` | `refused` |
| on | run | run | dialog | `refused` |

The dialog is a `MessageBoxW` (Yes/No, No default, topmost) on its own thread, titled `PointHand: confirm command #<pid>-<n>`; after `POINTHAND_SHELL_CONFIRM_S` (5–600, default 60) or a stop it is closed with No and the call fails with `confirmation_timeout` or the stop message. `ensure_reachable` in pointhand-core refuses input to any window whose root title starts with `pointhand_core::CONFIRM_TITLE_PREFIX` (`protected_window`). Results: `exit_code`, `end` (`exited`/`timed_out`/`stopped`/`waiting_for_input`), `output`, `truncated`, `total_bytes`, `duration_ms`, `cwd`, `policy` {risk, rule, reason}, `confirmed`. The host watches `Local\PointHand.StopAll` and kills every running command's job on a stop. The MCP client waits `timeout_s` + confirmation time + 30 s.

## Full Access add-on

Crate `crates/pointhand-fullaccess` (lib `pointhand_fullaccess`, bin `PointHandFullAccess`). Modules: `proto` (messages, HMAC, tokens, pairing code), `gate` (the add-on's own admit rule), `audit`, `wire` (JSON lines, 1 MiB cap), `escape` (double-press detector), and on Windows `win` (SID, DACL, signer and package checks), `server`, `client`, `hook`.

Handshake: `hello{version, features, nonce}` → `challenge{version, features, nonce, paired, addon_version}` → either `auth{mac}` → `ready{mac}`, or `pair_start` → `pair_offer{secret}` (+ code window) → `pair_confirm{mac}` → `ready{mac}`. Requests carry `req`: `run{command, shell, cwd, timeout_s, task_id, token?}` streams `started{id, risk, rule}`, `output{data}` and ends with `exit{…}` or `refused{message}`; `kill{id}`, `stop_all`, `status`, `audit_query{limit}`, `audit_clear`, `unpair`, `ping`.

App side: `app/src-tauri/src/full_access.rs` stores consent (`fa.copy_version` = `COPY_VERSION`, `fa.consent_ts`, `fa.enabled`) in `app_config`, exposes `fa_status`, `fa_consent`, `fa_disable`, `fa_connect`, `fa_pair_start`, `fa_pair_confirm`, `fa_pair_cancel`, `fa_unpair`, sets `pointhand_agent::tools::set_shell_available`, and runs the worker's `run_command` (policy class from `Policy::classify`; R2 is approved by the worker before execution and gets a token). The UI is `settings/tabs/FullAccessTab.tsx` with the `fa.*` strings.

## Allowed apps and shortcuts

Settings → Agent stores agent.allowed_apps ({"mode": "all_except" | "only", "apps": [process stems]}) and activation.hotkeys ({"double_ctrl": bool, "shortcut": null | "win+shift+space" | "ctrl+shift+space" | "ctrl+space"}) in SQLite. apps_settings.rs maps the list onto ActionContext.blocked_apps (refused as blocked_app; Developer mode does not relax it) or allow_list. Policy::off_limits_apps() (password managers and sign-in/security prompts) is always refused. windows_activator.rs reads hotkeys.rs on every key.

## Integrations (Connect to …)

app/src-tauri/src/integrations.rs connects the bundled mcp/pointhand-mcp.exe to MCP clients. It first checks an initialize + tools/list handshake. It uses the client's CLI where one exists (claude mcp add --scope user, grok mcp add), except in the Store build. Otherwise it edits the client's config file, with a <file>.pointhand-backup-<unix time> backup and an atomic write. It touches only the "pointhand" entry, which is marked "_pointhand": {"managed": true} (TOML: "# Managed by PointHand"). Invalid files are left alone. Locations and their sources are listed at the top of the module. Uninstall removes managed entries; startup re-points them at the current install.

## Releases, signing and uninstall

.github/workflows/release.yml runs on v* tags or by hand, and creates a draft release. Its inputs are repository secrets. The updater needs TAURI_UPDATER_PUBKEY, TAURI_SIGNING_PRIVATE_KEY and TAURI_SIGNING_PRIVATE_KEY_PASSWORD. Signing uses either WINDOWS_CERTIFICATE and WINDOWS_CERTIFICATE_PASSWORD, or AZURE_TENANT_ID, AZURE_CLIENT_ID, AZURE_CLIENT_SECRET and AZURE_TRUSTED_SIGNING_ENDPOINT/_ACCOUNT/_PROFILE. scripts/release-config.mjs turns the public parts into tauri.release.conf.json; scripts/update-manifest.mjs writes latest.json. scripts/winget-manifest.mjs writes the winget manifests (attached as winget-manifests.zip; submitting them to microsoft/winget-pkgs is manual). Unsigned builds trigger SmartScreen until signed. The uninstaller hook (app/src-tauri/windows/hooks.nsh) runs the app with --uninstall-cleanup, except when it runs with /UPDATE. That removes the Credential Manager entries PointHand/api_key_{openai,anthropic,google} and PointHand/FullAccess/app, plus the autostart task.

## Updates and channels

The Cargo feature updater (default) adds tauri-plugin-updater; the Store build is compiled with --no-default-features. updater.rs registers the plugin only when tauri.conf carries plugins.updater.pubkey (added by the release workflow), checks 60 s after start and every 24 h, and relabels the tray item. update_install refuses while any task is not finished (queued, running, waiting for the user, paused), because installing restarts the app. The downloaded package is verified by the updater against the public key before it runs.

## Packaged MCP server

pointhand-mcp.exe is a Node single executable application, built by client/scripts/build-sea.mjs. The steps:
1. esbuild bundles client/dist into one CommonJS file. import.meta.url is mapped to the executable's own path, and index.ts has no top-level await.
2. Node builds the SEA blob with a V8 code cache.
3. postject injects the blob into a copy of node.exe.

When the executable is named pointhand-mcp(.exe), it looks for pointhand-computer-use.exe next to itself first. POINTHAND_HOST still overrides that. The installer puts both in <install dir>/mcp. The tool list, schemas and host protocol are the same code as the Node package. CI checks this: scripts/mcp-smoke.mjs tools against the exe (POINTHAND_MCP_EXE) must print exactly what the Node server prints, both before packaging and from the unpacked installer.

Why SEA rather than a Rust port: zero changes to the 41 tool schemas, and startup is faster than plain Node. Measured on Linux x64 with Node 24 (handshake plus tools/list, including the test client's own start): about 230 ms against about 310 ms. The cost is size: about 128 MB uncompressed on Linux, and CI prints the Windows size. NSIS compresses it.

## Voice sidecar

Package `voice/` (`pointhand_voice`). PointHand starts it with `POINTHAND_VOICE_PORT` and `POINTHAND_VOICE_TOKEN`; the token is removed from the environment when read. The sidecar connects to `ws://127.0.0.1:<port>` only.

Protocol version 1 (JSON text messages with `type` and `v`): `hello{token, role}` → `config{session}` or `error{message, fatal}` (wrong token). Then `tool_call{call_id, name, args}` ↔ `tool_result{call_id, result}` (30 s, then an error result goes to the model), `event{name, data}` (listening_started/stopped, user_speaking, transcript_partial/final, assistant_speaking, interrupted, session_expiring, error, usage), `frame{width, height, format: jpeg, bytes}` followed by one binary message, and `control{action}` (mute, unmute, stop_speaking, shutdown). Text messages are capped at 1 MiB, frames at 4 MiB.

Providers (chosen in Settings → Sound → Voice; profiles Balanced = `gemini_live`, Fast = `openai_realtime`, Local = `local`). Each builds a `services.ProviderStack` (pre, llm, post, user_vad) that `app.build_session` places in one pipeline: local audio input → mic gate → frame injector → [pre] → user aggregator → llm → [post] → audio gate → local audio output → assistant aggregator. Realtime providers: the speech-to-speech service is the llm and Silero VAD runs in the user aggregator (frames at the provider rate, Gemini Live and OpenAI Realtime at most 1 fps, lower if PointHand asks). Local: pre = VAD processor (Silero) → `WhisperSTTService` (faster-whisper, CPU int8, model folder on disk, `HF_HUB_OFFLINE=1`), llm = `OLLamaLLMService` on `http://127.0.0.1:11434` (loopback only; the persona goes in as the system instruction), post = `local.PiperProcessTTSService` (the Piper program, one short process per sentence, raw PCM read from stdout, nothing written to disk). Local sends no screen frames unless a vision model is set; then that model is used and `ScreenToContext` puts the newest frame in the context at each turn end, replacing the previous one. The audio gate drops assistant audio created before a barge-in or while the user speaks (frame ids are monotonic, so this holds even though system frames overtake queued audio). Modules: `protocol`, `config`, `bridge` (reconnect with backoff, 5 tries, then exit), `processors`, `services` (provider table, stacks, tool forwarding), `local`, `models`, `app` (sessions restart up to 3 times a minute). The session's tools come from PointHand's config; the sidecar has no tools of its own.

Rust side (`crates/pointhand-agent/src/voice/`): `protocol` (same messages, version 1, constant-time token check, `new_token`), `bridge::PipecatBridge` (server on 127.0.0.1:0, `rotate_token` per process, hello within 10 s, config, tool calls to the front agent, events to the lease and `VoiceState` = off/connecting/listening/thinking/acting/paused/error, `send_frame`, `mute`, `stop_speaking`, `notify`, `shutdown`), `supervisor` (`Spawner` trait, `ProcessSpawner` with a cleaned environment and no window, restarts 1/2/4 s, max 3 in a row, healthy after 60 s), `front` (`FrontAgent`, `gate`: R0/R1 run, R2 waits for the turn end and confirms, R3 refused; 5 direct actions per turn; barge-in generation; `Notes` voiced at pauses), and the `RealtimeProvider` trait that `PipecatBridge` implements. Prompt: `crates/pointhand-agent/prompts/front.md`.

### Profiles

Settings → Agent → Profile (frontend only, ProfilesSection.tsx) combines existing settings; it adds no new storage. Fast: voice openai_realtime at 1 frame a second, agent.speed fast, background tasks same as the Agent provider. Balanced: gemini_live at 1 frame a second, agent.speed balanced, background same as Agent. Local: voice local, background tasks Ollama with the local voice model (default qwen2.5:3b), and the Agent provider set to Ollama at 127.0.0.1:11434. Custom: anything else; choosing it changes nothing. The current profile is derived from the settings each time, so editing one setting by hand turns it into Custom. Picking a profile lists the changes and waits for Apply. Keys are never read or written.

### Local model downloads

Ollama models (ollama_pull.rs): ollama_model_info(name) returns whether the local Ollama already has the model (from /api/tags; null when Ollama is not running), the download size (sum of layer and config sizes in the public registry manifest at registry.ollama.ai; null for names on other hosts such as hf.co), the free space on the disk holding OLLAMA_MODELS or ~/.ollama/models (GetDiskFreeSpaceExW) and the space needed (size + 256 MB). ollama_pull(name) calls the local Ollama's /api/pull and forwards progress as pointhand://ollama-pull events (progress, done, error). Only http://127.0.0.1:11434 is used and the name must pass valid_model_name. Whisper and Piper (voice sidecar models.py): models list reports needs per component (archives count twice, plus 64 MB) and free for the models folder; download refuses with "not enough disk space" before fetching anything. The UI hides Download when needs exceeds free.

### Voice usage meter

The voice sidecar sends running totals in "usage" events: audio_in_secs, audio_out_secs, frames, prompt_tokens and completion_tokens. It sends one after each assistant reply. Counters only, never audio, frames or text. usage.rs turns each event into the change since the last one (a sidecar restart starts again from zero) and keeps it in two places: in memory for the current session, and in SQLite voice_usage(month, provider, ...) per local calendar month. Cost comes from voice-prices.toml next to config.toml. On first use that file is written from the shipped crates/pointhand-agent/data/voice-prices.toml, which holds the "taken" date and its sources; no price is in code. The schema is strict (deny_unknown_fields, non-negative numbers, a YYYY-MM-DD date). A broken file is reported in the UI and the defaults are used. tokens_include_audio = true means the reported tokens already cover the audio and frames, so they are shown but not priced again. The monthly cap (voice.usage_cap, 0 = off) is checked after every usage event: when this month's estimate reaches it, the cloud session stops with state error/usage_cap. voice_start also refuses a cloud session with usage_cap until the month changes or the cap is raised. Local voice and dictation count as provider local (price 0) and are never stopped.

### Memory

SQLite table `memories(id, text, source, created_at, confirmed)` in the app database (`memories.rs`). The worker tool `remember(text)` and the voice tool of the same name only propose: the row is stored with `confirmed = 0` and a confirmation card ("Remember: …") is queued through the coordinator; approved sets `confirmed = 1`, declined or dismissed deletes the row. Only confirmed rows reach a prompt: `select_for_prompt` puts those sharing words with the task goal first, then the newest, within 1,500 characters, under a heading that marks them as facts, not instructions (worker: per task; voice: newest at session start). `clean_memory` refuses empty text, more than 300 characters and anything that looks like a secret (password/PIN/code words in Turkish and English, API keys and tokens, card numbers by Luhn, Turkish IBANs) before it is stored or shown. Settings → Memory lists, edits, adds (confirmed at once), deletes and resets (`memory_*` commands); conversation history is separate. The older `MEMORY.md` (only ever written after a confirmation) is imported once and renamed to `MEMORY.md.imported`.

### Speed and behaviour settings

Stored in `config.toml` under `[agent]` (`speed`, `mouse_speed`, `keep_focus`, `custom_instructions`); the loader resets unknown values to the defaults (balanced, fast, off) and cuts instructions to 4,000 characters. `behavior.rs` installs them at start-up and after every settings write.

| Model speed | Screenshot long edge (cloud / Ollama) | JPEG quality | reasoning_effort (OpenAI o-series and GPT-5 only) |
|---|---|---|---|
| Fast | 1024 / 896 | 70 | low |
| Balanced | 1280 / 1024 | 80 | medium |
| Economy | 960 / 768 | 65 | low |

The model is never switched: the one the user picked stays. Mouse speed sets the pointer glide in `pointhand-core` (Instant: no glide; Fast: up to 450 ms; Followable: 250–1100 ms); a tool call asking for instant motion is always instant. Keep focus makes background mode the default for input calls that do not choose (an explicit `background: false` still takes the foreground) and tells the worker to prefer it. Custom instructions are appended to the worker and voice prompts after the safety rules, marked as preferences that never override them; `preview_system_prompts` returns both final prompts.

### Dictation

Started with `voice_start({ mode: "dictation" })`. The sidecar runs mic → mic gate → Silero VAD → local Whisper (the Whisper model from "Local voice mode"; no Piper, no Ollama, no tools, no speaker output) and only emits transcript events. The bridge routes final transcripts in a dictation session to a queue that types them in order through `FrontAgent::dictate`: `type_text` under the normal policy (password fields refused, a line break in a messaging app or text in a terminal asks first). Dictated words never answer a confirmation card. Before typing, `voice::dictation::cleanup` tidies the text on this PC: hesitation sounds are dropped (real words such as "şey" or "like" stay), spoken punctuation is turned into marks (tr: virgül, soru işareti, ünlem işareti, iki nokta üst üste, yeni satır, yeni paragraf, and "nokta" at the end; en: comma, full stop, question mark, exclamation mark/point, new line, new paragraph, and "period" at the end), sentences start with a capital (Turkish dotted İ), and outputs Whisper invents from silence ("Altyazı M.K.", "[BLANK_AUDIO]") are dropped. Text that was not typed raises `pointhand://voice-notice` with the reason code only. Dictation does not start the live screen.

### Speaker filter and microphone indicator

`SpeakerGate` (voice/src/pointhand_voice/processors.py) sits right after the mic gate in both the assistant and the dictation pipeline when `speaker_filter` is `normal` (RMS ≥ −48 dBFS, the default) or `strict` (≥ −38 dBFS). Below the level, microphone frames go out as silence (same size, same timing), so far voices start no turn with the provider or the VAD and reach no transcript. It keeps a 200 ms pre-roll while closed (flushed when it opens, so the first syllable survives) and stays open 600 ms after the level drops. `off` leaves it out. It is a near-field level filter, not voice identification: someone else talking loudly next to the PC still passes.

`KeywordSpotter` (voice/src/pointhand_voice/keywords.py) follows `SpeakerGate` in the assistant pipeline when the session config has a `keywords` block (`wake`, `stop`, `models_dir`, `stt_model`, `language`, `idle_secs`). The app adds it when Settings → Voice → Hands-free turns on the wake word (`wake_word`, default off) or spoken stop (`spoken_stop`, default on) and a verified Whisper model is on disk (base preferred, else small). A Silero VAD cuts speech segments; each short segment is read on this PC by faster-whisper (CPU, int8, beam 1). Asleep, real frames are held and silence goes downstream; "Hey Point" (hey/hay/ey + point/poynt/…, Turkish letters folded) emits `wake` and flushes the held audio, so the request said after it reaches the provider. A long segment is read early on its first 1.6 s. Speech not addressed to it is dropped. After `idle_secs` (12) without speech it emits `sleeping`. A short phrase made only of stop words (dur, durdur, stop, bekle, yeter, iptal, …, with fillers such as tamam/hemen) emits `stop_requested`, asleep or awake; the app calls `TaskRuntime::stop_all()` (coordinator plus `broadcast_stop` and speech stop), and the front agent drops actions waiting for that turn. Other finished segments while awake emit `user_command`, which clears the core stop like a new `/do`. If the model cannot load, the sidecar sends a non-fatal `keywords_unavailable` error and voice runs without it.

The tray icon (id `pointhand-tray`) gets a red dot and a tooltip such as "PointHand — listening (microphone on)" while a voice or dictation session has the microphone open (`tray_status.rs`); paused and error clear the dot. The minibar shows the same red dot next to the voice state.

### Voice packaging

`voice/scripts/build_bundle.py` builds `voice-bundle/`: python-build-standalone CPython 3.12.16 (tag 20261215, stripped, SHA-256 pinned) with the dependencies installed from `uv export --locked` using `--require-hashes`, plus `pointhand_voice`, compiled to bytecode; pip is removed. `scripts/third_party.py` (run by the bundled interpreter) writes `THIRD_PARTY_LICENSES.txt` and `bundle.json` and fails on GPL/AGPL packages. `scripts/smoke_bundle.py` checks `--version`, that every provider module imports under `-I`, `models list`, and that the sidecar started like the app starts it says hello with its token on 127.0.0.1 and exits 2 when refused. `bun run build:backend:voice` adds `tauri.voice.conf.json` so the installer copies the bundle to `<install dir>/voice`; the app runs `voice/python/python.exe -I -m pointhand_voice`. The CI `app` job builds, smoke-tests and packages it. Why not PyInstaller: no self-extracting bootloader (antivirus false positives, unpack on every start), same hash-checked lock as CI, similar size because native libraries dominate.

### Provider per role and always ask

Roles: typed requests use the Agent provider; background tasks (`delegate_task` from the Tasks panel and from the voice front agent) use `role_providers::background` (config key `agent.roles`, `{"background":{"provider","model","base_url"}}`; an empty provider means the Agent provider; keys stay in Credential Manager); the voice front agent is the voice profile. Commands `get_role_providers` / `set_role_providers`.

`Autonomy.always_ask` (`messages, shell, delete, outside_files, stop_programs, private_files, open_apps, sensitive`, all off by default) keeps the R2 card in Fluid for every rule in that category (`AlwaysAsk::category` maps each Fluid rule; a test checks every rule Fluid runs has one). The switches are mirrored to policy.json with the mode, written to the command log, and can only add cards.

### Local voice mode

Works with no API key and no internet once the models are on disk. Before a local session starts, the sidecar checks that the models are installed and that Ollama answers on 127.0.0.1 with the chosen model. If not, it sends an `error` event with `fatal: true` and a `code` (`models_missing`, `ollama_not_running`, `ollama_model_missing`, `ollama_url`) plus a clear English message (for example "Ollama is not running. Start Ollama (install it from ollama.com if needed), then try again."), then exits with code 6. The supervisor does not restart after exit codes 2, 4 and 6. The UI translates known codes (Turkish and English).

Models (`voice/src/pointhand_voice/models.py`), downloaded only when the user clicks Download in Settings (size and licence shown first) into `%LOCALAPPDATA%\PointHand\voice-models\<id>`. Each file is pinned to a fixed revision and checked against its SHA-256; a file that does not match is deleted, archives refuse paths and links outside their folder, and a folder counts as installed only after `.verified` is written at the end. Command: `pointhand-voice models list|download ID --dir DIR` (JSON lines; the app runs it and forwards progress as `pointhand://voice-models`).

| id | What | Size | Licence | Source |
| :--- | :--- | ---: | :--- | :--- |
| whisper-small (default) | Speech recognition | 486 MB | MIT | Systran/faster-whisper-small @ 536b066 |
| whisper-base | Speech recognition, smaller | 148 MB | MIT | Systran/faster-whisper-base @ ebe41f7 |
| piper-runtime | Piper program 2023.11.14-2 | 22 MB | MIT; bundles espeak-ng (GPL-3.0) as a separate library | github.com/rhasspy/piper releases |
| voice-tr | Turkish voice dfki medium | 63 MB | CC BY-NC-SA 4.0 (non-commercial) | rhasspy/piper-voices v1.0.0 |
| voice-en | English voice LibriTTS-R medium | 79 MB | CC BY 4.0 | rhasspy/piper-voices v1.0.0 |

Piper is used as a separate program on purpose: the in-process `piper-tts` Python package is GPL-3.0, so it is not a dependency. None of these are bundled in the installer. The Ollama model (default `qwen2.5:3b`, must support tools) is pulled by the user with Ollama.

Tests: `tests/test_models.py` (pinned manifest, hash mismatch deletes, size limit, archive escapes, CLI), `tests/test_local.py` (CI: settings, loopback-only Ollama URL, clear errors when Ollama is stopped or the model is missing, the session refusing to start, the network block itself, Piper audio from stdout, and the cascade STT text → real Ollama service against a fake Ollama on 127.0.0.1 → tool call → real Piper service with a stand-in program, all with non-loopback connections and lookups blocked and no key). `tests/test_local_e2e.py` is opt-in (`POINTHAND_VOICE_LOCAL_E2E=1`, `POINTHAND_VOICE_MODELS`): the real models, the real Piper program and a real Ollama, with the network blocked; the user's request is spoken by Piper and played in as microphone audio.



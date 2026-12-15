# PointHand input behavior

PointHand serves drawing, design and development workflows. Exact endpoints and interruptibility take priority over decorative movement.

`move`, coordinate/element `click`, and `scroll` use a minimum-jerk acceleration curve by default. Travel time depends on distance (up to 450 ms), with approximately 8 ms scheduling intervals. Actual event delivery depends on Windows scheduling and the target application. The final point is exact. This is a predictable motion model, not a claim of indistinguishability from human input.

These tools accept `motion: "instant"` for direct positioning or `motion: "natural"` for the default curve. Drawing and stroke geometry remain unchanged: no random coordinate jitter or wandering is added. Wheel input is paced in single notches, with slower intervals at the ends of a burst. Each axis is limited to 100 notches per call. Instant mode sends the wheel delta together. Drag and typing timing still need further refinement and validation.

A new action waits until the mouse and keyboard have been idle. After it starts, mouse movement and clicks do not cancel it. Escape stops the active action and subsequent mutations. After a recent action, the next `get_window_state` or `screenshot` waits about 1 second, and up to 5 seconds more while a progress indicator is visible or the layout is still changing. That wait is not another idle check. Do not add a separate pause. If the target point stays under a different window after one raise, the pointer action is not sent. The error names the covering process and, when window capture works, attaches a new screenshot of the target. Retry that action once with the new region. Do not click the covering window. The native overlay follows the actual pointer and targets 60 FPS; UI smoothness still needs live testing on the user's display. Multiple monitors, mixed DPI and application-specific input handling require end-to-end checks before declaring the release complete.

## Who is in control

The user is always in charge. PointHand reads the low-level mouse and keyboard hooks (`WH_MOUSE_LL`, `WH_KEYBOARD_LL`) on their own thread and ignores every event Windows marks as injected, so PointHand's own input never counts. It keeps counts and timestamps only: no key text, no coordinates.

| | MCP host (default) | Desktop app |
|---|---|---|
| Stop mode (`POINTHAND_STOP_MODE`) | `single`: one Escape stops every later action until the host restarts | `double`: two Escapes within 1 second stop everything; one Escape only rejects a pending confirmation card |
| Takeover (`POINTHAND_TAKEOVER`) | off: a started action finishes when the mouse moves (`POINTHAND_TAKEOVER=1` turns it on) | on |

**Takeover.** While the agent works, a click, key press, wheel turn, or three mouse moves within 250 ms (a bumped desk does not count) end the current action at its next step with `user_takeover`. Held buttons and keys are released by the same cleanup Escape uses, and actions planned on the old screen are skipped. The app pauses the task, shows an amber "Paused · you have control" label at the top of the screen ("Duraklatıldı · kontrol sende" in Turkish), and continues 1.5 seconds after the user stops, starting with a fresh look at the screen. Settings → Agent → "Continue by itself when I stop using the mouse" turns automatic resume off; then the task waits for Resume.

**Stop.** Double Escape, the Stop all button, the minibar Stop button and the tray menu's "Stop all tasks" cancel every task and queue, drop pending confirmations, release held input and clear annotations. A stop in the app is also sent to every PointHand MCP host in the same Windows session (a shared `Local\PointHand.StopAll` event), and Escape reaches every PointHand process because each one has its own hook. Holding Escape counts as one press.

**Pause.** The minibar's Pause button and the tray's "Pause all tasks" / "Resume all tasks" hold and release every task. Summoning PointHand while tasks run puts keyboard focus on Stop all.

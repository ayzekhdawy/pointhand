# Performance runs

Manual measurements on real Windows machines. Fill in a row per run; keep older rows.

## Live screen stream (P6)

Setup: Settings → Agent → Live screen on, frame size 1280, debug recording off. 1080p monitor at 100% scaling, release build. Start a task and keep it running (or paused) while measuring. Read the numbers from Settings → Agent → Live screen → Performance, and CPU from Task Manager → Details (PointHand process, averaged over 60 s).

Targets:
- screen change → encoded frame ≤ 250 ms median;
- idle CPU < 5 %;
- typing in Notepad produces ≤ 1 frame per second.

| Date | Machine (CPU, GPU, RAM) | Scenario | Frames / min | KB / min | Median capture→JPEG (ms) | Encode (ms) | CPU % | Notes |
|---|---|---|---|---|---|---|---|---|
| | | Idle desktop, 60 s | | | | | | expect ~12 frames (heartbeat) |
| | | Typing in Notepad, 60 s | | | | | | expect ≤ 60 frames |
| | | Scrolling a web page, 60 s | | | | | | |
| | | Opening and closing a dialog 10 times | | | | | | every dialog should appear in a frame |

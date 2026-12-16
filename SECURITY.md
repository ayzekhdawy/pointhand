# Security

PointHand is a local desktop-control service. Run it only for clients you trust and keep it on stdio. It is not a sandbox or a remote authentication service.

Use `POINTHAND_ALLOW` to limit input to selected executables. A full path matches that exact executable path; an executable name matches that name in any directory. For example, a Paint-only creative session can use `POINTHAND_ALLOW=mspaint.exe`. Leaving the variable empty allows other apps.

The native host pauses for physical-input idle before an action starts. By default, mouse movement and clicks do not interrupt an MCP action that has already started, and one physical Escape stops further mutations. With takeover on (always in the desktop app, `POINTHAND_TAKEOVER=1` for MCP) the user's own click, key, wheel or sustained mouse movement ends the action at its next step and releases held input. In double-Escape mode (the app's default, `POINTHAND_STOP_MODE=double` for MCP) two Escapes within one second stop everything and a single Escape only rejects a pending confirmation, which never approves anything. A stop in the app is broadcast to PointHand MCP hosts in the same session. Injected keys are distinguished from physical input. Input monitoring records counts and timestamps, not typed content. Clipboard and screenshot tools can still expose sensitive desktop data to your MCP client; application input permissions do not redact those outputs.

The desktop app's native system tools (files, processes, registry and environment reads) never start a shell. They mask secret-looking values, refuse writes through junctions and links, delete to the Recycle Bin unless told otherwise, never stop session-critical processes, and follow the risk classes in `docs/technical-reference.md`: private data (keys, browser profiles, password managers, PointHand's own settings) and Windows system folders are never changed.

The live screen stream (Settings → Agent → Live screen) is off by default and runs only while a task is unfinished. Frames and UI summaries stay in memory (the last 20 frames) and are never written to disk unless debug recording is on, which shows a red dot on the minibar. Password fields are never described, and JPEGs carry no metadata.

The overlay is excluded from capture by default and does not accept clicks. This is a capture behavior for PointHand's own UI, not protection for other desktop content. Secure-desktop input is refused.

Do not include `.scratch/`, environment files, logs, checkpoints or personal screenshots in public reports. Report suspected vulnerabilities through [GitHub private vulnerability reporting](https://github.com/ayzekhdawy/pointhand/security/advisories/new). Do not disclose reproduction data in public issues before coordinated review.

Alpha 2 exposes `emergency_stop` over MCP. It signals the native event outside the input queue and leaves the host stopped until restart. It also broadcasts the session-wide stop, so the desktop app's tasks, other MCP hosts and running shell commands (with their whole process trees) stop too. Active input also rechecks desktop availability at a target interval of 50 ms and refuses to continue if physical-input monitoring is lost. Scheduling delays and native UIA calls can affect response time; this is not a hard real-time guarantee.

## Shell commands (MCP `run_command`)

Every command is classified by `crates/pointhand-agent/policy/shell-rules.toml` before it runs. `POINTHAND_SHELL=readonly` (default) runs only R0 reads; `on` runs R0/R1 and asks for R2 in a native Windows dialog owned by the host, titled `PointHand: confirm command`; PointHand's own input refuses that window (and its buttons), so the agent cannot approve itself. No answer means no. R3 (elevation, Defender/UAC off, wiping, credential dumping, stopping PointHand) is always refused. Commands run unelevated in a Job Object with a cleaned environment; the whole tree is killed on timeout, Stop, double Escape or `emergency_stop`. A command that waits for input is stopped, never answered. Settings → Shell (scope and allow/deny lists) can only be changed in the Settings window; blocked commands beat allowed ones, and system folders, private data and deletes keep their rules whatever the scope.

## Full Access add-on

- Transport: named pipe `\\.\pipe\PointHand.FullAccess.<SID>` with a protected DACL for the current user only, `PIPE_REJECT_REMOTE_CLIENTS`, created as the first instance (a second server cannot squat the name).
- Peer checks: the add-on gets the client PID (`GetNamedPipeClientProcessId`) and accepts only the PointHand Store package or `PointHand.exe` / `pointhand-app.exe` with a valid Authenticode signature from the same signer as the add-on; the app checks the add-on the same way. Unsigned builds refuse every peer unless `POINTHAND_FULLACCESS_DEV=1` is set on both sides.
- Pairing: 32-byte secret, 6-digit code derived from it and both nonces, confirmed by the user in the app; stored in Credential Manager on each side. Sessions: HMAC-SHA256 challenge-response in both directions; protocol versioned (`hello{version, features}`).
- Commands: the add-on runs its own classifier. R3 is refused even with a token; R2 needs a single-use token (HMAC over SHA-256 of the command, folder, task id, expiry ≤ 60 s and a nonce). Runs use the P5b-2 runner (Job Object, cleaned environment, no elevation, prompts never answered).
- Kill switches: shared stop event, the add-on's own double-Escape hook (physical keys only, nothing recorded), and closing the app connection.
- Log: `%LOCALAPPDATA%\PointHand\FullAccess\audit.jsonl`, secrets masked, local only.

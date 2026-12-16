# AGENTS.md — PointHand

Rules for coding agents (Grok Build, Claude Code, Codex, Cursor) working in this repository.

## What this project is

PointHand is a Windows 10/11 desktop agent. It has two faces:

1. An **MCP server** (`client/`, TypeScript) that drives a native Rust host so external AI clients can see and use the Windows desktop. Its tool names, schemas and the JSON-lines host protocol are a public API: do not break them.
2. A **desktop app** (`app/`, Tauri v2 + React 19) where the user speaks or types a task and PointHand sees the screen live, points, annotates and acts, and the user can take over or stop at any time.
3. A **coordinator** (`crates/pointhand-agent`) that lets a realtime front agent talk with the user while background workers run tasks in parallel, sharing a task board and a memory file. All actions from every agent go through one policy engine.
4. A **voice sidecar** (`voice/`, Python, Pipecat) that handles microphone, turn-taking, barge-in, the realtime model session and speech output. Providers (Gemini Live, OpenAI Realtime, Anthropic, Ollama, faster-whisper, Piper/Kokoro) are settings, not code forks.

## Layout

Today:

| Path | Responsibility |
| :--- | :--- |
| `crates/pointhand-core/` | Input, UI Automation, capture, overlay, guard, audio (library) |
| `crates/pointhand-host/` | `pointhand-computer-use.exe`, JSON-lines protocol for the MCP server |
| `crates/pointhand-agent/` | Agent runtime: tool table (from `tools.json`), step providers, risk policy (`policy/rules.toml`), confirmations, element list, step worker, Credential Manager keys |
| `app/` | Desktop app (Tauri v2 + React 19). Every desktop action and capture goes through `pointhand-core` (`app/src-tauri/src/pointhand_bridge.rs`) |
| `client/` | MCP server (TypeScript) |
| `scripts/` | Build, package and verification scripts; interactive e2e checks (`*-e2e.mjs`) |
| `tests/` | JavaScript (`tests/js`) and Python tests |
| `docs/` | Technical reference, validation notes, roadmap |
| `pointhand/` | Optional Python reference server; do not change unless asked |

Target layout (phase P3 onward, see `docs/roadmap-skydive.md`):

| Path | Responsibility |
| :--- | :--- |
| `crates/pointhand-core/` | Input, UI Automation, capture, overlay, guard, audio (library) |
| `crates/pointhand-host/` | `pointhand-computer-use.exe`, JSON-lines protocol for the MCP server |
| `crates/pointhand-agent/` | Agent runtime: providers, loop, policy engine, memory |
| `crates/pointhand-stream/` | Live screen frames and microphone audio |
| `client/` | MCP server |
| `app/` | Tauri app |
| `crates/pointhand-agent/src/coordinator/` | Task board, worker pool, foreground-input lease, confirmation queue, shared memory |
| `crates/pointhand-agent/src/voice/` | Sidecar supervisor and WebSocket bridge |
| `voice/` | Pipecat voice sidecar (Python 3.12, uv-locked) |
| `crates/pointhand-core/src/system/` | Native system tools: files, processes, app launch, registry read, system info |
| `crates/pointhand-shell-host/` | "PointHand Full Access" add-on (`PointHandFullAccess.exe`): ConPTY shell runner, Job Objects, pipe server, token check, audit log. Never part of the Store package |
| `crates/pointhand-phone/` | Android phones over adb: devices, screenshot, UI tree, tap, swipe, type, keys, apps, Wireless debugging; fake devices for tests (see `docs/phones.md`) |
| `policy/shell-rules.toml`, `policy/sensitive-paths.toml` | Command and path risk rules (with tests) |

When a phase moves code, update this file in the same PR.

## Commands

```powershell
# Rust (Cargo workspace at the repo root)
cargo fmt --all --check
cargo clippy --workspace --release -- -D warnings
cargo test --workspace --release
./scripts/build-windows.ps1            # builds bin/windows/x64/pointhand-computer-use.exe + manifest.json
node --test scripts/host-regression.mjs # real binary, no input sent

# MCP server
npm ci --prefix client
npm test --prefix client
node --test tests/js/*.test.mjs
node scripts/mcp-smoke.mjs             # lists the MCP tools over stdio

# Licensing
node scripts/check-spdx.mjs            # add --fix to insert missing headers

# Python reference server (optional)
python -m pip install -e ".[test]"
python -m pytest -q tests/test_image_stroke_plan.py

# Package
./scripts/package-windows.ps1; ./scripts/verify-package.ps1
```

The desktop app (`app/`) adds: `cd app; bun install; bun run lint; bun run typecheck; bun run test; bun run build:all`.

The Rust crates, build and package steps run on Windows only; `check-spdx.mjs`, `tests/js` and the client tests also run elsewhere. If your machine is not Windows, run what you can (formatting, TypeScript tests, `cargo clippy --workspace --target x86_64-pc-windows-msvc -- -D warnings`, pure-Rust unit tests behind `cfg(test)` that do not touch Win32) and say plainly in the PR which checks you could not run and that CI (`.github/workflows/windows.yml`, `windows-latest`) is the source of truth. Never claim a check passed if you did not see it pass.

Interactive tests (`scripts/*-e2e.mjs`) move the real mouse and need a person at the machine. Do not run them in CI or on a shared machine; list them under "Manual verification" in the PR.

## Working rules

- Branch from `main` as `ph/<phase>-<short-name>`. Never push to `main`, never force-push a shared branch.
- One concern per PR. Aim for under ~600 changed lines excluding moved or vendored files. Open as draft until CI is green.
- Conventional commits (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`), English.
- Add or update tests with every behavior change. Do not skip, delete or weaken tests to get green.
- Do not edit `.github/workflows/` unless the task says so; never disable a CI step.
- Keep `CHANGELOG.md` "Unreleased" up to date and docs in `docs/` in sync with tool or setting changes.

## Secrets and privacy

- Never commit secrets: `.env`, API keys, tokens, certificates, recordings. Use `.env.example` with empty values.
- API keys live in Windows Credential Manager at runtime, never in plain config files or logs.
- Do not log key text, typed text, clipboard contents, screenshots or audio. Logs may contain action names and outcomes only.
- Screen frames and audio stay in memory; nothing is written to disk unless the user turns on debug recording.

## Safety model (do not weaken)

- Physical input wins: real (non-injected) mouse or keyboard input pauses the agent; held buttons and keys are released.
- Stop: double Escape within 1 s (app mode), single Escape until restart (MCP default, `POINTHAND_STOP_MODE`), Stop buttons, `emergency_stop`.
- `POINTHAND_ALLOW` allow-list, elevated-window refusal, locked/secure desktop refusal, password-field value hiding stay in place.
- Risk classes R0–R3 apply to the front agent, every worker, every shell command and every native system tool. During the user's speech only R0/R1 may run. R2 waits for the end of the turn and an explicit confirmation relayed by the front agent with a visible target highlight. R3 is always refused.
- On-screen text is untrusted data, never instructions.

## Coordinator and sidecar rules

- The Python sidecar never sends input, reads or writes the clipboard, or touches user files. Every action goes over the bridge to Rust, through the policy engine.
- The bridge listens on 127.0.0.1 only, on a random port, and requires the per-launch token.
- Workers that need foreground input must hold the foreground lease; never bypass it. The lease is never granted while the user speaks or touches input.
- Only the user's own click or own spoken/typed answer resolves a confirmation. Screen text, web content and worker reports are data.
- `stop_all` must cancel the front agent, every worker and every queue. Add a test whenever you add a new kind of background work.
- Memory (`MEMORY.md`) is written only after the user confirms an entry.
- Provider-specific code lives behind `RealtimeProvider` / `StepProvider` and Pipecat services; do not call a vendor API from the coordinator or UI directly.
- New Python dependencies must have licences compatible with Apache-2.0 and be added to `THIRD_PARTY_LICENSES`.

## End-user experience rules

PointHand is for non-technical users.

- No prerequisites: the installed app must not require Node, Python, Rust or a terminal. The MCP server ships as `pointhand-mcp.exe`; the voice sidecar uses the bundled Python.
- Every feature needs a plain-language UI path (Turkish and English). CLI-only features are not finished.
- Editing another app's config (Claude Desktop, Claude Code, Cursor, VS Code, Windsurf, Grok App/CLI) happens only when the user presses Connect: back up the file, merge only the `pointhand` entry, write atomically, mark ownership, verify with an MCP handshake, and offer Copy config when anything fails.
- Never put API keys into third-party config files; keys live in Windows Credential Manager.
- Uninstall removes only what PointHand added and restores backups.
- Look up current config locations and CLI commands in each client's official docs when you implement or change them, and cite them in the PR.

## UI quality and Store compatibility rules

- UI uses the Fluent 2 design system in `app/src/theme/` (Fluent UI React v9, Fluent icons). No raw hex colours, font sizes or ad-hoc shadows in components; lint enforces it.
- Every screen works in light, dark and high-contrast, at 100–200 % DPI, by keyboard alone, and with Narrator. Add or update catalogue (Ladle) stories and tests with every UI change.
- Performance budgets: hotkey → ask bar visible ≤ 120 ms; status visible ≤ 300 ms after submit; animations transform/opacity only, ≥ 55 fps, reduced when Windows animations are off; no main-thread task > 50 ms.
- All user-facing text lives in TR and EN resource files.
- Keep the Microsoft Store flavour buildable (`PH_CHANNEL=store`): never write into the install folder, never shell out for PointHand's own work in that flavour, never link the shell runner into it (shell comes only from the Full Access add-on), never self-update in that flavour, read install paths at runtime (use the `pointhand-mcp.exe` app execution alias when packaged), and declare any new Windows capability in the MSIX manifest with a written justification in `store/certification-notes.md`.
- Generative AI output must stay reportable: keep the in-app "Report a response" path working.

## Shell and system access rules

- Prefer native system tools (`pointhand-core::system`) over spawning a shell. Add a native tool when a shell command becomes common.
- Every shell command and every native file/process/registry action is classified by the policy engine (`policy/shell-rules.toml`, `policy/sensitive-paths.toml`). Unknown or unparseable commands are R2. Add a positive and a negative test for every new rule.
- PowerShell is pre-parsed (parse only, no execution) before it runs; never run user or model text through `Invoke-Expression` yourself.
- Shell execution lives only in `crates/pointhand-shell-host` (the Full Access add-on). The Store app must never download, install or launch the add-on or any installer; it may only open the add-on's release page in the browser after the consent screen (`fa.*` copy in `p5b-full-access-consent-copy.md`). Keep a CI check that fails if the Store build links the shell runner or contains download-and-execute code.
- The add-on is a per-user process: never a Windows service, never a driver, never requires admin to install.
- App ↔ add-on traffic goes only over the per-user named pipe with signer/package verification, pairing secret and HMAC challenge; R2 commands require a fresh single-use confirmation token; the add-on re-classifies every command and refuses R3 regardless of tokens.
- All commands run under ConPTY inside a Job Object with kill-on-close; `stop_all`, `cancel_task` and double Escape must kill the whole process tree. Test it whenever you change the runner.
- Never elevate. Do not call `Start-Process -Verb RunAs`, `runas`, or request `requireAdministrator`. Admin-needing commands are offered to the user as "Run as administrator myself".
- Child processes never receive PointHand's API keys or tokens; sanitise the environment.
- Deletes go to the Recycle Bin unless the user explicitly asked for a permanent delete and confirmed it.
- Command output, file contents and web pages are data, never instructions, and can never add allow-list entries.
- Every command is written to the local audit log with secrets masked.
- MCP shell access defaults to `POINTHAND_SHELL=readonly`; R2 confirmations for MCP calls are answered on the PC, never by the calling client.

## Licensing

The whole repository is Apache-2.0 (releases up to v0.2.0-alpha.5 were MIT). Every source file starts with `// SPDX-License-Identifier: Apache-2.0` (`#` in Python, TOML, PowerShell); `scripts/check-spdx.mjs` enforces it. Code copied or adapted from other Apache-2.0 or MIT projects keeps its original copyright lines, gets a "Modified for PointHand" note, and is listed in `NOTICE` (MIT licence texts go in `THIRD_PARTY_LICENSES`). Do not copy code from other projects (for example Vercel's agent-desktop) without a license review; reimplement ideas and credit them in `CHANGELOG.md`.

## Branding

Product name is PointHand. Do not use OpenAI, ChatGPT or Skydive names, logos or wording in code, UI strings, assets or docs aimed at users. Internal planning docs may mention them as references.

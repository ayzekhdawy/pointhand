# pointhand-voice

Realtime voice sidecar for PointHand. It runs a Pipecat pipeline

    microphone -> Silero VAD -> realtime model -> speaker

and talks to PointHand (Rust) over a WebSocket on 127.0.0.1 with a one-time
token. The sidecar never touches input, the clipboard or files: every tool
call the model makes is forwarded to PointHand, which applies its policy and
runs it. Audio and screen frames stay in memory and are never written to disk.
API keys arrive in the config message from PointHand (read from Windows
Credential Manager) and are kept in memory only.

## Protocol (version 1)

Text messages are JSON objects with a type and v fields.

| Direction | type | Fields |
| :--- | :--- | :--- |
| sidecar -> app | hello | token, role = voice |
| app -> sidecar | config | session: provider, model, api_key, voice, system_prompt, tools, devices |
| app -> sidecar | error | message, fatal (a bad token gets this and the socket closes) |
| sidecar -> app | tool_call | call_id, name, args |
| app -> sidecar | tool_result | call_id, result |
| sidecar -> app | event | name, data |
| app -> sidecar | frame | width, height, format = jpeg, bytes; the next binary message is the JPEG |
| app -> sidecar | control | action: mute, unmute, stop_speaking, shutdown, notify (with text: a status report to voice at the next pause) |

Events: listening_started, listening_stopped, user_speaking, transcript_partial,
transcript_final, assistant_speaking, interrupted, session_expiring, error, usage.

A tool call without a result after 30 s returns an error result to the model.

## Development

    uv sync --group dev
    uv run pytest -q

CI never calls a real provider. Real-provider checks are opt-in locally with
POINTHAND_VOICE_LIVE=1 and the provider key in the environment.

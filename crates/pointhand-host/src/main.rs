// SPDX-License-Identifier: Apache-2.0
//! PointHand computer-use host.
//!
//! The TypeScript MCP server spawns this executable and speaks one JSON object
//! per line. The desktop work itself lives in `pointhand-core`; this binary
//! only parses arguments and runs the JSON-lines loop.

use std::io::{self, BufRead, Write};
use std::process::exit;
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use pointhand_core::Session;

mod phone;
mod run_command;

#[derive(Deserialize)]
struct Request {
    id: i64,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Serialize)]
struct Response {
    id: i64,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn main() {
    if let Some(pid) = argument_pid("--stop-pid") {
        // MCP emergency_stop stops everything, like the app's Stop: this
        // host, other MCP hosts, the app's tasks and running shell commands.
        let own = pointhand_core::signal_stop(pid);
        let shared = pointhand_core::broadcast_stop_and_wait();
        if let (Err(a), Err(b)) = (&own, &shared) {
            eprintln!("{a}; {b}");
            exit(1);
        }
        return;
    }
    let parent = parent_pid();
    if let Some(pid) = parent {
        thread::spawn(move || watch_parent(pid));
    }
    let _input_guard = pointhand_core::InputGuard::start();
    thread::spawn(pointhand_core::watch_stop_event);
    // A stop anywhere in the session also kills running shell commands.
    thread::spawn(pointhand_shell_host::runner::watch_shared_stop);
    pointhand_agent::devmode::set_observer(run_command::log_relaxation);
    let shell_mode = run_command::Mode::from_env();

    let mut session = match Session::new() {
        Ok(session) => session,
        Err(err) => {
            eprintln!("pointhand host failed to start: {err}");
            exit(1);
        }
    };
    let _overlay = pointhand_core::Overlay::start();
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut input = stdin.lock();
    loop {
        let line = match read_request_line(&mut input) {
            Ok(Some(Ok(line))) => line,
            Ok(Some(Err(error))) => {
                write_response(
                    &mut stdout,
                    &Response {
                        id: 0,
                        ok: false,
                        result: None,
                        error: Some(error),
                    },
                );
                continue;
            }
            Ok(None) => break,
            Err(err) => {
                eprintln!("stdin: {err}");
                break;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        let request: Request = match serde_json::from_str(&line) {
            Ok(request) => request,
            Err(err) => {
                write_response(
                    &mut stdout,
                    &Response {
                        id: 0,
                        ok: false,
                        result: None,
                        error: Some(format!("invalid json: {err}")),
                    },
                );
                continue;
            }
        };
        if pointhand_core::is_stopped() && !pointhand_core::allowed_while_stopped(&request.method) {
            write_response(
                &mut stdout,
                &Response {
                    id: request.id,
                    ok: false,
                    result: None,
                    error: Some(pointhand_core::STOPPED_MESSAGE.into()),
                },
            );
            continue;
        }
        let outcome = match request.method.as_str() {
            "run_command" => run_command::run(&request.params, shell_mode),
            method if phone::is_phone_method(method) => phone::run(method, &request.params),
            "guard_status" => {
                pointhand_core::execute(&mut session, "guard_status", &request.params).map(
                    |mut v| {
                        if let Some(o) = v.as_object_mut() {
                            o.insert("shell".into(), Value::from(shell_mode.name()));
                        }
                        v
                    },
                )
            }
            method => pointhand_core::execute(&mut session, method, &request.params),
        };
        let response = match outcome {
            Ok(result) => Response {
                id: request.id,
                ok: true,
                result: Some(result),
                error: None,
            },
            Err(err) => Response {
                id: request.id,
                ok: false,
                result: None,
                error: Some(err),
            },
        };
        if request.method == "close" {
            write_response(&mut stdout, &response);
            break;
        }
        write_response(&mut stdout, &response);
    }
    pointhand_core::discard_audio();
}

const MAX_REQUEST_BYTES: usize = 4 * 1024 * 1024;
// Drain oversized lines without allocating them, so the next request survives.
fn read_request_line(input: &mut impl BufRead) -> io::Result<Option<Result<String, String>>> {
    let mut bytes = Vec::new();
    let mut oversized = false;
    loop {
        let available = input.fill_buf()?;
        if available.is_empty() {
            if bytes.is_empty() && !oversized {
                return Ok(None);
            }
            break;
        }
        let end = available.iter().position(|v| *v == b'\n');
        let count = end.map_or(available.len(), |index| index + 1);
        if !oversized {
            if bytes.len() + count > MAX_REQUEST_BYTES {
                oversized = true;
                bytes.clear();
            } else {
                bytes.extend_from_slice(&available[..count]);
            }
        }
        input.consume(count);
        if end.is_some() {
            break;
        }
    }
    Ok(Some(if oversized {
        Err("request exceeds 4 MiB".into())
    } else {
        String::from_utf8(bytes).map_err(|_| "request is not valid UTF-8".into())
    }))
}

fn write_response(stdout: &mut impl Write, response: &Response) {
    if let Ok(line) = serde_json::to_string(response) {
        let _ = writeln!(stdout, "{line}");
        let _ = stdout.flush();
    }
}

fn parent_pid() -> Option<u32> {
    argument_pid("--parent-pid")
}
fn argument_pid(flag: &str) -> Option<u32> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == flag {
            return args.next().and_then(|value| value.parse().ok());
        }
    }
    None
}

fn watch_parent(pid: u32) {
    pointhand_core::wait_for_process_exit(pid);
    pointhand_core::request_stop();
    thread::sleep(Duration::from_millis(150));
    exit(0);
}

#[cfg(test)]
mod protocol_tests {
    use super::*;
    #[test]
    fn oversized_line_is_drained_then_next_request_is_read() {
        let mut data = vec![b'x'; MAX_REQUEST_BYTES + 1];
        data.extend_from_slice(b"\n{\"id\":2,\"method\":\"ping\"}\n");
        let mut input = std::io::Cursor::new(data);
        assert!(read_request_line(&mut input).unwrap().unwrap().is_err());
        let request: Request =
            serde_json::from_str(&read_request_line(&mut input).unwrap().unwrap().unwrap())
                .unwrap();
        assert_eq!(request.id, 2);
    }
    #[test]
    fn invalid_utf8_does_not_break_the_next_line() {
        let mut input = std::io::Cursor::new(vec![255, b'\n', b'{', b'}', b'\n']);
        assert!(read_request_line(&mut input).unwrap().unwrap().is_err());
        assert_eq!(
            read_request_line(&mut input).unwrap().unwrap().unwrap(),
            "{}\n"
        );
    }
    #[test]
    fn errors_are_valid_json_even_with_quotes_and_newlines() {
        let mut out = Vec::new();
        write_response(
            &mut out,
            &Response {
                id: 0,
                ok: false,
                result: None,
                error: Some("bad \"key\"\nline".into()),
            },
        );
        assert!(serde_json::from_slice::<Value>(&out).is_ok());
    }
}

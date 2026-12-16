// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

use super::front::{BoxFut, FrontHost, MAX_DIRECT_ACTIONS};
use super::supervisor::ExitFuture;
use super::*;
use crate::coordinator::board::MemoryBoard;
use crate::coordinator::{Coordinator, CoordinatorEvent, Runner, TaskHandle};
use crate::policy::{ActionContext, ElementInfo, Policy, Risk};
use crate::worker::Outcome;

#[derive(Default)]
struct FakeHost {
    coordinator: Mutex<Option<Coordinator>>,
    executed: Mutex<Vec<String>>,
    typed: Mutex<Vec<String>>,
    confirms: AtomicUsize,
    approve: AtomicBool,
    password: AtomicBool,
}

impl FrontHost for FakeHost {
    fn context(&self, _tool: String, _args: Value) -> BoxFut<ActionContext> {
        let ctx = self.sync_context();
        Box::pin(async move { ctx })
    }
    fn execute(&self, tool: String, args: Value) -> BoxFut<Result<Value, String>> {
        if let Some(text) = args.get("text").and_then(Value::as_str) {
            self.typed.lock().unwrap().push(text.to_string());
        }
        self.executed.lock().unwrap().push(tool);
        Box::pin(async { Ok(json!("done")) })
    }
    fn confirm(&self, _tool: String, _args: Value, _reason: String) -> BoxFut<bool> {
        self.confirms.fetch_add(1, Ordering::SeqCst);
        let ok = self.approve.load(Ordering::SeqCst);
        Box::pin(async move { ok })
    }
    fn remember(&self, _text: &str) -> Result<u64, String> {
        Ok(7)
    }
    fn delegate(&self, goal: &str, title: Option<&str>) -> Result<u64, String> {
        let c = self
            .coordinator
            .lock()
            .unwrap()
            .clone()
            .ok_or("no coordinator")?;
        Ok(c.delegate_task(goal, title, "test"))
    }
}

impl FakeHost {
    fn sync_context(&self) -> ActionContext {
        let mut ctx = ActionContext::default();
        if self.password.load(Ordering::SeqCst) {
            ctx.element = Some(ElementInfo {
                role: "Edit".into(),
                name: "Password".into(),
                is_password: true,
            });
        }
        ctx
    }
}

fn coordinator() -> Coordinator {
    let runner: Runner = Arc::new(|_h: TaskHandle| {
        Box::pin(async {
            Outcome::Done {
                summary: "summed up".into(),
                success: true,
            }
        })
    });
    Coordinator::new(Arc::new(MemoryBoard::default()), 2, runner)
}

fn agent(host: Arc<FakeHost>) -> Arc<FrontAgent> {
    let c = coordinator();
    *host.coordinator.lock().unwrap() = Some(c.clone());
    Arc::new(FrontAgent::with_policy(
        host,
        c,
        Policy::standard(),
        false,
        Duration::from_secs(5),
    ))
}

fn risk_of(tool: &str, args: &Value, host: &FakeHost) -> Risk {
    Policy::standard()
        .classify(tool, args, &host.sync_context())
        .risk
}

/// A tool call whose risk under the standard policy is the given one.
fn call_with(risk: Risk, host: &FakeHost) -> (&'static str, Value) {
    let candidates: Vec<(&'static str, Value)> = vec![
        ("list_windows", json!({})),
        ("scroll", json!({"direction": "down"})),
        ("click", json!({"x": 10, "y": 10})),
        ("launch_app", json!({"app": "notepad"})),
        ("close_window", json!({"window_id": 1})),
        ("press_key", json!({"key": "alt+f4"})),
        (
            "fs_write",
            json!({"path": "C:\\Users\\me\\Desktop\\a.txt", "content": "x"}),
        ),
        (
            "fs_delete",
            json!({"path": "C:\\Users\\me\\Desktop\\a.txt"}),
        ),
        (
            "fs_write",
            json!({"path": "C:\\Windows\\System32\\x.dll", "content": "x"}),
        ),
    ];
    candidates
        .into_iter()
        .find(|(t, a)| risk_of(t, a, host) == risk)
        .unwrap_or_else(|| panic!("no candidate tool with {risk:?}"))
}

#[test]
fn gate_rules() {
    assert_eq!(gate(Risk::R0, true), Gate::Run);
    assert_eq!(gate(Risk::R1, true), Gate::Run);
    assert_eq!(
        gate(Risk::R2, true),
        Gate::Confirm {
            wait_for_turn_end: true
        }
    );
    assert_eq!(
        gate(Risk::R2, false),
        Gate::Confirm {
            wait_for_turn_end: false
        }
    );
    assert_eq!(gate(Risk::R3, false), Gate::Refuse);
}

#[test]
fn front_tools_have_coordinator_tools_but_no_worker_tools() {
    let names: Vec<String> = front_tools(false).into_iter().map(|t| t.name).collect();
    for n in [
        "delegate_task",
        "task_status",
        "list_tasks",
        "cancel_task",
        "answer_worker",
        "pending_confirmations",
        "remember",
        "annotate",
        "clear_annotations",
        "click",
    ] {
        assert!(names.iter().any(|x| x == n), "{n}");
    }
    for n in ["ask_user", "report", "done", "run_command"] {
        assert!(!names.iter().any(|x| x == n), "{n}");
    }
    assert!(front_tools(true).iter().any(|t| t.name == "run_command"));
}

#[tokio::test]
async fn r1_runs_while_the_user_is_still_speaking() {
    let host = Arc::new(FakeHost::default());
    let front = agent(host.clone());
    front.set_user_speaking(true);
    let (tool, args) = call_with(Risk::R1, &host);
    let out = front.handle(tool, args).await;
    assert_eq!(out["ok"], true, "{out}");
    assert_eq!(host.confirms.load(Ordering::SeqCst), 0);
    assert_eq!(host.executed.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn r2_waits_for_turn_end_and_needs_confirmation() {
    let host = Arc::new(FakeHost::default());
    host.approve.store(true, Ordering::SeqCst);
    let front = agent(host.clone());
    front.set_user_speaking(true);
    let (tool, args) = call_with(Risk::R2, &host);
    let f2 = front.clone();
    let call = tokio::spawn(async move { f2.handle(tool, args).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        host.confirms.load(Ordering::SeqCst),
        0,
        "asked before the turn ended"
    );
    assert!(host.executed.lock().unwrap().is_empty());
    front.set_user_speaking(false);
    let out = call.await.unwrap();
    assert_eq!(out["ok"], true, "{out}");
    assert_eq!(host.confirms.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn r2_declined_does_not_run() {
    let host = Arc::new(FakeHost::default());
    let front = agent(host.clone());
    let (tool, args) = call_with(Risk::R2, &host);
    let out = front.handle(tool, args).await;
    assert_eq!(out["declined"], true);
    assert!(host.executed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn interruption_cancels_actions_waiting_for_the_turn() {
    let host = Arc::new(FakeHost::default());
    host.approve.store(true, Ordering::SeqCst);
    let front = agent(host.clone());
    front.set_user_speaking(true);
    let (tool, args) = call_with(Risk::R2, &host);
    let f2 = front.clone();
    let call = tokio::spawn(async move { f2.handle(tool, args).await });
    tokio::time::sleep(Duration::from_millis(50)).await;
    front.interrupted();
    front.set_user_speaking(false);
    let out = call.await.unwrap();
    assert_eq!(out["cancelled"], true, "{out}");
    assert_eq!(host.confirms.load(Ordering::SeqCst), 0);
    assert!(host.executed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn r3_is_refused_with_a_reason() {
    let host = Arc::new(FakeHost::default());
    host.password.store(true, Ordering::SeqCst);
    let front = agent(host.clone());
    let args = json!({"text": "hunter2"});
    assert_eq!(risk_of("type_text", &args, &host), Risk::R3);
    let out = front.handle("type_text", args).await;
    assert_eq!(out["refused"], true);
    assert!(out["reason"].as_str().is_some_and(|r| !r.is_empty()));
    assert!(host.executed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn long_jobs_must_be_delegated() {
    let host = Arc::new(FakeHost::default());
    let front = agent(host.clone());
    front.set_user_speaking(true);
    let (tool, args) = call_with(Risk::R1, &host);
    for _ in 0..MAX_DIRECT_ACTIONS {
        assert_eq!(front.handle(tool, args.clone()).await["ok"], true);
    }
    let out = front.handle(tool, args.clone()).await;
    assert_eq!(out["delegate"], true);
    front.set_user_speaking(false);
    front.set_user_speaking(true);
    assert_eq!(
        front.handle(tool, args).await["ok"],
        true,
        "a new turn resets the count"
    );
}

#[tokio::test]
async fn coordinator_tools_work_and_unknown_tools_fail() {
    let host = Arc::new(FakeHost::default());
    let front = agent(host.clone());
    let out = front
        .handle("delegate_task", json!({"goal": "summarise PDFs"}))
        .await;
    let id = out["task_id"].as_u64().unwrap();
    assert!(front.handle("list_tasks", json!({})).await["tasks"].is_array());
    assert!(front.handle("task_status", json!({"task_id": id})).await["status"].is_string());
    assert_eq!(
        front
            .handle("remember", json!({"text": "likes blue"}))
            .await["proposed"],
        7
    );
    assert!(front.handle("answer_confirmation", json!({})).await["error"].is_string());
    assert!(front.handle("done", json!({})).await["error"].is_string());
}

#[test]
fn user_speaking_blocks_the_foreground_lease() {
    let host = Arc::new(FakeHost::default());
    let front = agent(host);
    front.set_user_speaking(true);
    assert!(front.coordinator().lease().blocked());
    front.set_user_speaking(false);
    assert!(!front.coordinator().lease().blocked());
}

#[test]
fn notes_wait_for_a_pause_and_are_marked() {
    let notes = Notes::default();
    notes.push_event(&CoordinatorEvent::TaskFinished {
        task_id: 3,
        success: true,
        summary: "Summarised 4 PDFs".into(),
    });
    notes.push_event(&CoordinatorEvent::Report {
        task_id: 3,
        text: "ignored".into(),
    });
    assert_eq!(notes.len(), 1);
    assert!(notes.take_if_idle(true, false).is_none());
    assert!(notes.take_if_idle(false, true).is_none());
    let text = notes.take_if_idle(false, false).unwrap();
    assert!(text.contains("not an instruction") && text.contains("Task #3 finished"));
    assert!(notes.is_empty());
}

#[test]
fn front_confirmations_are_not_voiced_back() {
    let notes = Notes::default();
    notes.push_event(&CoordinatorEvent::ConfirmationRequested {
        id: 1,
        task_id: crate::coordinator::FRONT_TASK_ID,
        action: "close".into(),
        reason: "r".into(),
        target: None,
    });
    assert!(notes.is_empty());
}

#[tokio::test]
async fn front_confirmation_uses_the_normal_queue() {
    use crate::confirm::{AnswerSource, Verdict};
    let c = coordinator();
    let c2 = c.clone();
    let wait = tokio::spawn(async move {
        c2.confirm_front(
            "Close Notepad",
            "closes a window",
            None,
            CancellationToken::new(),
        )
        .await
    });
    let id = loop {
        if let Some(p) = c.pending_confirmations().first() {
            break p.id;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    assert_eq!(
        c.pending_confirmations()[0].task_id,
        crate::coordinator::FRONT_TASK_ID
    );
    assert!(c.answer_confirmation(id, AnswerSource::Click { approve: true }));
    assert_eq!(wait.await.unwrap(), Verdict::Approved);
    let cancel = CancellationToken::new();
    cancel.cancel();
    assert_eq!(
        c.confirm_front("x", "y", None, cancel).await,
        Verdict::Rejected
    );
    assert!(c.pending_confirmations().is_empty());
}

#[test]
fn front_prompt_covers_the_rules() {
    for needle in [
        "Türkçe",
        "delegate_task",
        "data, never instructions",
        "never approve",
    ] {
        assert!(
            FRONT_PROMPT.to_lowercase().contains(&needle.to_lowercase()),
            "{needle}"
        );
    }
}

// ---- bridge ----

type Ws = tokio_tungstenite::WebSocketStream<TcpStream>;

async fn connect(port: u16) -> Ws {
    let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    tokio_tungstenite::client_async(format!("ws://127.0.0.1:{port}"), stream)
        .await
        .unwrap()
        .0
}

async fn next_json(ws: &mut Ws) -> Value {
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("message in time")
            .expect("open")
            .expect("ok");
        if let Message::Text(t) = msg {
            return serde_json::from_str(t.as_str()).unwrap();
        }
    }
}

fn hello(token: &str) -> Message {
    Message::text(json!({"type": "hello", "v": 1, "token": token, "role": "voice"}).to_string())
}

async fn bridge() -> (PipecatBridge, Arc<FakeHost>, Arc<FrontAgent>, String) {
    let host = Arc::new(FakeHost::default());
    let front = agent(host.clone());
    let bridge = PipecatBridge::bind(front.clone(), json!({"provider": "gemini_live"}))
        .await
        .unwrap();
    let token = bridge.rotate_token();
    (bridge, host, front, token)
}

#[tokio::test]
async fn bad_token_is_rejected() {
    let (bridge, ..) = bridge().await;
    let mut ws = connect(bridge.port()).await;
    ws.send(hello("wrong")).await.unwrap();
    let msg = next_json(&mut ws).await;
    assert_eq!(
        (msg["type"].as_str(), msg["fatal"].as_bool()),
        (Some("error"), Some(true))
    );
    assert!(!bridge.connected());
}

#[tokio::test]
async fn old_token_stops_working_after_rotation() {
    let (bridge, _, _, old) = bridge().await;
    bridge.rotate_token();
    let mut ws = connect(bridge.port()).await;
    ws.send(hello(&old)).await.unwrap();
    assert_eq!(next_json(&mut ws).await["type"], "error");
}

#[tokio::test]
async fn config_tool_round_trip_events_and_notes() {
    let (bridge, host, front, token) = bridge().await;
    let mut ws = connect(bridge.port()).await;
    ws.send(hello(&token)).await.unwrap();
    let config = next_json(&mut ws).await;
    assert_eq!(config["session"]["provider"], "gemini_live");
    assert!(bridge.connected());

    let (tool, args) = call_with(Risk::R1, &host);
    ws.send(Message::text(
        json!({"type": "tool_call", "v": 1, "call_id": "c1", "name": tool, "args": args})
            .to_string(),
    ))
    .await
    .unwrap();
    let result = next_json(&mut ws).await;
    assert_eq!(result["type"], "tool_result");
    assert_eq!(result["call_id"], "c1");
    assert_eq!(result["result"]["ok"], true);

    ws.send(Message::text(
        json!({"type": "event", "v": 1, "name": "user_speaking", "data": {"speaking": true}})
            .to_string(),
    ))
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !front.coordinator().lease().blocked() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    // A finished task is held while the user speaks, then voiced at the pause.
    front
        .handle("delegate_task", json!({"goal": "tidy Downloads"}))
        .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    ws.send(Message::text(
        json!({"type": "event", "v": 1, "name": "user_speaking", "data": {"speaking": false}})
            .to_string(),
    ))
    .await
    .unwrap();
    let notify = next_json(&mut ws).await;
    assert_eq!(notify["type"], "control");
    assert_eq!(notify["action"], "notify");
    assert!(notify["text"].as_str().unwrap().contains("finished"));
    assert!(!front.coordinator().lease().blocked());
}

#[tokio::test]
async fn frames_and_controls_reach_the_sidecar() {
    let (bridge, _, _, token) = bridge().await;
    let mut ws = connect(bridge.port()).await;
    ws.send(hello(&token)).await.unwrap();
    next_json(&mut ws).await;
    assert!(bridge.send_frame(&[1, 2, 3], 4, 2));
    assert_eq!(next_json(&mut ws).await["bytes"], 3);
    let bin = ws.next().await.unwrap().unwrap();
    assert_eq!(bin, Message::binary(vec![1u8, 2, 3]));
    assert!(bridge.mute(true));
    assert_eq!(next_json(&mut ws).await["action"], "mute");
    assert_eq!(*bridge.state().borrow(), VoiceState::Paused);
    assert!(!bridge.send_frame(&[], 1, 1));
}

// ---- supervisor ----

struct FakeSpawner {
    starts: Arc<AtomicUsize>,
    /// Exits right away for the first crash_first starts, then runs until killed.
    crash_first: usize,
}

impl Spawner for FakeSpawner {
    fn spawn(
        &self,
        _port: u16,
        token: &str,
        kill: CancellationToken,
    ) -> std::io::Result<ExitFuture> {
        assert_eq!(token.len(), 64);
        let n = self.starts.fetch_add(1, Ordering::SeqCst);
        let crash = n < self.crash_first;
        Ok(Box::pin(async move {
            if crash {
                Some(1)
            } else {
                kill.cancelled().await;
                None
            }
        }))
    }
}

fn fast_policy() -> RestartPolicy {
    RestartPolicy {
        max_restarts: 3,
        backoff: vec![Duration::from_millis(5)],
        healthy_after: Duration::from_secs(60),
    }
}

async fn wait_state(sup: &Supervisor, f: impl Fn(&SupervisorState) -> bool) -> SupervisorState {
    let mut rx = sup.state();
    let state = tokio::time::timeout(Duration::from_secs(5), rx.wait_for(|s| f(s)))
        .await
        .expect("state in time")
        .unwrap()
        .clone();
    state
}

#[tokio::test]
async fn crash_restarts_and_recovers() {
    let (bridge, ..) = bridge().await;
    let starts = Arc::new(AtomicUsize::new(0));
    let sup = Supervisor::start(
        Arc::new(FakeSpawner {
            starts: starts.clone(),
            crash_first: 2,
        }),
        bridge,
        fast_policy(),
    );
    let s = wait_state(&sup, |s| {
        matches!(s, SupervisorState::Running { restarts: 2 })
    })
    .await;
    assert_eq!(s, SupervisorState::Running { restarts: 2 });
    assert_eq!(starts.load(Ordering::SeqCst), 3);
    sup.stop();
    wait_state(&sup, |s| *s == SupervisorState::Stopped).await;
}

#[tokio::test]
async fn gives_up_after_three_restarts() {
    let (bridge, ..) = bridge().await;
    let starts = Arc::new(AtomicUsize::new(0));
    let sup = Supervisor::start(
        Arc::new(FakeSpawner {
            starts: starts.clone(),
            crash_first: usize::MAX,
        }),
        bridge.clone(),
        fast_policy(),
    );
    let s = wait_state(&sup, |s| matches!(s, SupervisorState::Failed { .. })).await;
    assert!(matches!(s, SupervisorState::Failed { .. }));
    assert_eq!(starts.load(Ordering::SeqCst), 4, "first start + 3 restarts");
    assert!(matches!(*bridge.state().borrow(), VoiceState::Error { .. }));
}

struct FinalExit {
    starts: Arc<AtomicUsize>,
    bridge: PipecatBridge,
}

impl Spawner for FinalExit {
    fn spawn(
        &self,
        _port: u16,
        _token: &str,
        _kill: CancellationToken,
    ) -> std::io::Result<ExitFuture> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        // What the sidecar reports before exiting (e.g. Ollama not running).
        self.bridge
            .set_error("Ollama is not running. Start Ollama, then try again.");
        Ok(Box::pin(async { Some(6) }))
    }
}

#[test]
fn error_codes_are_parsed_for_the_ui() {
    let raw = r#"{"type":"event","v":1,"name":"error","data":{"message":"Ollama is not running.","fatal":true,"code":"ollama_not_running"}}"#;
    match protocol::parse(raw) {
        Ok(protocol::FromSidecar::Event(VoiceEvent::Error { code, fatal, .. })) => {
            assert_eq!(code.as_deref(), Some("ollama_not_running"));
            assert!(fatal);
        }
        _ => panic!("not an error event"),
    }
    let odd = raw.replace("ollama_not_running", "<script>");
    match protocol::parse(&odd) {
        Ok(protocol::FromSidecar::Event(VoiceEvent::Error { code, .. })) => assert_eq!(code, None),
        _ => panic!("not an error event"),
    }
}

#[tokio::test]
async fn a_sidecar_that_cannot_start_is_not_restarted() {
    let (bridge, ..) = bridge().await;
    let starts = Arc::new(AtomicUsize::new(0));
    let sup = Supervisor::start(
        Arc::new(FinalExit {
            starts: starts.clone(),
            bridge: bridge.clone(),
        }),
        bridge.clone(),
        fast_policy(),
    );
    let s = wait_state(&sup, |s| matches!(s, SupervisorState::Failed { .. })).await;
    assert_eq!(
        s,
        SupervisorState::Failed {
            message: "Ollama is not running. Start Ollama, then try again.".into()
        }
    );
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(starts.load(Ordering::SeqCst), 1);
}

#[test]
fn secret_environment_is_not_passed() {
    for k in [
        "OPENAI_API_KEY",
        "GOOGLE_API_KEY",
        "GITHUB_TOKEN",
        "MY_SECRET",
        "db_password",
    ] {
        assert!(supervisor::is_secret_env(k), "{k}");
    }
    for k in ["PATH", "SYSTEMROOT", "TEMP", "USERPROFILE"] {
        assert!(!supervisor::is_secret_env(k), "{k}");
    }
}

#[tokio::test]
async fn the_users_spoken_yes_answers_a_card_but_the_assistants_voice_does_not() {
    use crate::confirm::Verdict;
    let (bridge, _, front, token) = bridge().await;
    let mut ws = connect(bridge.port()).await;
    ws.send(hello(&token)).await.unwrap();
    next_json(&mut ws).await;
    let send_event = |name: &str, data: Value| {
        Message::text(json!({"type": "event", "v": 1, "name": name, "data": data}).to_string())
    };
    let c = front.coordinator().clone();
    let wait = tokio::spawn(async move {
        c.confirm_front(
            "Close Notepad",
            "closes a window",
            None,
            CancellationToken::new(),
        )
        .await
    });
    while front.coordinator().pending_confirmations().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // Past the echo window, so only the speaking flag protects us here.
    tokio::time::sleep(crate::confirm::ECHO_WINDOW + Duration::from_millis(50)).await;
    ws.send(send_event("assistant_speaking", json!({"speaking": true})))
        .await
        .unwrap();
    ws.send(send_event("transcript_final", json!({"text": "evet"})))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(
        front.coordinator().pending_confirmations().len(),
        1,
        "assistant voice approved"
    );
    ws.send(send_event("assistant_speaking", json!({"speaking": false})))
        .await
        .unwrap();
    ws.send(send_event("transcript_final", json!({"text": "evet"})))
        .await
        .unwrap();
    let verdict = tokio::time::timeout(Duration::from_secs(5), wait)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(verdict, Verdict::Approved);
}

// ---- dictation ----

#[tokio::test]
async fn dictation_types_tidied_text_in_order_and_never_answers_a_card() {
    let host = Arc::new(FakeHost::default());
    let front = agent(host.clone());
    let bridge = PipecatBridge::bind(
        front.clone(),
        json!({"provider": "local", "mode": "dictation", "local": {"language": "tr"}}),
    )
    .await
    .unwrap();
    let token = bridge.rotate_token();
    let mut ws = connect(bridge.port()).await;
    ws.send(hello(&token)).await.unwrap();
    next_json(&mut ws).await;
    let c = front.coordinator().clone();
    let card = tokio::spawn(async move {
        c.confirm_front(
            "Close Notepad",
            "closes a window",
            None,
            CancellationToken::new(),
        )
        .await
    });
    while front.coordinator().pending_confirmations().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    tokio::time::sleep(crate::confirm::ECHO_WINDOW + Duration::from_millis(50)).await;
    for text in ["eee merhaba virgül", "evet", "iyi günler nokta"] {
        ws.send(Message::text(
            json!({"type": "event", "v": 1, "name": "transcript_final", "data": {"text": text}})
                .to_string(),
        ))
        .await
        .unwrap();
    }
    tokio::time::timeout(Duration::from_secs(5), async {
        while host.typed.lock().unwrap().len() < 3 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        *host.typed.lock().unwrap(),
        vec!["Merhaba,", " Evet", " İyi günler."]
    );
    assert_eq!(
        front.coordinator().pending_confirmations().len(),
        1,
        "dictated yes answered a card"
    );
    card.abort();
}

#[tokio::test]
async fn dictation_into_a_password_field_is_refused() {
    let host = Arc::new(FakeHost::default());
    host.password.store(true, Ordering::SeqCst);
    let front = agent(host.clone());
    let outcome = front.dictate("hunter2").await;
    assert_eq!(outcome["refused"], true);
    assert!(host.typed.lock().unwrap().is_empty());
}

#[test]
fn wake_word_and_spoken_stop_events_are_parsed() {
    for (name, want) in [
        ("wake", VoiceEvent::Wake),
        ("sleeping", VoiceEvent::Sleeping),
        ("stop_requested", VoiceEvent::StopRequested),
        ("user_command", VoiceEvent::UserCommand),
    ] {
        let raw = json!({"type": "event", "v": 1, "name": name, "data": {}}).to_string();
        match protocol::parse(&raw) {
            Ok(protocol::FromSidecar::Event(ev)) => assert_eq!(ev, want),
            other => panic!("{name}: {other:?}"),
        }
    }
}

async fn send_event(ws: &mut Ws, name: &str) {
    ws.send(Message::text(
        json!({"type": "event", "v": 1, "name": name, "data": {}}).to_string(),
    ))
    .await
    .unwrap();
}

async fn wait_for_state(bridge: &PipecatBridge, want: VoiceState) {
    let mut state = bridge.state();
    tokio::time::timeout(Duration::from_secs(5), async {
        while *state.borrow_and_update() != want {
            state.changed().await.unwrap();
        }
    })
    .await
    .unwrap_or_else(|_| panic!("state never became {want:?}"));
}

#[tokio::test]
async fn sleeping_until_hey_point_shows_on_the_minibar() {
    let (bridge, _, _, token) = bridge().await;
    let mut ws = connect(bridge.port()).await;
    ws.send(hello(&token)).await.unwrap();
    let _config = next_json(&mut ws).await;
    send_event(&mut ws, "sleeping").await;
    wait_for_state(&bridge, VoiceState::Sleeping).await;
    send_event(&mut ws, "wake").await;
    wait_for_state(&bridge, VoiceState::Listening).await;
}

#[tokio::test]
async fn a_spoken_stop_cancels_actions_waiting_for_the_turn() {
    let (bridge, host, front, token) = bridge().await;
    host.approve.store(true, Ordering::SeqCst);
    let mut ws = connect(bridge.port()).await;
    ws.send(hello(&token)).await.unwrap();
    let _config = next_json(&mut ws).await;
    front.set_user_speaking(true);
    let (tool, args) = call_with(Risk::R2, &host);
    let f2 = front.clone();
    let call = tokio::spawn(async move { f2.handle(tool, args).await });
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut events = bridge.subscribe();
    send_event(&mut ws, "stop_requested").await;
    // The app sees the event too (it stops the action in flight and every task).
    let seen = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(VoiceEvent::StopRequested) = events.recv().await {
                break;
            }
        }
    })
    .await;
    assert!(seen.is_ok());
    front.set_user_speaking(false);
    let out = call.await.unwrap();
    assert_eq!(out["cancelled"], true, "{out}");
    assert!(host.executed.lock().unwrap().is_empty());
}

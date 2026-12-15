// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
use super::board::MemoryBoard;
use super::*;
use crate::confirm::TargetSnapshot;
use crate::elements::ElementTable;
use crate::policy::Policy;
use crate::provider::{ProviderError, Step, StepProvider, StepRequest};
use crate::worker::{tool, Worker, WorkerConfig};
use std::sync::atomic::AtomicUsize;
use std::time::Duration;
use tokio::time::{sleep, Instant};

type Spans = Arc<Mutex<Vec<(u64, Instant, Instant)>>>;

/// Records every executed call with its time span; sleeps `delay` per call.
#[derive(Clone)]
struct FakeDesk {
    spans: Spans,
    count: Arc<AtomicUsize>,
    delay: Duration,
    owner: u64,
}
impl Executor for FakeDesk {
    async fn observe(&self) -> Result<Observation, String> {
        Ok(Observation {
            window_id: Some(1),
            title: "Paint".into(),
            process: "mspaint.exe".into(),
            jpeg: None,
            table: ElementTable::new(1, vec![]),
        })
    }
    fn context(&self, _: &str, _: &Value, _: &Observation) -> ActionContext {
        ActionContext::default()
    }
    async fn focus(&self) -> FocusState {
        FocusState {
            window_id: Some(1),
            process: "mspaint.exe".into(),
            role: "Pane".into(),
            editable: true,
        }
    }
    async fn execute(&self, _tool: &str, _args: &Value) -> Result<String, String> {
        let s = Instant::now();
        sleep(self.delay).await;
        self.count.fetch_add(1, Ordering::SeqCst);
        self.spans
            .lock()
            .unwrap()
            .push((self.owner, s, Instant::now()));
        Ok("ok".into())
    }
}

fn desk(spans: &Spans, count: &Arc<AtomicUsize>, ms: u64, owner: u64) -> FakeDesk {
    FakeDesk {
        spans: spans.clone(),
        count: count.clone(),
        delay: Duration::from_millis(ms),
        owner,
    }
}

fn overlaps(a: &(u64, Instant, Instant), b: &(u64, Instant, Instant)) -> bool {
    a.1 < b.2 && b.1 < a.2
}

async fn finished(c: &Coordinator, n: usize) {
    for _ in 0..500 {
        if c.list_tasks()
            .iter()
            .filter(|t| t.state.is_finished())
            .count()
            >= n
        {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("tasks did not finish: {}", c.task_status(None));
}

/// Runner that executes `n` calls of `tool` (with `args`) through the scheduler.
fn looping_runner(
    spans: Spans,
    count: Arc<AtomicUsize>,
    tool: &'static str,
    args: Value,
    n: usize,
) -> Runner {
    Arc::new(move |h: TaskHandle| {
        let (spans, count, args) = (spans.clone(), count.clone(), args.clone());
        Box::pin(async move {
            let ex = ScheduledExecutor {
                inner: desk(&spans, &count, 30, h.id),
                task: h.clone(),
                priority: Priority::Worker,
            };
            for _ in 0..n {
                if ex.execute(tool, &args).await.is_err() {
                    return Outcome::Cancelled;
                }
            }
            Outcome::Done {
                summary: "ok".into(),
                success: true,
            }
        })
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn read_only_workers_run_concurrently() {
    let (spans, count) = (Spans::default(), Arc::new(AtomicUsize::new(0)));
    let c = Coordinator::new(
        Arc::new(MemoryBoard::default()),
        3,
        looping_runner(spans.clone(), count.clone(), "screenshot", json!({}), 2),
    );
    c.delegate_task("summarise PDFs", None, "fake");
    c.delegate_task("read mail", None, "fake");
    finished(&c, 2).await;
    let s = spans.lock().unwrap().clone();
    assert!(
        s.iter()
            .any(|a| s.iter().any(|b| a.0 != b.0 && overlaps(a, b))),
        "none-tools should overlap"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn foreground_workers_never_overlap() {
    let (spans, count) = (Spans::default(), Arc::new(AtomicUsize::new(0)));
    let c = Coordinator::new(
        Arc::new(MemoryBoard::default()),
        3,
        looping_runner(spans.clone(), count.clone(), "click", json!({}), 3),
    );
    for _ in 0..3 {
        c.delegate_task("draw", None, "fake");
    }
    finished(&c, 3).await;
    let s = spans.lock().unwrap().clone();
    assert_eq!(s.len(), 9);
    for (i, a) in s.iter().enumerate() {
        for b in &s[i + 1..] {
            assert!(!overlaps(a, b), "foreground input overlapped");
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn background_calls_serialise_per_window() {
    let (spans, count) = (Spans::default(), Arc::new(AtomicUsize::new(0)));
    let c = Coordinator::new(
        Arc::new(MemoryBoard::default()),
        4,
        looping_runner(
            spans.clone(),
            count.clone(),
            "type_text",
            json!({ "background": true, "window_id": 5 }),
            2,
        ),
    );
    c.delegate_task("a", None, "fake");
    c.delegate_task("b", None, "fake");
    finished(&c, 2).await;
    let s = spans.lock().unwrap().clone();
    for (i, a) in s.iter().enumerate() {
        for b in &s[i + 1..] {
            assert!(!overlaps(a, b), "same window overlapped");
        }
    }
    let (spans2, count2) = (Spans::default(), Arc::new(AtomicUsize::new(0)));
    let runner: Runner = {
        let (spans2, count2) = (spans2.clone(), count2.clone());
        Arc::new(move |h: TaskHandle| {
            let (spans2, count2) = (spans2.clone(), count2.clone());
            Box::pin(async move {
                let ex = ScheduledExecutor {
                    inner: desk(&spans2, &count2, 60, h.id),
                    task: h.clone(),
                    priority: Priority::Worker,
                };
                let _ = ex
                    .execute(
                        "type_text",
                        &json!({ "background": true, "window_id": h.id as i64 }),
                    )
                    .await;
                Outcome::Done {
                    summary: "ok".into(),
                    success: true,
                }
            })
        })
    };
    let c2 = Coordinator::new(Arc::new(MemoryBoard::default()), 4, runner);
    c2.delegate_task("a", None, "fake");
    c2.delegate_task("b", None, "fake");
    finished(&c2, 2).await;
    let s = spans2.lock().unwrap().clone();
    assert!(
        overlaps(&s[0], &s[1]),
        "different windows should run in parallel"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stop_all_cancels_everything_and_sends_no_more_input() {
    let (spans, count) = (Spans::default(), Arc::new(AtomicUsize::new(0)));
    let c = Coordinator::new(
        Arc::new(MemoryBoard::default()),
        2,
        looping_runner(spans, count.clone(), "click", json!({}), 1000),
    );
    let mut rx = c.subscribe();
    for _ in 0..3 {
        c.delegate_task("loop", None, "fake");
    }
    sleep(Duration::from_millis(100)).await;
    c.stop_all();
    finished(&c, 3).await;
    let after = count.load(Ordering::SeqCst);
    sleep(Duration::from_millis(150)).await;
    assert_eq!(count.load(Ordering::SeqCst), after, "input after stop_all");
    assert!(c
        .list_tasks()
        .iter()
        .all(|t| t.state == TaskState::Cancelled));
    assert_eq!(c.lease().holder(), None);
    let mut finished_events = 0;
    while let Ok(e) = rx.try_recv() {
        if matches!(e, CoordinatorEvent::TaskFinished { success: false, .. }) {
            finished_events += 1;
        }
    }
    assert_eq!(finished_events, 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancel_task_affects_one_task_only() {
    let (spans, count) = (Spans::default(), Arc::new(AtomicUsize::new(0)));
    let c = Coordinator::new(
        Arc::new(MemoryBoard::default()),
        3,
        looping_runner(spans, count, "screenshot", json!({}), 8),
    );
    let a = c.delegate_task("a", None, "fake");
    let b = c.delegate_task("b", None, "fake");
    sleep(Duration::from_millis(40)).await;
    assert!(c.cancel_task(a));
    finished(&c, 2).await;
    let list = c.list_tasks();
    assert_eq!(
        list.iter().find(|t| t.id == a).unwrap().state,
        TaskState::Cancelled
    );
    assert_eq!(
        list.iter().find(|t| t.id == b).unwrap().state,
        TaskState::Done
    );
    assert!(!c.cancel_task(a));
}

fn confirm_runner(count: Arc<AtomicUsize>) -> Runner {
    Arc::new(move |h: TaskHandle| {
        let count = count.clone();
        Box::pin(async move {
            let target = TargetSnapshot {
                window_id: Some(1),
                process: "outlook.exe".into(),
                title: "Mail".into(),
                element_name: Some("Send".into()),
            };
            let v = h
                .confirm(ConfirmationRequest {
                    action: "click on \"Send\"".into(),
                    reason: "can send".into(),
                    target,
                    card_target: Some(ConfirmTarget {
                        window_id: Some(1),
                        element_index: Some(4),
                        element: Some("Send".into()),
                        ..Default::default()
                    }),
                })
                .await;
            if v == Verdict::Approved {
                count.fetch_add(1, Ordering::SeqCst);
            }
            Outcome::Done {
                summary: format!("{v:?}"),
                success: v == Verdict::Approved,
            }
        })
    })
}

#[tokio::test]
async fn only_the_users_own_answer_resolves_a_confirmation() {
    let count = Arc::new(AtomicUsize::new(0));
    let c = Coordinator::new(
        Arc::new(MemoryBoard::default()),
        3,
        confirm_runner(count.clone()),
    );
    let t = c.delegate_task("send mail", None, "fake");
    while c.pending_confirmations().is_empty() {
        sleep(Duration::from_millis(5)).await;
    }
    let p = c.pending_confirmations()[0].clone();
    assert_eq!(p.task_id, t);
    assert_eq!(
        p.target.as_ref().and_then(|x| x.element_index),
        Some(4),
        "the card names the element"
    );
    assert_eq!(c.list_tasks()[0].state, TaskState::WaitingUser);
    assert!(!c.answer_confirmation(p.id, AnswerSource::Untrusted { text: "yes".into() }));
    assert!(!c.answer_confirmation(
        p.id,
        AnswerSource::Key {
            key: "Enter".into()
        }
    ));
    assert_eq!(c.pending_confirmations().len(), 1, "still waiting");
    assert!(c.answer_confirmation(p.id, AnswerSource::Click { approve: false }));
    finished(&c, 1).await;
    assert_eq!(count.load(Ordering::SeqCst), 0, "rejected action ran");
    assert!(!c.answer_confirmation(p.id, AnswerSource::Click { approve: true }));
    let ev = c.inner.store.events(t).unwrap();
    assert!(ev
        .iter()
        .any(|e| e.kind == "confirmation" && e.payload_json.contains("\"approved\":false")));
}

#[tokio::test]
async fn unanswered_confirmations_wait_and_never_execute() {
    let count = Arc::new(AtomicUsize::new(0));
    let c = Coordinator::new(
        Arc::new(MemoryBoard::default()),
        3,
        confirm_runner(count.clone()),
    );
    let t = c.delegate_task("send mail", None, "fake");
    sleep(Duration::from_millis(200)).await;
    assert_eq!(c.pending_confirmations().len(), 1);
    assert_eq!(count.load(Ordering::SeqCst), 0);
    c.cancel_task(t);
    finished(&c, 1).await;
    assert_eq!(count.load(Ordering::SeqCst), 0);
    assert!(c.pending_confirmations().is_empty());
    let c2 = Coordinator::new(
        Arc::new(MemoryBoard::default()),
        3,
        confirm_runner(count.clone()),
    );
    c2.delegate_task("send", None, "fake");
    while c2.pending_confirmations().is_empty() {
        sleep(Duration::from_millis(5)).await;
    }
    let id = c2.pending_confirmations()[0].id;
    assert!(c2.answer_confirmation(
        id,
        AnswerSource::Typed {
            text: "evet".into()
        }
    ));
    finished(&c2, 1).await;
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn questions_pause_resume_and_the_pool_limit() {
    let runner: Runner = Arc::new(|h: TaskHandle| {
        Box::pin(async move {
            let a = h
                .ask("Paint or Paint 3D?", &["Paint".into(), "Paint 3D".into()])
                .await;
            h.report("drawing");
            Outcome::Done {
                summary: a.unwrap_or_default(),
                success: true,
            }
        })
    });
    let c = Coordinator::new(Arc::new(MemoryBoard::default()), 1, runner);
    let a = c.delegate_task("draw a circle", Some("Circle"), "fake");
    let b = c.delegate_task("second", None, "fake");
    while c.pending_questions().is_empty() {
        sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(
        c.list_tasks().iter().find(|t| t.id == b).unwrap().state,
        TaskState::Queued,
        "pool of 1 queues the second task"
    );
    assert!(c.task_status(Some(a)).contains("Circle"));
    assert!(c.task_status(None).contains("second"));
    assert_eq!(c.task_status(Some(999)), "No task #999.");
    assert!(c.pause_task(a));
    assert_eq!(c.list_tasks()[0].state, TaskState::Paused);
    assert!(c.resume_task(a));
    assert!(!c.answer_worker(b, "x"));
    assert!(c.answer_worker(a, "Paint"));
    while c.pending_questions().is_empty() {
        sleep(Duration::from_millis(5)).await;
    }
    c.answer_worker(b, "Paint 3D");
    finished(&c, 2).await;
    let list = c.list_tasks();
    assert_eq!(list[0].result_summary.as_deref(), Some("Paint"));
    assert_eq!(list[1].result_summary.as_deref(), Some("Paint 3D"));
    assert!(!c.pause_task(a));
    assert!(!c.resume_task(a));
    assert_eq!(
        Coordinator::new(
            Arc::new(MemoryBoard::default()),
            1,
            Arc::new(|_h: TaskHandle| Box::pin(async { Outcome::StepLimit }) as _)
        )
        .task_status(None),
        "No tasks."
    );
}

struct Script(Mutex<Vec<Step>>);
impl StepProvider for Script {
    async fn next_step(
        &self,
        _: &StepRequest,
        _: &CancellationToken,
    ) -> Result<Step, ProviderError> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .pop()
            .unwrap_or(Step::Text("end".into())))
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_scripted_worker_completes_through_the_coordinator() {
    let (spans, count) = (Spans::default(), Arc::new(AtomicUsize::new(0)));
    let runner: Runner = {
        let (spans, count) = (spans.clone(), count.clone());
        Arc::new(move |h: TaskHandle| {
            let (spans, count) = (spans.clone(), count.clone());
            Box::pin(async move {
                let mut steps: Vec<Step> = (0..9).map(|_| tool("click", json!({}))).collect();
                steps.push(tool("done", json!({ "summary": "drew a circle" })));
                steps.reverse();
                let p = Script(Mutex::new(steps));
                let ex = ScheduledExecutor {
                    inner: desk(&spans, &count, 1, h.id),
                    task: h.clone(),
                    priority: Priority::Worker,
                };
                let policy = Policy::standard();
                let w = Worker {
                    goal: h.goal.clone(),
                    provider: &p,
                    exec: &ex,
                    user: &h,
                    policy: &policy,
                    config: WorkerConfig::default(),
                };
                w.run(&h.cancel).await.0
            })
        })
    };
    let c = Coordinator::new(Arc::new(MemoryBoard::default()), 3, runner);
    let mut rx = c.subscribe();
    let t = c.delegate_task("draw a circle in Paint", None, "fake");
    finished(&c, 1).await;
    assert_eq!(count.load(Ordering::SeqCst), 9);
    let rec = &c.list_tasks()[0];
    assert_eq!(rec.state, TaskState::Done);
    assert_eq!(rec.result_summary.as_deref(), Some("drew a circle"));
    let events = c.inner.store.events(t).unwrap();
    assert_eq!(events.iter().filter(|e| e.kind == "action").count(), 9);
    assert!(events.iter().all(|e| !e.payload_json.contains("text")));
    let mut saw_finish = false;
    while let Ok(e) = rx.try_recv() {
        saw_finish |= matches!(e, CoordinatorEvent::TaskFinished { success: true, .. });
    }
    assert!(saw_finish);
}

/// An executor whose physical-input monitor the test drives.
#[derive(Clone, Default)]
struct Hands {
    takeovers: Arc<AtomicU64>,
    idle_ms: Arc<AtomicU64>,
    /// The next execute fails as if the user grabbed the mouse mid-action.
    interrupt_next: Arc<std::sync::atomic::AtomicBool>,
    executed: Arc<AtomicUsize>,
}
impl Executor for Hands {
    async fn observe(&self) -> Result<Observation, String> {
        Err("unused".into())
    }
    fn context(&self, _: &str, _: &Value, _: &Observation) -> ActionContext {
        ActionContext::default()
    }
    async fn focus(&self) -> FocusState {
        FocusState {
            window_id: None,
            process: String::new(),
            role: String::new(),
            editable: false,
        }
    }
    async fn execute(&self, _tool: &str, _args: &Value) -> Result<String, String> {
        if self.interrupt_next.swap(false, Ordering::SeqCst) {
            self.takeovers.fetch_add(1, Ordering::SeqCst);
            self.idle_ms.store(0, Ordering::SeqCst);
            return Err(format!("{USER_TAKEOVER}: the user moved the mouse"));
        }
        self.executed.fetch_add(1, Ordering::SeqCst);
        Ok("ok".into())
    }
    fn takeovers(&self) -> u64 {
        self.takeovers.load(Ordering::SeqCst)
    }
    fn user_idle_ms(&self) -> u64 {
        self.idle_ms.load(Ordering::SeqCst)
    }
}

type Results = Arc<Mutex<Vec<Result<String, String>>>>;

fn hands_runner(hands: Hands, results: Results, calls: usize) -> Runner {
    Arc::new(move |h: TaskHandle| {
        let (hands, results) = (hands.clone(), results.clone());
        Box::pin(async move {
            let ex = ScheduledExecutor {
                inner: hands,
                task: h.clone(),
                priority: Priority::Worker,
            };
            for _ in 0..calls {
                let r = ex.execute("click", &json!({})).await;
                let stop = r.as_ref().is_err_and(|e| e == "cancelled");
                results.lock().unwrap().push(r);
                if stop {
                    return Outcome::Cancelled;
                }
            }
            Outcome::Done {
                summary: "ok".into(),
                success: true,
            }
        })
    })
}

async fn wait_state(c: &Coordinator, state: TaskState) {
    for _ in 0..300 {
        if c.list_tasks().first().is_some_and(|t| t.state == state) {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("never reached {state:?}: {}", c.task_status(None));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn takeover_pauses_then_auto_resumes_after_idle() {
    let hands = Hands::default();
    hands.idle_ms.store(u64::MAX, Ordering::SeqCst);
    hands.interrupt_next.store(true, Ordering::SeqCst);
    let results: Results = Arc::default();
    let c = Coordinator::new(
        Arc::new(MemoryBoard::default()),
        1,
        hands_runner(hands.clone(), results.clone(), 2),
    );
    c.set_takeover_policy(true, 200);
    let mut events = c.subscribe();
    c.delegate_task("draw", None, "fake");
    wait_state(&c, TaskState::Paused).await;
    // Still busy: the task must stay paused.
    hands.idle_ms.store(150, Ordering::SeqCst);
    sleep(Duration::from_millis(150)).await;
    assert_eq!(c.list_tasks()[0].state, TaskState::Paused);
    assert_eq!(hands.executed.load(Ordering::SeqCst), 0);
    // Idle for long enough: it resumes and the next action runs.
    hands.idle_ms.store(250, Ordering::SeqCst);
    finished(&c, 1).await;
    let r = results.lock().unwrap().clone();
    assert!(r[0].as_ref().unwrap_err().starts_with(USER_TAKEOVER));
    assert!(r[0]
        .as_ref()
        .unwrap_err()
        .contains("observe the screen again"));
    assert_eq!(r[1].as_deref(), Ok("ok"));
    let mut seen = Vec::new();
    while let Ok(e) = events.try_recv() {
        if let CoordinatorEvent::UserTakeover { paused, .. } = e {
            seen.push(paused);
        }
    }
    assert_eq!(seen, vec![true, false]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn takeover_between_actions_skips_the_stale_action() {
    let hands = Hands::default();
    hands.idle_ms.store(u64::MAX, Ordering::SeqCst);
    let results: Results = Arc::default();
    let gate = Arc::new(tokio::sync::Notify::new());
    let runner: Runner = {
        let (hands, results, gate) = (hands.clone(), results.clone(), gate.clone());
        Arc::new(move |h: TaskHandle| {
            let (hands, results, gate) = (hands.clone(), results.clone(), gate.clone());
            Box::pin(async move {
                let ex = ScheduledExecutor {
                    inner: hands.clone(),
                    task: h.clone(),
                    priority: Priority::Worker,
                };
                let r = ex.execute("click", &json!({})).await;
                results.lock().unwrap().push(r);
                gate.notified().await;
                let r = ex.execute("click", &json!({})).await;
                results.lock().unwrap().push(r);
                let r = ex.execute("click", &json!({})).await;
                results.lock().unwrap().push(r);
                Outcome::Done {
                    summary: "ok".into(),
                    success: true,
                }
            })
        })
    };
    let c = Coordinator::new(Arc::new(MemoryBoard::default()), 1, runner);
    c.set_takeover_policy(true, 200);
    c.delegate_task("draw", None, "fake");
    while results.lock().unwrap().is_empty() {
        sleep(Duration::from_millis(5)).await;
    }
    // The user moves the mouse between two actions.
    hands.takeovers.fetch_add(1, Ordering::SeqCst);
    gate.notify_one();
    finished(&c, 1).await;
    let r = results.lock().unwrap().clone();
    assert_eq!(r[0].as_deref(), Ok("ok"));
    assert!(r[1].as_ref().unwrap_err().contains("did not run"));
    assert_eq!(r[2].as_deref(), Ok("ok"));
    assert_eq!(hands.executed.load(Ordering::SeqCst), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn takeover_without_auto_resume_waits_for_resume() {
    let hands = Hands::default();
    hands.idle_ms.store(u64::MAX, Ordering::SeqCst);
    hands.interrupt_next.store(true, Ordering::SeqCst);
    let results: Results = Arc::default();
    let c = Coordinator::new(
        Arc::new(MemoryBoard::default()),
        1,
        hands_runner(hands.clone(), results.clone(), 2),
    );
    c.set_takeover_policy(false, 200);
    c.delegate_task("draw", None, "fake");
    wait_state(&c, TaskState::Paused).await;
    hands.idle_ms.store(u64::MAX, Ordering::SeqCst);
    sleep(Duration::from_millis(300)).await;
    assert_eq!(c.list_tasks()[0].state, TaskState::Paused);
    assert_eq!(hands.executed.load(Ordering::SeqCst), 0);
    let id = c.list_tasks()[0].id;
    assert!(c.resume_task(id));
    finished(&c, 1).await;
    assert_eq!(hands.executed.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_all_during_takeover_cancels() {
    let hands = Hands::default();
    hands.interrupt_next.store(true, Ordering::SeqCst);
    let results: Results = Arc::default();
    let c = Coordinator::new(
        Arc::new(MemoryBoard::default()),
        1,
        hands_runner(hands.clone(), results.clone(), 2),
    );
    c.set_takeover_policy(true, 200);
    c.delegate_task("draw", None, "fake");
    wait_state(&c, TaskState::Paused).await;
    c.stop_all();
    finished(&c, 1).await;
    assert_eq!(c.list_tasks()[0].state, TaskState::Cancelled);
    // The runner may be dropped before it records the cancelled call; it
    // must never have acted.
    assert!(results.lock().unwrap().iter().all(|r| r.is_err()));
    assert_eq!(hands.executed.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn answering_a_confirmation_is_not_a_takeover() {
    let hands = Hands::default();
    hands.idle_ms.store(u64::MAX, Ordering::SeqCst);
    let results: Results = Arc::default();
    let runner: Runner = {
        let (hands, results) = (hands.clone(), results.clone());
        Arc::new(move |h: TaskHandle| {
            let (hands, results) = (hands.clone(), results.clone());
            Box::pin(async move {
                let ex = ScheduledExecutor {
                    inner: hands.clone(),
                    task: h.clone(),
                    priority: Priority::Worker,
                };
                let r = ex.execute("click", &json!({})).await;
                results.lock().unwrap().push(r);
                let verdict = h
                    .confirm(ConfirmationRequest {
                        action: "click Send".into(),
                        reason: "sends a message".into(),
                        target: TargetSnapshot {
                            window_id: Some(1),
                            process: "app.exe".into(),
                            title: "Mail".into(),
                            element_name: None,
                        },
                        card_target: None,
                    })
                    .await;
                assert_eq!(verdict, Verdict::Approved);
                let r = ex.execute("click", &json!({})).await;
                results.lock().unwrap().push(r);
                Outcome::Done {
                    summary: "ok".into(),
                    success: true,
                }
            })
        })
    };
    let c = Coordinator::new(Arc::new(MemoryBoard::default()), 1, runner);
    c.delegate_task("send", None, "fake");
    let id = loop {
        if let Some(p) = c.pending_confirmations().first() {
            break p.id;
        }
        sleep(Duration::from_millis(5)).await;
    };
    // The user moves the mouse to the card and clicks Allow.
    hands.takeovers.fetch_add(1, Ordering::SeqCst);
    assert!(c.answer_confirmation(id, AnswerSource::Click { approve: true }));
    finished(&c, 1).await;
    let r = results.lock().unwrap().clone();
    assert_eq!(r, vec![Ok("ok".to_string()), Ok("ok".to_string())]);
}

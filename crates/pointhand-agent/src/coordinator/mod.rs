// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! The coordinator: lets the front agent talk with the user while workers run
//! tasks in parallel.
//!
//! - Task board ([`board`]), per-task notes and shared memory ([`memory`]).
//! - Worker pool: `max_parallel_workers` (default 3), each worker on its own
//!   Tokio task with its own cancellation token.
//! - Input scheduling ([`lease`]): foreground lease and per-window locks.
//! - Confirmation queue: a worker's R2 action waits for the user's own click
//!   or answer. Screen text, web content and other workers never resolve it.
//! - Stop semantics: `stop_all` cancels every worker and every queue;
//!   `cancel_task` stops one; physical input only blocks foreground input.

pub mod board;
pub mod lease;
pub mod memory;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::{broadcast, oneshot, watch, Semaphore};
use tokio_util::sync::CancellationToken;

use crate::confirm::{judge, AnswerSource, ConfirmTarget, Verdict};
use crate::observe::Observation;
use crate::policy::ActionContext;
use crate::tools::{self, Needs};
use crate::verify::FocusState;
use crate::worker::{ConfirmationRequest, Executor, Outcome, UserChannel};
use board::{now_secs, TaskEvent, TaskRecord, TaskState, TaskStore};
use lease::{ForegroundLease, Priority, WindowLocks};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CoordinatorEvent {
    TaskStateChanged {
        task_id: u64,
        state: TaskState,
    },
    ConfirmationRequested {
        id: u64,
        task_id: u64,
        action: String,
        reason: String,
        /// What the card names as the target; absent for actions without one.
        #[serde(skip_serializing_if = "Option::is_none")]
        target: Option<ConfirmTarget>,
    },
    ConfirmationResolved {
        id: u64,
        approved: bool,
    },
    Question {
        id: u64,
        task_id: u64,
        question: String,
        options: Vec<String>,
    },
    Report {
        task_id: u64,
        text: String,
    },
    TaskFinished {
        task_id: u64,
        success: bool,
        summary: String,
    },
    /// The user took the mouse or keyboard (`paused: true`) or the task got
    /// control back (`paused: false`).
    UserTakeover {
        task_id: u64,
        paused: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PendingConfirmation {
    pub id: u64,
    pub task_id: u64,
    pub action: String,
    pub reason: String,
    pub target: Option<ConfirmTarget>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PendingQuestion {
    pub id: u64,
    pub task_id: u64,
    pub question: String,
    pub options: Vec<String>,
}

type Responder<T> = Mutex<HashMap<u64, (T, oneshot::Sender<Option<String>>)>>;

/// Everything a running task can use.
#[derive(Clone)]
pub struct TaskHandle {
    pub id: u64,
    pub goal: String,
    pub cancel: CancellationToken,
    paused: watch::Receiver<bool>,
    inner: Arc<Inner>,
    /// Takeover count this task has already handled (`u64::MAX` = none yet).
    seen_takeovers: Arc<AtomicU64>,
}

pub type Runner =
    Arc<dyn Fn(TaskHandle) -> Pin<Box<dyn Future<Output = Outcome> + Send>> + Send + Sync>;

struct TaskSlot {
    cancel: CancellationToken,
    pause: watch::Sender<bool>,
}

struct Inner {
    store: Arc<dyn TaskStore>,
    events: broadcast::Sender<CoordinatorEvent>,
    lease: Arc<ForegroundLease>,
    windows: WindowLocks,
    pool: Arc<Semaphore>,
    tasks: Mutex<HashMap<u64, TaskSlot>>,
    confirmations: Mutex<HashMap<u64, (PendingConfirmation, oneshot::Sender<Verdict>)>>,
    questions: Responder<PendingQuestion>,
    ids: AtomicU64,
    auto_resume: AtomicBool,
    resume_after_ms: AtomicU64,
    memory: Mutex<Option<MemoryHook>>,
}

/// Stores a proposed memory (text, source) and asks the user; set by the
/// app. Returns the memory id.
pub type MemoryHook = Arc<dyn Fn(&str, &str) -> Result<u64, String> + Send + Sync>;

impl Inner {
    fn set_state(
        &self,
        task_id: u64,
        state: TaskState,
        note: Option<String>,
        summary: Option<String>,
    ) {
        if let Ok(list) = self.store.list() {
            if let Some(mut t) = list.into_iter().find(|t| t.id == task_id) {
                if t.state.is_finished() {
                    return;
                }
                t.state = state;
                t.updated_at = now_secs();
                if note.is_some() {
                    t.last_note = note;
                }
                if summary.is_some() {
                    t.result_summary = summary;
                }
                let _ = self.store.update(&t);
            }
        }
        let _ = self
            .events
            .send(CoordinatorEvent::TaskStateChanged { task_id, state });
    }

    fn event(&self, task_id: u64, kind: &str, payload: Value) {
        let _ = self.store.add_event(&TaskEvent {
            task_id,
            ts: now_secs(),
            kind: kind.into(),
            payload_json: payload.to_string(),
        });
    }

    fn next_id(&self) -> u64 {
        self.ids.fetch_add(1, Ordering::SeqCst)
    }
}

#[derive(Clone)]
pub struct Coordinator {
    inner: Arc<Inner>,
    runner: Runner,
}

impl Coordinator {
    /// Where workers' and the voice assistant's memory proposals go.
    pub fn set_memory_hook(&self, hook: MemoryHook) {
        *self.inner.memory.lock().unwrap() = Some(hook);
    }

    /// Proposes a memory through the app (stored unconfirmed, the user is
    /// asked). Fails when the app set no hook.
    pub fn propose_memory(&self, text: &str, source: &str) -> Result<u64, String> {
        let hook = self.inner.memory.lock().unwrap().clone();
        hook.ok_or_else(|| "Memory is not available here.".to_string())
            .and_then(|h| h(text, source))
    }

    pub fn new(store: Arc<dyn TaskStore>, max_parallel_workers: usize, runner: Runner) -> Self {
        let start = store
            .list()
            .ok()
            .and_then(|l| l.iter().map(|t| t.id).max())
            .unwrap_or(0)
            + 1;
        let (events, _) = broadcast::channel(256);
        Self {
            inner: Arc::new(Inner {
                store,
                events,
                lease: ForegroundLease::new(),
                windows: WindowLocks::default(),
                pool: Arc::new(Semaphore::new(max_parallel_workers.max(1))),
                tasks: Mutex::new(HashMap::new()),
                confirmations: Mutex::new(HashMap::new()),
                questions: Mutex::new(HashMap::new()),
                ids: AtomicU64::new(start),
                auto_resume: AtomicBool::new(true),
                resume_after_ms: AtomicU64::new(DEFAULT_RESUME_AFTER_MS),
                memory: Mutex::new(None),
            }),
            runner,
        }
    }

    /// After a takeover, resume once the user has been idle for
    /// `resume_after_ms` (`auto_resume`), or wait for [`Self::resume_task`].
    pub fn set_takeover_policy(&self, auto_resume: bool, resume_after_ms: u64) {
        self.inner.auto_resume.store(auto_resume, Ordering::Relaxed);
        self.inner
            .resume_after_ms
            .store(resume_after_ms.clamp(200, 60_000), Ordering::Relaxed);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<CoordinatorEvent> {
        self.inner.events.subscribe()
    }

    pub fn lease(&self) -> Arc<ForegroundLease> {
        self.inner.lease.clone()
    }

    /// Starts a task; it waits in the queue while the pool is full.
    pub fn delegate_task(&self, goal: &str, title: Option<&str>, provider: &str) -> u64 {
        let id = self.inner.next_id();
        let now = now_secs();
        let title = title
            .map(str::to_string)
            .unwrap_or_else(|| goal.chars().take(60).collect());
        let _ = self.inner.store.insert(&TaskRecord {
            id,
            title,
            goal: goal.into(),
            state: TaskState::Queued,
            provider: provider.into(),
            created_at: now,
            updated_at: now,
            last_note: None,
            result_summary: None,
        });
        let cancel = CancellationToken::new();
        let (pause, paused) = watch::channel(false);
        self.inner.tasks.lock().unwrap().insert(
            id,
            TaskSlot {
                cancel: cancel.clone(),
                pause,
            },
        );
        let handle = TaskHandle {
            id,
            goal: goal.into(),
            cancel: cancel.clone(),
            paused,
            inner: self.inner.clone(),
            seen_takeovers: Arc::new(AtomicU64::new(u64::MAX)),
        };
        let inner = self.inner.clone();
        let runner = self.runner.clone();
        tokio::spawn(async move {
            let permit = tokio::select! {
                _ = cancel.cancelled() => None,
                p = inner.pool.clone().acquire_owned() => p.ok(),
            };
            let outcome = match permit {
                None => Outcome::Cancelled,
                Some(_permit) => {
                    inner.set_state(id, TaskState::Running, None, None);
                    tokio::select! {
                        o = runner(handle) => o,
                        _ = cancel.cancelled() => Outcome::Cancelled,
                    }
                }
            };
            let (state, success, summary) = match &outcome {
                Outcome::Done { summary, success } => (
                    if *success {
                        TaskState::Done
                    } else {
                        TaskState::Failed
                    },
                    *success,
                    summary.clone(),
                ),
                Outcome::Cancelled => (TaskState::Cancelled, false, "Stopped.".to_string()),
                Outcome::StepLimit => (
                    TaskState::Failed,
                    false,
                    "Stopped after too many steps.".to_string(),
                ),
                Outcome::Failed(why) => (TaskState::Failed, false, why.clone()),
            };
            inner.set_state(id, state, None, Some(summary.clone()));
            inner.tasks.lock().unwrap().remove(&id);
            let _ = inner.events.send(CoordinatorEvent::TaskFinished {
                task_id: id,
                success,
                summary,
            });
        });
        id
    }

    pub fn list_tasks(&self) -> Vec<TaskRecord> {
        self.inner.store.list().unwrap_or_default()
    }

    /// One task, or a one-line summary of all of them.
    pub fn task_status(&self, task_id: Option<u64>) -> String {
        let list = self.list_tasks();
        let line = |t: &TaskRecord| {
            format!(
                "#{} {} — {}{}",
                t.id,
                t.title,
                t.state.as_str(),
                t.last_note
                    .as_ref()
                    .map(|n| format!(" ({n})"))
                    .unwrap_or_default()
            )
        };
        match task_id {
            Some(id) => list
                .iter()
                .find(|t| t.id == id)
                .map(line)
                .unwrap_or_else(|| format!("No task #{id}.")),
            None if list.is_empty() => "No tasks.".into(),
            None => list.iter().map(line).collect::<Vec<_>>().join("\n"),
        }
    }

    pub fn cancel_task(&self, task_id: u64) -> bool {
        let found = self
            .inner
            .tasks
            .lock()
            .unwrap()
            .get(&task_id)
            .map(|s| s.cancel.cancel())
            .is_some();
        if found {
            self.drop_pending(Some(task_id));
        }
        found
    }

    pub fn pause_task(&self, task_id: u64) -> bool {
        let ok = self
            .inner
            .tasks
            .lock()
            .unwrap()
            .get(&task_id)
            .map(|s| s.pause.send(true).is_ok())
            .unwrap_or(false);
        if ok {
            self.inner.set_state(task_id, TaskState::Paused, None, None);
        }
        ok
    }

    pub fn resume_task(&self, task_id: u64) -> bool {
        let ok = self
            .inner
            .tasks
            .lock()
            .unwrap()
            .get(&task_id)
            .map(|s| s.pause.send(false).is_ok())
            .unwrap_or(false);
        if ok {
            self.inner
                .set_state(task_id, TaskState::Running, None, None);
        }
        ok
    }

    /// Double Escape or the Stop button: cancels every worker and queue.
    pub fn stop_all(&self) {
        for slot in self.inner.tasks.lock().unwrap().values() {
            slot.cancel.cancel();
        }
        self.drop_pending(None);
    }

    fn drop_pending(&self, task_id: Option<u64>) {
        let keep = |t: u64| task_id.is_some_and(|id| id != t);
        let mut c = self.inner.confirmations.lock().unwrap();
        let ids: Vec<u64> = c
            .iter()
            .filter(|(_, (p, _))| !keep(p.task_id))
            .map(|(k, _)| *k)
            .collect();
        for id in ids {
            if let Some((_, tx)) = c.remove(&id) {
                let _ = tx.send(Verdict::Rejected);
            }
        }
        drop(c);
        let mut q = self.inner.questions.lock().unwrap();
        let ids: Vec<u64> = q
            .iter()
            .filter(|(_, (p, _))| !keep(p.task_id))
            .map(|(k, _)| *k)
            .collect();
        for id in ids {
            if let Some((_, tx)) = q.remove(&id) {
                let _ = tx.send(None);
            }
        }
    }

    pub fn pending_confirmations(&self) -> Vec<PendingConfirmation> {
        let mut v: Vec<_> = self
            .inner
            .confirmations
            .lock()
            .unwrap()
            .values()
            .map(|(p, _)| p.clone())
            .collect();
        v.sort_by_key(|p| p.id);
        v
    }

    pub fn pending_questions(&self) -> Vec<PendingQuestion> {
        let mut v: Vec<_> = self
            .inner
            .questions
            .lock()
            .unwrap()
            .values()
            .map(|(p, _)| p.clone())
            .collect();
        v.sort_by_key(|p| p.id);
        v
    }

    /// Resolves a confirmation from the user's own answer. Answers that are
    /// not the user's (or are ignored by the rules) leave it waiting.
    pub fn answer_confirmation(&self, id: u64, answer: AnswerSource) -> bool {
        let verdict = judge(&answer);
        if verdict == Verdict::Ignored {
            return false;
        }
        let Some((p, tx)) = self.inner.confirmations.lock().unwrap().remove(&id) else {
            return false;
        };
        let approved = verdict == Verdict::Approved;
        let _ = self
            .inner
            .events
            .send(CoordinatorEvent::ConfirmationResolved { id, approved });
        self.inner.event(
            p.task_id,
            "confirmation",
            json!({ "action": p.action, "approved": approved }),
        );
        let _ = tx.send(verdict);
        true
    }

    /// A confirmation for the voice front agent, which is not a task
    /// (task id FRONT_TASK_ID). Same queue, card and answer path as a
    /// worker's; only the user's own answer resolves it. Rejected on cancel.
    pub async fn confirm_front(
        &self,
        action: &str,
        reason: &str,
        target: Option<ConfirmTarget>,
        cancel: CancellationToken,
    ) -> Verdict {
        let id = self.inner.next_id();
        let (tx, rx) = oneshot::channel();
        let pending = PendingConfirmation {
            id,
            task_id: FRONT_TASK_ID,
            action: action.into(),
            reason: reason.into(),
            target: target.clone(),
        };
        self.inner
            .confirmations
            .lock()
            .unwrap()
            .insert(id, (pending, tx));
        let _ = self
            .inner
            .events
            .send(CoordinatorEvent::ConfirmationRequested {
                id,
                task_id: FRONT_TASK_ID,
                action: action.into(),
                reason: reason.into(),
                target,
            });
        let v = tokio::select! {
            _ = cancel.cancelled() => Verdict::Rejected,
            r = rx => r.unwrap_or(Verdict::Rejected),
        };
        if self
            .inner
            .confirmations
            .lock()
            .unwrap()
            .remove(&id)
            .is_some()
        {
            let _ = self
                .inner
                .events
                .send(CoordinatorEvent::ConfirmationResolved {
                    id,
                    approved: false,
                });
        }
        v
    }

    /// The user's answer to a worker's question (newest open question of that task).
    pub fn answer_worker(&self, task_id: u64, answer: &str) -> bool {
        let mut q = self.inner.questions.lock().unwrap();
        let Some(id) = q
            .iter()
            .filter(|(_, (p, _))| p.task_id == task_id)
            .map(|(k, _)| *k)
            .max()
        else {
            return false;
        };
        let (_, tx) = q.remove(&id).unwrap();
        let _ = tx.send(Some(answer.to_string()));
        true
    }
}

impl TaskHandle {
    pub fn note(&self, text: &str) {
        self.inner
            .set_state(self.id, TaskState::Running, Some(text.to_string()), None);
    }

    pub fn event(&self, kind: &str, payload: Value) {
        self.inner.event(self.id, kind, payload);
    }

    pub fn lease(&self) -> Arc<ForegroundLease> {
        self.inner.lease.clone()
    }

    /// Same as [`Coordinator::pause_task`], from inside the task.
    fn pause_self(&self) {
        let sent = self
            .inner
            .tasks
            .lock()
            .unwrap()
            .get(&self.id)
            .map(|s| s.pause.send(true).is_ok())
            .unwrap_or(false);
        if sent {
            self.inner.set_state(self.id, TaskState::Paused, None, None);
        }
    }

    async fn wait_unpaused(&self) -> bool {
        let mut p = self.paused.clone();
        loop {
            if self.cancel.is_cancelled() {
                return false;
            }
            if !*p.borrow() {
                return true;
            }
            tokio::select! {
                _ = self.cancel.cancelled() => return false,
                r = p.changed() => if r.is_err() { return false },
            }
        }
    }
}

/// The coordinator's side of a worker's user channel: confirmations and
/// questions go into the coordinator queues; reports update the task note.
impl UserChannel for TaskHandle {
    async fn confirm(&self, req: ConfirmationRequest) -> Verdict {
        let id = self.inner.next_id();
        let (tx, rx) = oneshot::channel();
        let pending = PendingConfirmation {
            id,
            task_id: self.id,
            action: req.action.clone(),
            reason: req.reason.clone(),
            target: req.card_target.clone(),
        };
        self.inner
            .confirmations
            .lock()
            .unwrap()
            .insert(id, (pending, tx));
        self.inner.set_state(
            self.id,
            TaskState::WaitingUser,
            Some(req.reason.clone()),
            None,
        );
        let _ = self
            .inner
            .events
            .send(CoordinatorEvent::ConfirmationRequested {
                id,
                task_id: self.id,
                action: req.action,
                reason: req.reason,
                target: req.card_target,
            });
        let v = tokio::select! {
            _ = self.cancel.cancelled() => Verdict::Rejected,
            r = rx => r.unwrap_or(Verdict::Rejected),
        };
        self.inner.confirmations.lock().unwrap().remove(&id);
        if !self.cancel.is_cancelled() {
            self.inner
                .set_state(self.id, TaskState::Running, None, None);
        }
        // Clicking or typing the answer is the user's own input, not a
        // takeover: start counting again from here.
        self.seen_takeovers.store(u64::MAX, Ordering::Release);
        v
    }

    async fn ask(&self, question: &str, options: &[String]) -> Option<String> {
        let id = self.inner.next_id();
        let (tx, rx) = oneshot::channel();
        let p = PendingQuestion {
            id,
            task_id: self.id,
            question: question.into(),
            options: options.to_vec(),
        };
        self.inner.questions.lock().unwrap().insert(id, (p, tx));
        self.inner.set_state(
            self.id,
            TaskState::WaitingUser,
            Some(question.to_string()),
            None,
        );
        let _ = self.inner.events.send(CoordinatorEvent::Question {
            id,
            task_id: self.id,
            question: question.into(),
            options: options.to_vec(),
        });
        let a = tokio::select! {
            _ = self.cancel.cancelled() => None,
            r = rx => r.ok().flatten(),
        };
        if !self.cancel.is_cancelled() {
            self.inner
                .set_state(self.id, TaskState::Running, None, None);
        }
        // Clicking or typing the answer is the user's own input, not a
        // takeover: start counting again from here.
        self.seen_takeovers.store(u64::MAX, Ordering::Release);
        a
    }

    fn report(&self, text: &str) {
        self.note(text);
        let _ = self.inner.events.send(CoordinatorEvent::Report {
            task_id: self.id,
            text: text.into(),
        });
    }

    fn remember(&self, text: &str) -> Result<u64, String> {
        let hook = self.inner.memory.lock().unwrap().clone();
        hook.ok_or_else(|| "Memory is not available here.".to_string())
            .and_then(|h| h(text, "task"))
    }
}

/// Task id used for the voice front agent's own confirmations.
pub const FRONT_TASK_ID: u64 = 0;

/// Idle time after a takeover before the task continues (auto resume).
pub const DEFAULT_RESUME_AFTER_MS: u64 = 1500;

/// Error prefix of an action the user interrupted with their own input.
pub const USER_TAKEOVER: &str = "user_takeover";

/// Wraps an executor with the coordinator's scheduling: foreground calls hold
/// the lease, background calls lock their window, nothing runs while the task
/// is paused, and nothing runs after a cancel or `stop_all`.
pub struct ScheduledExecutor<E: Executor> {
    pub inner: E,
    pub task: TaskHandle,
    pub priority: Priority,
}

impl<E: Executor> ScheduledExecutor<E> {
    /// True once per takeover this task has not handled yet.
    fn took_over(&self) -> bool {
        let now = self.inner.takeovers();
        let seen = self.task.seen_takeovers.swap(now, Ordering::AcqRel);
        seen != u64::MAX && seen != now
    }

    /// The user has the mouse and keyboard: pause until they have been idle
    /// long enough (auto resume) or press Resume. False when cancelled.
    async fn yield_to_user(&self) -> bool {
        let t = &self.task;
        let send = |paused: bool| {
            let _ = t.inner.events.send(CoordinatorEvent::UserTakeover {
                task_id: t.id,
                paused,
            });
        };
        send(true);
        t.event("takeover", json!({ "paused": true }));
        let resumed = if t.inner.auto_resume.load(Ordering::Relaxed) {
            t.inner.set_state(t.id, TaskState::Paused, None, None);
            let after = t.inner.resume_after_ms.load(Ordering::Relaxed);
            loop {
                if t.cancel.is_cancelled() {
                    break false;
                }
                if self.inner.user_idle_ms() >= after {
                    break true;
                }
                tokio::select! {
                    _ = t.cancel.cancelled() => break false,
                    _ = tokio::time::sleep(Duration::from_millis(50)) => {}
                }
            }
        } else {
            t.pause_self();
            t.wait_unpaused().await
        };
        t.seen_takeovers
            .store(self.inner.takeovers(), Ordering::Release);
        send(false);
        // A manual Pause pressed meanwhile still holds the task.
        if !resumed || !t.wait_unpaused().await {
            return false;
        }
        t.inner.set_state(t.id, TaskState::Running, None, None);
        t.event("takeover", json!({ "paused": false }));
        true
    }

    async fn after_takeover(&self, error: String) -> Result<String, String> {
        if self.yield_to_user().await {
            Err(format!(
                "{error} The user had control and has stopped; observe the screen again before the next action."
            ))
        } else {
            Err("cancelled".into())
        }
    }
}

impl<E: Executor> Executor for ScheduledExecutor<E> {
    fn takeovers(&self) -> u64 {
        self.inner.takeovers()
    }
    fn phone(&self) -> Option<pointhand_phone::Phone<Box<dyn pointhand_phone::AdbRunner>>> {
        self.inner.phone()
    }
    fn user_idle_ms(&self) -> u64 {
        self.inner.user_idle_ms()
    }
    async fn observe(&self) -> Result<Observation, String> {
        self.inner.observe().await
    }
    fn context(&self, tool: &str, args: &Value, obs: &Observation) -> ActionContext {
        self.inner.context(tool, args, obs)
    }
    async fn focus(&self) -> FocusState {
        self.inner.focus().await
    }
    async fn execute(&self, tool: &str, args: &Value) -> Result<String, String> {
        if !self.task.wait_unpaused().await {
            return Err("cancelled".into());
        }
        let result = match tools::needs(tool, args) {
            Needs::None => self.inner.execute(tool, args).await,
            Needs::Background => {
                let window = args.get("window_id").and_then(Value::as_i64).unwrap_or(0);
                let _g = self.task.inner.windows.lock(window).await;
                if self.task.cancel.is_cancelled() {
                    return Err("cancelled".into());
                }
                self.inner.execute(tool, args).await
            }
            Needs::Foreground => {
                let lease = self.task.inner.lease.clone();
                let Some(_g) = lease
                    .acquire(self.task.id, self.priority, &self.task.cancel)
                    .await
                else {
                    return Err("cancelled".into());
                };
                if self.task.cancel.is_cancelled() {
                    return Err("cancelled".into());
                }
                if self.took_over() {
                    drop(_g);
                    return self
                        .after_takeover(format!(
                            "{USER_TAKEOVER}: the user used the mouse or keyboard before this action, so it did not run."
                        ))
                        .await;
                }
                match self.inner.execute(tool, args).await {
                    Err(e) if e.starts_with(USER_TAKEOVER) => {
                        drop(_g);
                        return self.after_takeover(e).await;
                    }
                    other => other,
                }
            }
        };
        self.task
            .event("action", json!({ "tool": tool, "ok": result.is_ok() }));
        result
    }
}

#[cfg(test)]
mod tests;

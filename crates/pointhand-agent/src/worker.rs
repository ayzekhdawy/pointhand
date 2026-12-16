// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! The step worker: observe → step → policy → (confirm) → execute → verify,
//! until `done`, the step limit (default 40), cancellation, or 3 failures in
//! a row.

use std::future::Future;

use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::confirm::{target_unchanged, ConfirmTarget, TargetSnapshot, Verdict};
use crate::elements::{check_choice, Pick};
use crate::observe::Observation;
use crate::policy::{ActionContext, Policy, Risk};
use crate::prompt::WORKER_SYSTEM_PROMPT;
use crate::provider::{Part, Role, Step, StepProvider, StepRequest, Turn};
use crate::tools;
use crate::verify::{self, Check, FocusState};

/// Desktop access, implemented by the app on top of `pointhand-core`.
pub trait Executor: Send + Sync {
    fn observe(&self) -> impl Future<Output = Result<Observation, String>> + Send;
    /// Window and element facts the policy needs for this call.
    fn context(&self, tool: &str, args: &Value, obs: &Observation) -> ActionContext;
    fn execute(
        &self,
        tool: &str,
        args: &Value,
    ) -> impl Future<Output = Result<String, String>> + Send;
    fn focus(&self) -> impl Future<Output = FocusState> + Send;
    /// How many times the user has taken over with their own mouse or
    /// keyboard (only ever grows). Executors without a physical-input
    /// monitor report 0.
    fn takeovers(&self) -> u64 {
        0
    }
    /// Milliseconds since the user last touched the mouse or keyboard.
    fn user_idle_ms(&self) -> u64 {
        u64::MAX
    }
    /// An Android phone for the phone_* tools, when adb is available. None
    /// (the default) leaves the phone tools out of the worker's table.
    fn phone(&self) -> Option<pointhand_phone::Phone<Box<dyn pointhand_phone::AdbRunner>>> {
        None
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConfirmationRequest {
    pub action: String,
    pub reason: String,
    pub target: TargetSnapshot,
    /// Shown on the card; lets the user ask to see the target again.
    pub card_target: Option<ConfirmTarget>,
}

/// The user, through the UI (and later the voice front agent).
pub trait UserChannel: Send + Sync {
    fn confirm(&self, req: ConfirmationRequest) -> impl Future<Output = Verdict> + Send;
    fn ask(
        &self,
        question: &str,
        options: &[String],
    ) -> impl Future<Output = Option<String>> + Send;
    fn report(&self, text: &str);
    /// Proposes a memory; it is kept only after the user confirms a card.
    fn remember(&self, _text: &str) -> Result<u64, String> {
        Err("Memory is not available here.".into())
    }
}

#[derive(Clone, Debug)]
pub struct WorkerConfig {
    pub max_steps: usize,
    pub max_failures: usize,
    /// The user's custom instructions (Settings → Agent), capped.
    pub instructions: String,
    /// Keep focus in PointHand: prefer background input.
    pub keep_focus: bool,
    /// Confirmed memories chosen for this task (memory::memory_block).
    pub memory: String,
}

impl Default for WorkerConfig {
    fn default() -> Self {
        Self {
            max_steps: 40,
            max_failures: 3,
            instructions: String::new(),
            keep_focus: false,
            memory: String::new(),
        }
    }
}

impl WorkerConfig {
    /// The worker's system prompt with the user's settings applied.
    pub fn system_prompt(&self) -> String {
        let mut base = if self.keep_focus {
            format!("{WORKER_SYSTEM_PROMPT}\n{}", crate::prompt::KEEP_FOCUS_NOTE)
        } else {
            WORKER_SYSTEM_PROMPT.to_string()
        };
        if !self.memory.is_empty() {
            base = format!("{base}\n\n{}", self.memory);
        }
        crate::prompt::with_user_instructions(&base, &self.instructions)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Done { summary: String, success: bool },
    Cancelled,
    StepLimit,
    Failed(String),
}

/// What happened at one step. Action names and outcomes only: no typed text.
#[derive(Clone, Debug, PartialEq)]
pub struct StepRecord {
    pub tool: String,
    pub result: &'static str,
}

fn snapshot(obs: &Observation, ctx: &ActionContext) -> TargetSnapshot {
    TargetSnapshot {
        window_id: obs.window_id,
        process: obs.process.clone(),
        title: obs.title.clone(),
        element_name: ctx.element.as_ref().map(|e| e.name.clone()),
    }
}

fn describe(tool: &str, ctx: &ActionContext) -> String {
    match &ctx.element {
        Some(e) => format!("{tool} on \"{}\"", e.name),
        None => tool.to_string(),
    }
}

/// Annotation ids for the target shown while the user decides.
pub const CONFIRM_MARKS: [&str; 2] = ["ph-confirm-target", "ph-confirm-text"];

pub struct Worker<'a, P: StepProvider, E: Executor, U: UserChannel> {
    pub goal: String,
    pub provider: &'a P,
    pub exec: &'a E,
    pub user: &'a U,
    pub policy: &'a Policy,
    pub config: WorkerConfig,
}

impl<P: StepProvider, E: Executor, U: UserChannel> Worker<'_, P, E, U> {
    /// Frames the target element on screen with the planned action while
    /// the user decides. Returns true when something was drawn.
    async fn show_target(
        &self,
        name: &str,
        args: &Value,
        obs: &Observation,
        ctx: &ActionContext,
    ) -> bool {
        let (Some(window_id), Some(index), Some(_)) = (
            obs.window_id,
            args.get("element_index").and_then(Value::as_u64),
            ctx.element.as_ref(),
        ) else {
            return false;
        };
        let marks = json!({
            "window_id": window_id,
            "annotations": [
                { "id": CONFIRM_MARKS[0], "kind": "highlight", "element_index": index },
                { "id": CONFIRM_MARKS[1], "kind": "text", "element_index": index, "text": describe(name, ctx) },
            ],
        });
        self.exec.execute("annotate", &marks).await.is_ok()
    }

    pub async fn run(&self, cancel: &CancellationToken) -> (Outcome, Vec<StepRecord>) {
        let mut records = Vec::new();
        let mut turns: Vec<Turn> = Vec::new();
        let system = self.config.system_prompt();
        let mut failures = 0usize;
        let mut table = tools::table();
        if self.exec.phone().is_some() {
            table.extend(tools::phone_specs());
        }
        let mut pending_result: Option<Part> = None;

        for _ in 0..self.config.max_steps {
            if cancel.is_cancelled() {
                return (Outcome::Cancelled, records);
            }
            let obs = match self.exec.observe().await {
                Ok(o) => o,
                Err(e) => {
                    return (
                        Outcome::Failed(format!("Could not see the window: {e}")),
                        records,
                    )
                }
            };
            // Only the newest screenshot goes to the model.
            for t in turns.iter_mut() {
                t.parts.retain(|p| !matches!(p, Part::Jpeg(_)));
            }
            let mut parts = Vec::new();
            if let Some(r) = pending_result.take() {
                parts.push(r);
            }
            if turns.is_empty() {
                parts.push(Part::Text(format!("Task from the user: {}", self.goal)));
            }
            parts.push(Part::Text(obs.to_text()));
            if let Some(j) = &obs.jpeg {
                parts.push(Part::Jpeg(base64_encode(j)));
            }
            turns.push(Turn {
                role: Role::User,
                parts,
            });

            let req = StepRequest {
                system: system.clone(),
                tools: table.clone(),
                turns: turns.clone(),
            };
            let step = match self.provider.next_step(&req, cancel).await {
                Ok(s) => s,
                Err(crate::provider::ProviderError::Cancelled) => {
                    return (Outcome::Cancelled, records)
                }
                Err(e) => {
                    failures += 1;
                    if failures >= self.config.max_failures {
                        return (Outcome::Failed(e.to_string()), records);
                    }
                    turns.pop();
                    continue;
                }
            };
            let (id, name, args) = match step {
                Step::Tool { id, name, args } => (id, name, args),
                Step::Text(t) => {
                    turns.push(Turn {
                        role: Role::Assistant,
                        parts: vec![Part::Text(t)],
                    });
                    turns.push(Turn {
                        role: Role::User,
                        parts: vec![Part::Text("Call exactly one tool.".into())],
                    });
                    failures += 1;
                    if failures >= self.config.max_failures {
                        return (
                            Outcome::Failed("The model stopped calling tools.".into()),
                            records,
                        );
                    }
                    continue;
                }
            };
            turns.push(Turn {
                role: Role::Assistant,
                parts: vec![Part::ToolCall {
                    id: id.clone(),
                    name: name.clone(),
                    args: args.clone(),
                }],
            });
            let (result, ok) = self.handle(&name, &args, &obs, cancel).await;
            match result {
                Handled::Finish(o) => {
                    records.push(StepRecord {
                        tool: name,
                        result: "done",
                    });
                    return (o, records);
                }
                Handled::Reply(text, label) => {
                    records.push(StepRecord {
                        tool: name.clone(),
                        result: label,
                    });
                    pending_result = Some(Part::ToolResult { id, name, text });
                }
            }
            if ok {
                failures = 0;
            } else {
                failures += 1;
                if failures >= self.config.max_failures {
                    return (
                        Outcome::Failed("Three steps in a row did not work.".into()),
                        records,
                    );
                }
            }
        }
        (Outcome::StepLimit, records)
    }

    /// A phone_* call: judged by the phone policy, R2 on the usual card,
    /// adb work off the async threads. Phone actions never need the
    /// desktop's foreground lease.
    async fn handle_phone(
        &self,
        name: &str,
        args: &Value,
        cancel: &CancellationToken,
    ) -> (Handled, bool) {
        use crate::phone_tools::{act, refusal, text_reply, Plan, PlanEnv};
        if self.exec.phone().is_none() {
            return (
                Handled::Reply(
                    "No phone tools: adb is not available (Settings → Phones).".into(),
                    "no_phone",
                ),
                false,
            );
        }
        let choices = crate::user_policy::UserPolicy::load();
        let env = PlanEnv {
            autonomy: choices.autonomy,
            dev: choices.dev(),
            blocked_packages: choices.phone.blocked_packages.clone(),
        };
        let first = match plan_phone(self.exec.phone(), name, args, &env).await {
            Ok(Plan::Read(v)) => return (Handled::Reply(text_reply(v), "phone_read"), true),
            Ok(Plan::Act(p)) => p,
            Err(e) => return (Handled::Reply(format!("Failed: {e}"), "failed"), false),
        };
        match first.decision.risk {
            Risk::R3 => {
                return (
                    Handled::Reply(
                        format!(
                            "Refused: {} Do not try another way.",
                            refusal(&first.decision)
                        ),
                        "refused",
                    ),
                    false,
                )
            }
            Risk::R2 => {
                let verdict = self
                    .user
                    .confirm(ConfirmationRequest {
                        action: format!("Phone: {}", first.what),
                        reason: first.decision.reason.clone(),
                        target: crate::confirm::TargetSnapshot {
                            window_id: None,
                            process: first.app.clone(),
                            title: format!("Phone {}", first.serial),
                            element_name: first.target.as_ref().map(|t| t.name.clone()),
                        },
                        card_target: None,
                    })
                    .await;
                if cancel.is_cancelled() {
                    return (Handled::Finish(Outcome::Cancelled), true);
                }
                if verdict != Verdict::Approved {
                    return (
                        Handled::Reply("The user declined. Do not do this.".into(), "declined"),
                        true,
                    );
                }
                // Re-check the phone right before acting.
                match plan_phone(self.exec.phone(), name, args, &env).await {
                    Ok(Plan::Act(now)) if first.same_target(&now) => {}
                    _ => {
                        return (
                            Handled::Reply(
                                "Not done: the phone's screen changed after the user approved."
                                    .into(),
                                "target_changed",
                            ),
                            false,
                        )
                    }
                }
            }
            Risk::R0 | Risk::R1 => {}
        }
        if cancel.is_cancelled() {
            return (Handled::Finish(Outcome::Cancelled), true);
        }
        let Some(phone) = self.exec.phone() else {
            return (
                Handled::Reply("Failed: the phone went away.".into(), "failed"),
                false,
            );
        };
        let p = first.clone();
        let done = tokio::task::spawn_blocking(move || act(&phone, &p))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
        match done {
            Ok(v) => (Handled::Reply(text_reply(v), "phone_done"), true),
            Err(e) => (Handled::Reply(format!("Failed: {e}"), "failed"), false),
        }
    }

    async fn handle(
        &self,
        name: &str,
        args: &Value,
        obs: &Observation,
        cancel: &CancellationToken,
    ) -> (Handled, bool) {
        match name {
            "done" => {
                let summary = args["summary"].as_str().unwrap_or_default().to_string();
                let success = args["success"].as_bool().unwrap_or(true);
                return (Handled::Finish(Outcome::Done { summary, success }), true);
            }
            "remember" => {
                let reply = match self
                    .user
                    .remember(args["text"].as_str().unwrap_or_default())
                {
                    Ok(_) => {
                        "Proposed. The user is asked to confirm it; do not wait for the answer."
                            .to_string()
                    }
                    Err(e) => format!("Not remembered: {e}"),
                };
                return (Handled::Reply(reply, "remember"), true);
            }
            "report" => {
                self.user.report(args["text"].as_str().unwrap_or_default());
                return (
                    Handled::Reply("Shown to the user.".into(), "reported"),
                    true,
                );
            }
            "ask_user" => {
                let options: Vec<String> = args["options"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();
                let answer = self
                    .user
                    .ask(args["question"].as_str().unwrap_or_default(), &options)
                    .await;
                return match answer {
                    Some(a) => (
                        Handled::Reply(format!("The user answered: {a}"), "answered"),
                        true,
                    ),
                    None => (
                        Handled::Finish(Outcome::Done {
                            summary: "Stopped: no answer from you.".into(),
                            success: false,
                        }),
                        true,
                    ),
                };
            }
            _ => {}
        }
        if crate::phone_tools::WORKER_PHONE_TOOLS.contains(&name) {
            return self.handle_phone(name, args, cancel).await;
        }
        if !tools::WORKER_DESKTOP_TOOLS.contains(&name) {
            return (
                Handled::Reply(format!("Unknown tool {name}."), "unknown_tool"),
                false,
            );
        }
        // Element numbers must come from the latest list and fit the user's words.
        if let Some(idx) = args.get("element_index").and_then(Value::as_u64) {
            let element = match obs.table.resolve(obs.table.generation, idx as usize) {
                Ok(e) => e,
                Err(r) => return (Handled::Reply(format!("Refused: element {idx} is not usable ({r:?}). Pick a number from the latest list."), "bad_element"), false),
            };
            match check_choice(&obs.table, element, &self.goal) {
                Ok(()) => {}
                Err(Pick::Ask(a, b)) => {
                    let q = format!("\"{}\" or \"{}\"?", a.name, b.name);
                    let answer = self.user.ask(&q, &[a.name.clone(), b.name.clone()]).await;
                    let text = match answer {
                        Some(ans) => format!("Not done. The user chose: {ans}"),
                        None => "Not done. The user did not choose.".into(),
                    };
                    return (Handled::Reply(text, "asked_tie"), true);
                }
                Err(Pick::One(better)) => {
                    return (
                        Handled::Reply(
                            format!(
                                "Not done: \"{}\" does not match the request; [{}] \"{}\" does.",
                                element.name, better.index, better.name
                            ),
                            "mismatch",
                        ),
                        false,
                    );
                }
                Err(Pick::None) => {}
            }
        }
        let ctx = self.exec.context(name, args, obs);
        let decision = self.policy.classify(name, args, &ctx);
        match decision.risk {
            Risk::R3 => {
                return (
                    Handled::Reply(
                        format!("Refused: {}. Do not try another way.", decision.reason),
                        "refused",
                    ),
                    false,
                )
            }
            Risk::R2 => {
                let approved_target = snapshot(obs, &ctx);
                let shown = self.show_target(name, args, obs, &ctx).await;
                let verdict = self
                    .user
                    .confirm(ConfirmationRequest {
                        action: describe(name, &ctx),
                        reason: decision.reason.clone(),
                        target: approved_target.clone(),
                        card_target: Some(card_target(args, obs, &ctx)),
                    })
                    .await;
                if shown {
                    let _ = self
                        .exec
                        .execute("clear_annotations", &json!({ "ids": CONFIRM_MARKS }))
                        .await;
                }
                if cancel.is_cancelled() {
                    return (Handled::Finish(Outcome::Cancelled), true);
                }
                if verdict != Verdict::Approved {
                    return (
                        Handled::Reply("The user declined. Do not do this.".into(), "declined"),
                        true,
                    );
                }
                // Re-check the target right before acting.
                let now = match self.exec.observe().await {
                    Ok(o) => o,
                    Err(e) => {
                        return (
                            Handled::Reply(
                                format!("Not done: could not re-check the target ({e})."),
                                "recheck_failed",
                            ),
                            false,
                        )
                    }
                };
                let now_ctx = self.exec.context(name, args, &now);
                if !target_unchanged(&approved_target, &snapshot(&now, &now_ctx)) {
                    return (
                        Handled::Reply(
                            "Not done: the target changed after the user approved.".into(),
                            "target_changed",
                        ),
                        false,
                    );
                }
            }
            Risk::R0 | Risk::R1 => {}
        }
        if cancel.is_cancelled() {
            return (Handled::Finish(Outcome::Cancelled), true);
        }
        match self.exec.execute(name, args).await {
            Err(e) => (Handled::Reply(format!("Failed: {e}"), "failed"), false),
            Ok(text) => {
                let check = if matches!(name, "type_text" | "paste" | "set_value") {
                    verify::after_text(obs.window_id, &self.exec.focus().await)
                } else if matches!(name, "click" | "press_key") {
                    verify::after_pointer(obs.window_id, &self.exec.focus().await)
                } else {
                    Check::Ok
                };
                match check.explain() {
                    None => (Handled::Reply(text, "ok"), true),
                    Some(why) => (Handled::Finish(Outcome::Failed(why)), false),
                }
            }
        }
    }
}

/// Judges a phone call off the async threads (adb blocks).
async fn plan_phone(
    phone: Option<pointhand_phone::Phone<Box<dyn pointhand_phone::AdbRunner>>>,
    name: &str,
    args: &Value,
    env: &crate::phone_tools::PlanEnv,
) -> Result<crate::phone_tools::Plan, String> {
    let phone = phone.ok_or("adb is not available (Settings → Phones)")?;
    let (name, args, env) = (name.to_string(), args.clone(), env.clone());
    tokio::task::spawn_blocking(move || crate::phone_tools::plan_tool(&phone, &name, &args, &env))
        .await
        .map_err(|e| e.to_string())?
}

enum Handled {
    Reply(String, &'static str),
    Finish(Outcome),
}

fn base64_encode(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// A scripted tool step, for tests and examples.
pub fn tool(name: &str, args: Value) -> Step {
    Step::Tool {
        id: format!("call-{name}"),
        name: name.into(),
        args,
    }
}

/// The confirmation card's target: window, element number and name.
pub fn card_target(args: &Value, obs: &Observation, ctx: &ActionContext) -> ConfirmTarget {
    let element = ctx.element.as_ref();
    ConfirmTarget {
        window_id: obs.window_id,
        element_index: element.and(args.get("element_index").and_then(Value::as_u64)),
        role: element.map(|e| e.role.clone()),
        element: element.map(|e| e.name.clone()),
        app: obs.process.clone(),
        title: obs.title.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elements::{Element, ElementTable};
    use crate::policy::{ElementInfo, WindowInfo};
    use crate::provider::ProviderError;
    use serde_json::json;
    use std::sync::Mutex;

    struct Script(Mutex<Vec<Result<Step, ProviderError>>>);
    impl Script {
        fn new(steps: Vec<Step>) -> Self {
            let mut v: Vec<_> = steps.into_iter().map(Ok).collect();
            v.reverse();
            Self(Mutex::new(v))
        }
    }
    impl StepProvider for Script {
        async fn next_step(
            &self,
            _req: &StepRequest,
            cancel: &CancellationToken,
        ) -> Result<Step, ProviderError> {
            if cancel.is_cancelled() {
                return Err(ProviderError::Cancelled);
            }
            self.0
                .lock()
                .unwrap()
                .pop()
                .unwrap_or(Ok(Step::Text("out of script".into())))
        }
    }

    struct Desk {
        process: String,
        elements: Vec<Element>,
        executed: Mutex<Vec<String>>,
        focus: FocusState,
        fail: bool,
        switch_after_confirm: bool,
        observed: Mutex<u32>,
        adb: Option<std::sync::Arc<pointhand_phone::fake::FakeAdb>>,
    }

    /// Lets every phone() call share one fake adb, so the test can read the
    /// calls afterwards.
    struct SharedAdb(std::sync::Arc<pointhand_phone::fake::FakeAdb>);
    impl pointhand_phone::AdbRunner for SharedAdb {
        fn run(
            &self,
            args: &[String],
            timeout: std::time::Duration,
        ) -> pointhand_phone::Result<pointhand_phone::AdbOutput> {
            self.0.run(args, timeout)
        }
    }
    impl Desk {
        fn new(process: &str) -> Self {
            Desk {
                process: process.into(),
                elements: vec![
                    el("Button", "Gönder"),
                    el("Edit", "Konu"),
                    el("Button", "Save"),
                    el("MenuItem", "Save"),
                ],
                executed: Mutex::new(vec![]),
                focus: FocusState {
                    window_id: Some(1),
                    process: process.into(),
                    role: "Edit".into(),
                    editable: true,
                },
                fail: false,
                switch_after_confirm: false,
                observed: Mutex::new(0),
                adb: None,
            }
        }
    }
    fn el(role: &str, name: &str) -> Element {
        Element {
            index: 0,
            role: role.into(),
            name: name.into(),
            value: None,
            is_password: false,
            enabled: true,
            rect: (0, 0, 1, 1),
        }
    }
    impl Executor for Desk {
        async fn observe(&self) -> Result<Observation, String> {
            let mut n = self.observed.lock().unwrap();
            *n += 1;
            let id = if self.switch_after_confirm && *n > 1 {
                2
            } else {
                1
            };
            Ok(Observation {
                window_id: Some(id),
                title: "W".into(),
                process: self.process.clone(),
                jpeg: Some(vec![1, 2, 3]),
                table: ElementTable::new(7, self.elements.clone()),
            })
        }
        fn context(&self, _tool: &str, args: &Value, obs: &Observation) -> ActionContext {
            let element = args
                .get("element_index")
                .and_then(Value::as_u64)
                .and_then(|i| obs.table.resolve(obs.table.generation, i as usize).ok())
                .map(|e| ElementInfo {
                    role: e.role.clone(),
                    name: e.name.clone(),
                    is_password: e.is_password,
                });
            ActionContext {
                window: Some(WindowInfo {
                    title: obs.title.clone(),
                    process: obs.process.clone(),
                    ..Default::default()
                }),
                element,
                allow_list: None,
                blocked_apps: None,
                scope: None,
                shell_lists: None,
                dev: Default::default(),
                autonomy: None,
            }
        }
        async fn execute(&self, tool: &str, _args: &Value) -> Result<String, String> {
            self.executed.lock().unwrap().push(tool.into());
            if self.fail {
                Err("boom".into())
            } else {
                Ok("ok".into())
            }
        }
        async fn focus(&self) -> FocusState {
            self.focus.clone()
        }
        fn phone(&self) -> Option<pointhand_phone::Phone<Box<dyn pointhand_phone::AdbRunner>>> {
            self.adb.as_ref().map(|a| {
                pointhand_phone::Phone::new(
                    Box::new(SharedAdb(a.clone())) as Box<dyn pointhand_phone::AdbRunner>
                )
            })
        }
    }

    struct User {
        verdict: Verdict,
        answer: Option<String>,
        asked: Mutex<Vec<String>>,
        confirms: Mutex<u32>,
    }
    impl User {
        fn new(verdict: Verdict) -> Self {
            User {
                verdict,
                answer: Some("Save".into()),
                asked: Mutex::new(vec![]),
                confirms: Mutex::new(0),
            }
        }
    }
    impl UserChannel for User {
        async fn confirm(&self, _req: ConfirmationRequest) -> Verdict {
            *self.confirms.lock().unwrap() += 1;
            self.verdict.clone()
        }
        async fn ask(&self, q: &str, _o: &[String]) -> Option<String> {
            self.asked.lock().unwrap().push(q.into());
            self.answer.clone()
        }
        fn report(&self, _t: &str) {}
    }

    async fn run(
        goal: &str,
        steps: Vec<Step>,
        desk: &Desk,
        user: &User,
    ) -> (Outcome, Vec<StepRecord>) {
        let p = Script::new(steps);
        let policy = Policy::standard();
        let w = Worker {
            goal: goal.into(),
            provider: &p,
            exec: desk,
            user,
            policy: &policy,
            config: WorkerConfig::default(),
        };
        w.run(&CancellationToken::new()).await
    }

    fn phone_desk(adb: pointhand_phone::fake::FakeAdb) -> Desk {
        let mut desk = Desk::new("notepad.exe");
        desk.adb = Some(std::sync::Arc::new(adb));
        desk
    }

    fn banking() -> pointhand_phone::fake::FakeAdb {
        pointhand_phone::fake::FakeAdb::one_phone().respond(
            "dumpsys window",
            "mCurrentFocus=Window{1 u0 com.garanti.cepsubesi/.Main}\n",
        )
    }

    #[tokio::test]
    async fn phone_reads_run_and_screenshots_stay_out_of_the_text() {
        let desk = phone_desk(pointhand_phone::fake::FakeAdb::one_phone());
        let user = User::new(Verdict::Rejected);
        let (_, rec) = run(
            "telefona bak",
            vec![
                tool("phone_screenshot", json!({})),
                tool("phone_get_elements", json!({})),
                tool("done", json!({ "summary": "x" })),
            ],
            &desk,
            &user,
        )
        .await;
        assert_eq!(rec[0].result, "phone_read");
        assert_eq!(rec[1].result, "phone_read");
        assert_eq!(*user.confirms.lock().unwrap(), 0);
        assert!(desk.adb.as_ref().unwrap().shell_calls().is_empty());
        assert!(desk.executed.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn phone_password_field_is_refused_without_a_card() {
        let desk = phone_desk(pointhand_phone::fake::FakeAdb::one_phone());
        let user = User::new(Verdict::Approved);
        let (_, rec) = run(
            "x",
            vec![
                tool("phone_tap", json!({ "x": 300, "y": 1500 })),
                tool("done", json!({ "summary": "x" })),
            ],
            &desk,
            &user,
        )
        .await;
        assert_eq!(rec[0].result, "refused");
        assert_eq!(*user.confirms.lock().unwrap(), 0);
        assert!(desk.adb.as_ref().unwrap().shell_calls().is_empty());
    }

    #[tokio::test]
    async fn phone_banking_asks_and_declined_does_nothing() {
        let desk = phone_desk(banking());
        let user = User::new(Verdict::Rejected);
        let (_, rec) = run(
            "kaydır",
            vec![
                tool("phone_swipe", json!({ "direction": "up" })),
                tool("done", json!({ "summary": "x", "success": false })),
            ],
            &desk,
            &user,
        )
        .await;
        assert_eq!(rec[0].result, "declined");
        assert_eq!(*user.confirms.lock().unwrap(), 1);
        assert!(desk.adb.as_ref().unwrap().shell_calls().is_empty());
    }

    #[tokio::test]
    async fn phone_banking_approved_runs_once() {
        let desk = phone_desk(banking());
        let user = User::new(Verdict::Approved);
        let (_, rec) = run(
            "kaydır",
            vec![
                tool("phone_swipe", json!({ "direction": "up" })),
                tool("done", json!({ "summary": "x" })),
            ],
            &desk,
            &user,
        )
        .await;
        assert_eq!(rec[0].result, "phone_done");
        let calls = desk.adb.as_ref().unwrap().shell_calls();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert!(calls[0].starts_with("input swipe"), "{calls:?}");
    }

    #[tokio::test]
    async fn phone_tools_without_adb_say_so() {
        let desk = Desk::new("notepad.exe");
        let user = User::new(Verdict::Approved);
        let (_, rec) = run(
            "x",
            vec![
                tool("phone_screenshot", json!({})),
                tool("done", json!({ "summary": "x" })),
            ],
            &desk,
            &user,
        )
        .await;
        assert_eq!(rec[0].result, "no_phone");
    }

    #[tokio::test]
    async fn completes_a_ten_step_task() {
        let desk = Desk::new("notepad.exe");
        let user = User::new(Verdict::Rejected);
        let mut steps: Vec<Step> = (0..9)
            .map(|i| {
                if i % 2 == 0 {
                    tool("type_text", json!({ "text": "a" }))
                } else {
                    tool("screenshot", json!({}))
                }
            })
            .collect();
        steps.push(tool("done", json!({ "summary": "typed" })));
        let (o, rec) = run("type a", steps, &desk, &user).await;
        assert_eq!(
            o,
            Outcome::Done {
                summary: "typed".into(),
                success: true
            }
        );
        assert_eq!(rec.len(), 10);
        assert_eq!(desk.executed.lock().unwrap().len(), 9);
    }

    #[tokio::test]
    async fn rejected_confirmation_never_executes() {
        let desk = Desk::new("outlook.exe");
        let user = User::new(Verdict::Rejected);
        let (o, rec) = run(
            "mail gönder",
            vec![
                tool("click", json!({ "element_index": 1 })),
                tool("done", json!({ "summary": "x", "success": false })),
            ],
            &desk,
            &user,
        )
        .await;
        assert!(matches!(o, Outcome::Done { success: false, .. }));
        assert_eq!(rec[0].result, "declined");
        // The target was shown while asking, then cleared; the click never ran.
        assert_eq!(
            *desk.executed.lock().unwrap(),
            vec!["annotate", "clear_annotations"]
        );
        assert_eq!(*user.confirms.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn approved_confirmation_executes_when_the_target_is_unchanged() {
        let desk = Desk::new("outlook.exe");
        let user = User::new(Verdict::Approved);
        let (_, rec) = run(
            "gönder",
            vec![
                tool("click", json!({ "element_index": 1 })),
                tool("done", json!({ "summary": "sent" })),
            ],
            &desk,
            &user,
        )
        .await;
        assert_eq!(rec[0].result, "ok");
        assert_eq!(
            *desk.executed.lock().unwrap(),
            vec!["annotate", "clear_annotations", "click"]
        );
    }

    #[tokio::test]
    async fn a_target_change_after_approval_blocks_the_action() {
        let mut desk = Desk::new("outlook.exe");
        desk.switch_after_confirm = true;
        let user = User::new(Verdict::Approved);
        let (_, rec) = run(
            "gönder",
            vec![
                tool("click", json!({ "element_index": 1 })),
                tool("done", json!({ "summary": "x" })),
            ],
            &desk,
            &user,
        )
        .await;
        assert_eq!(rec[0].result, "target_changed");
        assert_eq!(
            *desk.executed.lock().unwrap(),
            vec!["annotate", "clear_annotations"]
        );
    }

    #[tokio::test]
    async fn refused_and_made_up_elements_do_not_execute() {
        let desk = Desk::new("KeePassXC.exe");
        let user = User::new(Verdict::Approved);
        let (_, rec) = run(
            "x",
            vec![
                tool("click", json!({ "element_index": 99 })),
                tool("click", json!({})),
                tool("done", json!({ "summary": "x" })),
            ],
            &desk,
            &user,
        )
        .await;
        assert_eq!(rec[0].result, "bad_element");
        assert_eq!(rec[1].result, "refused");
        assert!(desk.executed.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn ties_ask_the_user_and_mismatches_are_refused() {
        let desk = Desk::new("notepad.exe");
        let user = User::new(Verdict::Approved);
        let (_, rec) = run(
            "save it",
            vec![
                tool("click", json!({ "element_index": 3 })),
                tool("done", json!({ "summary": "x" })),
            ],
            &desk,
            &user,
        )
        .await;
        assert_eq!(rec[0].result, "asked_tie");
        assert_eq!(user.asked.lock().unwrap()[0], "\"Save\" or \"Save\"?");
        let (_, rec) = run(
            "konu yaz",
            vec![
                tool("click", json!({ "element_index": 3 })),
                tool("done", json!({ "summary": "x" })),
            ],
            &desk,
            &user,
        )
        .await;
        assert_eq!(rec[0].result, "mismatch");
    }

    #[tokio::test]
    async fn three_failures_in_a_row_stop_the_task() {
        let mut desk = Desk::new("notepad.exe");
        desk.fail = true;
        let user = User::new(Verdict::Approved);
        let (o, _) = run(
            "x",
            vec![
                tool("scroll", json!({})),
                tool("scroll", json!({})),
                tool("scroll", json!({})),
            ],
            &desk,
            &user,
        )
        .await;
        assert!(matches!(o, Outcome::Failed(_)));
        let (o, _) = run("x", vec![], &Desk::new("notepad.exe"), &user).await;
        assert_eq!(
            o,
            Outcome::Failed("The model stopped calling tools.".into())
        );
    }

    #[tokio::test]
    async fn text_that_lands_nowhere_stops_the_task() {
        let mut desk = Desk::new("chrome.exe");
        desk.focus = FocusState {
            window_id: Some(1),
            process: "chrome.exe".into(),
            role: "Button".into(),
            editable: false,
        };
        let user = User::new(Verdict::Approved);
        let (o, _) = run(
            "x",
            vec![tool("type_text", json!({ "text": "hi" }))],
            &desk,
            &user,
        )
        .await;
        assert!(matches!(o, Outcome::Failed(ref why) if why.contains("did not land")));
    }

    #[tokio::test]
    async fn step_limit_cancel_ask_and_report() {
        let desk = Desk::new("notepad.exe");
        let user = User::new(Verdict::Approved);
        let p = Script::new(
            (0..5)
                .map(|_| tool("report", json!({ "text": "working" })))
                .collect(),
        );
        let policy = Policy::standard();
        let w = Worker {
            goal: "x".into(),
            provider: &p,
            exec: &desk,
            user: &user,
            policy: &policy,
            config: WorkerConfig {
                max_steps: 3,
                max_failures: 3,
                ..WorkerConfig::default()
            },
        };
        assert_eq!(w.run(&CancellationToken::new()).await.0, Outcome::StepLimit);
        let c = CancellationToken::new();
        c.cancel();
        assert_eq!(w.run(&c).await.0, Outcome::Cancelled);
        assert!(desk.executed.lock().unwrap().is_empty());

        let (_, rec) = run(
            "x",
            vec![
                tool("ask_user", json!({ "question": "Which file?" })),
                tool("nope", json!({})),
                tool("done", json!({ "summary": "ok" })),
            ],
            &desk,
            &user,
        )
        .await;
        assert_eq!(rec[0].result, "answered");
        assert_eq!(rec[1].result, "unknown_tool");
        let mut silent = User::new(Verdict::Approved);
        silent.answer = None;
        let (o, _) = run(
            "x",
            vec![tool("ask_user", json!({ "question": "?" }))],
            &desk,
            &silent,
        )
        .await;
        assert!(matches!(o, Outcome::Done { success: false, .. }));
    }

    #[test]
    fn base64_matches_the_standard_alphabet() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn system_prompt_carries_custom_instructions_and_focus_note() {
        let plain = WorkerConfig::default().system_prompt();
        assert_eq!(plain, WORKER_SYSTEM_PROMPT);
        let c = WorkerConfig {
            instructions: "Always answer in Turkish.".into(),
            keep_focus: true,
            ..WorkerConfig::default()
        };
        let p = c.system_prompt();
        assert!(p.starts_with(WORKER_SYSTEM_PROMPT));
        assert!(p.contains("background: true"));
        assert!(p.ends_with("Always answer in Turkish."));
    }

    #[tokio::test]
    async fn remember_is_only_a_proposal_and_never_touches_the_desktop() {
        let desk = Desk::new("notepad.exe");
        let user = User::new(Verdict::Approved);
        let (_, rec) = run(
            "x",
            vec![
                tool("remember", json!({ "text": "Invoices go to Muhasebe" })),
                tool("done", json!({ "summary": "ok" })),
            ],
            &desk,
            &user,
        )
        .await;
        // The test user has no memory: the proposal fails politely.
        assert_eq!(rec[0].result, "remember");
        assert!(desk.executed.lock().unwrap().is_empty());
        assert_eq!(*user.confirms.lock().unwrap(), 0);
    }
}

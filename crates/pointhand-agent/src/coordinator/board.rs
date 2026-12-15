// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Task board. The app stores it in its SQLite database
//! (\`tasks\`, \`task_steps\`, \`task_events\`); [\`MemoryBoard\`] is the in-memory
//! version used in tests. Events hold action names and outcomes only: never
//! typed text, clipboard contents, images or audio.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    Queued,
    Running,
    WaitingUser,
    Paused,
    Done,
    Failed,
    Cancelled,
}

impl TaskState {
    pub fn is_finished(self) -> bool {
        matches!(
            self,
            TaskState::Done | TaskState::Failed | TaskState::Cancelled
        )
    }
    pub fn as_str(self) -> &'static str {
        match self {
            TaskState::Queued => "queued",
            TaskState::Running => "running",
            TaskState::WaitingUser => "waiting_user",
            TaskState::Paused => "paused",
            TaskState::Done => "done",
            TaskState::Failed => "failed",
            TaskState::Cancelled => "cancelled",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskRecord {
    pub id: u64,
    pub title: String,
    pub goal: String,
    pub state: TaskState,
    pub provider: String,
    pub created_at: u64,
    pub updated_at: u64,
    pub last_note: Option<String>,
    pub result_summary: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskEvent {
    pub task_id: u64,
    pub ts: u64,
    pub kind: String,
    /// Action names and outcomes only.
    pub payload_json: String,
}

pub trait TaskStore: Send + Sync {
    fn insert(&self, task: &TaskRecord) -> Result<(), String>;
    fn update(&self, task: &TaskRecord) -> Result<(), String>;
    fn add_event(&self, event: &TaskEvent) -> Result<(), String>;
    fn set_steps(&self, task_id: u64, steps: &[(String, String)]) -> Result<(), String>;
    fn list(&self) -> Result<Vec<TaskRecord>, String>;
    fn events(&self, task_id: u64) -> Result<Vec<TaskEvent>, String>;
}

#[derive(Default)]
pub struct MemoryBoard {
    tasks: Mutex<HashMap<u64, TaskRecord>>,
    events: Mutex<Vec<TaskEvent>>,
    steps: Mutex<HashMap<u64, Vec<(String, String)>>>,
}

impl TaskStore for MemoryBoard {
    fn insert(&self, task: &TaskRecord) -> Result<(), String> {
        self.tasks.lock().unwrap().insert(task.id, task.clone());
        Ok(())
    }
    fn update(&self, task: &TaskRecord) -> Result<(), String> {
        self.insert(task)
    }
    fn add_event(&self, event: &TaskEvent) -> Result<(), String> {
        self.events.lock().unwrap().push(event.clone());
        Ok(())
    }
    fn set_steps(&self, task_id: u64, steps: &[(String, String)]) -> Result<(), String> {
        self.steps.lock().unwrap().insert(task_id, steps.to_vec());
        Ok(())
    }
    fn list(&self) -> Result<Vec<TaskRecord>, String> {
        let mut v: Vec<_> = self.tasks.lock().unwrap().values().cloned().collect();
        v.sort_by_key(|t| t.id);
        Ok(v)
    }
    fn events(&self, task_id: u64) -> Result<Vec<TaskEvent>, String> {
        Ok(self
            .events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e.task_id == task_id)
            .cloned()
            .collect())
    }
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_board_round_trip() {
        let b = MemoryBoard::default();
        let mut t = TaskRecord {
            id: 1,
            title: "t".into(),
            goal: "g".into(),
            state: TaskState::Queued,
            provider: "p".into(),
            created_at: 1,
            updated_at: 1,
            last_note: None,
            result_summary: None,
        };
        b.insert(&t).unwrap();
        t.state = TaskState::Done;
        b.update(&t).unwrap();
        b.add_event(&TaskEvent {
            task_id: 1,
            ts: 2,
            kind: "action".into(),
            payload_json: "{}".into(),
        })
        .unwrap();
        b.set_steps(1, &[("plan".into(), "done".into())]).unwrap();
        assert_eq!(b.list().unwrap()[0].state, TaskState::Done);
        assert_eq!(b.events(1).unwrap().len(), 1);
        assert!(TaskState::Cancelled.is_finished() && !TaskState::Paused.is_finished());
        assert_eq!(TaskState::WaitingUser.as_str(), "waiting_user");
        assert!(now_secs() > 1_700_000_000);
    }
}

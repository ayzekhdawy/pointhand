// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! The add-on's command log: one JSON object per line, secrets masked, kept
//! on this PC in %LOCALAPPDATA%\PointHand\FullAccess\audit.jsonl. Capped by
//! trimming the oldest half when it grows past MAX_BYTES.

use pointhand_agent::shell::mask_command;
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const MAX_BYTES: u64 = 8 * 1024 * 1024;

pub fn default_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| {
        PathBuf::from(d)
            .join("PointHand")
            .join("FullAccess")
            .join("audit.jsonl")
    })
}

pub struct Entry<'a> {
    pub ts: u64,
    pub task_id: Option<u64>,
    pub command: &'a str,
    pub cwd: &'a str,
    pub risk: &'a str,
    pub rule: &'a str,
    /// ran, refused, rejected
    pub outcome: &'a str,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
}

pub fn line(e: &Entry) -> String {
    json!({
        "ts": e.ts,
        "task_id": e.task_id,
        "command": mask_command(e.command),
        "cwd": mask_command(e.cwd),
        "risk": e.risk,
        "rule": e.rule,
        "outcome": e.outcome,
        "exit_code": e.exit_code,
        "duration_ms": e.duration_ms,
    })
    .to_string()
}

pub fn append(path: &Path, e: &Entry) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    if fs::metadata(path)
        .map(|m| m.len() > MAX_BYTES)
        .unwrap_or(false)
    {
        let text = fs::read_to_string(path).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        let keep = lines[lines.len() / 2..].join("\n");
        fs::write(path, keep + "\n")?;
    }
    let mut f = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(f, "{}", line(e))
}

/// The newest entries first.
pub fn read_last(path: &Path, limit: usize) -> Vec<Value> {
    let text = fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .rev()
        .filter_map(|l| serde_json::from_str(l).ok())
        .take(limit)
        .collect()
}

pub fn clear(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(command: &str) -> Entry<'_> {
        Entry {
            ts: 1,
            task_id: Some(2),
            command,
            cwd: "C:\\w",
            risk: "R2",
            rule: "shell_delete",
            outcome: "ran",
            exit_code: Some(0),
            duration_ms: Some(3),
        }
    }

    #[test]
    fn appends_masked_and_reads_newest_first() {
        let dir = std::env::temp_dir().join(format!("ph-fa-audit-{}", std::process::id()));
        let path = dir.join("audit.jsonl");
        let _ = fs::remove_dir_all(&dir);
        append(&path, &entry("git status")).unwrap();
        append(&path, &entry("mysql -password hunter2")).unwrap();
        let all = read_last(&path, 10);
        assert_eq!(all.len(), 2);
        assert!(!all[0]["command"].as_str().unwrap().contains("hunter2"));
        assert_eq!(all[1]["command"], "git status");
        assert_eq!(read_last(&path, 1).len(), 1);
        clear(&path).unwrap();
        assert!(read_last(&path, 10).is_empty());
        clear(&path).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }
}

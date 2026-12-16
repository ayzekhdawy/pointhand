// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Command log: every shell command and every native file delete or program
//! stop, with who asked, the risk class, what the user decided and how it
//! ended. Secret-looking parts are masked before anything is stored. Local
//! only; Settings → Shell shows, exports and clears it.

use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use pointhand_agent::policy::Risk;
use pointhand_agent::shell::mask_command;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Rows kept; the oldest go first.
pub const MAX_ROWS: i64 = 50_000;

const SCHEMA: &str = concat!(
    "CREATE TABLE IF NOT EXISTS command_audit (",
    "  id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, task_id INTEGER,",
    "  origin TEXT NOT NULL, tool TEXT NOT NULL, command_text_masked TEXT NOT NULL,",
    "  cwd TEXT NOT NULL, risk TEXT NOT NULL, decision TEXT NOT NULL,",
    "  exit_code INTEGER, duration_ms INTEGER);",
    "CREATE INDEX IF NOT EXISTS idx_command_audit_ts ON command_audit(ts DESC);",
);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Front,
    Worker,
    Mcp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// R0/R1: ran without asking.
    Auto,
    /// R2: the user said yes.
    Approved,
    /// R2: the user said no; nothing ran.
    Rejected,
    /// R3: refused; nothing ran.
    Refused,
    /// Developer mode relaxed the policy for this action.
    Relaxed,
}

fn origin_str(o: Origin) -> &'static str {
    match o {
        Origin::Front => "front",
        Origin::Worker => "worker",
        Origin::Mcp => "mcp",
    }
}

fn decision_str(d: Decision) -> &'static str {
    match d {
        Decision::Auto => "auto",
        Decision::Approved => "approved",
        Decision::Rejected => "rejected",
        Decision::Refused => "refused",
        Decision::Relaxed => "relaxed",
    }
}

pub fn risk_str(r: Risk) -> &'static str {
    match r {
        Risk::R0 => "R0",
        Risk::R1 => "R1",
        Risk::R2 => "R2",
        Risk::R3 => "R3",
    }
}

/// One stored row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: i64,
    pub ts: i64,
    pub task_id: Option<i64>,
    pub origin: String,
    pub tool: String,
    pub command: String,
    pub cwd: String,
    pub risk: String,
    pub decision: String,
    pub exit_code: Option<i64>,
    pub duration_ms: Option<i64>,
}

/// A row to store; the command and folder are masked on the way in.
#[derive(Clone, Debug)]
pub struct NewEntry {
    pub task_id: Option<u64>,
    pub origin: Origin,
    pub tool: String,
    pub command: String,
    pub cwd: String,
    pub risk: Risk,
    pub decision: Decision,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn ensure(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(SCHEMA)
}

pub fn record_at(conn: &Connection, e: &NewEntry, ts: i64) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO command_audit (ts, task_id, origin, tool, command_text_masked, cwd, risk, decision, exit_code, duration_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            ts,
            e.task_id.map(|t| t as i64),
            origin_str(e.origin),
            e.tool,
            mask_command(&e.command),
            mask_command(&e.cwd),
            risk_str(e.risk),
            decision_str(e.decision),
            e.exit_code,
            e.duration_ms.map(|d| d as i64),
        ],
    )?;
    let id = conn.last_insert_rowid();
    conn.execute(
        "DELETE FROM command_audit WHERE id <= (SELECT id FROM command_audit ORDER BY id DESC LIMIT 1 OFFSET ?1)",
        params![MAX_ROWS],
    )?;
    Ok(id)
}

pub fn record(conn: &Connection, e: &NewEntry) -> rusqlite::Result<i64> {
    record_at(conn, e, now_ms())
}

/// Newest first.
pub fn list(conn: &Connection, limit: u32, offset: u32) -> rusqlite::Result<Vec<Entry>> {
    let mut st = conn.prepare(
        "SELECT id, ts, task_id, origin, tool, command_text_masked, cwd, risk, decision, exit_code, duration_ms FROM command_audit ORDER BY id DESC LIMIT ?1 OFFSET ?2",
    )?;
    let rows = st.query_map(params![limit.min(5000), offset], |r| {
        Ok(Entry {
            id: r.get(0)?,
            ts: r.get(1)?,
            task_id: r.get(2)?,
            origin: r.get(3)?,
            tool: r.get(4)?,
            command: r.get(5)?,
            cwd: r.get(6)?,
            risk: r.get(7)?,
            decision: r.get(8)?,
            exit_code: r.get(9)?,
            duration_ms: r.get(10)?,
        })
    })?;
    rows.collect()
}

pub fn clear(conn: &Connection) -> rusqlite::Result<usize> {
    conn.execute("DELETE FROM command_audit", [])
}

/// One CSV cell: quoted, and a leading = + - @ neutralised so a spreadsheet
/// never runs it as a formula.
fn cell(s: &str) -> String {
    let guarded = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    format!("\"{}\"", guarded.replace('"', "\"\""))
}

pub fn to_csv(entries: &[Entry]) -> String {
    let mut out =
        String::from("id,ts,task_id,origin,tool,command,cwd,risk,decision,exit_code,duration_ms\n");
    for e in entries {
        let opt = |v: Option<i64>| v.map(|x| x.to_string()).unwrap_or_default();
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{}\n",
            e.id,
            e.ts,
            opt(e.task_id),
            cell(&e.origin),
            cell(&e.tool),
            cell(&e.command),
            cell(&e.cwd),
            cell(&e.risk),
            cell(&e.decision),
            opt(e.exit_code),
            opt(e.duration_ms)
        ));
    }
    out
}

/// The log entry for a native action, for the actions that are logged: file
/// deletes and program stops. The worker already classified it, so running
/// an R2 one means the user approved it.
pub fn native_entry(
    tool: &str,
    args: &Value,
    risk: Risk,
    ok: bool,
    duration_ms: u64,
) -> Option<NewEntry> {
    let s = |k: &str| {
        args.get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let command = match tool {
        "fs_delete" => {
            let how = if args.get("permanent").and_then(Value::as_bool) == Some(true) {
                "for good"
            } else {
                "to the Recycle Bin"
            };
            format!("fs_delete {} ({how})", s("path"))
        }
        "process_stop" => {
            let pid = args.get("pid").and_then(Value::as_u64).unwrap_or(0);
            let how = if args.get("force").and_then(Value::as_bool) == Some(true) {
                "force"
            } else {
                "close"
            };
            format!("process_stop pid {pid} ({how})")
        }
        _ => return None,
    };
    Some(NewEntry {
        task_id: None,
        origin: Origin::Worker,
        tool: tool.to_string(),
        command,
        cwd: String::new(),
        risk,
        decision: if risk >= Risk::R2 {
            Decision::Approved
        } else {
            Decision::Auto
        },
        exit_code: Some(if ok { 0 } else { 1 }),
        duration_ms: Some(duration_ms),
    })
}

// ─── App-wide log ───────────────────────────────────────────────────────────

static LOG: OnceLock<Mutex<Connection>> = OnceLock::new();

/// Opens the log on its own connection (called once at start-up).
pub fn init(conn: Connection) -> rusqlite::Result<()> {
    ensure(&conn)?;
    let _ = LOG.set(Mutex::new(conn));
    Ok(())
}

/// Stores an entry; logging never stops the action it describes.
pub fn log(e: &NewEntry) {
    if let Some(m) = LOG.get() {
        if let Ok(c) = m.lock() {
            let _ = record(&c, e);
        }
    }
}

fn with<T>(f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
    let m = LOG.get().ok_or("the command log is not open")?;
    let c = m.lock().map_err(|_| "the command log is busy")?;
    f(&c).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_command_log(limit: Option<u32>, offset: Option<u32>) -> Result<Vec<Entry>, String> {
    with(|c| list(c, limit.unwrap_or(200), offset.unwrap_or(0)))
}

#[tauri::command]
pub fn clear_command_log() -> Result<usize, String> {
    with(clear)
}

/// The whole log as "json" or "csv" text; the window saves it.
#[tauri::command]
pub fn export_command_log(format: String) -> Result<String, String> {
    let all = with(|c| list(c, 5000, 0))?;
    match format.as_str() {
        "csv" => Ok(to_csv(&all)),
        "json" => serde_json::to_string_pretty(&all).map_err(|e| e.to_string()),
        other => Err(format!("unknown format {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        ensure(&c).unwrap();
        c
    }

    fn entry(cmd: &str, risk: Risk, decision: Decision) -> NewEntry {
        NewEntry {
            task_id: Some(7),
            origin: Origin::Worker,
            tool: "run_command".into(),
            command: cmd.into(),
            cwd: r"C:\Users\x\Documents\PointHand Workspace".into(),
            risk,
            decision,
            exit_code: Some(0),
            duration_ms: Some(42),
        }
    }

    #[test]
    fn stores_masked_and_lists_newest_first() {
        let c = db();
        record_at(&c, &entry("git status", Risk::R0, Decision::Auto), 1).unwrap();
        record_at(
            &c,
            &entry(
                "mysql -u root -password hunter2",
                Risk::R2,
                Decision::Approved,
            ),
            2,
        )
        .unwrap();
        let all = list(&c, 10, 0).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].ts, 2);
        assert!(!all[0].command.contains("hunter2"), "{}", all[0].command);
        assert_eq!(
            (
                all[0].risk.as_str(),
                all[0].decision.as_str(),
                all[0].origin.as_str()
            ),
            ("R2", "approved", "worker")
        );
        assert_eq!(all[1].command, "git status");
        assert_eq!(all[1].task_id, Some(7));
        assert_eq!(list(&c, 1, 1).unwrap()[0].ts, 1);
    }

    #[test]
    fn clear_removes_everything() {
        let c = db();
        for i in 0..3 {
            record_at(&c, &entry("dir", Risk::R0, Decision::Auto), i).unwrap();
        }
        assert_eq!(clear(&c).unwrap(), 3);
        assert!(list(&c, 10, 0).unwrap().is_empty());
    }

    #[test]
    fn csv_quotes_and_blocks_formulas() {
        let c = db();
        record_at(
            &c,
            &entry("=HYPERLINK(\"x\")", Risk::R2, Decision::Rejected),
            5,
        )
        .unwrap();
        let csv = to_csv(&list(&c, 10, 0).unwrap());
        let line = csv.lines().nth(1).unwrap();
        assert!(line.contains("\"'=HYPERLINK(\"\"x\"\")\""), "{line}");
        assert!(line.contains("\"rejected\""));
        assert!(csv.starts_with("id,ts,task_id,origin"));
    }

    #[test]
    fn deletes_and_stops_are_logged_other_tools_are_not() {
        let d = native_entry(
            "fs_delete",
            &json!({"path": r"C:\tmp\a.txt"}),
            Risk::R2,
            true,
            12,
        )
        .unwrap();
        assert_eq!(d.command, r"fs_delete C:\tmp\a.txt (to the Recycle Bin)");
        assert_eq!(d.decision, Decision::Approved);
        let d = native_entry(
            "fs_delete",
            &json!({"path": "x", "permanent": true}),
            Risk::R2,
            false,
            1,
        )
        .unwrap();
        assert!(d.command.ends_with("(for good)"));
        assert_eq!(d.exit_code, Some(1));
        let p = native_entry(
            "process_stop",
            &json!({"pid": 42, "force": true}),
            Risk::R2,
            true,
            3,
        )
        .unwrap();
        assert_eq!(p.command, "process_stop pid 42 (force)");
        assert!(native_entry("fs_read", &json!({"path": "x"}), Risk::R0, true, 1).is_none());
    }

    #[test]
    fn the_oldest_rows_go_past_the_limit() {
        let c = db();
        c.execute_batch("CREATE TEMP TABLE n(x); WITH RECURSIVE s(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM s WHERE i < 50000) INSERT INTO command_audit (ts, origin, tool, command_text_masked, cwd, risk, decision) SELECT i, 'mcp', 't', 'c', '', 'R0', 'auto' FROM s;").unwrap();
        record_at(&c, &entry("newest", Risk::R0, Decision::Auto), 60_000).unwrap();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM command_audit", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, MAX_ROWS);
        let min: i64 = c
            .query_row("SELECT MIN(ts) FROM command_audit", [], |r| r.get(0))
            .unwrap();
        assert_eq!(min, 2);
    }
}

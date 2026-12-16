// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Memory: short facts the user confirmed (Settings → Memory).
//!
//! The task worker and the voice assistant can only *propose* a memory. It
//! is stored unconfirmed and the user gets a card; only confirmed memories
//! reach a prompt (most relevant and newest first, at most 1,500
//! characters). Passwords, codes, keys and card numbers are refused before
//! anything is stored or shown. Conversation history is separate.

use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use pointhand_agent::confirm::Verdict;
use pointhand_agent::coordinator::memory::{
    clean_memory, memory_block, select_for_prompt, MemoryItem, MAX_PROMPT_MEMORY,
};
use pointhand_agent::coordinator::Coordinator;
use rusqlite::{params, Connection};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio_util::sync::CancellationToken;

pub const MEMORY_EVENT: &str = "pointhand://memory";

static DB: OnceLock<Mutex<Connection>> = OnceLock::new();
static APP: OnceLock<AppHandle> = OnceLock::new();

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Memory {
    pub id: i64,
    pub text: String,
    /// "task", "voice", "settings" or "import".
    pub source: String,
    pub created_at: i64,
    pub confirmed: bool,
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn create_table(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS memories (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            text TEXT NOT NULL,
            source TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            confirmed INTEGER NOT NULL DEFAULT 0
        );",
    )
}

pub fn insert(conn: &Connection, text: &str, source: &str, confirmed: bool) -> Result<i64, String> {
    let text = clean_memory(text)?;
    conn.execute(
        "INSERT INTO memories (text, source, created_at, confirmed) VALUES (?1, ?2, ?3, ?4)",
        params![text, source, now(), confirmed as i64],
    )
    .map_err(|e| e.to_string())?;
    Ok(conn.last_insert_rowid())
}

pub fn list(conn: &Connection) -> Result<Vec<Memory>, String> {
    let mut stmt = conn
        .prepare("SELECT id, text, source, created_at, confirmed FROM memories ORDER BY created_at DESC, id DESC")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Memory {
                id: r.get(0)?,
                text: r.get(1)?,
                source: r.get(2)?,
                created_at: r.get(3)?,
                confirmed: r.get::<_, i64>(4)? != 0,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub fn set_confirmed(conn: &Connection, id: i64) -> Result<bool, String> {
    conn.execute(
        "UPDATE memories SET confirmed = 1 WHERE id = ?1",
        params![id],
    )
    .map(|n| n > 0)
    .map_err(|e| e.to_string())
}

pub fn update(conn: &Connection, id: i64, text: &str) -> Result<bool, String> {
    let text = clean_memory(text)?;
    conn.execute(
        "UPDATE memories SET text = ?2 WHERE id = ?1",
        params![id, text],
    )
    .map(|n| n > 0)
    .map_err(|e| e.to_string())
}

pub fn delete(conn: &Connection, id: i64) -> Result<bool, String> {
    conn.execute("DELETE FROM memories WHERE id = ?1", params![id])
        .map(|n| n > 0)
        .map_err(|e| e.to_string())
}

pub fn reset(conn: &Connection) -> Result<(), String> {
    conn.execute("DELETE FROM memories", [])
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The prompt block of confirmed memories for a request.
pub fn block_for(conn: &Connection, query: &str) -> String {
    let items: Vec<MemoryItem> = list(conn)
        .unwrap_or_default()
        .into_iter()
        .filter(|m| m.confirmed)
        .map(|m| MemoryItem {
            id: m.id,
            text: m.text,
            created_at: m.created_at,
        })
        .collect();
    memory_block(&select_for_prompt(&items, query, MAX_PROMPT_MEMORY))
}

/// The older MEMORY.md (lines "- YYYY-MM-DD text", written only after a
/// confirmation) moves into the table once; the file is renamed.
pub fn import_markdown(conn: &Connection, file: &Path) -> usize {
    let Ok(body) = std::fs::read_to_string(file) else {
        return 0;
    };
    let mut n = 0;
    for line in body.lines() {
        let Some(rest) = line.strip_prefix("- ") else {
            continue;
        };
        let text = match rest.split_once(' ') {
            Some((date, t)) if date.len() == 10 && date.chars().nth(4) == Some('-') => t,
            _ => rest,
        };
        if insert(conn, text, "import", true).is_ok() {
            n += 1;
        }
    }
    let _ = std::fs::rename(file, file.with_extension("md.imported"));
    n
}

fn with_db<T>(f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
    let db = DB.get().ok_or("memory is not open")?;
    let conn = db.lock().map_err(|_| "memory is busy")?;
    f(&conn)
}

fn changed() {
    if let Some(app) = APP.get() {
        let _ = app.emit(MEMORY_EVENT, ());
    }
}

/// Stores a proposal and asks the user on a card. Approved: kept. Declined
/// or dismissed: deleted.
pub fn propose(coordinator: &Coordinator, text: &str, source: &str) -> Result<u64, String> {
    let id = with_db(|c| insert(c, text, source, false))?;
    changed();
    let clean = clean_memory(text)?;
    let coordinator = coordinator.clone();
    tauri::async_runtime::spawn(async move {
        let verdict = coordinator
            .confirm_front(
                &format!("Remember: “{clean}”"),
                "PointHand will use this in later tasks. You can edit or delete it in Settings → Memory.",
                None,
                CancellationToken::new(),
            )
            .await;
        let _ = with_db(|c| {
            if verdict == Verdict::Approved {
                set_confirmed(c, id)
            } else {
                delete(c, id)
            }
        });
        changed();
    });
    Ok(id as u64)
}

pub fn init(conn: Connection, app: AppHandle, memory_dir: &Path, coordinator: &Coordinator) {
    if let Err(e) = create_table(&conn) {
        eprintln!("pointhand: memory unavailable: {e}");
        return;
    }
    let imported = import_markdown(&conn, &memory_dir.join("MEMORY.md"));
    if imported > 0 {
        eprintln!("pointhand: moved {imported} memories from MEMORY.md");
    }
    let _ = DB.set(Mutex::new(conn));
    let _ = APP.set(app);
    let c = coordinator.clone();
    coordinator.set_memory_hook(Arc::new(move |text: &str, source: &str| {
        propose(&c, text, source)
    }));
}

/// Prompt block for a request (empty when memory is not open).
pub fn prompt_block(query: &str) -> String {
    with_db(|c| Ok(block_for(c, query))).unwrap_or_default()
}

#[tauri::command]
pub fn memory_list() -> Result<Vec<Memory>, String> {
    with_db(list)
}

/// Added by the user in Settings: confirmed at once.
#[tauri::command]
pub fn memory_add(text: String) -> Result<i64, String> {
    let id = with_db(|c| insert(c, &text, "settings", true))?;
    changed();
    Ok(id)
}

#[tauri::command]
pub fn memory_update(id: i64, text: String) -> Result<bool, String> {
    let ok = with_db(|c| update(c, id, &text))?;
    changed();
    Ok(ok)
}

#[tauri::command]
pub fn memory_delete(id: i64) -> Result<bool, String> {
    let ok = with_db(|c| delete(c, id))?;
    changed();
    Ok(ok)
}

#[tauri::command]
pub fn memory_reset() -> Result<(), String> {
    with_db(reset)?;
    changed();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        create_table(&c).unwrap();
        c
    }

    #[test]
    fn proposals_are_not_in_the_prompt_until_confirmed() {
        let c = db();
        let id = insert(&c, "Invoices go to the Muhasebe folder", "task", false).unwrap();
        assert_eq!(block_for(&c, "save the invoice"), "");
        assert!(set_confirmed(&c, id).unwrap());
        assert!(block_for(&c, "save the invoice").contains("Muhasebe"));
    }

    #[test]
    fn edit_delete_and_reset() {
        let c = db();
        let a = insert(&c, "Likes dark mode", "settings", true).unwrap();
        insert(&c, "Works at Noniux", "settings", true).unwrap();
        assert!(update(&c, a, "Likes light mode").unwrap());
        assert!(update(&c, a, "my password is hunter2").is_err());
        assert_eq!(
            list(&c).unwrap().iter().find(|m| m.id == a).unwrap().text,
            "Likes light mode"
        );
        assert!(delete(&c, a).unwrap());
        assert_eq!(list(&c).unwrap().len(), 1);
        reset(&c).unwrap();
        assert!(list(&c).unwrap().is_empty());
    }

    #[test]
    fn secrets_are_never_stored() {
        let c = db();
        for s in [
            "şifrem Kedi123",
            "card 4111 1111 1111 1111",
            concat!("sk", "-abcdefghijklmnopqrstuvwx"),
        ] {
            assert!(insert(&c, s, "task", false).is_err(), "{s}");
        }
        assert!(list(&c).unwrap().is_empty());
    }

    #[test]
    fn old_memory_file_moves_in_once() {
        let dir = std::env::temp_dir().join(format!("ph-memimport-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("MEMORY.md");
        std::fs::write(
            &file,
            concat!(
                "# PointHand memory\n\n- 2026-12-01 Prefers Turkish replies\n",
                "- 2026-12-02 api key sk",
                "-abcdefghijklmnopqrstuvwx\n"
            ),
        )
        .unwrap();
        let c = db();
        assert_eq!(import_markdown(&c, &file), 1);
        assert!(!file.exists());
        assert_eq!(import_markdown(&c, &file), 0);
        let all = list(&c).unwrap();
        assert_eq!(all[0].text, "Prefers Turkish replies");
        assert!(all[0].confirmed);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

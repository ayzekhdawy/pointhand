// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Shared memory (\`MEMORY.md\`) and per-task notes.
//!
//! MEMORY.md is loaded into the front agent and every worker. It is written
//! only through [\`SharedMemory::remember\`], which creates a pending entry;
//! the entry is appended (with a date) only after the user confirms it.
//! Each task has \`tasks/<id>/notes.md\` (plan, decisions, next step) so a
//! restarted worker can resume.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct SharedMemory {
    path: PathBuf,
    pending: Mutex<HashMap<u64, String>>,
    next: Mutex<u64>,
}

/// Civil date (YYYY-MM-DD, UTC) for a Unix time.
pub fn date_string(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    // Howard Hinnant's days-to-civil algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

impl SharedMemory {
    /// \`base\` is %APPDATA%\\PointHand; the file is \`memory/MEMORY.md\`.
    pub fn new(base: &Path) -> Self {
        Self {
            path: base.join("memory").join("MEMORY.md"),
            pending: Mutex::new(HashMap::new()),
            next: Mutex::new(1),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> String {
        std::fs::read_to_string(&self.path).unwrap_or_default()
    }

    /// Proposes an entry. Nothing is written until [\`Self::confirm\`].
    pub fn remember(&self, text: &str) -> u64 {
        let mut n = self.next.lock().unwrap();
        let id = *n;
        *n += 1;
        self.pending
            .lock()
            .unwrap()
            .insert(id, text.trim().replace('\n', " "));
        id
    }

    pub fn pending(&self) -> Vec<(u64, String)> {
        let mut v: Vec<_> = self
            .pending
            .lock()
            .unwrap()
            .iter()
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        v.sort();
        v
    }

    /// The user confirmed: append "- YYYY-MM-DD text".
    pub fn confirm(&self, id: u64, unix_secs: u64) -> Result<bool, String> {
        let Some(text) = self.pending.lock().unwrap().remove(&id) else {
            return Ok(false);
        };
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let mut body = self.load();
        if body.is_empty() {
            body.push_str("# PointHand memory\n\n");
        }
        body.push_str(&format!("- {} {}\n", date_string(unix_secs), text));
        std::fs::write(&self.path, body).map_err(|e| e.to_string())?;
        Ok(true)
    }

    pub fn reject(&self, id: u64) -> bool {
        self.pending.lock().unwrap().remove(&id).is_some()
    }

    /// "Reset memory": clears the file and every pending entry.
    pub fn reset(&self) -> Result<(), String> {
        self.pending.lock().unwrap().clear();
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

pub fn notes_path(base: &Path, task_id: u64) -> PathBuf {
    base.join("tasks")
        .join(task_id.to_string())
        .join("notes.md")
}

pub fn write_notes(base: &Path, task_id: u64, text: &str) -> Result<(), String> {
    let p = notes_path(base, task_id);
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(p, text).map_err(|e| e.to_string())
}

pub fn read_notes(base: &Path, task_id: u64) -> Option<String> {
    std::fs::read_to_string(notes_path(base, task_id)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("ph-mem-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn dates() {
        assert_eq!(date_string(0), "1970-01-01");
        assert_eq!(date_string(1_797_379_200), "2026-12-16");
        assert_eq!(date_string(951_782_400), "2000-02-29");
    }

    #[test]
    fn memory_writes_need_confirmation() {
        let base = tmp("confirm");
        let m = SharedMemory::new(&base);
        let a = m.remember("Prefers Turkish replies\n");
        let b = m.remember("Uses Outlook");
        assert_eq!(m.load(), "", "nothing written before confirmation");
        assert_eq!(m.pending().len(), 2);
        assert!(m.reject(b));
        assert!(!m.reject(b));
        assert!(m.confirm(a, 1_797_379_200).unwrap());
        assert!(!m.confirm(a, 0).unwrap());
        assert_eq!(
            m.load(),
            "# PointHand memory\n\n- 2026-12-16 Prefers Turkish replies\n"
        );
        assert!(m.path().ends_with("memory/MEMORY.md") || m.path().ends_with("memory\\MEMORY.md"));
        m.remember("x");
        m.reset().unwrap();
        assert_eq!(m.load(), "");
        assert!(m.pending().is_empty());
        m.reset().unwrap();
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn notes_round_trip() {
        let base = tmp("notes");
        assert_eq!(read_notes(&base, 4), None);
        write_notes(&base, 4, "plan: open Paint").unwrap();
        assert_eq!(read_notes(&base, 4).as_deref(), Some("plan: open Paint"));
        let _ = std::fs::remove_dir_all(&base);
    }
}

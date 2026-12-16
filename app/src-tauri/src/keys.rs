// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy.
//! Cloud provider API keys. They live in Windows Credential Manager under
//! "PointHand/api_key_<provider>", never in SQLite or config.toml. Older
//! builds kept them in the `app_config` table; `migrate` moves them once at
//! startup and deletes the rows.

use std::sync::{Arc, OnceLock};

use pointhand_agent::secrets::{self, SecretStore};
use rusqlite::Connection;

/// Settings rows and secret names for keys start with this.
pub const PREFIX: &str = "api_key_";

/// The process-wide store (memory only in unit tests).
pub fn store() -> &'static Arc<dyn SecretStore> {
    static STORE: OnceLock<Arc<dyn SecretStore>> = OnceLock::new();
    STORE.get_or_init(|| {
        #[cfg(test)]
        {
            Arc::new(secrets::MemoryStore::default())
        }
        #[cfg(not(test))]
        {
            secrets::system_store()
        }
    })
}

pub fn is_key_setting(key: &str) -> bool {
    key.starts_with(PREFIX)
}

/// Secret name for a cloud provider; local providers have no key.
pub fn secret_name(provider: &str) -> Result<String, String> {
    match provider.to_ascii_lowercase().as_str() {
        p @ ("openai" | "anthropic" | "google") => Ok(format!("{PREFIX}{p}")),
        _ => Err(format!("{provider} does not use an API key")),
    }
}

pub fn get(store: &dyn SecretStore, provider: &str) -> Option<String> {
    let name = secret_name(provider).ok()?;
    store.get(&name).ok().flatten().filter(|k| !k.is_empty())
}

pub fn has(store: &dyn SecretStore, provider: &str) -> bool {
    get(store, provider).is_some()
}

/// Stores a key; an empty key removes it.
pub fn set(store: &dyn SecretStore, provider: &str, key: &str) -> Result<(), String> {
    let name = secret_name(provider)?;
    match key.trim() {
        "" => store.delete(&name),
        k => store.set(&name, k),
    }
}

/// Moves `api_key_*` rows from `app_config` into the store and deletes the
/// rows that were stored (or empty). Returns how many rows were removed.
pub fn migrate(conn: &Connection, store: &dyn SecretStore) -> Result<usize, String> {
    let rows: Vec<(String, String)> = {
        let mut stmt = conn
            .prepare("SELECT key, value FROM app_config WHERE key LIKE 'api\\_key\\_%' ESCAPE '\\'")
            .map_err(|e| e.to_string())?;
        let mapped = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        mapped.filter_map(Result::ok).collect()
    };
    let done = secrets::migrate_rows(&rows, store);
    for name in &done {
        conn.execute("DELETE FROM app_config WHERE key = ?1", [name])
            .map_err(|e| e.to_string())?;
    }
    Ok(done.len())
}

#[tauri::command]
pub fn set_api_key(provider: String, key: String) -> Result<(), String> {
    set(store().as_ref(), &provider, &key)
}

#[tauri::command]
pub fn has_api_key(provider: String) -> bool {
    has(store().as_ref(), &provider)
}

#[tauri::command]
pub fn clear_api_key(provider: String) -> Result<(), String> {
    set(store().as_ref(), &provider, "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use pointhand_agent::secrets::MemoryStore;

    #[test]
    fn migrates_rows_and_deletes_them() {
        let conn = crate::database::open_in_memory().unwrap();
        crate::database::set_config(&conn, "api_key_openai", "sk-1").unwrap();
        crate::database::set_config(&conn, "api_key_anthropic", "").unwrap();
        crate::database::set_config(&conn, "apixkeyxother", "keep").unwrap();
        crate::database::set_config(&conn, "agent_model", "m").unwrap();
        let s = MemoryStore::default();
        assert_eq!(migrate(&conn, &s).unwrap(), 2);
        assert_eq!(get(&s, "openai").as_deref(), Some("sk-1"));
        assert!(!has(&s, "anthropic"));
        assert!(crate::database::get_config(&conn, "api_key_openai")
            .unwrap()
            .is_none());
        assert_eq!(
            crate::database::get_config(&conn, "agent_model")
                .unwrap()
                .as_deref(),
            Some("m")
        );
        assert_eq!(
            crate::database::get_config(&conn, "apixkeyxother")
                .unwrap()
                .as_deref(),
            Some("keep")
        );
        assert_eq!(migrate(&conn, &s).unwrap(), 0);
    }

    #[test]
    fn set_get_clear() {
        let s = MemoryStore::default();
        set(&s, "OpenAI", " sk-2 ").unwrap();
        assert_eq!(get(&s, "openai").as_deref(), Some("sk-2"));
        set(&s, "openai", "").unwrap();
        assert!(!has(&s, "openai"));
        assert!(set(&s, "ollama", "x").is_err());
        assert!(is_key_setting("api_key_openai") && !is_key_setting("agent_model"));
    }
}

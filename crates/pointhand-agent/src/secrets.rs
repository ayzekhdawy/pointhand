// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Provider API keys live in Windows Credential Manager (generic credentials
//! named "PointHand/<name>", current user only). [`migrate_plain_keys`] moves
//! any key still sitting in a plain config file into the store and removes it
//! from the file.

use toml::{Table, Value};

pub const TARGET_PREFIX: &str = "PointHand/";

pub trait SecretStore: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<String>, String>;
    fn set(&self, name: &str, secret: &str) -> Result<(), String>;
    fn delete(&self, name: &str) -> Result<(), String>;
}

/// In-memory store for tests and non-Windows builds.
#[derive(Default)]
pub struct MemoryStore(std::sync::Mutex<std::collections::HashMap<String, String>>);

impl SecretStore for MemoryStore {
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        Ok(self.0.lock().map_err(|e| e.to_string())?.get(name).cloned())
    }
    fn set(&self, name: &str, secret: &str) -> Result<(), String> {
        self.0
            .lock()
            .map_err(|e| e.to_string())?
            .insert(name.into(), secret.into());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<(), String> {
        self.0.lock().map_err(|e| e.to_string())?.remove(name);
        Ok(())
    }
}

#[cfg(windows)]
pub use credman::CredentialManager;

#[cfg(windows)]
mod credman {
    use super::{SecretStore, TARGET_PREFIX};
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_NOT_FOUND;
    use windows::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };

    /// Windows Credential Manager, current user.
    #[derive(Default)]
    pub struct CredentialManager;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn is_not_found(e: &windows::core::Error) -> bool {
        e.code() == ERROR_NOT_FOUND.to_hresult()
    }

    impl SecretStore for CredentialManager {
        fn get(&self, name: &str) -> Result<Option<String>, String> {
            let target = wide(&format!("{TARGET_PREFIX}{name}"));
            let mut out: *mut CREDENTIALW = std::ptr::null_mut();
            // SAFETY: target is NUL-terminated; out is freed with CredFree below.
            match unsafe { CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut out) } {
                Ok(()) => {
                    // SAFETY: CredReadW succeeded, so out points to a valid CREDENTIALW.
                    let secret = unsafe {
                        let c = &*out;
                        let bytes = std::slice::from_raw_parts(
                            c.CredentialBlob,
                            c.CredentialBlobSize as usize,
                        );
                        let units_len = bytes.len() / 2;
                        let units: Vec<u16> = (0..units_len)
                            .map(|i| u16::from_le_bytes([bytes[2 * i], bytes[2 * i + 1]]))
                            .collect();
                        let s = String::from_utf16_lossy(&units);
                        CredFree(out as *const _);
                        s
                    };
                    Ok(Some(secret))
                }
                Err(e) if is_not_found(&e) => Ok(None),
                Err(e) => Err(format!("Credential Manager read failed: {e}")),
            }
        }

        fn set(&self, name: &str, secret: &str) -> Result<(), String> {
            let mut target = wide(&format!("{TARGET_PREFIX}{name}"));
            let mut user = wide("PointHand");
            let mut blob: Vec<u8> = secret.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let cred = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: PWSTR(target.as_mut_ptr()),
                CredentialBlobSize: blob.len() as u32,
                CredentialBlob: blob.as_mut_ptr(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                UserName: PWSTR(user.as_mut_ptr()),
                ..Default::default()
            };
            // SAFETY: every pointer in cred outlives the call.
            unsafe { CredWriteW(&cred, 0) }
                .map_err(|e| format!("Credential Manager write failed: {e}"))
        }

        fn delete(&self, name: &str) -> Result<(), String> {
            let target = wide(&format!("{TARGET_PREFIX}{name}"));
            // SAFETY: target is NUL-terminated.
            match unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None) } {
                Ok(()) => Ok(()),
                Err(e) if is_not_found(&e) => Ok(()),
                Err(e) => Err(format!("Credential Manager delete failed: {e}")),
            }
        }
    }
}

/// The user's secret store: Credential Manager on Windows, memory elsewhere.
pub fn system_store() -> std::sync::Arc<dyn SecretStore> {
    #[cfg(windows)]
    {
        std::sync::Arc::new(CredentialManager)
    }
    #[cfg(not(windows))]
    {
        std::sync::Arc::new(MemoryStore::default())
    }
}

/// Moves plain-text keys kept as settings rows (name, value) into the store.
/// Returns the names of the rows that are safe to delete: stored ones and
/// empty ones. A row whose store write fails is kept, so no key is lost.
pub fn migrate_rows(rows: &[(String, String)], store: &dyn SecretStore) -> Vec<String> {
    let mut done = Vec::new();
    for (name, value) in rows {
        if value.trim().is_empty() || store.set(name, value.trim()).is_ok() {
            done.push(name.clone());
        }
    }
    done
}

/// Moves plain-text keys out of a TOML config.
///
/// `keys` maps a dotted config path (for example "agent.api_key") to the
/// secret name in the store. Non-empty values are stored, then removed from
/// the file. Returns the new file text (None when nothing changed) and the
/// secret names that were migrated. The file is only rewritten after every
/// key was stored, so a failure never loses a key.
pub fn migrate_plain_keys(
    config_text: &str,
    keys: &[(&str, &str)],
    store: &dyn SecretStore,
) -> Result<(Option<String>, Vec<String>), String> {
    let mut table: Table = config_text
        .parse()
        .map_err(|e: toml::de::Error| e.to_string())?;
    let mut moved = Vec::new();
    let mut changed = false;
    for (path, secret_name) in keys {
        let parts: Vec<&str> = path.split('.').collect();
        let Some(value) = take(&mut table, &parts) else {
            continue;
        };
        changed = true;
        if let Value::String(v) = value {
            if !v.trim().is_empty() {
                store.set(secret_name, v.trim())?;
                moved.push(secret_name.to_string());
            }
        }
    }
    if !changed {
        return Ok((None, moved));
    }
    Ok((
        Some(toml::to_string(&table).map_err(|e| e.to_string())?),
        moved,
    ))
}

/// Removes and returns the value at a dotted path.
fn take(table: &mut Table, parts: &[&str]) -> Option<Value> {
    match parts {
        [] => None,
        [leaf] => table.remove(*leaf),
        [head, rest @ ..] => match table.get_mut(*head) {
            Some(Value::Table(t)) => take(t, rest),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_rows_moves_keys_and_keeps_failures() {
        struct Failing;
        impl SecretStore for Failing {
            fn get(&self, _: &str) -> Result<Option<String>, String> {
                Ok(None)
            }
            fn set(&self, _: &str, _: &str) -> Result<(), String> {
                Err("locked".into())
            }
            fn delete(&self, _: &str) -> Result<(), String> {
                Ok(())
            }
        }
        let rows = vec![
            ("api_key_openai".to_string(), " sk-1 ".to_string()),
            ("api_key_x".to_string(), String::new()),
        ];
        let s = MemoryStore::default();
        assert_eq!(migrate_rows(&rows, &s), vec!["api_key_openai", "api_key_x"]);
        assert_eq!(s.get("api_key_openai").unwrap().as_deref(), Some("sk-1"));
        assert_eq!(migrate_rows(&rows, &Failing), vec!["api_key_x"]);
        let _ = system_store();
    }

    #[test]
    fn memory_store_round_trip() {
        let s = MemoryStore::default();
        assert_eq!(s.get("a").unwrap(), None);
        s.set("a", "1").unwrap();
        assert_eq!(s.get("a").unwrap().as_deref(), Some("1"));
        s.delete("a").unwrap();
        assert_eq!(s.get("a").unwrap(), None);
    }

    #[test]
    fn migrates_keys_and_removes_them_from_the_file() {
        let s = MemoryStore::default();
        let cfg =
            "[agent]\nprovider = \"anthropic\"\napi_key = \"sk-ant-123\"\n\n[search]\nkey = \"\"\n";
        let (text, moved) = migrate_plain_keys(
            cfg,
            &[
                ("agent.api_key", "anthropic"),
                ("search.key", "search"),
                ("missing.key", "x"),
            ],
            &s,
        )
        .unwrap();
        let text = text.unwrap();
        assert_eq!(moved, vec!["anthropic"]);
        assert!(!text.contains("sk-ant-123"));
        assert!(!text.contains("api_key"));
        assert!(!text.contains("key = "));
        assert!(text.contains("provider = \"anthropic\""));
        assert_eq!(s.get("anthropic").unwrap().as_deref(), Some("sk-ant-123"));
    }

    #[test]
    fn nothing_to_migrate_leaves_the_file_alone() {
        let s = MemoryStore::default();
        let (text, moved) = migrate_plain_keys(
            "[agent]\nprovider = \"ollama\"\n",
            &[("agent.api_key", "a")],
            &s,
        )
        .unwrap();
        assert_eq!(text, None);
        assert!(moved.is_empty());
        assert!(migrate_plain_keys("not = [toml", &[], &s).is_err());
    }

    struct Failing;
    impl SecretStore for Failing {
        fn get(&self, _: &str) -> Result<Option<String>, String> {
            Ok(None)
        }
        fn set(&self, _: &str, _: &str) -> Result<(), String> {
            Err("locked".into())
        }
        fn delete(&self, _: &str) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn a_failed_store_write_keeps_the_key_in_the_file() {
        let r = migrate_plain_keys(
            "[agent]\napi_key = \"k\"\n",
            &[("agent.api_key", "a")],
            &Failing,
        );
        assert_eq!(r, Err("locked".into()));
        assert_eq!(Failing.get("a").unwrap(), None);
        assert!(Failing.delete("a").is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn credential_manager_round_trip() {
        let s = CredentialManager;
        let name = format!("test-{}", std::process::id());
        s.set(&name, "sëcret").unwrap();
        assert_eq!(s.get(&name).unwrap().as_deref(), Some("sëcret"));
        s.delete(&name).unwrap();
        assert_eq!(s.get(&name).unwrap(), None);
        s.delete(&name).unwrap();
    }
}

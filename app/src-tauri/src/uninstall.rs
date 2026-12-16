// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Uninstall cleanup. The uninstaller (windows/hooks.nsh) runs
//! "PointHand --uninstall-cleanup" before removing files; this removes what
//! PointHand put outside its install folder: its Credential Manager entries
//! and its start-with-Windows task. It is not run when an update reinstalls.
//! User data (%APPDATA%) is kept unless the user ticks "Delete the
//! application data" on the uninstall page.

use pointhand_agent::secrets::SecretStore;

pub const FLAG: &str = "--uninstall-cleanup";

/// Every secret name PointHand stores (under "PointHand/" in Credential
/// Manager).
pub fn secret_names() -> Vec<String> {
    let mut names: Vec<String> = ["openai", "anthropic", "google"]
        .iter()
        .filter_map(|p| crate::keys::secret_name(p).ok())
        .collect();
    names.push(pointhand_fullaccess::proto::APP_SECRET.to_string());
    names
}

/// Deletes every PointHand secret; returns the names that could not be
/// deleted (a missing entry is not an error).
pub fn delete_secrets(store: &dyn SecretStore) -> Vec<String> {
    secret_names()
        .into_iter()
        .filter(|n| store.delete(n).is_err())
        .collect()
}

/// Removes what PointHand put outside its folder: stored secrets, the
/// start-with-Windows entry and its MCP entries in other apps' configs.
/// Returns what could not be removed.
pub fn cleanup() -> Vec<String> {
    let store = pointhand_agent::secrets::system_store();
    let failed: Vec<String> = delete_secrets(store.as_ref())
        .into_iter()
        .map(|n| format!("stored secret {n}"))
        .collect();
    // A missing task is not an error worth reporting.
    #[cfg(windows)]
    let _ = crate::autostart::disable_auto_start();
    crate::integrations::remove_all();
    failed
}

/// Runs the cleanup when PointHand was started with FLAG. Returns true when
/// it did, so the caller exits without starting the app.
pub fn run_if_requested() -> bool {
    if !std::env::args().any(|a| a == FLAG) {
        return false;
    }
    for item in cleanup() {
        eprintln!("pointhand: could not remove the {item}");
    }
    true
}

/// Settings → About → Prepare to uninstall. The Store (MSIX) build has no
/// uninstaller hook, so the user runs the same cleanup before removing the
/// app from Windows Settings. Settings and history are kept.
#[tauri::command]
pub fn prepare_uninstall() -> Result<(), String> {
    let failed = cleanup();
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("Could not remove: {}", failed.join(", ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pointhand_agent::secrets::MemoryStore;

    #[test]
    fn removes_every_key_and_the_full_access_pairing_only() {
        let store = MemoryStore::default();
        for n in secret_names() {
            store.set(&n, "x").unwrap();
        }
        store.set("someone_else", "keep").unwrap();
        assert!(delete_secrets(&store).is_empty());
        for n in secret_names() {
            assert_eq!(store.get(&n).unwrap(), None, "{n}");
        }
        assert_eq!(store.get("someone_else").unwrap().as_deref(), Some("keep"));
        assert!(secret_names().contains(&"api_key_openai".to_string()));
        assert!(secret_names().contains(&"FullAccess/app".to_string()));
    }
}

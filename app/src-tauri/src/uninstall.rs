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

/// Runs the cleanup when PointHand was started with FLAG. Returns true when
/// it did, so the caller exits without starting the app.
pub fn run_if_requested() -> bool {
    if !std::env::args().any(|a| a == FLAG) {
        return false;
    }
    let store = pointhand_agent::secrets::system_store();
    let failed = delete_secrets(store.as_ref());
    #[cfg(windows)]
    let _ = crate::autostart::disable_auto_start();
    crate::integrations::remove_all();
    for name in failed {
        eprintln!("pointhand: could not remove the stored secret {name}");
    }
    true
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

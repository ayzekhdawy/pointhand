// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Tray menu text in the Windows display language (Turkish or English).

/// Whether Windows shows its own interface in Turkish.
#[cfg(target_os = "windows")]
pub fn turkish() -> bool {
    // LANG_TURKISH = 0x1F; the primary language is the low 10 bits.
    // SAFETY: no arguments, no pointers.
    let lang = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    lang & 0x3ff == 0x1f
}

#[cfg(not(target_os = "windows"))]
pub fn turkish() -> bool {
    false
}

/// The tray label for `id`, in Turkish when `tr`.
pub fn label(id: &str, tr: bool) -> &'static str {
    match (id, tr) {
        ("show", false) => "Open PointHand",
        ("show", true) => "PointHand'i aç",
        ("pause_all", false) => "Pause all tasks",
        ("pause_all", true) => "Tüm görevleri duraklat",
        ("resume_all", false) => "Resume all tasks",
        ("resume_all", true) => "Tüm görevleri sürdür",
        ("stop_all", false) => "Stop all tasks",
        ("stop_all", true) => "Tüm görevleri durdur",
        ("tasks", false) => "Tasks",
        ("tasks", true) => "Görevler",
        ("settings", false) => "Settings",
        ("settings", true) => "Ayarlar",
        ("update", false) => "Check for updates",
        ("update", true) => "Güncellemeleri denetle",
        ("quit", false) => "Quit",
        ("quit", true) => "Çıkış",
        _ => "",
    }
}

/// "Update to {v} and restart" in the display language.
pub fn update_to(version: &str, tr: bool) -> String {
    if tr {
        format!("{version} sürümüne güncelle ve yeniden başlat")
    } else {
        format!("Update to {version} and restart")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tray_item_has_both_languages() {
        for id in [
            "show", "pause_all", "resume_all", "stop_all", "tasks", "settings", "update", "quit",
        ] {
            assert!(!label(id, false).is_empty(), "{id} en");
            assert!(!label(id, true).is_empty(), "{id} tr");
            assert_ne!(label(id, false), label(id, true), "{id}");
        }
        assert!(update_to("0.3.0", true).contains("0.3.0"));
        assert_eq!(update_to("0.3.0", false), "Update to 0.3.0 and restart");
    }
}

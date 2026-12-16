// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Window surfaces: Windows 11 rounded corners and Mica / Acrylic backdrops.
//!
//! Materials are progressive enhancement. An earlier version of the app removed blur
//! because it flickered on some GPUs, so PointHand only turns a backdrop on
//! when Windows can draw it well (Windows 11; Acrylic from 22H2) and the user
//! has transparency effects on, and the user can switch it off in Settings.
//! The front end always keeps a solid token surface as the fallback.
//!
//! Docs: https://learn.microsoft.com/windows/apps/design/style/mica,
//! https://learn.microsoft.com/windows/apps/desktop/modernize/apply-rounded-corners

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Material {
    Mica,
    Acrylic,
    None,
}

/// First Windows 11 build (Mica available).
const WIN11_BUILD: u32 = 22000;
/// Windows 11 22H2: system backdrop API, Acrylic without resize lag.
const WIN11_22H2_BUILD: u32 = 22621;

/// Which material to draw. Pure so it can be tested anywhere.
pub fn choose_material(
    requested: Material,
    enabled: bool,
    build: Option<u32>,
    transparency_effects: bool,
) -> Material {
    if !enabled || !transparency_effects {
        return Material::None;
    }
    match (requested, build) {
        (Material::Acrylic, Some(b)) if b >= WIN11_22H2_BUILD => Material::Acrylic,
        (Material::Mica, Some(b)) if b >= WIN11_BUILD => Material::Mica,
        _ => Material::None,
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWMWCP_ROUNDSMALL,
        DWM_WINDOW_CORNER_PREFERENCE,
    };
    use windows::Win32::System::Registry::{
        RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    };

    fn reg_dword(root: HKEY, key: PCWSTR, value: PCWSTR) -> Option<u32> {
        let mut data: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: data/size point to a valid u32 buffer for the call.
        let status = unsafe {
            RegGetValueW(
                root,
                key,
                value,
                RRF_RT_REG_DWORD,
                None,
                Some(&mut data as *mut u32 as *mut _),
                Some(&mut size),
            )
        };
        status.is_ok().then_some(data)
    }

    fn reg_string(root: HKEY, key: PCWSTR, value: PCWSTR) -> Option<String> {
        let mut buf = [0u16; 64];
        let mut size = (buf.len() * 2) as u32;
        // SAFETY: buf/size describe a valid UTF-16 buffer for the call.
        let status = unsafe {
            RegGetValueW(
                root,
                key,
                value,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut _),
                Some(&mut size),
            )
        };
        if status.is_err() {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }

    pub fn windows_build() -> Option<u32> {
        reg_string(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
        )
        .and_then(|s| s.trim().parse().ok())
    }

    /// Settings > Personalisation > Colours > "Choose your default Windows
    /// mode" is Light (the taskbar is light).
    pub fn taskbar_is_light() -> bool {
        reg_dword(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
        ) == Some(1)
    }

    /// Settings > Personalisation > Colours > Transparency effects.
    pub fn transparency_effects_enabled() -> bool {
        reg_dword(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("EnableTransparency"),
        )
        .map(|v| v != 0)
        .unwrap_or(true)
    }

    pub fn round_corners(hwnd: HWND, small: bool) {
        let pref: DWM_WINDOW_CORNER_PREFERENCE = if small {
            DWMWCP_ROUNDSMALL
        } else {
            DWMWCP_ROUND
        };
        // SAFETY: valid HWND from Tauri; attribute size matches the value type.
        // Fails harmlessly on Windows 10, which has no rounded corners.
        let _ = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &pref as *const _ as *const _,
                std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
            )
        };
    }
}

/// Applies the backdrop and rounded corners to the calling window and returns
/// what is actually drawn, so the front end can pick a translucent or solid
/// surface.
#[cfg(target_os = "windows")]
#[cfg_attr(coverage_nightly, coverage(off))]
#[tauri::command]
pub fn apply_window_material(
    window: tauri::WebviewWindow,
    material: Material,
    enabled: bool,
) -> Material {
    use tauri::utils::config::WindowEffectsConfig;
    use tauri::window::{Effect, EffectState};

    if let Ok(hwnd) = window.hwnd() {
        platform::round_corners(windows::Win32::Foundation::HWND(hwnd.0 as _), false);
    }
    let chosen = choose_material(
        material,
        enabled,
        platform::windows_build(),
        platform::transparency_effects_enabled(),
    );
    let effect = match chosen {
        Material::Mica => Some(Effect::Mica),
        Material::Acrylic => Some(Effect::Acrylic),
        Material::None => None,
    };
    let config = effect.map(|e| WindowEffectsConfig {
        effects: vec![e],
        state: Some(EffectState::FollowsWindowActiveState),
        radius: None,
        color: None,
    });
    match window.set_effects(config) {
        Ok(()) => chosen,
        Err(_) => {
            let _ = window.set_effects(None::<WindowEffectsConfig>);
            Material::None
        }
    }
}

/// Whether the Windows taskbar is light, to pick the tray glyph.
#[cfg(target_os = "windows")]
pub fn taskbar_is_light() -> bool {
    platform::taskbar_is_light()
}

#[cfg(not(target_os = "windows"))]
pub fn taskbar_is_light() -> bool {
    false
}

#[cfg(not(target_os = "windows"))]
#[tauri::command]
pub fn apply_window_material(_material: Material, _enabled: bool) -> Material {
    Material::None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_or_no_transparency_means_solid() {
        assert_eq!(
            choose_material(Material::Mica, false, Some(26100), true),
            Material::None
        );
        assert_eq!(
            choose_material(Material::Mica, true, Some(26100), false),
            Material::None
        );
    }

    #[test]
    fn mica_needs_windows_11() {
        assert_eq!(
            choose_material(Material::Mica, true, Some(19045), true),
            Material::None
        );
        assert_eq!(
            choose_material(Material::Mica, true, Some(22000), true),
            Material::Mica
        );
        assert_eq!(
            choose_material(Material::Mica, true, None, true),
            Material::None
        );
    }

    #[test]
    fn acrylic_needs_22h2() {
        assert_eq!(
            choose_material(Material::Acrylic, true, Some(22000), true),
            Material::None
        );
        assert_eq!(
            choose_material(Material::Acrylic, true, Some(22621), true),
            Material::Acrylic
        );
        assert_eq!(
            choose_material(Material::None, true, Some(26100), true),
            Material::None
        );
    }

    #[test]
    fn serialises_lowercase() {
        assert_eq!(
            serde_json::to_string(&Material::Acrylic).unwrap(),
            "\"acrylic\""
        );
        let m: Material = serde_json::from_str("\"mica\"").unwrap();
        assert_eq!(m, Material::Mica);
    }
}

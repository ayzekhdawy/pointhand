// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Helpers for the first-run wizard: test an API key, see whether Ollama
//! runs, size the local model to this PC, and open links and the Windows
//! microphone page. Keys are read from Credential Manager or passed in and
//! are never logged or stored here.

use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

/// Default local model (small enough for 8 GB machines).
pub const LOCAL_MODEL: &str = "qwen2.5:3b";
/// Offered on machines with plenty of memory.
pub const LARGER_LOCAL_MODEL: &str = "qwen2.5:7b";
const LARGER_MIN_GB: u64 = 24;

/// The request that checks a key: a cheap "list models" call.
#[derive(Debug, PartialEq)]
pub struct KeyCheck {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
}

pub fn key_check(provider: &str, key: &str) -> Result<KeyCheck, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("Paste a key first".into());
    }
    match provider {
        "openai" => Ok(KeyCheck {
            url: "https://api.openai.com/v1/models".into(),
            headers: vec![("authorization", format!("Bearer {key}"))],
        }),
        "anthropic" => Ok(KeyCheck {
            url: "https://api.anthropic.com/v1/models".into(),
            headers: vec![
                ("x-api-key", key.to_string()),
                ("anthropic-version", "2023-06-01".into()),
            ],
        }),
        "google" => Ok(KeyCheck {
            url: "https://generativelanguage.googleapis.com/v1beta/models".into(),
            headers: vec![("x-goog-api-key", key.to_string())],
        }),
        other => Err(format!("{other} does not use an API key")),
    }
}

/// Words for a key-check answer.
pub fn key_verdict(status: u16) -> Result<String, String> {
    match status {
        200..=299 => Ok("The key works.".into()),
        401 | 403 => Err("The provider refused this key. Check that you copied all of it.".into()),
        429 => Ok("The key works, but the provider is limiting requests right now.".into()),
        s => Err(format!("The provider answered {s}. Try again in a moment.")),
    }
}

/// Tests a key: the one passed in, else the stored one.
#[tauri::command]
pub async fn test_api_key(provider: String, key: Option<String>) -> Result<String, String> {
    let key = match key.filter(|k| !k.trim().is_empty()) {
        Some(k) => k,
        None => crate::keys::get(crate::keys::store().as_ref(), &provider)
            .ok_or("No key saved for this provider yet")?,
    };
    let check = key_check(&provider, &key)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client.get(&check.url);
    for (name, value) in &check.headers {
        req = req.header(*name, value);
    }
    let resp = req
        .send()
        .await
        .map_err(|_| "Could not reach the provider. Check your internet connection.".to_string())?;
    key_verdict(resp.status().as_u16())
}

#[derive(Debug, Serialize, PartialEq)]
pub struct OllamaStatus {
    pub running: bool,
    pub version: Option<String>,
}

/// Whether Ollama answers on 127.0.0.1:11434.
#[tauri::command]
pub async fn ollama_status() -> OllamaStatus {
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
    {
        Ok(c) => c,
        Err(_) => {
            return OllamaStatus {
                running: false,
                version: None,
            }
        }
    };
    match client
        .get("http://127.0.0.1:11434/api/version")
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => {
            let version = r
                .json::<Value>()
                .await
                .ok()
                .and_then(|v| v.get("version").and_then(Value::as_str).map(str::to_string));
            OllamaStatus {
                running: true,
                version,
            }
        }
        _ => OllamaStatus {
            running: false,
            version: None,
        },
    }
}

#[derive(Debug, Serialize, PartialEq)]
pub struct LocalModelAdvice {
    pub memory_gb: Option<u64>,
    pub recommended: &'static str,
    /// A bigger model worth offering on this machine, if any.
    pub larger: Option<&'static str>,
}

pub fn advise(memory_gb: Option<u64>) -> LocalModelAdvice {
    LocalModelAdvice {
        memory_gb,
        recommended: LOCAL_MODEL,
        larger: memory_gb
            .filter(|gb| *gb >= LARGER_MIN_GB)
            .map(|_| LARGER_LOCAL_MODEL),
    }
}

#[cfg(target_os = "windows")]
fn memory_gb() -> Option<u64> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut s = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut s) }.ok()?;
    // Round to the size on the box (15.7 GB usable → 16).
    Some((s.ullTotalPhys + (1 << 29)) >> 30)
}

#[cfg(not(target_os = "windows"))]
fn memory_gb() -> Option<u64> {
    None
}

/// Which local model suits this PC.
#[tauri::command]
pub fn local_model_advice() -> LocalModelAdvice {
    advise(memory_gb())
}

/// Links the app may open: https pages and the Windows microphone page.
pub fn openable(url: &str) -> bool {
    if url == "ms-settings:privacy-microphone" {
        return true;
    }
    url.starts_with("https://")
        && url.len() <= 2048
        && !url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "\"<>^|`".contains(c))
}

/// Opens a link in the default browser (or Windows Settings). The URL is
/// passed as one argument, never through a shell.
#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    if !openable(&url) {
        return Err("PointHand only opens https links here".into());
    }
    #[cfg(target_os = "windows")]
    {
        let mut cmd = if url.starts_with("ms-settings:") {
            let mut c = std::process::Command::new("explorer.exe");
            c.arg(&url);
            c
        } else {
            let mut c = std::process::Command::new("rundll32.exe");
            c.args(["url.dll,FileProtocolHandler", &url]);
            c
        };
        cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Opening links is only wired up on Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_checks_use_the_list_models_call() {
        let k = key_check("openai", " k1 ").unwrap();
        assert_eq!(k.url, "https://api.openai.com/v1/models");
        assert_eq!(k.headers, vec![("authorization", "Bearer k1".to_string())]);
        let a = key_check("anthropic", "k2").unwrap();
        assert!(a.headers.contains(&("x-api-key", "k2".to_string())));
        let g = key_check("google", "k3").unwrap();
        assert!(!g.url.contains("k3"), "the key must not go in the URL");
        assert!(key_check("ollama", "k").is_err());
        assert!(key_check("openai", "  ").is_err());
    }

    #[test]
    fn verdicts() {
        assert!(key_verdict(200).is_ok());
        assert!(key_verdict(401).unwrap_err().contains("refused"));
        assert!(key_verdict(429).is_ok());
        assert!(key_verdict(500).is_err());
    }

    #[test]
    fn local_model_is_sized_to_memory() {
        assert_eq!(advise(Some(8)).recommended, "qwen2.5:3b");
        assert_eq!(advise(Some(16)).larger, None);
        assert_eq!(advise(Some(32)).larger, Some("qwen2.5:7b"));
        assert_eq!(advise(None).larger, None);
    }

    #[test]
    fn only_https_and_the_microphone_page_open() {
        assert!(openable("https://ollama.com/download"));
        assert!(openable("ms-settings:privacy-microphone"));
        assert!(!openable("http://example.com"));
        assert!(!openable("file:///C:/Windows/System32/calc.exe"));
        assert!(!openable("https://x.com/a b"));
        assert!(!openable("https://x.com/\"&calc"));
        assert!(!openable("ms-settings:privacy-webcam"));
    }
}

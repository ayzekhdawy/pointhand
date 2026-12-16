// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Local-model download helper for Ollama models.
//!
//! Before a pull the user sees the model's download size (from the public
//! Ollama registry manifest) and the free space on the disk that holds the
//! Ollama models folder. The pull itself is Ollama's own `/api/pull` on this
//! PC; progress arrives as OLLAMA_EVENT events. Nothing downloads unless the
//! user presses Download, and only the local Ollama address is used.

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

pub const OLLAMA_EVENT: &str = "pointhand://ollama-pull";
const OLLAMA_URL: &str = "http://127.0.0.1:11434";
const REGISTRY: &str = "https://registry.ollama.ai/v2/";
/// Room kept free beyond the model itself.
pub const HEADROOM: u64 = 256 << 20;

/// The registry manifest URL for a model name such as "qwen2.5:3b" or
/// "user/model:tag"; None for names on another host (for example hf.co/...).
pub fn manifest_url(name: &str) -> Option<String> {
    let name = name.trim();
    if !crate::voice::valid_model_name(name) {
        return None;
    }
    let (path, tag) = match name.rfind(':') {
        Some(i) if !name[i..].contains('/') => (&name[..i], &name[i + 1..]),
        _ => (name, "latest"),
    };
    if path.is_empty() || tag.is_empty() {
        return None;
    }
    let parts: Vec<&str> = path.split('/').collect();
    let repo = match parts.as_slice() {
        [one] => format!("library/{one}"),
        [ns, model] if !ns.contains('.') => format!("{ns}/{model}"),
        _ => return None,
    };
    Some(format!("{REGISTRY}{repo}/manifests/{tag}"))
}

/// Total download size from a registry manifest (layers plus config).
pub fn manifest_size(manifest: &Value) -> Option<u64> {
    let layers = manifest.get("layers")?.as_array()?;
    let mut total = manifest["config"]["size"].as_u64().unwrap_or(0);
    for l in layers {
        total += l.get("size")?.as_u64()?;
    }
    (total > 0).then_some(total)
}

/// Whether an installed tag list holds the model ("x" means "x:latest").
pub fn is_installed(installed: &[String], name: &str) -> bool {
    let full = |n: &str| {
        if n.rsplit('/').next().is_some_and(|last| last.contains(':')) {
            n.to_string()
        } else {
            format!("{n}:latest")
        }
    };
    let want = full(name.trim());
    installed.iter().any(|n| full(n) == want)
}

/// One progress line from Ollama's pull stream, as an event payload.
pub fn progress_event(name: &str, line: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(line).ok()?;
    if let Some(err) = v["error"].as_str() {
        return Some(json!({ "event": "error", "name": name, "message": err }));
    }
    let status = v["status"].as_str().unwrap_or("");
    if status == "success" {
        return Some(json!({ "event": "done", "name": name }));
    }
    Some(json!({
        "event": "progress",
        "name": name,
        "status": status,
        "done": v["completed"].as_u64().unwrap_or(0),
        "total": v["total"].as_u64().unwrap_or(0),
    }))
}

/// Where Ollama keeps its models: OLLAMA_MODELS, else ~/.ollama/models.
fn models_dir() -> Option<std::path::PathBuf> {
    if let Some(p) = std::env::var_os("OLLAMA_MODELS").filter(|p| !p.is_empty()) {
        return Some(p.into());
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(std::path::Path::new(&home).join(".ollama").join("models"))
}

/// Free bytes on the disk that holds path (or its nearest existing parent).
pub fn disk_free(path: &std::path::Path) -> Option<u64> {
    let mut p = path;
    while !p.exists() {
        p = p.parent()?;
    }
    free_bytes(p)
}

#[cfg(windows)]
fn free_bytes(p: &std::path::Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = p
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free = 0u64;
    // SAFETY: wide is NUL-terminated and outlives the call; free is a valid out pointer.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

#[cfg(not(windows))]
fn free_bytes(_p: &std::path::Path) -> Option<u64> {
    None
}

#[derive(Debug, Serialize)]
pub struct OllamaModelInfo {
    pub name: String,
    /// None when Ollama is not running.
    pub installed: Option<bool>,
    /// Download size in bytes; None when the registry cannot say.
    pub size: Option<u64>,
    /// Free bytes where Ollama stores models.
    pub free: Option<u64>,
    pub needs: Option<u64>,
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(5))
        .build()
        .map_err(|e| e.to_string())
}

/// Size, free disk space and whether the model is already pulled.
#[tauri::command]
pub async fn ollama_model_info(name: String) -> Result<OllamaModelInfo, String> {
    let name = name.trim().to_string();
    if !crate::voice::valid_model_name(&name) {
        return Err("not a valid Ollama model name".into());
    }
    let http = client()?;
    let installed = crate::models::fetch_installed_model_names(&http, OLLAMA_URL)
        .await
        .ok()
        .map(|list| is_installed(&list, &name));
    let mut size = None;
    if let Some(url) = manifest_url(&name) {
        if let Ok(resp) = http
            .get(url)
            .header(
                "Accept",
                "application/vnd.docker.distribution.manifest.v2+json",
            )
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(v) = resp.json::<Value>().await {
                    size = manifest_size(&v);
                }
            }
        }
    }
    let free = models_dir().and_then(|d| disk_free(&d));
    Ok(OllamaModelInfo {
        name,
        installed,
        size,
        free,
        needs: size.map(|s| s + HEADROOM),
    })
}

/// Pulls a model through the local Ollama; progress as OLLAMA_EVENT events.
#[tauri::command]
pub async fn ollama_pull(app: AppHandle, name: String) -> Result<(), String> {
    let name = name.trim().to_string();
    if !crate::voice::valid_model_name(&name) {
        return Err("not a valid Ollama model name".into());
    }
    let resp = client()?
        .post(format!("{OLLAMA_URL}/api/pull"))
        .json(&json!({ "model": name, "stream": true }))
        .send()
        .await
        .map_err(|_| {
            "Ollama is not running. Install it from ollama.com and start it, then try again."
                .to_string()
        })?;
    if !resp.status().is_success() {
        return Err(format!("Ollama answered HTTP {}", resp.status().as_u16()));
    }
    tauri::async_runtime::spawn(async move {
        use futures_util::StreamExt;
        let mut stream = resp.bytes_stream();
        let mut buf: Vec<u8> = Vec::new();
        let mut finished = false;
        let mut last_pct: i64 = -1;
        while let Some(chunk) = stream.next().await {
            let Ok(chunk) = chunk else { break };
            buf.extend_from_slice(&chunk);
            while let Some(i) = buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = buf.drain(..=i).collect();
                let Some(ev) = progress_event(&name, String::from_utf8_lossy(&line).trim()) else {
                    continue;
                };
                if ev["event"] == "progress" {
                    let (d, t) = (
                        ev["done"].as_u64().unwrap_or(0),
                        ev["total"].as_u64().unwrap_or(0),
                    );
                    let pct = (d * 100).checked_div(t).map_or(-1, |p| p as i64);
                    if pct == last_pct && t > 0 {
                        continue;
                    }
                    last_pct = pct;
                } else {
                    finished = true;
                }
                let _ = app.emit(OLLAMA_EVENT, ev);
            }
        }
        if !finished {
            let _ = app.emit(
                OLLAMA_EVENT,
                json!({ "event": "error", "name": name, "message": "download stopped" }),
            );
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_urls_follow_the_registry_layout() {
        assert_eq!(
            manifest_url("qwen2.5:3b").as_deref(),
            Some("https://registry.ollama.ai/v2/library/qwen2.5/manifests/3b")
        );
        assert_eq!(
            manifest_url("llama3.2").as_deref(),
            Some("https://registry.ollama.ai/v2/library/llama3.2/manifests/latest")
        );
        assert_eq!(
            manifest_url("someone/model:q4").as_deref(),
            Some("https://registry.ollama.ai/v2/someone/model/manifests/q4")
        );
        assert_eq!(manifest_url("hf.co/x/y:q4"), None);
        assert_eq!(manifest_url("bad name"), None);
        assert_eq!(manifest_url("x:"), None);
    }

    #[test]
    fn sizes_add_layers_and_config() {
        let m = json!({ "config": { "size": 10 }, "layers": [{ "size": 100 }, { "size": 5 }] });
        assert_eq!(manifest_size(&m), Some(115));
        assert_eq!(
            manifest_size(&json!({ "layers": [{ "digest": "x" }] })),
            None
        );
        assert_eq!(manifest_size(&json!({})), None);
    }

    #[test]
    fn installed_treats_a_bare_name_as_latest() {
        let list = vec!["qwen2.5:3b".to_string(), "llama3.2:latest".to_string()];
        assert!(is_installed(&list, "qwen2.5:3b"));
        assert!(is_installed(&list, "llama3.2"));
        assert!(!is_installed(&list, "qwen2.5"));
        assert!(!is_installed(&list, "qwen2.5:7b"));
    }

    #[test]
    fn pull_lines_become_events() {
        let p = progress_event(
            "m",
            r#"{"status":"pulling abc","completed":50,"total":200}"#,
        )
        .unwrap();
        assert_eq!(
            (p["event"].as_str(), p["done"].as_u64(), p["total"].as_u64()),
            (Some("progress"), Some(50), Some(200))
        );
        assert_eq!(
            progress_event("m", r#"{"status":"success"}"#).unwrap()["event"],
            "done"
        );
        let e = progress_event(
            "m",
            r#"{"error":"pull model manifest: file does not exist"}"#,
        )
        .unwrap();
        assert_eq!(e["event"], "error");
        assert!(progress_event("m", "not json").is_none());
    }

    #[test]
    fn free_space_walks_up_to_an_existing_folder() {
        let missing = std::env::temp_dir()
            .join("pointhand-no-such-dir")
            .join("deeper");
        let got = disk_free(&missing);
        if cfg!(windows) {
            assert!(got.unwrap_or(0) > 0);
        } else {
            assert!(got.is_none());
        }
    }
}

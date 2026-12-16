// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Settings → Agent → Provider per role.
//!
//! Requests typed in the ask bar use the Agent provider. Background tasks
//! (the Tasks panel and tasks the voice assistant starts) can use another
//! one, for example Ollama to keep everything on this PC with the Local
//! voice profile. The voice assistant itself is set in Settings → Sound →
//! Voice. API keys stay in Credential Manager; nothing here holds a key.

use std::sync::{Mutex, OnceLock};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::providers::ProviderConfig;

const KEY: &str = "agent.roles";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoleProvider {
    /// "" = same as the Agent provider; otherwise ollama, openai or anthropic.
    pub provider: String,
    pub model: String,
    pub base_url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoleSettings {
    /// Background tasks (delegated work).
    pub background: RoleProvider,
}

fn default_url(provider: &str) -> &'static str {
    match provider {
        "openai" => "https://api.openai.com/v1",
        "anthropic" => "https://api.anthropic.com",
        _ => "http://127.0.0.1:11434",
    }
}

impl RoleProvider {
    fn normalized(mut self) -> Self {
        self.provider = self.provider.trim().to_lowercase();
        if !matches!(self.provider.as_str(), "ollama" | "openai" | "anthropic") {
            return Self::default();
        }
        self.model = self.model.trim().chars().take(100).collect();
        self.base_url = self.base_url.trim().to_string();
        if self.base_url.is_empty() {
            self.base_url = default_url(&self.provider).into();
        }
        if self.model.is_empty() {
            return Self::default();
        }
        self
    }

    /// The config for this role: its own provider, or the Agent one.
    pub fn resolve(&self, agent: ProviderConfig) -> ProviderConfig {
        match crate::agent::parse_provider(&self.provider) {
            Ok(kind) if !self.model.is_empty() => ProviderConfig {
                provider: kind,
                model: self.model.clone(),
                base_url: self.base_url.clone(),
                api_key: String::new(),
            },
            _ => agent,
        }
    }
}

impl RoleSettings {
    pub fn normalized(self) -> Self {
        Self {
            background: self.background.normalized(),
        }
    }

    pub fn parse(text: Option<&str>) -> Self {
        text.and_then(|t| serde_json::from_str::<Self>(t).ok())
            .unwrap_or_default()
            .normalized()
    }
}

static DB: OnceLock<Mutex<Connection>> = OnceLock::new();

pub fn init(conn: Connection) {
    let _ = DB.set(Mutex::new(conn));
}

pub fn load() -> RoleSettings {
    let stored = DB.get().and_then(|db| {
        let conn = db.lock().ok()?;
        crate::database::get_config(&conn, KEY).ok().flatten()
    });
    RoleSettings::parse(stored.as_deref())
}

/// The provider for background tasks.
pub fn background(agent: ProviderConfig) -> ProviderConfig {
    load().background.resolve(agent)
}

#[tauri::command]
pub fn get_role_providers() -> RoleSettings {
    load()
}

#[tauri::command]
pub fn set_role_providers(settings: RoleSettings) -> Result<RoleSettings, String> {
    let s = settings.normalized();
    let db = DB.get().ok_or("settings are not open")?;
    let conn = db.lock().map_err(|_| "settings are busy")?;
    let json = serde_json::to_string(&s).map_err(|e| e.to_string())?;
    crate::database::set_config(&conn, KEY, &json).map_err(|e| e.to_string())?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::Provider;

    fn agent() -> ProviderConfig {
        ProviderConfig {
            provider: Provider::Anthropic,
            model: "claude".into(),
            base_url: "https://api.anthropic.com".into(),
            api_key: String::new(),
        }
    }

    #[test]
    fn same_as_agent_by_default_and_for_bad_values() {
        assert_eq!(RoleSettings::parse(None), RoleSettings::default());
        let r = RoleSettings::parse(Some(r#"{"background":{"provider":"evil","model":"x"}}"#));
        assert_eq!(r.background, RoleProvider::default());
        assert_eq!(r.background.resolve(agent()).model, "claude");
    }

    #[test]
    fn background_can_use_ollama_while_typed_requests_use_the_agent() {
        let r = RoleSettings::parse(Some(
            r#"{"background":{"provider":"Ollama","model":"qwen2.5:3b"}}"#,
        ));
        let c = r.background.resolve(agent());
        assert_eq!(c.provider, Provider::Ollama);
        assert_eq!(c.model, "qwen2.5:3b");
        assert_eq!(c.base_url, "http://127.0.0.1:11434");
        assert!(c.api_key.is_empty());
    }

    #[test]
    fn a_role_without_a_model_falls_back() {
        let r = RoleSettings::parse(Some(r#"{"background":{"provider":"openai","model":"  "}}"#));
        assert_eq!(r.background, RoleProvider::default());
    }
}

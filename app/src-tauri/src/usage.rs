// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Settings → Sound → Voice → Usage: what voice sessions used (audio
//! seconds in and out, screen frames, tokens when reported), the estimated
//! cost from the user's price table (voice-prices.toml next to config.toml),
//! per session and per month, and an optional monthly cap that ends a cloud
//! voice session when reached. Counters only: no audio, frames or text.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use pointhand_agent::voice::usage::{cap_reached, Counters, PriceTable, DEFAULT_PRICES};
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

pub const USAGE_EVENT: &str = "pointhand://voice-usage";
const CAP_KEY: &str = "voice.usage_cap";
const PRICES_FILE: &str = "voice-prices.toml";

struct Store {
    conn: Connection,
    prices_path: Option<PathBuf>,
}

static STORE: OnceLock<Mutex<Store>> = OnceLock::new();

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SessionUsage {
    pub provider: String,
    pub counters: Counters,
    #[serde(skip)]
    last: Counters,
}

static SESSION: Mutex<Option<SessionUsage>> = Mutex::new(None);

pub fn create_table(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS voice_usage (
            month TEXT NOT NULL,
            provider TEXT NOT NULL,
            audio_in_secs REAL NOT NULL DEFAULT 0,
            audio_out_secs REAL NOT NULL DEFAULT 0,
            frames INTEGER NOT NULL DEFAULT 0,
            prompt_tokens INTEGER NOT NULL DEFAULT 0,
            completion_tokens INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (month, provider)
        );",
    )
}

/// The current month on this PC, as YYYY-MM.
pub fn this_month(conn: &Connection) -> rusqlite::Result<String> {
    conn.query_row("SELECT strftime('%Y-%m', 'now', 'localtime')", [], |r| {
        r.get(0)
    })
}

pub fn add_to_month(
    conn: &Connection,
    month: &str,
    provider: &str,
    d: &Counters,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO voice_usage (month, provider, audio_in_secs, audio_out_secs, frames, prompt_tokens, completion_tokens)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(month, provider) DO UPDATE SET
            audio_in_secs = audio_in_secs + excluded.audio_in_secs,
            audio_out_secs = audio_out_secs + excluded.audio_out_secs,
            frames = frames + excluded.frames,
            prompt_tokens = prompt_tokens + excluded.prompt_tokens,
            completion_tokens = completion_tokens + excluded.completion_tokens",
        params![
            month,
            provider,
            d.audio_in_secs,
            d.audio_out_secs,
            d.frames as i64,
            d.prompt_tokens as i64,
            d.completion_tokens as i64
        ],
    )?;
    Ok(())
}

pub fn month_rows(conn: &Connection, month: &str) -> rusqlite::Result<Vec<(String, Counters)>> {
    let mut stmt = conn.prepare(
        "SELECT provider, audio_in_secs, audio_out_secs, frames, prompt_tokens, completion_tokens
         FROM voice_usage WHERE month = ?1 ORDER BY provider",
    )?;
    let rows = stmt.query_map(params![month], |r| {
        Ok((
            r.get::<_, String>(0)?,
            Counters {
                audio_in_secs: r.get(1)?,
                audio_out_secs: r.get(2)?,
                frames: r.get::<_, i64>(3)?.max(0) as u64,
                prompt_tokens: r.get::<_, i64>(4)?.max(0) as u64,
                completion_tokens: r.get::<_, i64>(5)?.max(0) as u64,
            },
        ))
    })?;
    rows.collect()
}

pub fn month_cost(rows: &[(String, Counters)], prices: &PriceTable) -> f64 {
    rows.iter().filter_map(|(p, c)| prices.cost(p, c)).sum()
}

/// A monthly cap in the price table's currency; 0 = off.
pub fn parse_cap(text: Option<&str>) -> f64 {
    text.and_then(|t| serde_json::from_str::<Value>(t).ok())
        .and_then(|v| v["monthly_cap"].as_f64())
        .filter(|c| c.is_finite() && *c > 0.0)
        .map(|c| c.min(100_000.0))
        .unwrap_or(0.0)
}

/// The user's price table, written from the shipped defaults on first use.
/// A table that does not parse is reported and the defaults are used.
pub fn load_prices(path: Option<&Path>) -> (PriceTable, Option<String>) {
    let Some(path) = path else {
        return (PriceTable::defaults(), None);
    };
    if !path.exists() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, DEFAULT_PRICES);
    }
    match std::fs::read_to_string(path) {
        Ok(text) => match PriceTable::parse(&text) {
            Ok(t) => (t, None),
            Err(e) => (PriceTable::defaults(), Some(e)),
        },
        Err(e) => (PriceTable::defaults(), Some(e.to_string())),
    }
}

pub fn init(conn: Connection, config_dir: Option<PathBuf>) {
    if let Err(e) = create_table(&conn) {
        eprintln!("pointhand: usage meter unavailable: {e}");
        return;
    }
    let _ = STORE.set(Mutex::new(Store {
        conn,
        prices_path: config_dir.map(|d| d.join(PRICES_FILE)),
    }));
}

fn cap_now(conn: &Connection) -> f64 {
    parse_cap(
        crate::database::get_config(conn, CAP_KEY)
            .ok()
            .flatten()
            .as_deref(),
    )
}

/// Starts counting a new session.
pub fn begin_session(provider: &str) {
    *SESSION.lock().unwrap() = Some(SessionUsage {
        provider: provider.to_string(),
        ..Default::default()
    });
}

/// The monthly cap is set and this month's estimate has reached it.
pub fn cap_already_reached() -> bool {
    let Some(store) = STORE.get() else {
        return false;
    };
    let Ok(s) = store.lock() else { return false };
    let cap = cap_now(&s.conn);
    if cap <= 0.0 {
        return false;
    }
    let (prices, _) = load_prices(s.prices_path.as_deref());
    let rows = this_month(&s.conn)
        .and_then(|m| month_rows(&s.conn, &m))
        .unwrap_or_default();
    cap_reached(month_cost(&rows, &prices), cap)
}

/// Adds one "usage" event (running totals for the session). Returns true
/// when the monthly cap is now reached.
pub fn record(app: &AppHandle, event: &Value) -> bool {
    let now = Counters::from_event(event);
    let (provider, delta) = {
        let mut guard = SESSION.lock().unwrap();
        let Some(sess) = guard.as_mut() else {
            return false;
        };
        let d = now.since(&sess.last);
        sess.last = now;
        sess.counters.add(&d);
        (sess.provider.clone(), d)
    };
    let mut reached = false;
    if let Some(store) = STORE.get() {
        if let Ok(s) = store.lock() {
            if let Ok(month) = this_month(&s.conn) {
                if !delta.is_empty() {
                    let _ = add_to_month(&s.conn, &month, &provider, &delta);
                }
                let cap = cap_now(&s.conn);
                if cap > 0.0 && provider != "local" {
                    let (prices, _) = load_prices(s.prices_path.as_deref());
                    let rows = month_rows(&s.conn, &month).unwrap_or_default();
                    reached = cap_reached(month_cost(&rows, &prices), cap);
                }
            }
        }
    }
    let _ = app.emit(USAGE_EVENT, json!({ "reached": reached }));
    reached
}

#[derive(Serialize)]
pub struct Line {
    pub provider: String,
    pub counters: Counters,
    /// None when the price table has no entry for the provider.
    pub cost: Option<f64>,
}

#[derive(Serialize)]
pub struct Summary {
    pub session: Option<Line>,
    pub month: String,
    pub rows: Vec<Line>,
    pub month_total: f64,
    pub cap: f64,
    pub currency: String,
    pub taken: String,
    pub prices_path: Option<String>,
    /// Why the price table could not be read (then the defaults are used).
    pub prices_error: Option<String>,
}

#[tauri::command]
pub fn usage_summary() -> Result<Summary, String> {
    let store = STORE.get().ok_or("the usage meter is not open")?;
    let s = store.lock().map_err(|_| "the usage meter is busy")?;
    let (prices, prices_error) = load_prices(s.prices_path.as_deref());
    let month = this_month(&s.conn).map_err(|e| e.to_string())?;
    let rows = month_rows(&s.conn, &month).map_err(|e| e.to_string())?;
    let session = SESSION.lock().unwrap().as_ref().map(|x| Line {
        provider: x.provider.clone(),
        counters: x.counters,
        cost: prices.cost(&x.provider, &x.counters),
    });
    Ok(Summary {
        session,
        month_total: month_cost(&rows, &prices),
        rows: rows
            .into_iter()
            .map(|(provider, counters)| Line {
                cost: prices.cost(&provider, &counters),
                provider,
                counters,
            })
            .collect(),
        month,
        cap: cap_now(&s.conn),
        currency: prices.currency.clone(),
        taken: prices.taken.clone(),
        prices_path: s.prices_path.as_ref().map(|p| p.display().to_string()),
        prices_error,
    })
}

#[tauri::command]
pub fn set_usage_cap(monthly_cap: f64) -> Result<f64, String> {
    let cap = if monthly_cap.is_finite() && monthly_cap > 0.0 {
        monthly_cap.min(100_000.0)
    } else {
        0.0
    };
    let store = STORE.get().ok_or("the usage meter is not open")?;
    let s = store.lock().map_err(|_| "the usage meter is busy")?;
    crate::database::set_config(&s.conn, CAP_KEY, &json!({ "monthly_cap": cap }).to_string())
        .map_err(|e| e.to_string())?;
    Ok(cap)
}

/// Shows the price table in Explorer so the user can edit it.
#[tauri::command]
pub fn reveal_price_table() -> Result<(), String> {
    let path = {
        let store = STORE.get().ok_or("the usage meter is not open")?;
        let s = store.lock().map_err(|_| "the usage meter is busy")?;
        let path = s.prices_path.clone().ok_or("no settings folder")?;
        let _ = load_prices(Some(&path));
        path
    };
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Err("only on Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        create_table(&conn).unwrap();
        conn
    }

    #[test]
    fn months_add_up_per_provider() {
        let conn = db();
        let d = Counters {
            audio_in_secs: 60.0,
            audio_out_secs: 30.0,
            frames: 10,
            prompt_tokens: 5,
            completion_tokens: 2,
        };
        add_to_month(&conn, "2026-12", "gemini_live", &d).unwrap();
        add_to_month(&conn, "2026-12", "gemini_live", &d).unwrap();
        add_to_month(&conn, "2026-12", "local", &d).unwrap();
        add_to_month(&conn, "2026-11", "gemini_live", &d).unwrap();
        let rows = month_rows(&conn, "2026-12").unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, "gemini_live");
        assert_eq!(rows[0].1.frames, 20);
        assert!((rows[0].1.audio_in_secs - 120.0).abs() < 1e-9);
        let month = this_month(&conn).unwrap();
        assert_eq!(month.len(), 7);
    }

    #[test]
    fn month_cost_uses_the_table_and_the_cap_stops_at_the_limit() {
        let prices = PriceTable::parse(
            "taken = \"2026-12-16\"\n[providers.gemini_live]\naudio_in_per_minute = 0.5\n[providers.local]\n",
        )
        .unwrap();
        let rows = vec![
            (
                "gemini_live".to_string(),
                Counters {
                    audio_in_secs: 600.0,
                    ..Default::default()
                },
            ),
            (
                "local".to_string(),
                Counters {
                    audio_in_secs: 6000.0,
                    ..Default::default()
                },
            ),
            ("unknown".to_string(), Counters::default()),
        ];
        let total = month_cost(&rows, &prices);
        assert!((total - 5.0).abs() < 1e-9);
        assert!(cap_reached(total, 5.0));
        assert!(!cap_reached(total, 5.01));
        assert!(!cap_reached(total, 0.0));
    }

    #[test]
    fn cap_parsing_is_strict() {
        assert_eq!(parse_cap(None), 0.0);
        assert_eq!(parse_cap(Some("nope")), 0.0);
        assert_eq!(parse_cap(Some(r#"{"monthly_cap":-3}"#)), 0.0);
        assert_eq!(parse_cap(Some(r#"{"monthly_cap":7.5}"#)), 7.5);
        assert_eq!(parse_cap(Some(r#"{"monthly_cap":1e12}"#)), 100_000.0);
    }

    #[test]
    fn price_table_is_written_once_and_a_broken_edit_falls_back() {
        let dir = std::env::temp_dir().join(format!("ph-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join(PRICES_FILE);
        let (t, err) = load_prices(Some(&path));
        assert!(err.is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), DEFAULT_PRICES);
        assert_eq!(t, PriceTable::defaults());
        std::fs::write(&path, "taken = \"2026-12-16\"\ncurrency = \"EUR\"\n").unwrap();
        assert_eq!(load_prices(Some(&path)).0.currency, "EUR");
        std::fs::write(&path, "taken = 5").unwrap();
        let (t, err) = load_prices(Some(&path));
        assert!(err.is_some());
        assert_eq!(t, PriceTable::defaults());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

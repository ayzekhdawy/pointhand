// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Wire protocol: one JSON object per line over the pipe.
//!
//! Handshake: client hello{version, features, nonce} → server
//! challenge{version, features, nonce, paired, addon_version}. Paired: client
//! auth{mac = HMAC(S, "auth"|sn|cn)} → server ready{mac = HMAC(S,
//! "server"|cn|sn)}, so both sides prove they hold the secret. Not paired:
//! client pair_start → server pair_offer{secret} and shows the 6-digit code
//! in its own window; the app shows the same code; the user clicks Connect →
//! client pair_confirm{mac = HMAC(S, "confirm"|sn|cn)} → server stores S and
//! answers ready. Requests carry "req" and answers echo it.

use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub const PROTOCOL_VERSION: u64 = 1;
pub const FEATURES: &[&str] = &["run", "kill", "stop_all", "status", "audit_query", "unpair"];
/// Longest lifetime of a confirmation token.
pub const TOKEN_MAX_S: u64 = 60;
/// Clock skew tolerated between the app and the add-on.
pub const SKEW_S: u64 = 5;
/// Longest accepted line.
pub const MAX_LINE: usize = 1 << 20;
/// Credential Manager names (prefixed "PointHand/").
pub const ADDON_SECRET: &str = "FullAccess/addon";
pub const APP_SECRET: &str = "FullAccess/app";

type HmacSha256 = Hmac<Sha256>;

pub fn pipe_name(sid: &str) -> String {
    format!(r"\\.\pipe\PointHand.FullAccess.{sid}")
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() & 1 == 1 || s.len() > 512 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

pub fn random(n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    getrandom::getrandom(&mut b).expect("system random source");
    b
}

pub fn nonce() -> String {
    hex(&random(16))
}

pub fn mac(secret: &[u8], parts: &[&str]) -> String {
    let mut m = HmacSha256::new_from_slice(secret).expect("any key length");
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            m.update(b"\n");
        }
        m.update(p.as_bytes());
    }
    hex(&m.finalize().into_bytes())
}

/// Constant-time check of a hex MAC.
pub fn verify(secret: &[u8], parts: &[&str], given: &str) -> bool {
    let Some(given) = unhex(given) else {
        return false;
    };
    let mut m = HmacSha256::new_from_slice(secret).expect("any key length");
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            m.update(b"\n");
        }
        m.update(p.as_bytes());
    }
    m.verify_slice(&given).is_ok()
}

pub fn sha256_hex(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

/// The 6-digit code both windows show while pairing.
pub fn pair_code(secret: &[u8], client_nonce: &str, server_nonce: &str) -> String {
    let m = mac(secret, &["pair", client_nonce, server_nonce]);
    let n = u32::from_str_radix(&m[..8], 16).unwrap_or(0) % 1_000_000;
    format!("{n:06}")
}

pub fn auth_mac(secret: &[u8], cn: &str, sn: &str) -> String {
    mac(secret, &["auth", sn, cn])
}
pub fn server_mac(secret: &[u8], cn: &str, sn: &str) -> String {
    mac(secret, &["server", cn, sn])
}
pub fn confirm_mac(secret: &[u8], cn: &str, sn: &str) -> String {
    mac(secret, &["confirm", sn, cn])
}

/// Permission for one approved R2 command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub expiry: u64,
    pub nonce: String,
    pub mac: String,
}

fn token_parts<'a>(
    command_hash: &'a str,
    cwd: &'a str,
    task: &'a str,
    expiry: &'a str,
    nonce: &'a str,
) -> [&'a str; 6] {
    ["token", command_hash, cwd, task, expiry, nonce]
}

impl Token {
    /// Minted by the app right after the user approved the command.
    pub fn mint(
        secret: &[u8],
        command: &str,
        cwd: &str,
        task_id: Option<u64>,
        now: u64,
        ttl_s: u64,
    ) -> Token {
        let expiry = now + ttl_s.min(TOKEN_MAX_S);
        let nonce = nonce();
        let (h, t, e) = (sha256_hex(command), task_text(task_id), expiry.to_string());
        let mac = mac(secret, &token_parts(&h, cwd, &t, &e, &nonce));
        Token { expiry, nonce, mac }
    }

    pub fn to_json(&self) -> Value {
        json!({ "expiry": self.expiry, "nonce": self.nonce, "mac": self.mac })
    }

    pub fn from_json(v: &Value) -> Option<Token> {
        Some(Token {
            expiry: v.get("expiry")?.as_u64()?,
            nonce: v.get("nonce")?.as_str()?.to_string(),
            mac: v.get("mac")?.as_str()?.to_string(),
        })
    }

    /// Checks the MAC, the lifetime and that the token was never used.
    pub fn check(
        &self,
        secret: &[u8],
        command: &str,
        cwd: &str,
        task_id: Option<u64>,
        now: u64,
        used: &mut UsedNonces,
    ) -> Result<(), String> {
        if self.expiry + SKEW_S < now {
            return Err("token_expired: the approval is older than 60 seconds".into());
        }
        if self.expiry > now + TOKEN_MAX_S + SKEW_S {
            return Err("token_invalid: the approval lasts too long".into());
        }
        if self.nonce.len() != 32 || unhex(&self.nonce).is_none() {
            return Err("token_invalid: bad nonce".into());
        }
        let (h, t, e) = (
            sha256_hex(command),
            task_text(task_id),
            self.expiry.to_string(),
        );
        if !verify(
            secret,
            &token_parts(&h, cwd, &t, &e, &self.nonce),
            &self.mac,
        ) {
            return Err("token_invalid: the approval does not match this command".into());
        }
        if !used.take(&self.nonce, self.expiry, now) {
            return Err("token_reused: this approval was already used".into());
        }
        Ok(())
    }
}

fn task_text(task_id: Option<u64>) -> String {
    task_id.map(|t| t.to_string()).unwrap_or_default()
}

/// Nonces of tokens already used, until they expire.
#[derive(Default, Debug)]
pub struct UsedNonces(HashMap<String, u64>);

impl UsedNonces {
    /// False when the nonce was used before.
    pub fn take(&mut self, nonce: &str, expiry: u64, now: u64) -> bool {
        self.0.retain(|_, e| *e + SKEW_S >= now);
        if self.0.contains_key(nonce) {
            return false;
        }
        self.0.insert(nonce.to_string(), expiry);
        true
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

pub fn now_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn hello(cn: &str) -> Value {
    json!({ "type": "hello", "version": PROTOCOL_VERSION, "features": FEATURES, "nonce": cn })
}

pub fn kind(v: &Value) -> &str {
    v.get("type").and_then(Value::as_str).unwrap_or("")
}

pub fn error(req: Option<u64>, code: &str, message: &str) -> Value {
    json!({ "type": "error", "req": req, "code": code, "message": message })
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &[u8] = b"0123456789abcdef0123456789abcdef";

    #[test]
    fn hex_round_trips_and_rejects_junk() {
        assert_eq!(unhex(&hex(&[0, 255, 16])), Some(vec![0, 255, 16]));
        assert_eq!(unhex("abc"), None);
        assert_eq!(unhex("zz"), None);
        assert_eq!(nonce().len(), 32);
        assert_ne!(nonce(), nonce());
    }

    #[test]
    fn macs_verify_only_with_the_same_secret_and_parts() {
        let m = mac(S, &["a", "b"]);
        assert!(verify(S, &["a", "b"], &m));
        assert!(!verify(S, &["a", "c"], &m));
        assert!(!verify(S, &["ab"], &m), "parts are separated");
        assert!(!verify(b"other", &["a", "b"], &m));
        assert!(!verify(S, &["a", "b"], "nothex"));
        assert_ne!(auth_mac(S, "c", "s"), server_mac(S, "c", "s"));
        assert_ne!(auth_mac(S, "c", "s"), confirm_mac(S, "c", "s"));
    }

    #[test]
    fn pairing_code_is_six_digits_and_depends_on_everything() {
        let c = pair_code(S, "cn", "sn");
        assert_eq!(c.len(), 6);
        assert!(c.chars().all(|ch| ch.is_ascii_digit()));
        assert_eq!(c, pair_code(S, "cn", "sn"));
        assert_ne!(c, pair_code(S, "cn2", "sn"));
        assert_ne!(c, pair_code(b"another secret", "cn", "sn"));
    }

    #[test]
    fn token_accepts_once_and_binds_command_folder_and_task() {
        let now = 1_000_000;
        let t = Token::mint(S, "npm install", r"C:\w", Some(3), now, 60);
        let mut used = UsedNonces::default();
        assert!(t
            .check(S, "npm install x", r"C:\w", Some(3), now, &mut used)
            .is_err());
        assert!(t
            .check(S, "npm install", r"C:\x", Some(3), now, &mut used)
            .is_err());
        assert!(t
            .check(S, "npm install", r"C:\w", Some(4), now, &mut used)
            .is_err());
        assert!(t
            .check(
                b"wrong secret",
                "npm install",
                r"C:\w",
                Some(3),
                now,
                &mut used
            )
            .is_err());
        assert_eq!(used.len(), 0, "failed checks never burn the nonce");
        assert!(t
            .check(S, "npm install", r"C:\w", Some(3), now + 10, &mut used)
            .is_ok());
        let again = t
            .check(S, "npm install", r"C:\w", Some(3), now + 11, &mut used)
            .unwrap_err();
        assert!(again.starts_with("token_reused"), "{again}");
    }

    #[test]
    fn token_expires_and_cannot_last_longer_than_a_minute() {
        let now = 5_000;
        let t = Token::mint(S, "x", "c", None, now, 600);
        assert_eq!(t.expiry, now + TOKEN_MAX_S, "ttl is capped");
        let mut used = UsedNonces::default();
        let e = t
            .check(S, "x", "c", None, now + TOKEN_MAX_S + SKEW_S + 1, &mut used)
            .unwrap_err();
        assert!(e.starts_with("token_expired"), "{e}");
        // A forged long expiry fails even with a matching MAC.
        let far = now + 3_600;
        let nonce = "00".repeat(16);
        let forged = Token {
            expiry: far,
            nonce: nonce.clone(),
            mac: mac(
                S,
                &token_parts(&sha256_hex("x"), "c", "", &far.to_string(), &nonce),
            ),
        };
        assert!(forged
            .check(S, "x", "c", None, now, &mut used)
            .unwrap_err()
            .contains("too long"));
    }

    #[test]
    fn token_json_round_trips() {
        let t = Token::mint(S, "x", "c", None, 1, 30);
        assert_eq!(Token::from_json(&t.to_json()), Some(t));
        assert_eq!(Token::from_json(&json!({"expiry": 1})), None);
    }

    #[test]
    fn used_nonces_forget_expired_entries() {
        let mut u = UsedNonces::default();
        assert!(u.take("a", 100, 50));
        assert!(!u.take("a", 100, 60));
        assert!(u.take("b", 300, 200), "a expired and was dropped");
        assert_eq!(u.len(), 1);
    }

    #[test]
    fn pipe_name_has_the_user_sid() {
        assert_eq!(
            pipe_name("S-1-5-21-1"),
            r"\\.\pipe\PointHand.FullAccess.S-1-5-21-1"
        );
        assert_eq!(kind(&hello("n")), "hello");
    }
}

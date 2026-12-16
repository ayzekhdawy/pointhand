// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Child environment: the user's normal environment minus anything that
//! looks like a secret, and never PointHand's own variables.

use std::sync::OnceLock;

use regex::Regex;

/// Always kept (Windows needs them to start programs).
const KEEP: &[&str] = &[
    "path",
    "pathext",
    "systemroot",
    "windir",
    "systemdrive",
    "comspec",
    "temp",
    "tmp",
    "userprofile",
    "homedrive",
    "homepath",
    "appdata",
    "localappdata",
    "programdata",
    "programfiles",
    "programfiles(x86)",
    "programw6432",
    "commonprogramfiles",
    "commonprogramfiles(x86)",
    "commonprogramw6432",
    "number_of_processors",
    "processor_architecture",
    "processor_identifier",
    "processor_level",
    "processor_revision",
    "os",
    "username",
    "userdomain",
    "computername",
    "psmodulepath",
    "public",
    "allusersprofile",
    "driverdata",
    "onedrive",
    "lang",
    "lc_all",
];

fn secret_name() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(^pointhand|^ph_|key|token|secret|passw|pwd|credential|auth|cookie|session|private|signing|_pat$|^pat_|connection_?string|dsn$|webhook|şifre|parola)").unwrap()
    })
}

fn secret_value() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(sk-[A-Za-z0-9_-]{16,}|ghp_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|xox[abp]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16}|eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}|-----BEGIN|://[^/\s:@]+:[^/\s@]+@)").unwrap()
    })
}

/// A long run of letters, digits and symbols with no spaces or path
/// separators: probably a token.
fn looks_like_token(v: &str) -> bool {
    v.len() >= 32
        && !v.contains([' ', '\\', '/', ';'])
        && v.chars().any(|c| c.is_ascii_digit())
        && v.chars().any(|c| c.is_ascii_uppercase())
        && v.chars().any(|c| c.is_ascii_lowercase())
}

/// True when the variable is passed to the child.
pub fn allowed(name: &str, value: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if KEEP.contains(&lower.as_str()) {
        return true;
    }
    if name.starts_with('=') || name.is_empty() {
        // cmd's per-drive working folders ("=C:").
        return name.len() > 1;
    }
    !(secret_name().is_match(name) || secret_value().is_match(value) || looks_like_token(value))
}

/// The cleaned environment, sorted as Windows expects (case-insensitive).
pub fn sanitize(vars: impl IntoIterator<Item = (String, String)>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vars.into_iter().filter(|(k, v)| allowed(k, v)).collect();
    out.sort_by_key(|(k, _)| k.to_uppercase());
    out.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
    out
}

/// Names that were dropped, for the runner's report (never the values).
pub fn dropped(vars: impl IntoIterator<Item = (String, String)>) -> Vec<String> {
    vars.into_iter()
        .filter(|(k, v)| !allowed(k, v))
        .map(|(k, _)| k)
        .collect()
}

/// "K=V\0K=V\0\0" in UTF-16 for CreateProcessW.
pub fn block(vars: &[(String, String)]) -> Vec<u16> {
    let mut out = Vec::new();
    for (k, v) in vars {
        out.extend(format!("{k}={v}").encode_utf16());
        out.push(0);
    }
    if vars.is_empty() {
        out.push(0);
    }
    out.push(0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(k: &str, val: &str) -> (String, String) {
        (k.into(), val.into())
    }

    #[test]
    fn secrets_and_pointhand_variables_are_dropped() {
        let fake = format!("sk-{}", "a".repeat(24));
        let vars = vec![
            v("PATH", r"C:\Windows;C:\Tools"),
            v("OPENAI_API_KEY", &fake),
            v("ANTHROPIC_API_KEY", "x"),
            v("GITHUB_TOKEN", "y"),
            v("POINTHAND_SHELL", "on"),
            v("DB_PASSWORD", "z"),
            v("AWS_SECRET_ACCESS_KEY", "q"),
            v("SOMETHING", &fake),
            v("DATABASE_URL", "postgres://bob:pw@host/db"),
            v("RANDOM_BLOB", "aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3z"),
            v("EDITOR", "code"),
            v("JAVA_HOME", r"C:\Program Files\Java\jdk"),
            v("=C:", r"C:\work"),
        ];
        let kept: Vec<String> = sanitize(vars.clone()).into_iter().map(|(k, _)| k).collect();
        assert_eq!(kept, vec!["=C:", "EDITOR", "JAVA_HOME", "PATH"]);
        let gone = dropped(vars);
        assert!(
            gone.contains(&"OPENAI_API_KEY".to_string())
                && gone.contains(&"DATABASE_URL".to_string())
        );
    }

    #[test]
    fn windows_essentials_are_always_kept() {
        for k in [
            "SystemRoot",
            "ComSpec",
            "TEMP",
            "USERPROFILE",
            "PSModulePath",
            "PATHEXT",
        ] {
            assert!(allowed(k, r"C:\x"), "{k}");
        }
        // Even a value that looks odd: Windows needs them.
        assert!(allowed("PATH", "aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3z"));
    }

    #[test]
    fn block_is_double_nul_terminated() {
        let b = block(&[v("A", "1"), v("B", "2")]);
        assert_eq!(String::from_utf16_lossy(&b), "A=1\0B=2\0\0");
        assert_eq!(block(&[]), vec![0, 0]);
    }

    #[test]
    fn sorting_ignores_case_and_drops_duplicates() {
        let s = sanitize(vec![v("b", "1"), v("A", "2"), v("B", "3")]);
        assert_eq!(
            s.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(),
            vec!["A", "b"]
        );
    }
}

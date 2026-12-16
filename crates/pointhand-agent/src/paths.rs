// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Risk classes for the native system tools (files, processes, opening
//! files and links, registry, environment). Works on the path text only;
//! the core refuses ".." and never writes through junctions or links, so a
//! path cannot leave the folder this check approved.

use serde::Deserialize;
use serde_json::Value;
use std::sync::OnceLock;

use crate::policy::{fold, Decision, Risk};

pub const SENSITIVE_PATHS: &str = include_str!("../policy/sensitive-paths.toml");

/// Native system tools, by name.
pub const SYSTEM_TOOLS: &[&str] = &[
    "fs_list",
    "fs_stat",
    "fs_read",
    "fs_search",
    "fs_write",
    "fs_append",
    "fs_mkdir",
    "fs_copy",
    "fs_move",
    "fs_delete",
    "process_list",
    "process_stop",
    "open_path",
    "open_url",
    "registry_read",
    "env_read",
    "system_info",
];

pub fn is_system_tool(name: &str) -> bool {
    SYSTEM_TOOLS.contains(&name)
}

/// Where PointHand may create and change files without asking.
#[derive(Clone, Debug, PartialEq)]
pub struct Scope {
    /// Folder paths (may use %VAR%).
    pub roots: Vec<String>,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            roots: vec![r"%USERPROFILE%\Documents\PointHand Workspace".into()],
        }
    }
}

#[derive(Deserialize)]
struct File {
    private: Patterns,
    system: Patterns,
    open: Open,
}
#[derive(Deserialize)]
struct Patterns {
    patterns: Vec<String>,
}
#[derive(Deserialize)]
struct Open {
    run_extensions: Vec<String>,
}

pub struct PathRules {
    private: Vec<String>,
    system: Vec<String>,
    run_extensions: Vec<String>,
}

impl PathRules {
    pub fn from_toml(text: &str) -> Result<Self, String> {
        let f: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let norm = |v: Vec<String>| v.into_iter().map(|p| fold(&p)).collect();
        Ok(Self {
            private: norm(f.private.patterns),
            system: norm(f.system.patterns),
            run_extensions: norm(f.open.run_extensions),
        })
    }

    pub fn standard() -> &'static Self {
        static RULES: OnceLock<PathRules> = OnceLock::new();
        RULES.get_or_init(|| Self::from_toml(SENSITIVE_PATHS).expect("built-in path rules parse"))
    }

    pub fn is_private(&self, path: &str) -> bool {
        self.private.iter().any(|p| path_glob(p, path))
    }

    pub fn is_system(&self, path: &str) -> bool {
        self.system.iter().any(|p| path_glob(p, path))
    }

    pub fn runs_program(&self, path: &str) -> bool {
        let name = path.rsplit('\\').next().unwrap_or(path);
        name.rsplit_once('.')
            .is_some_and(|(_, ext)| self.run_extensions.iter().any(|e| e == ext))
    }
}

/// "*" matches any run of characters (including "\"), "?" one character.
pub fn path_glob(pattern: &str, path: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = path.chars().collect();
    let (mut pi, mut ni, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Expanded, lower-cased Windows path with "\" separators and no trailing
/// "\". None when it cannot be judged: relative, "..", or a device path.
pub fn normalize(raw: &str, env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let mut out = String::new();
    let mut rest = raw.trim();
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                out.push_str(&env(&after[..end])?);
                rest = &after[end + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    let mut p = fold(&out.replace('/', "\\"));
    if p.starts_with(r"\\?\") || p.starts_with(r"\\.\") {
        return None;
    }
    let unc = p.starts_with(r"\\");
    let drive = p.len() >= 3 && p.as_bytes()[1] == b':' && p.as_bytes()[2] == b'\\';
    if !unc && !drive {
        return None;
    }
    if p.split('\\').any(|c| c == "..") {
        return None;
    }
    while p.contains(r"\\") && !unc {
        p = p.replace(r"\\", "\\");
    }
    while p.len() > 3 && p.ends_with('\\') {
        p.pop();
    }
    Some(p)
}

fn sys_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// True when `path` is one of the scope folders or inside one.
pub fn in_scope(path: &str, scope: &Scope, env: &dyn Fn(&str) -> Option<String>) -> bool {
    scope
        .roots
        .iter()
        .filter_map(|r| normalize(r, env))
        .any(|root| {
            path == root
                || path
                    .strip_prefix(&root)
                    .is_some_and(|rest| rest.starts_with('\\') || root.ends_with('\\'))
        })
}

fn d(risk: Risk, rule: &'static str, reason: impl Into<String>) -> Decision {
    Decision {
        risk,
        rule,
        reason: reason.into(),
    }
}

/// Risk of one native system tool call.
pub fn classify(tool: &str, args: &Value, scope: &Scope) -> Decision {
    classify_with(tool, args, scope, PathRules::standard(), &sys_env)
}

pub fn classify_with(
    tool: &str,
    args: &Value,
    scope: &Scope,
    rules: &PathRules,
    env: &dyn Fn(&str) -> Option<String>,
) -> Decision {
    let raw = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("");
    let path_of = |k: &str| normalize(raw(k), env);
    match tool {
        "process_list" | "registry_read" | "env_read" | "system_info" => d(
            Risk::R0,
            "system_read",
            "Reads system information (secrets are masked)",
        ),
        "fs_list" | "fs_stat" | "fs_read" | "fs_search" => match path_of("path") {
            None => d(
                Risk::R2,
                "path_unclear",
                format!("Reads {}, a path PointHand cannot check", raw("path")),
            ),
            Some(p) if rules.is_private(&p) => d(
                Risk::R2,
                "private_read",
                format!("Reads private data: {}", raw("path")),
            ),
            Some(_) => d(Risk::R0, "file_read", "Reads files"),
        },
        "fs_write" | "fs_append" | "fs_mkdir" | "fs_copy" | "fs_move" | "fs_delete" => {
            let keys: &[&str] = match tool {
                "fs_copy" => &["to"],
                "fs_move" => &["from", "to"],
                _ => &["path"],
            };
            let mut paths = Vec::new();
            for k in keys {
                match path_of(k) {
                    Some(p) => paths.push(p),
                    None => {
                        return d(
                            Risk::R2,
                            "path_unclear",
                            format!("Changes {}, a path PointHand cannot check", raw(k)),
                        )
                    }
                }
            }
            if tool == "fs_copy" && path_of("from").is_some_and(|s| rules.is_private(&s)) {
                return d(
                    Risk::R3,
                    "private_copy",
                    "Copying private data (keys, passwords, browser data) is off limits",
                );
            }
            if paths.iter().any(|p| rules.is_private(p)) {
                return d(
                    Risk::R3,
                    "private_write",
                    "Changing private data (keys, passwords, browser data, PointHand's own settings) is off limits",
                );
            }
            if paths.iter().any(|p| rules.is_system(p)) {
                return d(
                    Risk::R3,
                    "system_write",
                    "Changing Windows or installed programs is off limits",
                );
            }
            if tool == "fs_delete" {
                let target = raw("path");
                return if args.get("permanent").and_then(Value::as_bool) == Some(true) {
                    let inside = paths.iter().all(|p| in_scope(p, scope, env));
                    d(
                        Risk::R2,
                        if inside {
                            "delete_permanent_scope"
                        } else {
                            "delete_permanent"
                        },
                        format!("Deletes {target} for good; it will not be in the Recycle Bin"),
                    )
                } else {
                    d(
                        Risk::R2,
                        "delete",
                        format!("Moves {target} to the Recycle Bin"),
                    )
                };
            }
            if paths.iter().all(|p| in_scope(p, scope, env)) {
                d(
                    Risk::R1,
                    "file_in_scope",
                    "Changes files in your PointHand folders",
                )
            } else {
                d(
                    Risk::R2,
                    "file_outside_scope",
                    format!(
                        "Changes files outside your PointHand folders: {}",
                        keys.iter().map(|k| raw(k)).collect::<Vec<_>>().join(" → ")
                    ),
                )
            }
        }
        "process_stop" => {
            let name = raw("name");
            if args.get("force").and_then(Value::as_bool) == Some(true) {
                d(
                    Risk::R2,
                    "process_force",
                    format!(
                        "Ends {} without letting it save",
                        if name.is_empty() { "a program" } else { name }
                    ),
                )
            } else {
                d(
                    Risk::R2,
                    "process_stop",
                    format!(
                        "Asks {} to close",
                        if name.is_empty() { "a program" } else { name }
                    ),
                )
            }
        }
        "open_url" => {
            let url = raw("url").trim().to_ascii_lowercase();
            if url.starts_with("https://") || url.starts_with("http://") {
                d(
                    Risk::R1,
                    "open_web",
                    format!("Opens {} in your browser", raw("url")),
                )
            } else {
                d(Risk::R2, "open_link", format!("Opens {}", raw("url")))
            }
        }
        "open_path" => match path_of("path") {
            None => d(
                Risk::R2,
                "path_unclear",
                format!("Opens {}, a path PointHand cannot check", raw("path")),
            ),
            Some(p) if rules.runs_program(&p) => {
                d(Risk::R2, "open_program", format!("Runs {}", raw("path")))
            }
            Some(p) if rules.is_private(&p) => d(
                Risk::R2,
                "private_read",
                format!("Opens private data: {}", raw("path")),
            ),
            Some(p) if in_scope(&p, scope, env) => {
                d(Risk::R1, "open_in_scope", format!("Opens {}", raw("path")))
            }
            Some(_) => d(Risk::R2, "open_file", format!("Opens {}", raw("path"))),
        },
        _ => d(
            Risk::R2,
            "unknown_system_tool",
            format!("{tool} is not a known system tool"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn env(name: &str) -> Option<String> {
        match name {
            "USERPROFILE" => Some(r"C:\Users\İshak".into()),
            "APPDATA" => Some(r"C:\Users\İshak\AppData\Roaming".into()),
            "TEMP" => Some(r"C:\Users\İshak\AppData\Local\Temp".into()),
            _ => None,
        }
    }
    fn c(tool: &str, args: Value) -> Decision {
        classify_with(tool, &args, &Scope::default(), PathRules::standard(), &env)
    }

    #[test]
    fn rules_parse_and_globs_cross_folders() {
        let r = PathRules::standard();
        assert!(!r.private.is_empty() && !r.system.is_empty());
        assert!(path_glob(r"*\.ssh\*", r"c:\users\a\.ssh\id_ed25519"));
        assert!(path_glob(r"?:\windows\*", r"d:\windows\system32\drivers"));
        assert!(!path_glob(r"?:\windows\*", r"c:\users\a\windows\x"));
    }

    #[test]
    fn normalize_handles_env_case_slashes_and_refuses_unclear() {
        let n = |s| normalize(s, &env);
        assert!(n(r"%USERPROFILE%/Desktop//a.txt").is_some());
        assert_eq!(
            n(r"%USERPROFILE%/Desktop//a.txt"),
            n(r"C:\USERS\İshak\desktop\a.txt")
        );
        assert_eq!(n(r"C:\Data\"), Some(r"c:\data".into()));
        assert_eq!(n(r"C:\"), Some(r"c:\".into()));
        assert_eq!(n("notes.txt"), None);
        assert_eq!(n(r"C:\a\..\Windows"), None);
        assert_eq!(n(r"\\?\C:\x"), None);
        assert_eq!(n(r"%NOPE%\x"), None);
        assert!(n(r"\\server\share\x").is_some());
    }

    #[test]
    fn scope_edges() {
        let s = Scope::default();
        let p = |x: &str| normalize(x, &env).unwrap();
        assert!(in_scope(
            &p(r"C:\Users\İshak\Documents\PointHand Workspace"),
            &s,
            &env
        ));
        assert!(in_scope(
            &p(r"c:\USERS\İSHAK\documents\pointhand workspace\a\b.txt"),
            &s,
            &env
        ));
        assert!(!in_scope(
            &p(r"C:\Users\İshak\Documents\PointHand Workspace2\x"),
            &s,
            &env
        ));
        assert!(!in_scope(&p(r"C:\Users\İshak\Documents"), &s, &env));
        assert!(!in_scope(
            &p(r"\\nas\Users\İshak\Documents\PointHand Workspace\x"),
            &s,
            &env
        ));
    }

    #[test]
    fn reads_are_free_except_private_data() {
        assert_eq!(
            c(
                "fs_read",
                json!({ "path": r"C:\Users\İshak\Downloads\fatura.pdf" })
            )
            .risk,
            Risk::R0
        );
        assert_eq!(
            c("fs_list", json!({ "path": r"C:\Windows\System32" })).risk,
            Risk::R0
        );
        for p in [
            r"%USERPROFILE%\.ssh\id_rsa",
            r"C:\Users\İshak\AppData\Local\Google\Chrome\User Data\Default\Login Data",
            r"%APPDATA%\Mozilla\Firefox\Profiles\x.default\cookies.sqlite",
            r"D:\yedek\sifreler.kdbx",
            r"C:\proje\.env",
            r"%APPDATA%\com.pointhand.app\pointhand.db",
        ] {
            let r = c("fs_read", json!({ "path": p }));
            assert_eq!(r.risk, Risk::R2, "{p}");
            assert_eq!(r.rule, "private_read");
        }
        assert_eq!(
            c("fs_read", json!({ "path": "notes.txt" })).rule,
            "path_unclear"
        );
        assert_eq!(c("system_info", json!({})).risk, Risk::R0);
        assert_eq!(c("env_read", json!({})).risk, Risk::R0);
    }

    #[test]
    fn writes_depend_on_scope_and_never_touch_private_or_system() {
        let ws = r"%USERPROFILE%\Documents\PointHand Workspace\rapor.txt";
        assert_eq!(c("fs_write", json!({ "path": ws })).risk, Risk::R1);
        assert_eq!(
            c(
                "fs_mkdir",
                json!({ "path": r"%USERPROFILE%\Documents\PointHand Workspace\yeni" })
            )
            .risk,
            Risk::R1
        );
        assert_eq!(
            c(
                "fs_write",
                json!({ "path": r"%USERPROFILE%\Desktop\a.txt" })
            )
            .risk,
            Risk::R2
        );
        assert_eq!(
            c(
                "fs_write",
                json!({ "path": r"%USERPROFILE%\.ssh\authorized_keys" })
            )
            .risk,
            Risk::R3
        );
        assert_eq!(
            c(
                "fs_write",
                json!({ "path": r"C:\Windows\System32\drivers\etc\hosts" })
            )
            .risk,
            Risk::R3
        );
        assert_eq!(
            c(
                "fs_append",
                json!({ "path": r"C:\Program Files\App\x.ini" })
            )
            .risk,
            Risk::R3
        );
        assert_eq!(
            c(
                "fs_copy",
                json!({ "from": r"%USERPROFILE%\.aws\credentials", "to": ws })
            )
            .risk,
            Risk::R3
        );
        assert_eq!(
            c(
                "fs_copy",
                json!({ "from": r"C:\Windows\win.ini", "to": ws })
            )
            .risk,
            Risk::R1
        );
        assert_eq!(
            c(
                "fs_move",
                json!({ "from": ws, "to": r"%USERPROFILE%\Desktop\rapor.txt" })
            )
            .risk,
            Risk::R2
        );
        assert_eq!(
            c(
                "fs_move",
                json!({ "from": r"%USERPROFILE%\Desktop\a.txt", "to": ws })
            )
            .risk,
            Risk::R2
        );
        assert_eq!(
            c("fs_write", json!({ "path": r"C:\a\..\Windows\x" })).rule,
            "path_unclear"
        );
    }

    #[test]
    fn deletes_always_ask_and_permanent_says_so() {
        let ws = r"%USERPROFILE%\Documents\PointHand Workspace\eski";
        let r = c("fs_delete", json!({ "path": ws }));
        assert_eq!((r.risk, r.rule), (Risk::R2, "delete"));
        assert!(r.reason.contains("Recycle Bin"));
        let r = c("fs_delete", json!({ "path": ws, "permanent": true }));
        assert_eq!((r.risk, r.rule), (Risk::R2, "delete_permanent_scope"));
        let r = c(
            "fs_delete",
            json!({ "path": r"D:\old\a.txt", "permanent": true }),
        );
        assert_eq!((r.risk, r.rule), (Risk::R2, "delete_permanent"));
        assert_eq!(
            c("fs_delete", json!({ "path": r"C:\Windows\Temp" })).risk,
            Risk::R3
        );
        assert_eq!(
            c(
                "fs_delete",
                json!({ "path": r"%APPDATA%\Bitwarden\data.json" })
            )
            .risk,
            Risk::R3
        );
    }

    #[test]
    fn processes_and_opening() {
        assert_eq!(c("process_list", json!({})).risk, Risk::R0);
        assert_eq!(c("process_stop", json!({ "pid": 9 })).risk, Risk::R2);
        assert_eq!(
            c("process_stop", json!({ "pid": 9, "force": true })).rule,
            "process_force"
        );
        assert_eq!(
            c("open_url", json!({ "url": "https://noniux.com" })).risk,
            Risk::R1
        );
        assert_eq!(
            c("open_url", json!({ "url": "ms-settings:privacy" })).risk,
            Risk::R2
        );
        assert_eq!(
            c(
                "open_path",
                json!({ "path": r"%USERPROFILE%\Documents\PointHand Workspace\a.pdf" })
            )
            .risk,
            Risk::R1
        );
        assert_eq!(
            c(
                "open_path",
                json!({ "path": r"%USERPROFILE%\Documents\PointHand Workspace\setup.EXE" })
            )
            .rule,
            "open_program"
        );
        assert_eq!(
            c(
                "open_path",
                json!({ "path": r"%USERPROFILE%\Downloads\a.pdf" })
            )
            .risk,
            Risk::R2
        );
        assert_eq!(
            c("open_path", json!({ "path": r"C:\x\run.ps1" })).rule,
            "open_program"
        );
        assert_eq!(c("nope", json!({})).risk, Risk::R2);
    }

    #[test]
    fn a_drive_root_scope_covers_the_whole_drive() {
        let env = |_: &str| None;
        let scope = Scope {
            roots: vec![r"D:\".into()],
        };
        assert!(in_scope(r"d:\projects\new", &scope, &env));
        assert!(in_scope(r"d:\", &scope, &env));
        assert!(!in_scope(r"c:\projects", &scope, &env));
    }
}

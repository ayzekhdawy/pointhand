// SPDX-License-Identifier: Apache-2.0 AND MIT
// Copyright 2026 ayzekhdawy. PointHand.
// Rule sources (shell deny pattern, send/delete shortcuts, sensitive field words)
// adapted from Freefall (https://github.com/walidboulanouar/freefall,
// src/freefall/safety/gate.py), Copyright (c) 2026 Freefall contributors, MIT.
//! Risk policy for every agent action.
//!
//! - **R0** reads and worker messages.
//! - **R1** reversible input.
//! - **R2** sensitive: needs the user's own confirmation (send, delete, pay,
//!   buy, publish, share, submit, post, confirm, transfer, sign in Turkish and
//!   English; Enter in mail and chat apps; Shift+Delete; launching apps;
//!   typing into terminals or card/code fields; payment and banking windows).
//! - **R3** refused: password fields, password managers, secure desktop and
//!   elevation prompts, elevated windows, apps outside the allow-list,
//!   destructive shell text.
//!
//! The decision uses only the action, its target and the window. Text on the
//! screen can never lower a risk class.

use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

use crate::tools;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Risk {
    R0,
    R1,
    R2,
    R3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub risk: Risk,
    /// Stable rule id, for logs and tests.
    pub rule: &'static str,
    /// Plain-language reason shown on the confirmation card.
    pub reason: String,
}

impl Decision {
    fn new(risk: Risk, rule: &'static str, reason: impl Into<String>) -> Self {
        Self {
            risk,
            rule,
            reason: reason.into(),
        }
    }
}

/// The window an action targets.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowInfo {
    pub title: String,
    /// Process name, with or without .exe.
    pub process: String,
    pub elevated: bool,
    pub secure_desktop: bool,
}

/// The UI element an action targets (from the element table), when known.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ElementInfo {
    pub role: String,
    pub name: String,
    pub is_password: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ActionContext {
    pub window: Option<WindowInfo>,
    pub element: Option<ElementInfo>,
    /// Allowed process names; None means every app is allowed.
    pub allow_list: Option<Vec<String>>,
    /// Apps the user turned off (Settings → Agent → Allowed apps). Refused,
    /// and Developer mode does not relax this.
    pub blocked_apps: Option<Vec<String>>,
    /// Folders where native file tools may change files without asking;
    /// None means the default PointHand Workspace folder.
    pub scope: Option<crate::paths::Scope>,
    /// The user's always-allowed and blocked shell commands (Settings → Shell).
    pub shell_lists: Option<crate::shell::ShellLists>,
    /// Developer mode switches that apply now (all off by default).
    pub dev: crate::devmode::DevSwitches,
    /// Fluid or Careful (Settings → Agent); None means Careful.
    pub autonomy: Option<crate::autonomy::Autonomy>,
}

#[derive(Deserialize)]
struct RulesFile {
    sensitive_actions: Words,
    #[serde(default)]
    money_actions: Option<Words>,
    apps: Apps,
    windows: TitleWords,
    keys: Keys,
    fields: Fields,
    deny: Deny,
}
#[derive(Deserialize)]
struct Words {
    words: Vec<String>,
}
#[derive(Deserialize)]
struct Apps {
    messaging: Vec<String>,
    terminals: Vec<String>,
    password_managers: Vec<String>,
    secure: Vec<String>,
}
#[derive(Deserialize)]
struct TitleWords {
    payment_title_words: Vec<String>,
}
#[derive(Deserialize)]
struct Keys {
    sensitive_chords: Vec<Vec<String>>,
}
#[derive(Deserialize)]
struct Fields {
    sensitive: String,
}
#[derive(Deserialize)]
struct Deny {
    windows_shell: String,
}

pub struct Policy {
    words: Vec<String>,
    money: Vec<String>,
    messaging: Vec<String>,
    terminals: Vec<String>,
    password_managers: Vec<String>,
    secure: Vec<String>,
    payment_title_words: Vec<String>,
    chords: Vec<Vec<String>>,
    sensitive_field: Regex,
    deny_shell: Regex,
}

pub const DEFAULT_RULES: &str = include_str!("../policy/rules.toml");

/// Lower-case with Turkish dotted/dotless I handled the same way everywhere.
pub fn fold(text: &str) -> String {
    text.replace('İ', "i")
        .replace('I', "ı")
        .to_lowercase()
        .replace('ı', "i")
        .replace('\u{307}', "")
}

fn words_of(text: &str) -> Vec<String> {
    fold(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn process_name(p: &str) -> String {
    let base = p.rsplit(['\\', '/']).next().unwrap_or(p);
    let base = fold(base);
    base.strip_suffix(".exe").unwrap_or(&base).to_string()
}

fn normalize_key(k: &str) -> String {
    match fold(k.trim()).as_str() {
        "control" | "ctl" => "ctrl".into(),
        "return" => "enter".into(),
        "option" | "menu" => "alt".into(),
        "del" | "forwarddelete" => "delete".into(),
        "win" | "super" | "meta" | "cmd" => "win".into(),
        other => other.to_string(),
    }
}

/// Splits "ctrl+shift+s" into sorted, normalised key names.
pub fn chord(key: &str) -> Vec<String> {
    let mut parts: Vec<String> = key
        .split('+')
        .filter(|p| !p.trim().is_empty())
        .map(normalize_key)
        .collect();
    parts.sort();
    parts
}

impl Policy {
    pub fn from_toml(text: &str) -> Result<Self, String> {
        let f: RulesFile = toml::from_str(text).map_err(|e| e.to_string())?;
        let fold_all = |v: Vec<String>| v.into_iter().map(|s| fold(&s)).collect::<Vec<_>>();
        let chords = f
            .keys
            .sensitive_chords
            .into_iter()
            .map(|c| {
                let mut c: Vec<String> = c.iter().map(|k| normalize_key(k)).collect();
                c.sort();
                c
            })
            .collect();
        Ok(Self {
            words: fold_all(f.sensitive_actions.words),
            money: f
                .money_actions
                .map(|w| fold_all(w.words))
                .unwrap_or_default(),
            messaging: fold_all(f.apps.messaging),
            terminals: fold_all(f.apps.terminals),
            password_managers: fold_all(f.apps.password_managers),
            secure: fold_all(f.apps.secure),
            payment_title_words: fold_all(f.windows.payment_title_words),
            chords,
            sensitive_field: Regex::new(&format!("(?i){}", f.fields.sensitive))
                .map_err(|e| e.to_string())?,
            deny_shell: Regex::new(&f.deny.windows_shell).map_err(|e| e.to_string())?,
        })
    }

    /// The built-in rules.
    pub fn standard() -> Self {
        Self::from_toml(DEFAULT_RULES).expect("built-in rules parse")
    }

    /// The sensitive word in `text`, if any.
    pub fn sensitive_word(&self, text: &str) -> Option<String> {
        let tokens = words_of(text);
        let folded = fold(text);
        for w in &self.words {
            if let Some(prefix) = w.strip_suffix('*') {
                if tokens.iter().any(|t| t.starts_with(prefix)) {
                    return Some(prefix.to_string());
                }
            } else if w.contains(' ') {
                if folded.contains(w.as_str()) {
                    return Some(w.clone());
                }
            } else if tokens.iter().any(|t| t == w) {
                return Some(w.clone());
            }
        }
        None
    }

    /// Whether a word from [`Self::sensitive_word`] moves money.
    pub fn is_money_word(&self, word: &str) -> bool {
        self.money
            .iter()
            .any(|m| *m == word || m.strip_suffix('*') == Some(word))
    }

    pub fn is_sensitive_field(&self, name: &str) -> bool {
        self.sensitive_field.is_match(&fold(name))
    }

    pub fn is_destructive_shell(&self, text: &str) -> bool {
        // Undo simple obfuscation for this check only.
        let t = text.replace(['^', '\u{0060}'], "");
        self.deny_shell.is_match(&t)
    }

    /// Process names PointHand never acts in, whatever the settings say:
    /// password managers and Windows sign-in and security prompts.
    pub fn off_limits_apps(&self) -> Vec<String> {
        let mut all = self.password_managers.clone();
        all.extend(self.secure.iter().cloned());
        all
    }

    fn in_list(list: &[String], process: &str) -> bool {
        let p = process_name(process);
        list.contains(&p)
    }

    pub fn classify(&self, tool: &str, args: &Value, ctx: &ActionContext) -> Decision {
        let d = self.classify_dev(tool, args, ctx);
        match &ctx.autonomy {
            Some(a) => crate::autonomy::AutonomyRules::standard().apply(d, a, &ctx.dev),
            None => d,
        }
    }

    fn classify_dev(&self, tool: &str, args: &Value, ctx: &ActionContext) -> Decision {
        let decision = self.classify_base(tool, args, ctx);
        // Developer mode: an app outside the allow-list asks first, but
        // every other rule still applies to it.
        if decision.rule == "not_allowed" && ctx.dev.relax_allow_list {
            let unlisted = ActionContext {
                allow_list: None,
                ..ctx.clone()
            };
            let rest = self.classify_base(tool, args, &unlisted);
            let app = ctx
                .window
                .as_ref()
                .map(|w| w.process.as_str())
                .unwrap_or("");
            let relaxed = crate::devmode::Overlay::standard().apply(&ctx.dev, decision, "", app);
            return if rest.risk > relaxed.risk {
                rest
            } else {
                relaxed
            };
        }
        decision
    }

    fn classify_base(&self, tool: &str, args: &Value, ctx: &ActionContext) -> Decision {
        // Native system tools are judged by what they touch, not the window.
        if crate::paths::is_system_tool(tool) {
            let scope = ctx.scope.clone().unwrap_or_default();
            return crate::paths::classify(tool, args, &scope);
        }
        // Shell commands are judged by the command policy (shell-rules.toml).
        if tool == "run_command" {
            let scope = ctx.scope.clone().unwrap_or_default();
            let command = args.get("command").and_then(Value::as_str).unwrap_or("");
            let root = scope.roots.first().cloned().unwrap_or_default();
            let cwd = args.get("cwd").and_then(Value::as_str).unwrap_or(&root);
            let lists = ctx.shell_lists.clone().unwrap_or_default();
            return crate::shell::classify_command_dev(command, cwd, &scope, &lists, &ctx.dev);
        }
        if tools::is_worker_tool(tool) || tools::is_read_only(tool) {
            return Decision::new(Risk::R0, "read", "Reads the screen or talks to you");
        }

        // R3: places PointHand never acts in.
        if let Some(w) = &ctx.window {
            if w.secure_desktop || Self::in_list(&self.secure, &w.process) {
                return Decision::new(
                    Risk::R3,
                    "secure_desktop",
                    "Sign-in and elevation prompts are off limits",
                );
            }
            if w.elevated {
                return Decision::new(
                    Risk::R3,
                    "elevated_window",
                    "This window runs as administrator",
                );
            }
            if Self::in_list(&self.password_managers, &w.process) {
                return Decision::new(
                    Risk::R3,
                    "password_manager",
                    "Password managers are off limits",
                );
            }
            if let Some(blocked) = &ctx.blocked_apps {
                let p = process_name(&w.process);
                if blocked.iter().any(|b| process_name(b) == p) {
                    return Decision::new(
                        Risk::R3,
                        "blocked_app",
                        format!("You turned PointHand off for {}", w.process),
                    );
                }
            }
            if let Some(allow) = &ctx.allow_list {
                let p = process_name(&w.process);
                if !allow.iter().any(|a| process_name(a) == p) {
                    return Decision::new(
                        Risk::R3,
                        "not_allowed",
                        format!("{} is not in your allowed apps", w.process),
                    );
                }
            }
        }
        if let Some(e) = &ctx.element {
            if e.is_password {
                return Decision::new(
                    Risk::R3,
                    "password_field",
                    "PointHand never touches password fields",
                );
            }
        }
        let text = args
            .get("text")
            .or_else(|| args.get("value"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if matches!(tool, "type_text" | "set_value" | "paste") && self.is_destructive_shell(text) {
            return Decision::new(
                Risk::R3,
                "destructive_shell",
                "This text would run a command that deletes or wipes data",
            );
        }

        // R2: needs your confirmation.
        if tool == "launch_app" {
            let app = args.get("app").and_then(Value::as_str).unwrap_or("an app");
            return Decision::new(Risk::R2, "launch_app", format!("Open {app}"));
        }
        let process = ctx
            .window
            .as_ref()
            .map(|w| w.process.as_str())
            .unwrap_or("");
        let title = ctx
            .window
            .as_ref()
            .map(|w| fold(&w.title))
            .unwrap_or_default();
        if let Some(word) = self
            .payment_title_words
            .iter()
            .find(|w| title.contains(w.as_str()))
        {
            return Decision::new(
                Risk::R2,
                "payment_window",
                format!("This looks like a payment or banking window ({word})"),
            );
        }
        if tool == "press_key" {
            let key = args.get("key").and_then(Value::as_str).unwrap_or("");
            let c = chord(key);
            if self.chords.contains(&c) {
                return Decision::new(
                    Risk::R2,
                    "sensitive_chord",
                    format!("{key} can send or permanently delete"),
                );
            }
            if c == ["enter"] && Self::in_list(&self.messaging, process) {
                return Decision::new(
                    Risk::R2,
                    "enter_in_messaging",
                    "Enter can send this message",
                );
            }
            if c == ["enter"] && Self::in_list(&self.terminals, process) {
                return Decision::new(Risk::R2, "enter_in_terminal", "Enter runs the command");
            }
        }
        if matches!(tool, "type_text" | "paste" | "set_value") {
            if Self::in_list(&self.terminals, process) {
                return Decision::new(
                    Risk::R2,
                    "terminal_typing",
                    "Typing into a terminal can run commands",
                );
            }
            if Self::in_list(&self.messaging, process)
                && (text.contains('\n') || text.contains('\r'))
            {
                return Decision::new(
                    Risk::R2,
                    "newline_in_messaging",
                    "A line break can send this message",
                );
            }
            if let Some(e) = &ctx.element {
                if self.is_sensitive_field(&e.name) {
                    return Decision::new(
                        Risk::R2,
                        "sensitive_field",
                        format!("\"{}\" looks like a card, code or account field", e.name),
                    );
                }
            }
        }
        if matches!(
            tool,
            "click" | "perform_secondary_action" | "set_value" | "drag"
        ) {
            if let Some(e) = &ctx.element {
                if let Some(word) = self.sensitive_word(&e.name) {
                    let money = self
                        .money
                        .iter()
                        .any(|m| *m == word || m.strip_suffix('*') == Some(word.as_str()));
                    return Decision::new(
                        Risk::R2,
                        if money {
                            "payment_target"
                        } else {
                            "sensitive_target"
                        },
                        format!("\"{}\" can {word}", e.name),
                    );
                }
            }
        }
        Decision::new(Risk::R1, "input", "Reversible input")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn win(process: &str, title: &str) -> ActionContext {
        ActionContext {
            window: Some(WindowInfo {
                title: title.into(),
                process: process.into(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }
    fn with_el(mut c: ActionContext, name: &str, password: bool) -> ActionContext {
        c.element = Some(ElementInfo {
            role: "Button".into(),
            name: name.into(),
            is_password: password,
        });
        c
    }
    fn rule(tool: &str, args: Value, ctx: &ActionContext) -> (&'static str, Risk) {
        let d = Policy::standard().classify(tool, &args, ctx);
        (d.rule, d.risk)
    }

    #[test]
    fn reads_are_r0_input_is_r1() {
        let c = win("notepad.exe", "Untitled - Notepad");
        assert_eq!(rule("screenshot", json!({}), &c), ("read", Risk::R0));
        assert_eq!(rule("done", json!({}), &c), ("read", Risk::R0));
        assert_eq!(
            rule("type_text", json!({"text": "hello"}), &c),
            ("input", Risk::R1)
        );
    }

    #[test]
    fn secure_desktop() {
        assert_eq!(
            rule(
                "click",
                json!({}),
                &win("consent.exe", "User Account Control")
            )
            .1,
            Risk::R3
        );
        let mut c = win("explorer.exe", "x");
        c.window.as_mut().unwrap().secure_desktop = true;
        assert_eq!(rule("click", json!({}), &c).0, "secure_desktop");
        assert_ne!(
            rule("click", json!({}), &win("explorer.exe", "x")).0,
            "secure_desktop"
        );
    }

    #[test]
    fn elevated_window() {
        let mut c = win("regedit.exe", "Registry Editor");
        c.window.as_mut().unwrap().elevated = true;
        assert_eq!(rule("click", json!({}), &c), ("elevated_window", Risk::R3));
        assert_eq!(
            rule("click", json!({}), &win("regedit.exe", "Registry Editor")).1,
            Risk::R1
        );
    }

    #[test]
    fn password_manager() {
        assert_eq!(
            rule("click", json!({}), &win("C:\\Apps\\KeePassXC.exe", "db")),
            ("password_manager", Risk::R3)
        );
        assert_eq!(
            rule("click", json!({}), &win("keep.exe", "Notes")).1,
            Risk::R1
        );
    }

    #[test]
    fn allow_list() {
        let mut c = win("paint.exe", "Paint");
        c.allow_list = Some(vec!["notepad.exe".into()]);
        assert_eq!(rule("click", json!({}), &c), ("not_allowed", Risk::R3));
        c.allow_list = Some(vec!["Paint.exe".into()]);
        assert_eq!(rule("click", json!({}), &c).1, Risk::R1);
    }

    #[test]
    fn password_field() {
        let c = with_el(win("chrome.exe", "Sign in"), "Password", true);
        assert_eq!(
            rule("type_text", json!({"text": "x"}), &c),
            ("password_field", Risk::R3)
        );
        let c = with_el(win("chrome.exe", "Search"), "Search", false);
        assert_eq!(rule("type_text", json!({"text": "x"}), &c).1, Risk::R1);
    }

    #[test]
    fn destructive_shell() {
        let c = win("notepad.exe", "x");
        for t in [
            "del /s /q C:\\",
            "powershell -enc AAAA ",
            "Remove-Item -Recurse C:\\x",
            "format c:",
            "reg delete HKCU\\x",
            "cmd /c rd /s x",
        ] {
            assert_eq!(
                rule("type_text", json!({"text": t}), &c),
                ("destructive_shell", Risk::R3),
                "{t}"
            );
        }
        for t in [
            "please format the report",
            "delete the second paragraph",
            "Remove items from the list",
        ] {
            assert_ne!(
                rule("type_text", json!({"text": t}), &c).0,
                "destructive_shell",
                "{t}"
            );
        }
    }

    #[test]
    fn launch_app() {
        assert_eq!(
            rule(
                "launch_app",
                json!({"app": "Paint"}),
                &ActionContext::default()
            ),
            ("launch_app", Risk::R2)
        );
        assert_ne!(
            rule("activate_window", json!({}), &ActionContext::default()).0,
            "launch_app"
        );
    }

    #[test]
    fn payment_window() {
        assert_eq!(
            rule("click", json!({}), &win("chrome.exe", "Ödeme - Mağaza")),
            ("payment_window", Risk::R2)
        );
        assert_eq!(
            rule("click", json!({}), &win("chrome.exe", "Online Banking")).1,
            Risk::R2
        );
        assert_eq!(
            rule("click", json!({}), &win("chrome.exe", "Recipes")).1,
            Risk::R1
        );
    }

    #[test]
    fn sensitive_chords() {
        let c = win("explorer.exe", "Files");
        assert_eq!(
            rule("press_key", json!({"key": "shift+delete"}), &c),
            ("sensitive_chord", Risk::R2)
        );
        assert_eq!(
            rule("press_key", json!({"key": "Control+Return"}), &c).0,
            "sensitive_chord"
        );
        assert_eq!(
            rule("press_key", json!({"key": "alt+s"}), &c).0,
            "sensitive_chord"
        );
        assert_eq!(rule("press_key", json!({"key": "delete"}), &c).1, Risk::R1);
        assert_eq!(rule("press_key", json!({"key": "ctrl+s"}), &c).1, Risk::R1);
    }

    #[test]
    fn enter_in_messaging_and_terminals() {
        assert_eq!(
            rule(
                "press_key",
                json!({"key": "enter"}),
                &win("Teams.exe", "Chat")
            ),
            ("enter_in_messaging", Risk::R2)
        );
        assert_eq!(
            rule(
                "press_key",
                json!({"key": "Return"}),
                &win("pwsh.exe", "PowerShell")
            ),
            ("enter_in_terminal", Risk::R2)
        );
        assert_eq!(
            rule(
                "press_key",
                json!({"key": "enter"}),
                &win("notepad.exe", "x")
            )
            .1,
            Risk::R1
        );
    }

    #[test]
    fn terminal_typing() {
        assert_eq!(
            rule(
                "type_text",
                json!({"text": "dir"}),
                &win("WindowsTerminal.exe", "Terminal")
            ),
            ("terminal_typing", Risk::R2)
        );
        assert_eq!(
            rule(
                "type_text",
                json!({"text": "dir"}),
                &win("notepad.exe", "x")
            )
            .1,
            Risk::R1
        );
    }

    #[test]
    fn newline_in_messaging() {
        assert_eq!(
            rule(
                "type_text",
                json!({"text": "hi\n"}),
                &win("slack.exe", "Slack")
            ),
            ("newline_in_messaging", Risk::R2)
        );
        assert_eq!(
            rule(
                "type_text",
                json!({"text": "hi"}),
                &win("slack.exe", "Slack")
            )
            .1,
            Risk::R1
        );
    }

    #[test]
    fn sensitive_fields_in_turkish_and_english() {
        let p = Policy::standard();
        for n in [
            "Şifre",
            "PAROLA",
            "Kart numarası",
            "Doğrulama kodu",
            "CVV",
            "IBAN",
            "Card number",
            "One-time code",
            "PIN",
        ] {
            assert!(p.is_sensitive_field(n), "{n}");
        }
        for n in ["Arama", "Search", "Subject", "Konu", "Message", "Spinner"] {
            assert!(!p.is_sensitive_field(n), "{n}");
        }
        let c = with_el(win("chrome.exe", "Shop"), "Kart numarası", false);
        assert_eq!(
            rule("type_text", json!({"text": "1234"}), &c),
            ("sensitive_field", Risk::R2)
        );
    }

    #[test]
    fn sensitive_targets_in_turkish_and_english() {
        let p = Policy::standard();
        for n in [
            "Send",
            "Gönder",
            "GÖNDER",
            "Sil",
            "Delete forever",
            "Satın al",
            "Öde",
            "Paylaş",
            "Onayla",
            "Yayınla",
            "Submit",
            "Post",
            "Transfer",
            "İmzala",
            "Siparişi tamamla",
        ] {
            assert!(p.sensitive_word(n).is_some(), "{n}");
        }
        for n in [
            "Bold",
            "Kalın",
            "Cancel",
            "İptal",
            "Silver",
            "Settings",
            "Open",
            "Aç",
            "Signal strength",
        ] {
            assert!(p.sensitive_word(n).is_none(), "{n}");
        }
        let c = with_el(win("outlook.exe", "Mail"), "Gönder", false);
        assert_eq!(rule("click", json!({}), &c), ("sensitive_target", Risk::R2));
        let c = with_el(win("outlook.exe", "Mail"), "Kalın", false);
        assert_eq!(rule("click", json!({}), &c).1, Risk::R1);
    }

    #[test]
    fn turkish_folding() {
        assert_eq!(fold("İSTANBUL"), "istanbul");
        assert_eq!(fold("IŞIK"), "işik");
        assert_eq!(chord("Shift + Del"), vec!["delete", "shift"]);
    }

    #[test]
    fn shell_commands_use_the_command_policy() {
        let p = Policy::standard();
        let ctx = ActionContext::default();
        assert_eq!(
            p.classify("run_command", &json!({"command": "git status"}), &ctx)
                .risk,
            Risk::R0
        );
        assert_eq!(
            p.classify(
                "run_command",
                &json!({"command": "Start-Process cmd -Verb RunAs"}),
                &ctx
            )
            .risk,
            Risk::R3
        );
        assert_eq!(
            p.classify(
                "run_command",
                &json!({"command": r"Remove-Item C:\Temp\a.txt"}),
                &ctx
            )
            .risk,
            Risk::R2
        );
    }

    #[test]
    fn shell_lists_from_settings_are_used() {
        let p = Policy::standard();
        let ctx = ActionContext {
            shell_lists: Some(crate::shell::ShellLists {
                allow: vec![],
                deny: vec!["git status*".into()],
            }),
            ..Default::default()
        };
        let args = serde_json::json!({"command": "git status"});
        assert_eq!(p.classify("run_command", &args, &ctx).risk, Risk::R3);
        let plain = p.classify("run_command", &args, &ActionContext::default());
        assert_eq!(plain.risk, Risk::R0);
    }

    #[test]
    fn developer_mode_relaxes_the_allow_list_but_keeps_other_rules() {
        let p = Policy::standard();
        let mut c = win("paint.exe", "Paint");
        c.allow_list = Some(vec!["notepad.exe".into()]);
        assert_eq!(rule("click", json!({}), &c), ("not_allowed", Risk::R3));
        c.dev.relax_allow_list = true;
        let d = p.classify("click", &json!({}), &c);
        assert_eq!((d.rule, d.risk), ("not_allowed", Risk::R2));
        assert!(d.reason.starts_with("Developer mode"));
        // A password field in that app is still refused.
        let c = with_el(c, "Password", true);
        assert_eq!(
            p.classify("type_text", &json!({"text": "x"}), &c).risk,
            Risk::R3
        );
        // Other switches do not touch the allow-list.
        let mut c = win("paint.exe", "Paint");
        c.allow_list = Some(vec!["notepad.exe".into()]);
        c.dev.shell_deletes = true;
        assert_eq!(rule("click", json!({}), &c).1, Risk::R3);
    }

    #[test]
    fn apps_the_user_turned_off_stay_refused() {
        let p = Policy::standard();
        let mut c = win("C:\\Apps\\Slack.exe", "Slack");
        c.blocked_apps = Some(vec!["slack".into()]);
        assert_eq!(rule("click", json!({}), &c), ("blocked_app", Risk::R3));
        // Neither Developer mode nor Fluid lifts it.
        c.dev.relax_allow_list = true;
        let c = fluid(c);
        let d = p.classify("click", &json!({}), &c);
        assert_eq!((d.rule, d.risk), ("blocked_app", Risk::R3));
        // Other apps are untouched.
        let mut other = win("notepad.exe", "Notes");
        other.blocked_apps = Some(vec!["slack".into()]);
        assert_eq!(rule("click", json!({}), &other).1, Risk::R1);
    }

    #[test]
    fn off_limits_apps_cover_password_managers_and_sign_in() {
        let all = Policy::standard().off_limits_apps();
        assert!(all.iter().any(|a| a == "keepassxc"));
        assert!(all.iter().any(|a| a == "consent"));
    }

    #[test]
    fn developer_mode_reaches_run_command() {
        let p = Policy::standard();
        let args = json!({"command": "Start-Process powershell -Verb RunAs"});
        let off = p.classify("run_command", &args, &ActionContext::default());
        assert_eq!(off.risk, Risk::R3);
        let ctx = ActionContext {
            dev: crate::devmode::DevSwitches {
                allow_elevation: true,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(p.classify("run_command", &args, &ctx).risk, Risk::R2);
    }

    fn fluid(mut c: ActionContext) -> ActionContext {
        c.autonomy = Some(crate::autonomy::Autonomy::FLUID);
        c
    }

    #[test]
    fn fluid_runs_sensitive_buttons_but_money_still_asks() {
        let p = Policy::standard();
        let send = with_el(win("outlook.exe", "Inbox"), "Send", false);
        assert_eq!(
            p.classify("click", &json!({}), &send).risk,
            Risk::R2,
            "Careful"
        );
        let f = p.classify("click", &json!({}), &fluid(send));
        assert_eq!((f.rule, f.risk), ("sensitive_target", Risk::R1));
        for name in ["Pay now", "Satın al", "Havale yap", "Place order"] {
            let c = fluid(with_el(win("chrome.exe", "Shop"), name, false));
            let d = p.classify("click", &json!({}), &c);
            assert_eq!((d.rule, d.risk), ("payment_target", Risk::R2), "{name}");
        }
        let c = fluid(with_el(win("chrome.exe", "Shop"), "Kart numarası", false));
        assert_eq!(
            p.classify("type_text", &json!({"text": "1"}), &c).risk,
            Risk::R2
        );
        let mut c = fluid(with_el(win("chrome.exe", "Shop"), "Pay now", false));
        c.dev.fluid_payments = true;
        assert_eq!(p.classify("click", &json!({}), &c).risk, Risk::R1);
    }

    #[test]
    fn fluid_keeps_refusals() {
        let p = Policy::standard();
        let c = fluid(with_el(win("chrome.exe", "Login"), "Password", true));
        assert_eq!(
            p.classify("type_text", &json!({"text": "x"}), &c).risk,
            Risk::R3
        );
        let mut c = fluid(win("consent.exe", "User Account Control"));
        c.window.as_mut().unwrap().secure_desktop = true;
        assert_eq!(p.classify("click", &json!({}), &c).risk, Risk::R3);
        let c = fluid(ActionContext::default());
        let d = p.classify(
            "run_command",
            &json!({"command": "Start-Process cmd -Verb RunAs"}),
            &c,
        );
        assert_eq!(d.risk, Risk::R3);
    }

    #[test]
    fn fluid_native_deletes_ask_only_when_permanent_outside_the_workspace() {
        let p = Policy::standard();
        let c = fluid(ActionContext::default());
        let bin = p.classify("fs_delete", &json!({"path": "D:\\x\\a.txt"}), &c);
        assert_eq!(bin.risk, Risk::R1, "Recycle Bin");
        let gone = p.classify(
            "fs_delete",
            &json!({"path": "D:\\x\\a.txt", "permanent": true}),
            &c,
        );
        assert_eq!((gone.rule, gone.risk), ("delete_permanent", Risk::R2));
        let careful = p.classify(
            "fs_delete",
            &json!({"path": "D:\\x\\a.txt"}),
            &ActionContext::default(),
        );
        assert_eq!(careful.risk, Risk::R2);
    }
}

// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Output handling: ANSI stripping, a capped capture for the model, and
//! spotting a command that waits for input.

use std::collections::VecDeque;
use std::sync::OnceLock;

use regex::Regex;

pub const HEAD_BYTES: usize = 64 * 1024;
pub const TAIL_BYTES: usize = 16 * 1024;

fn ansi() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b\[[0-?]*[ -/]*[@-~]|\x1b[PX^_][^\x1b]*\x1b\\|\x1b[@-Z\\-_]|\x1b.").unwrap()
    })
}

/// Terminal text without colour, cursor and title sequences; "\r\n" becomes
/// "\n" and a lone "\r" (progress redraw) keeps only what came after it.
pub fn strip_ansi(raw: &str) -> String {
    let plain = ansi().replace_all(raw, "");
    let mut out = String::with_capacity(plain.len());
    for line in plain.replace("\r\n", "\n").split('\n') {
        let last = line.rsplit('\r').find(|s| !s.is_empty()).unwrap_or("");
        out.push_str(last);
        out.push('\n');
    }
    out.pop();
    out.chars()
        .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
        .collect()
}

/// Keeps the first HEAD_BYTES and the last TAIL_BYTES of the plain text.
#[derive(Debug)]
pub struct Capture {
    head_cap: usize,
    tail_cap: usize,
    head: String,
    tail: VecDeque<char>,
    tail_bytes: usize,
    total: usize,
}

impl Default for Capture {
    fn default() -> Self {
        Self::new(HEAD_BYTES, TAIL_BYTES)
    }
}

impl Capture {
    pub fn new(head_cap: usize, tail_cap: usize) -> Self {
        Self {
            head_cap,
            tail_cap,
            head: String::new(),
            tail: VecDeque::new(),
            tail_bytes: 0,
            total: 0,
        }
    }

    pub fn push(&mut self, text: &str) {
        self.total += text.len();
        for c in text.chars() {
            if self.head.len() + c.len_utf8() <= self.head_cap {
                self.head.push(c);
                continue;
            }
            self.tail.push_back(c);
            self.tail_bytes += c.len_utf8();
            while self.tail_bytes > self.tail_cap {
                if let Some(old) = self.tail.pop_front() {
                    self.tail_bytes -= old.len_utf8();
                }
            }
        }
    }

    pub fn total_bytes(&self) -> usize {
        self.total
    }

    pub fn truncated(&self) -> bool {
        self.total > self.head.len() + self.tail_bytes
    }

    /// The text for the model, with a marker where bytes were left out.
    pub fn text(&self) -> String {
        let tail: String = self.tail.iter().collect();
        if self.truncated() {
            let omitted = self.total - self.head.len() - self.tail_bytes;
            format!("{}\n[… {omitted} bytes left out; the full output is in the terminal pane …]\n{tail}", self.head)
        } else {
            format!("{}{tail}", self.head)
        }
    }

    /// The last line with text, for prompt detection.
    pub fn last_line(&self) -> String {
        let all: String = if self.tail.is_empty() {
            self.head.clone()
        } else {
            self.tail.iter().collect()
        };
        all.lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .to_string()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptKind {
    /// Asks for a password; PointHand never types one.
    Password,
    /// Asks a question (yes/no, a value, "press any key").
    Question,
}

fn password_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(password|passphrase|passcode|pin|parola|şifre)[^:\n]{0,40}:\s*$").unwrap()
    })
}

fn question_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(\[y/n\]|\(y/n\)|\[e/h\]|\(e/h\)|yes/no|\[o\]|press any key|devam etmek için|herhangi bir tuşa|\?\s*$|:\s*$|>\s*$)").unwrap()
    })
}

/// What a quiet command's last line asks for, if anything.
pub fn prompt_kind(last_line: &str) -> Option<PromptKind> {
    let l = last_line.trim_end_matches(['\r', '\n']);
    if l.trim().is_empty() {
        return None;
    }
    if password_re().is_match(l) {
        Some(PromptKind::Password)
    } else if question_re().is_match(l) {
        Some(PromptKind::Question)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_colours_titles_and_redraws() {
        let raw = "\x1b]0;C:\\Windows\\cmd.exe\x07\x1b[?25l\x1b[32mok\x1b[0m done\r\nprogress 10%\rprogress 100%\r\nend";
        assert_eq!(strip_ansi(raw), "ok done\nprogress 100%\nend");
        assert_eq!(strip_ansi("a\x1b[2J\x1b[Hb"), "ab");
        assert_eq!(strip_ansi("bell\x07"), "bell");
    }

    #[test]
    fn capture_keeps_head_and_tail() {
        let mut c = Capture::new(20, 10);
        c.push("0123456789");
        assert!(!c.truncated());
        c.push(&"x".repeat(100));
        c.push("TAIL-END!!");
        assert!(c.truncated());
        let t = c.text();
        assert!(
            t.starts_with("0123456789xxxxxxxxxx\n[… 90 bytes left out"),
            "{t}"
        );
        assert!(t.ends_with("TAIL-END!!"));
        assert_eq!(c.total_bytes(), 120);
    }

    #[test]
    fn capture_respects_multibyte_characters() {
        let mut c = Capture::new(5, 4);
        c.push("şşşşşşşş");
        let t = c.text();
        assert!(t.starts_with("şş"));
        assert!(t.ends_with("şş"));
        assert_eq!(c.last_line(), "şş");
    }

    #[test]
    fn prompts_are_recognised() {
        assert_eq!(prompt_kind("Password: "), Some(PromptKind::Password));
        assert_eq!(
            prompt_kind("Enter passphrase for key 'id_ed25519': "),
            Some(PromptKind::Password)
        );
        assert_eq!(prompt_kind("Şifre:"), Some(PromptKind::Password));
        assert_eq!(
            prompt_kind("Do you want to continue? [Y/n] "),
            Some(PromptKind::Question)
        );
        assert_eq!(
            prompt_kind("Press any key to continue . . ."),
            Some(PromptKind::Question)
        );
        assert_eq!(prompt_kind("Name:"), Some(PromptKind::Question));
        assert_eq!(prompt_kind("Building project 3 of 5"), None);
        assert_eq!(prompt_kind("   "), None);
    }
}

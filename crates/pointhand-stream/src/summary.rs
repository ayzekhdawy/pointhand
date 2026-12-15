// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Text summaries of the foreground window's UI.
//!
//! Window title, process, the focused element and up to 30 interactive
//! elements with their numbers. Password fields never show a value; other
//! values are cut to 80 characters on one line. At most two summaries a
//! second, and only when the text changed.

/// One element as the source sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiElement {
    pub index: usize,
    pub role: String,
    pub name: String,
    pub value: Option<String>,
    pub is_password: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiSnapshot {
    pub title: String,
    pub process: String,
    pub focused: Option<UiElement>,
    pub elements: Vec<UiElement>,
}

pub const MAX_ELEMENTS: usize = 30;
pub const MAX_VALUE_CHARS: usize = 80;
/// Smallest gap between two summaries.
pub const MIN_GAP_MS: u64 = 500;

const INTERACTIVE: &[&str] = &[
    "button",
    "splitbutton",
    "edit",
    "checkbox",
    "radiobutton",
    "combobox",
    "hyperlink",
    "link",
    "menuitem",
    "listitem",
    "tabitem",
    "treeitem",
    "slider",
    "spinner",
    "document",
];

/// Roles worth listing (case-insensitive, spaces ignored).
pub fn is_interactive(role: &str) -> bool {
    let r: String = role
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    INTERACTIVE.contains(&r.as_str())
}

fn one_line(s: &str, max: usize) -> String {
    let flat: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        flat
    } else {
        let mut cut: String = flat.chars().take(max).collect();
        cut.push('…');
        cut
    }
}

fn describe(e: &UiElement) -> String {
    let mut s = format!("[{}] {}", e.index, one_line(&e.role, 30));
    if !e.name.trim().is_empty() {
        s.push_str(&format!(" \"{}\"", one_line(&e.name, MAX_VALUE_CHARS)));
    }
    if e.is_password {
        s.push_str(" (password, hidden)");
    } else if let Some(v) = e.value.as_deref().filter(|v| !v.trim().is_empty()) {
        s.push_str(&format!(" = \"{}\"", one_line(v, MAX_VALUE_CHARS)));
    }
    s
}

pub fn summarize(s: &UiSnapshot) -> String {
    let mut out = format!(
        "Window: {} ({})\n",
        one_line(&s.title, 120),
        one_line(&s.process, 60)
    );
    if let Some(f) = &s.focused {
        out.push_str(&format!("Focused: {}\n", describe(f)));
    }
    let listed: Vec<&UiElement> = s
        .elements
        .iter()
        .filter(|e| is_interactive(&e.role))
        .collect();
    for e in listed.iter().take(MAX_ELEMENTS) {
        out.push_str(&describe(e));
        out.push('\n');
    }
    if listed.len() > MAX_ELEMENTS {
        out.push_str(&format!("(+{} more)\n", listed.len() - MAX_ELEMENTS));
    }
    out
}

/// Lets a summary through at most every MIN_GAP_MS and only when it changed.
#[derive(Debug, Default)]
pub struct SummaryGate {
    last_at: Option<u64>,
    last_text: String,
}

impl SummaryGate {
    pub fn ready(&self, now: u64) -> bool {
        self.last_at
            .is_none_or(|t| now.saturating_sub(t) >= MIN_GAP_MS)
    }

    /// True (and remembered) when the text is new.
    pub fn admit(&mut self, now: u64, text: &str) -> bool {
        if !self.ready(now) || text == self.last_text {
            return false;
        }
        self.last_at = Some(now);
        self.last_text = text.to_string();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(index: usize, role: &str, name: &str, value: Option<&str>, pw: bool) -> UiElement {
        UiElement {
            index,
            role: role.into(),
            name: name.into(),
            value: value.map(Into::into),
            is_password: pw,
        }
    }

    #[test]
    fn passwords_are_never_summarised() {
        let pw = el(2, "Edit", "Password", Some("hunter2"), true);
        let s = UiSnapshot {
            title: "Sign in".into(),
            process: "chrome.exe".into(),
            focused: Some(pw.clone()),
            elements: vec![el(1, "Edit", "User", Some("ayse"), false), pw],
        };
        let text = summarize(&s);
        assert!(!text.contains("hunter2"), "{text}");
        assert!(text.contains("[2] Edit \"Password\" (password, hidden)"));
        assert!(text.contains("[1] Edit \"User\" = \"ayse\""));
        assert!(text.starts_with("Window: Sign in (chrome.exe)\nFocused: [2]"));
    }

    #[test]
    fn lists_at_most_30_interactive_elements() {
        let mut elements: Vec<UiElement> = (1..=40)
            .map(|i| el(i, "Button", &format!("B{i}"), None, false))
            .collect();
        elements.push(el(41, "Text", "label", None, false));
        let text = summarize(&UiSnapshot {
            elements,
            ..Default::default()
        });
        assert!(text.contains("[30] Button \"B30\""));
        assert!(!text.contains("[31]"));
        assert!(!text.contains("label"));
        assert!(text.contains("(+10 more)"));
        assert!(
            is_interactive("Menu Item") && is_interactive("COMBOBOX") && !is_interactive("pane")
        );
    }

    #[test]
    fn long_values_are_cut_to_one_line() {
        let long = format!("line one\nline two {}", "x".repeat(200));
        let text = summarize(&UiSnapshot {
            elements: vec![el(1, "Document", "Body", Some(&long), false)],
            ..Default::default()
        });
        let line = text.lines().nth(1).unwrap();
        assert!(line.contains("line one line two"));
        assert!(line.ends_with("…\""));
    }

    #[test]
    fn gate_limits_rate_and_repeats() {
        let mut g = SummaryGate::default();
        assert!(g.admit(0, "a"));
        assert!(!g.admit(100, "b"), "too soon");
        assert!(!g.admit(600, "a"), "same text");
        assert!(g.admit(600, "b"));
    }
}

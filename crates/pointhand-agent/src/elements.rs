// SPDX-License-Identifier: Apache-2.0 AND MIT
// Copyright 2026 ayzekhdawy. PointHand.
// The numbered element table (password values never shown, stale numbers
// refused, act by number) follows the design of Freefall's UIA table
// (https://github.com/walidboulanouar/freefall, clients/windows/src/uia.rs),
// Copyright (c) 2026 Freefall contributors, MIT.
//! Numbered UI-element list.
//!
//! The worker shows the model a short numbered list of the window's UI
//! elements and asks for one action on one number. Before acting:
//! - a number that is not in the latest list is refused (the model made it up
//!   or the list is stale);
//! - the chosen element is compared with the user's own words, and when two
//!   elements fit equally well the worker asks "A or B?" instead of guessing.

use crate::policy::fold;

#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    /// Number shown to the model (1-based, per snapshot).
    pub index: usize,
    pub role: String,
    pub name: String,
    /// Current value; never shown for password fields.
    pub value: Option<String>,
    pub is_password: bool,
    pub enabled: bool,
    /// Screen rectangle (x, y, width, height) in physical pixels.
    pub rect: (i32, i32, i32, i32),
}

/// One observation's element list. `generation` grows with every new snapshot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ElementTable {
    pub generation: u64,
    pub elements: Vec<Element>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The number came from an older list.
    Stale {
        asked: u64,
        current: u64,
    },
    /// No element has this number.
    NotOnScreen(usize),
    Disabled(usize),
}

/// Most elements the model sees; the rest are summarised.
pub const MAX_LISTED: usize = 120;

impl ElementTable {
    pub fn new(generation: u64, mut elements: Vec<Element>) -> Self {
        for (i, e) in elements.iter_mut().enumerate() {
            e.index = i + 1;
            if e.is_password {
                e.value = None;
            }
        }
        Self {
            generation,
            elements,
        }
    }

    /// Keeps the numbers the elements already have (from the host's tree).
    pub fn from_indexed(generation: u64, mut elements: Vec<Element>) -> Self {
        for e in elements.iter_mut().filter(|e| e.is_password) {
            e.value = None;
        }
        Self {
            generation,
            elements,
        }
    }

    /// Compact text for the model: "[3] Button \"Send\"". Password fields say
    /// "password" and never carry a value; long values are cut.
    pub fn render(&self) -> String {
        let mut out = String::new();
        for e in self.elements.iter().take(MAX_LISTED) {
            out.push_str(&format!(
                "[{}] {} \"{}\"",
                e.index,
                e.role,
                e.name.replace('"', "'")
            ));
            if e.is_password {
                out.push_str(" password");
            } else if let Some(v) = e.value.as_deref().filter(|v| !v.is_empty()) {
                let short: String = v.chars().take(40).collect();
                out.push_str(&format!(" value=\"{}\"", short.replace('"', "'")));
            }
            if !e.enabled {
                out.push_str(" disabled");
            }
            out.push('\n');
        }
        if self.elements.len() > MAX_LISTED {
            out.push_str(&format!(
                "… {} more elements not listed\n",
                self.elements.len() - MAX_LISTED
            ));
        }
        out
    }

    /// The element for a number from snapshot `generation`.
    pub fn resolve(&self, generation: u64, index: usize) -> Result<&Element, Refusal> {
        if generation != self.generation {
            return Err(Refusal::Stale {
                asked: generation,
                current: self.generation,
            });
        }
        let e = self
            .elements
            .iter()
            .find(|e| e.index == index)
            .ok_or(Refusal::NotOnScreen(index))?;
        if !e.enabled {
            return Err(Refusal::Disabled(index));
        }
        Ok(e)
    }
}

fn tokens(text: &str) -> Vec<String> {
    fold(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 1)
        .map(str::to_string)
        .collect()
}

/// How well an element's name matches the user's words, 0.0–1.0: the share of
/// the element's name words that appear in the request (prefix match, so
/// "kaydet" fits "kaydetsene").
pub fn match_score(element_name: &str, user_words: &str) -> f32 {
    let name = tokens(element_name);
    if name.is_empty() {
        return 0.0;
    }
    let said = tokens(user_words);
    let hits = name
        .iter()
        .filter(|n| {
            said.iter()
                .any(|s| s.starts_with(n.as_str()) || n.starts_with(s.as_str()))
        })
        .count();
    hits as f32 / name.len() as f32
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pick<'a> {
    One(&'a Element),
    /// Two elements fit equally well: ask "A or B?".
    Ask(&'a Element, &'a Element),
    None,
}

/// Picks the element the user's words name. Ties within 0.05 ask.
pub fn pick<'a>(table: &'a ElementTable, user_words: &str) -> Pick<'a> {
    let mut scored: Vec<(f32, &Element)> = table
        .elements
        .iter()
        .filter(|e| e.enabled && !e.is_password)
        .map(|e| (match_score(&e.name, user_words), e))
        .filter(|(s, _)| *s >= 0.5)
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    match scored.as_slice() {
        [] => Pick::None,
        [(_, a)] => Pick::One(a),
        [(sa, a), (sb, b), ..] if (sa - sb).abs() < 0.05 => Pick::Ask(a, b),
        [(_, a), ..] => Pick::One(a),
    }
}

/// Checks the model's choice against the user's words. When the user named
/// something and the chosen element does not fit while another one does, the
/// choice is refused and that other element is returned.
pub fn check_choice<'a>(
    table: &'a ElementTable,
    chosen: &'a Element,
    user_words: &str,
) -> Result<(), Pick<'a>> {
    let best = pick(table, user_words);
    // The chosen element ties with another one: ask instead of guessing.
    if let Pick::Ask(a, b) = &best {
        if a.index == chosen.index || b.index == chosen.index {
            return Err(best);
        }
    }
    if match_score(&chosen.name, user_words) >= 0.5 {
        return Ok(());
    }
    match best {
        Pick::None => Ok(()), // the user did not name an element; trust the plan
        other => Err(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(role: &str, name: &str) -> Element {
        Element {
            index: 0,
            role: role.into(),
            name: name.into(),
            value: None,
            is_password: false,
            enabled: true,
            rect: (0, 0, 10, 10),
        }
    }
    fn table() -> ElementTable {
        let mut pw = el("Edit", "Şifre");
        pw.is_password = true;
        pw.value = Some("hunter2".into());
        let mut off = el("Button", "Archive");
        off.enabled = false;
        ElementTable::new(
            3,
            vec![
                el("Button", "Gönder"),
                el("Button", "Taslağı kaydet"),
                pw,
                off,
                el("Button", "Kaydet"),
            ],
        )
    }

    #[test]
    fn render_numbers_and_hides_passwords() {
        let t = table();
        let text = t.render();
        assert!(text.starts_with("[1] Button \"Gönder\"\n"));
        assert!(text.contains("[3] Edit \"Şifre\" password\n"));
        assert!(!text.contains("hunter2"));
        assert!(text.contains("[4] Button \"Archive\" disabled"));
        assert_eq!(t.elements[2].value, None);
    }

    #[test]
    fn render_caps_long_lists() {
        let t = ElementTable::new(
            1,
            (0..130).map(|i| el("Button", &format!("b{i}"))).collect(),
        );
        assert!(t.render().contains("10 more elements not listed"));
    }

    #[test]
    fn resolve_refuses_made_up_stale_and_disabled_numbers() {
        let t = table();
        assert_eq!(t.resolve(3, 1).unwrap().name, "Gönder");
        assert_eq!(
            t.resolve(2, 1),
            Err(Refusal::Stale {
                asked: 2,
                current: 3
            })
        );
        assert_eq!(t.resolve(3, 99), Err(Refusal::NotOnScreen(99)));
        assert_eq!(t.resolve(3, 4), Err(Refusal::Disabled(4)));
    }

    #[test]
    fn picks_by_the_users_words_and_asks_on_ties() {
        let t = table();
        assert!(matches!(pick(&t, "gönder'e bas"), Pick::One(e) if e.name == "Gönder"));
        // "kaydet" fits both "Kaydet" (1.0) and half of "Taslağı kaydet" (0.5): the full match wins.
        assert!(matches!(pick(&t, "kaydet"), Pick::One(e) if e.name == "Kaydet"));
        let tie = ElementTable::new(1, vec![el("Button", "Save"), el("MenuItem", "Save")]);
        assert!(matches!(pick(&tie, "save it"), Pick::Ask(_, _)));
        assert_eq!(pick(&t, "hello"), Pick::None);
        // Password fields are never picked.
        assert_eq!(pick(&t, "şifre"), Pick::None);
    }

    #[test]
    fn model_choice_is_checked_against_the_request() {
        let t = table();
        let send = &t.elements[0];
        let save = &t.elements[4];
        assert!(check_choice(&t, save, "kaydet").is_ok());
        assert!(
            matches!(check_choice(&t, send, "kaydet"), Err(Pick::One(e)) if e.name == "Kaydet")
        );
        assert!(check_choice(&t, send, "finish the task").is_ok());
    }
}

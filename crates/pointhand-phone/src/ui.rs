// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! The phone's UI tree from `uiautomator dump`.

use regex::Regex;
use serde::Serialize;
use std::sync::OnceLock;

/// One element on the phone's screen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct UiNode {
    pub index: usize,
    pub parent: Option<usize>,
    pub depth: usize,
    pub text: String,
    pub content_desc: String,
    pub hint: String,
    pub resource_id: String,
    pub class: String,
    pub package: String,
    /// left, top, right, bottom in screen pixels.
    pub bounds: [i64; 4],
    pub clickable: bool,
    pub enabled: bool,
    pub focused: bool,
    pub password: bool,
    pub scrollable: bool,
}

impl UiNode {
    /// What a person would call it: its text, else its description, else its hint.
    pub fn label(&self) -> &str {
        [&self.text, &self.content_desc, &self.hint]
            .into_iter()
            .map(|s| s.trim())
            .find(|s| !s.is_empty())
            .unwrap_or("")
    }
    pub fn contains(&self, x: i64, y: i64) -> bool {
        let [l, t, r, b] = self.bounds;
        x >= l && x < r && y >= t && y < b
    }
    pub fn area(&self) -> i64 {
        let [l, t, r, b] = self.bounds;
        (r - l).max(0) * (b - t).max(0)
    }
    pub fn center(&self) -> (i64, i64) {
        let [l, t, r, b] = self.bounds;
        ((l + r) / 2, (t + b) / 2)
    }
    pub fn editable(&self) -> bool {
        self.class.ends_with("EditText") || self.class.ends_with("AutoCompleteTextView")
    }
    /// The short class name (Button, EditText…).
    pub fn role(&self) -> &str {
        self.class.rsplit('.').next().unwrap_or("")
    }
}

/// What an action lands on, for the policy.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Target {
    pub role: String,
    /// Labels of the element and the clickable control around it, joined.
    pub name: String,
    pub resource_id: String,
    pub password: bool,
    pub editable: bool,
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';') else { break };
        let ent = &rest[1..end];
        let decoded = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if ent.starts_with("#x") => u32::from_str_radix(&ent[2..], 16)
                .ok()
                .and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn bounds(s: &str) -> [i64; 4] {
    let n: Vec<i64> = s
        .split(|c: char| !c.is_ascii_digit() && c != '-')
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.parse().ok())
        .collect();
    if n.len() == 4 {
        [n[0], n[1], n[2], n[3]]
    } else {
        [0, 0, 0, 0]
    }
}

/// Parses uiautomator's XML. Returns None when the text holds no hierarchy.
pub fn parse_ui_dump(xml: &str) -> Option<Vec<UiNode>> {
    if !xml.contains("<hierarchy") {
        return None;
    }
    static TAG: OnceLock<Regex> = OnceLock::new();
    static ATTR: OnceLock<Regex> = OnceLock::new();
    let tag =
        TAG.get_or_init(|| Regex::new(r#"<node\b((?:[^>"]|"[^"]*")*?)(/?)>|</node>"#).unwrap());
    let attr = ATTR.get_or_init(|| Regex::new(r#"([\w:-]+)="([^"]*)""#).unwrap());
    let mut nodes: Vec<UiNode> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for cap in tag.captures_iter(xml) {
        let Some(attrs) = cap.get(1) else {
            stack.pop();
            continue;
        };
        let index = nodes.len();
        let mut n = UiNode {
            index,
            parent: stack.last().copied(),
            depth: stack.len(),
            enabled: true,
            ..Default::default()
        };
        for a in attr.captures_iter(attrs.as_str()) {
            let v = unescape(&a[2]);
            match &a[1] {
                "text" => n.text = v,
                "content-desc" => n.content_desc = v,
                "hint" => n.hint = v,
                "resource-id" => n.resource_id = v,
                "class" => n.class = v,
                "package" => n.package = v,
                "bounds" => n.bounds = bounds(&v),
                "clickable" => n.clickable = v == "true",
                "enabled" => n.enabled = v == "true",
                "focused" => n.focused = v == "true",
                "password" => n.password = v == "true",
                "scrollable" => n.scrollable = v == "true",
                _ => {}
            }
        }
        nodes.push(n);
        if cap.get(2).map(|m| m.as_str()) != Some("/") {
            stack.push(index);
        }
    }
    Some(nodes)
}

fn ancestors(nodes: &[UiNode], i: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut cur = nodes[i].parent;
    while let Some(p) = cur {
        out.push(p);
        cur = nodes[p].parent;
    }
    out
}

fn describe(nodes: &[UiNode], i: usize) -> Target {
    let n = &nodes[i];
    let mut names: Vec<String> = Vec::new();
    let mut push = |s: &str| {
        let s = s.trim();
        if !s.is_empty() && !names.iter().any(|x| x == s) {
            names.push(s.to_string());
        }
    };
    push(n.label());
    // The clickable control around it (a row or button holding this text) and
    // that control's own labelled children: a tap anywhere on it presses it.
    let control = std::iter::once(i)
        .chain(ancestors(nodes, i))
        .find(|&j| nodes[j].clickable);
    if let Some(c) = control {
        push(nodes[c].label());
        for m in nodes
            .iter()
            .filter(|m| ancestors(nodes, m.index).contains(&c))
        {
            push(m.label());
        }
    }
    let lineage: Vec<usize> = std::iter::once(i).chain(ancestors(nodes, i)).collect();
    Target {
        role: n.role().to_string(),
        name: names.join(" | "),
        resource_id: n.resource_id.clone(),
        password: lineage.iter().any(|&j| nodes[j].password),
        editable: n.editable(),
    }
}

/// The element under a point: the smallest one that holds it.
pub fn target_at(nodes: &[UiNode], x: i64, y: i64) -> Option<Target> {
    nodes
        .iter()
        .filter(|n| n.contains(x, y) && n.area() > 0)
        .min_by_key(|n| (n.area(), std::cmp::Reverse(n.depth)))
        .map(|n| describe(nodes, n.index))
}

/// The element that takes typing: the focused one.
pub fn focused_target(nodes: &[UiNode]) -> Option<Target> {
    nodes
        .iter()
        .filter(|n| n.focused)
        .max_by_key(|n| n.depth)
        .map(|n| {
            let mut t = describe(nodes, n.index);
            if t.name.is_empty() {
                t.name = n.resource_id.rsplit('/').next().unwrap_or("").to_string();
            }
            t
        })
}

/// Elements worth listing for a model: labelled or clickable, on screen.
pub fn visible_elements(nodes: &[UiNode]) -> Vec<&UiNode> {
    nodes
        .iter()
        .filter(|n| n.area() > 0 && (n.clickable || n.editable() || !n.label().is_empty()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::CHAT_UI;

    #[test]
    fn parses_tree_with_parents_and_escapes() {
        let nodes = parse_ui_dump(CHAT_UI).unwrap();
        assert!(nodes.len() >= 6);
        assert_eq!(nodes[0].parent, None);
        assert!(nodes.iter().skip(1).all(|n| n.parent.is_some()));
        let name = nodes.iter().find(|n| n.text.contains("Ayşe")).unwrap();
        assert_eq!(name.text, "Ayşe & Co <3");
        assert_eq!(name.bounds, [200, 100, 800, 200]);
    }

    #[test]
    fn target_under_point_includes_clickable_parent_label() {
        let nodes = parse_ui_dump(CHAT_UI).unwrap();
        // The send icon itself has no text; its button says "Gönder".
        let t = target_at(&nodes, 1000, 2210).unwrap();
        assert!(t.name.contains("Gönder"), "{t:?}");
        assert!(!t.password);
        let pw = target_at(&nodes, 300, 1500).unwrap();
        assert!(pw.password && pw.editable);
    }

    #[test]
    fn focused_field() {
        let nodes = parse_ui_dump(CHAT_UI).unwrap();
        let t = focused_target(&nodes).unwrap();
        assert_eq!(t.role, "EditText");
        assert!(t.name.contains("Mesaj"));
    }

    #[test]
    fn no_hierarchy_is_none() {
        assert!(parse_ui_dump("ERROR: could not get idle state.").is_none());
    }

    #[test]
    fn visible_skips_empty_layouts() {
        let nodes = parse_ui_dump(CHAT_UI).unwrap();
        let v = visible_elements(&nodes);
        assert!(v
            .iter()
            .all(|n| n.class != "android.widget.FrameLayout" || n.clickable));
    }
}

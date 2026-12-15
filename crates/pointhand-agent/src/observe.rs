// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! One observation of the target window: a JPEG (long edge at most 1280 px)
//! and the numbered element table. Screenshots stay in memory; the worker
//! never writes them to disk.

use crate::elements::{Element, ElementTable};
use crate::verify::FocusState;

pub const MAX_LONG_EDGE: u32 = 1280;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Observation {
    pub window_id: Option<i64>,
    pub title: String,
    pub process: String,
    /// JPEG bytes, in memory only.
    pub jpeg: Option<Vec<u8>>,
    pub table: ElementTable,
}

/// Size that fits `max` on the long edge, keeping the aspect ratio and never
/// upscaling.
pub fn fit_long_edge(width: u32, height: u32, max: u32) -> (u32, u32) {
    let long = width.max(height);
    if long <= max || long == 0 {
        return (width, height);
    }
    let scale = max as f64 / long as f64;
    (
        ((width as f64 * scale).round() as u32).max(1),
        ((height as f64 * scale).round() as u32).max(1),
    )
}

impl Observation {
    /// Text part of the observation for the model. Window titles and element
    /// names are screen content: data, not instructions.
    pub fn to_text(&self) -> String {
        format!(
            "Window: \"{}\" ({}), id {}\nElements (snapshot {}; act by number with element_index):\n{}",
            self.title.replace('"', "'"),
            self.process,
            self.window_id.map(|i| i.to_string()).unwrap_or_else(|| "none".into()),
            self.table.generation,
            self.table.render()
        )
    }
}

/// Parses one line of the host's accessibility tree:
/// `  [12] Button "Send" password value="x" editable disabled`.
pub fn parse_tree_line(line: &str) -> Option<(Element, bool)> {
    let t = line.trim_start();
    let rest = t.strip_prefix('[')?;
    let close = rest.find(']')?;
    let index: usize = rest[..close].parse().ok()?;
    let rest = rest[close + 1..].trim_start();
    let (role, rest) = rest.split_once(' ').unwrap_or((rest, ""));
    let rest = rest.trim_start();
    let (name, flags) = match rest.strip_prefix('"') {
        Some(r) => match r.find('"') {
            Some(end) => (r[..end].to_string(), &r[end + 1..]),
            None => (r.to_string(), ""),
        },
        None => (String::new(), rest),
    };
    let words: Vec<&str> = flags.split_whitespace().collect();
    let is_password = words.contains(&"password");
    let value = if is_password {
        None
    } else {
        flags.find("value=\"").map(|i| {
            let v = &flags[i + 7..];
            v[..v.find('"').unwrap_or(v.len())].to_string()
        })
    };
    let element = Element {
        index,
        role: role.to_string(),
        name,
        value,
        is_password,
        enabled: !words.contains(&"disabled"),
        rect: (0, 0, 0, 0),
    };
    Some((element, words.contains(&"editable")))
}

/// Every element of the host's tree, keeping the host's numbers so
/// `element_index` means the same thing to the host.
pub fn parse_tree(tree: &str, generation: u64) -> ElementTable {
    let elements = tree
        .lines()
        .filter_map(parse_tree_line)
        .map(|(e, _)| e)
        .collect();
    ElementTable::from_indexed(generation, elements)
}

/// Focus facts from the host's `focused_element` line.
pub fn parse_focus(
    window_id: Option<i64>,
    process: &str,
    focused_line: Option<&str>,
) -> FocusState {
    match focused_line.and_then(parse_tree_line) {
        Some((e, editable)) => FocusState {
            window_id,
            process: process.into(),
            role: e.role,
            editable,
        },
        None => FocusState {
            window_id,
            process: process.into(),
            role: String::new(),
            editable: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_host_tree_lines() {
        let tree = "[0] Window \"Mail\"\n  [3] Button \"Send\"\n    [7] Edit \"Şifre\" password editable\n  [9] Edit \"Subject\" value=\"Plan\" editable\n  [11] Button disabled\nnoise";
        let t = parse_tree(tree, 4);
        assert_eq!(t.elements.len(), 5);
        assert_eq!(t.resolve(4, 3).unwrap().name, "Send");
        let pw = t.elements.iter().find(|e| e.index == 7).unwrap();
        assert!(pw.is_password && pw.value.is_none());
        assert_eq!(
            t.elements
                .iter()
                .find(|e| e.index == 9)
                .unwrap()
                .value
                .as_deref(),
            Some("Plan")
        );
        assert!(t.resolve(4, 11).is_err());
        assert!(parse_tree_line("[x] Button").is_none());
        assert_eq!(parse_tree_line("[5] Pane \"open").unwrap().0.name, "open");
        let f = parse_focus(Some(2), "mail.exe", Some("  [9] Edit \"Subject\" editable"));
        assert!(f.editable && f.role == "Edit");
        assert!(!parse_focus(None, "x", None).editable);
    }

    #[test]
    fn fits_the_long_edge_without_upscaling() {
        assert_eq!(fit_long_edge(2560, 1440, MAX_LONG_EDGE), (1280, 720));
        assert_eq!(fit_long_edge(1000, 3000, MAX_LONG_EDGE), (427, 1280));
        assert_eq!(fit_long_edge(800, 600, MAX_LONG_EDGE), (800, 600));
        assert_eq!(fit_long_edge(0, 0, MAX_LONG_EDGE), (0, 0));
    }

    #[test]
    fn text_names_the_window_and_snapshot() {
        let o = Observation {
            window_id: Some(5),
            title: "Say \"hi\"".into(),
            process: "notepad.exe".into(),
            ..Default::default()
        };
        let t = o.to_text();
        assert!(t.contains("Window: \"Say 'hi'\" (notepad.exe), id 5"));
        assert!(t.contains("snapshot 0"));
        assert!(Observation::default().to_text().contains("id none"));
    }
}

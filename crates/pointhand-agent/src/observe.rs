// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! One observation of the target window: a JPEG (long edge at most 1280 px)
//! and the numbered element table. Screenshots stay in memory; the worker
//! never writes them to disk.

use crate::elements::ElementTable;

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

/// Size that fits \`max\` on the long edge, keeping the aspect ratio and never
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

#[cfg(test)]
mod tests {
    use super::*;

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

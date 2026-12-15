// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Checks after an action, so the worker never reports "typed it" when the
//! text went nowhere. After typing or pasting, focus must still be in the
//! expected window and on an editable element; after a click, the expected
//! window must still be in front. Otherwise the worker stops and tells the
//! user. Apps that draw their own text surface (terminals, code editors,
//! remote desktop, meeting and design apps) are exempt from the editable check.

use crate::policy::fold;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FocusState {
    pub window_id: Option<i64>,
    pub process: String,
    /// UIA role of the focused element ("Edit", "Document", "Button", …).
    pub role: String,
    pub editable: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Check {
    Ok,
    /// Focus moved to another window or app.
    WrongWindow {
        expected: Option<i64>,
        found: Option<i64>,
    },
    /// Text went to something that is not a text field.
    NotEditable {
        role: String,
    },
}

const EXEMPT: &[&str] = &[
    "windowsterminal",
    "cmd",
    "powershell",
    "pwsh",
    "conhost",
    "code",
    "cursor",
    "devenv",
    "idea64",
    "mstsc",
    "teams",
    "ms-teams",
    "zoom",
    "figma",
    "photoshop",
    "illustrator",
    "blender",
];

fn exempt(process: &str) -> bool {
    let p = fold(process.rsplit(['\\', '/']).next().unwrap_or(process));
    let p = p.strip_suffix(".exe").unwrap_or(&p);
    EXEMPT.contains(&p)
}

/// After \`type_text\`, \`paste\` or \`set_value\`.
pub fn after_text(expected_window: Option<i64>, now: &FocusState) -> Check {
    if expected_window.is_some() && now.window_id != expected_window {
        return Check::WrongWindow {
            expected: expected_window,
            found: now.window_id,
        };
    }
    if !now.editable && !exempt(&now.process) {
        return Check::NotEditable {
            role: now.role.clone(),
        };
    }
    Check::Ok
}

/// After a click or key press that should leave the same window in front.
pub fn after_pointer(expected_window: Option<i64>, now: &FocusState) -> Check {
    if expected_window.is_some() && now.window_id != expected_window {
        return Check::WrongWindow {
            expected: expected_window,
            found: now.window_id,
        };
    }
    Check::Ok
}

impl Check {
    /// One sentence for the user.
    pub fn explain(&self) -> Option<String> {
        match self {
            Check::Ok => None,
            Check::WrongWindow { .. } => {
                Some("Another window took focus, so I stopped before doing anything else.".into())
            }
            Check::NotEditable { role } => Some(format!(
                "The text did not land in a text field (focus is on a {role}). Nothing was sent."
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn focus(id: i64, process: &str, role: &str, editable: bool) -> FocusState {
        FocusState {
            window_id: Some(id),
            process: process.into(),
            role: role.into(),
            editable,
        }
    }

    #[test]
    fn text_must_land_in_an_editable_element_of_the_same_window() {
        assert_eq!(
            after_text(Some(1), &focus(1, "notepad.exe", "Document", true)),
            Check::Ok
        );
        assert_eq!(
            after_text(Some(1), &focus(2, "notepad.exe", "Document", true)),
            Check::WrongWindow {
                expected: Some(1),
                found: Some(2)
            }
        );
        assert_eq!(
            after_text(Some(1), &focus(1, "chrome.exe", "Button", false)),
            Check::NotEditable {
                role: "Button".into()
            }
        );
        assert!(
            after_text(Some(1), &focus(1, "chrome.exe", "Button", false))
                .explain()
                .unwrap()
                .contains("Button")
        );
    }

    #[test]
    fn self_drawn_text_apps_are_exempt() {
        assert_eq!(
            after_text(
                Some(1),
                &focus(1, "C:\\x\\WindowsTerminal.exe", "Pane", false)
            ),
            Check::Ok
        );
        assert_eq!(
            after_text(None, &focus(1, "Code.exe", "Pane", false)),
            Check::Ok
        );
    }

    #[test]
    fn pointer_checks_only_the_window() {
        assert_eq!(
            after_pointer(Some(1), &focus(1, "x", "Button", false)),
            Check::Ok
        );
        assert!(matches!(
            after_pointer(Some(1), &focus(3, "x", "Button", false)),
            Check::WrongWindow { .. }
        ));
        assert_eq!(Check::Ok.explain(), None);
        assert!(Check::WrongWindow {
            expected: None,
            found: None
        }
        .explain()
        .is_some());
    }
}

// SPDX-License-Identifier: Apache-2.0
//! Fast lookup: one UI Automation call returns every clickable item of a window
//! with its name, role and box already filled in (FindAllBuildCache), instead of
//! walking the tree one element at a time. A click uses the element's own Invoke,
//! so it lands on that exact item even if the page moved, and the mouse stays still.
use serde_json::{json, Value};
use uiautomation::patterns::UIInvokePattern;
use uiautomation::types::{ControlType, Handle, TreeScope, UIProperty};
use uiautomation::variants::Variant;
use uiautomation::UIElement;
use windows::Win32::Foundation::HWND;

use super::windows_ops::window_param;
use super::Session;

/// Roles a person clicks.
const ROLES: [ControlType; 9] = [
    ControlType::Button,
    ControlType::Hyperlink,
    ControlType::MenuItem,
    ControlType::TabItem,
    ControlType::ListItem,
    ControlType::CheckBox,
    ControlType::RadioButton,
    ControlType::Edit,
    ControlType::ComboBox,
];

impl Session {
    /// `{window_id}` -> `{items: [{index, role, name, rect}], ms}`; indexes are for `quick_click`.
    pub fn quick_items(&mut self, params: &Value) -> Result<Value, String> {
        let window_id = window_param(params)?;
        self.ensure_allowed(window_id)?;
        crate::check_running()?;
        let started = std::time::Instant::now();
        let a = &self.automation;
        let root = a
            .element_from_handle(Handle::from(HWND(
                window_id as isize as *mut std::ffi::c_void,
            )))
            .map_err(|e| e.to_string())?;
        let mut condition = None;
        for role in ROLES {
            let one = a
                .create_property_condition(
                    UIProperty::ControlType,
                    Variant::from(role as i32),
                    None,
                )
                .map_err(|e| e.to_string())?;
            condition = Some(match condition {
                None => one,
                Some(rest) => a
                    .create_or_condition(rest, one)
                    .map_err(|e| e.to_string())?,
            });
        }
        let request = a.create_cache_request().map_err(|e| e.to_string())?;
        for property in [
            UIProperty::Name,
            UIProperty::ControlType,
            UIProperty::BoundingRectangle,
        ] {
            request.add_property(property).map_err(|e| e.to_string())?;
        }
        let condition = condition.expect("roles");
        // A web page's own items first, so the browser's buttons do not crowd it out.
        let document = a
            .create_property_condition(
                UIProperty::ControlType,
                Variant::from(ControlType::Document as i32),
                None,
            )
            .and_then(|doc| root.find_first(TreeScope::Descendants, &doc))
            .ok();
        let page_box = document
            .as_ref()
            .and_then(|d| d.get_bounding_rectangle().ok());
        let mut found = Vec::new();
        if let Some(doc) = &document {
            found.extend(
                doc.find_all_build_cache(TreeScope::Descendants, &condition, &request)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|e| (e, true)),
            );
        }
        found.extend(
            root.find_all_build_cache(TreeScope::Descendants, &condition, &request)
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|e| (e, false)),
        );
        let mut items = Vec::new();
        let mut kept: Vec<UIElement> = Vec::new();
        for (element, in_page) in found {
            let name = element.get_cached_name().unwrap_or_default();
            let Ok(rect) = element.get_cached_bounding_rectangle() else {
                continue;
            };
            if name.trim().is_empty() || rect.get_width() <= 0 || rect.get_height() <= 0 {
                continue;
            }
            let inside = |b: &uiautomation::types::Rect| {
                rect.get_left() >= b.get_left()
                    && rect.get_top() >= b.get_top()
                    && rect.get_right() <= b.get_right()
                    && rect.get_bottom() <= b.get_bottom()
            };
            if !in_page && page_box.as_ref().is_some_and(inside) {
                continue; // already listed with the page
            }
            let role = element
                .get_cached_control_type()
                .map(|kind| format!("{kind:?}"))
                .unwrap_or_else(|_| "Unknown".into());
            items.push(json!({
                "index": kept.len(),
                "role": role,
                "name": name,
                "rect": [rect.get_left(), rect.get_top(), rect.get_right(), rect.get_bottom()],
            }));
            kept.push(element);
        }
        self.quick = kept;
        self.quick_hwnd = window_id as isize;
        Ok(
            json!({ "window_id": window_id, "items": items, "ms": started.elapsed().as_millis() as u64 }),
        )
    }

    /// `{window_id, index}`: invokes the item `quick_items` returned, without moving the mouse.
    pub fn quick_click(&mut self, params: &Value) -> Result<Value, String> {
        let window_id = window_param(params)?;
        self.ensure_allowed(window_id)?;
        crate::check_running()?;
        if window_id as isize != self.quick_hwnd {
            return Err("list belongs to another window; look again".into());
        }
        let index = params
            .get("index")
            .and_then(|v| v.as_u64())
            .ok_or("missing index")? as usize;
        let element = self.quick.get(index).ok_or("no such item; look again")?;
        let rect = element
            .get_bounding_rectangle()
            .map_err(|_| "the item is gone; look again")?;
        crate::overlay::signal(
            (rect.get_left() + rect.get_right()) / 2,
            (rect.get_top() + rect.get_bottom()) / 2,
            true,
        );
        let invoked = element
            .get_pattern::<UIInvokePattern>()
            .and_then(|pattern| pattern.invoke())
            .is_ok();
        if !invoked {
            // No Invoke (text boxes, some list items): one quick real click on its center.
            let (x, y) = (
                (rect.get_left() + rect.get_right()) / 2,
                (rect.get_top() + rect.get_bottom()) / 2,
            );
            self.click(&json!({ "x": x, "y": y, "motion": "instant" }))?;
        }
        Ok(json!({ "index": index, "how": if invoked { "invoke" } else { "mouse" } }))
    }
}

// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Mirrors Settings → Shell, Developer mode and Autonomy to
//! %APPDATA%\com.pointhand.app\policy.json so the MCP host and the Full
//! Access add-on apply the owner's choices too. The app is the only writer;
//! the file is private data for every PointHand tool.

use pointhand_agent::user_policy::UserPolicy;

/// The choices as they are now.
pub fn current() -> UserPolicy {
    UserPolicy {
        shell: crate::shell_settings::current(),
        dev: crate::dev_mode::current(),
        autonomy: crate::autonomy_settings::current(),
        phone: crate::phone_settings::current(),
        ..UserPolicy::default()
    }
}

/// Writes the file; a failure is reported, never fatal (readers fall back
/// to the defaults, which are the strictest choices).
pub fn write() {
    let Some(path) = UserPolicy::path() else {
        return;
    };
    if let Err(e) = current().save_to(&path) {
        eprintln!("pointhand: could not save the policy for other PointHand tools: {e}");
    }
}

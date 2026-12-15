// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Logan Nguyen, 2026 ayzekhdawy. Modified for PointHand.
// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// The main entry point for the desktop application.
///
/// This function calls into the common core library to start the application.
fn main() {
    pointhand_app_lib::run()
}

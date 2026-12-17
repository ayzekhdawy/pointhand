// SPDX-License-Identifier: Apache-2.0
//! `ph`: PointHand for any AI.
//!
//! Any AI that can run a command (Claude Code, Codex, Gemini CLI, Cursor, a
//! script) controls the PC with short commands, and every command answers in
//! one or two plain lines with what actually happened on screen:
//!
//! ```text
//! > ph open chrome
//! ok 412ms · now: chrome.exe "Yeni Sekme - Google Chrome"
//! ```
//!
//! No MCP, no session to keep connected, nothing loaded into the model's
//! context up front. A small PointHand core runs in the background (`ph
//! serve`, started on first use) and keeps what must outlive one command:
//! the desktop session, a scroll that keeps going ("faster", "stop"), speech.

mod client;
mod commands;
mod motion;
mod serve;
mod setup;
mod speech;
mod text;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("serve") => serve::run(),
        Some("setup") | Some("kur") => setup::run(&args[1..]),
        Some("version") | Some("--version") | Some("-V") | Some("surum") | Some("sürüm") => {
            println!(
                "ph {} · build {} · {}",
                env!("CARGO_PKG_VERSION"),
                client::build_id(),
                client::core_status()
            );
            0
        }
        None | Some("help") | Some("yardım") | Some("yardim") | Some("--help") | Some("-h") => {
            print!("{}", text::HELP);
            0
        }
        _ => client::run(&args),
    };
    std::process::exit(code);
}

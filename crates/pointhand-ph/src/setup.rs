// SPDX-License-Identifier: Apache-2.0
//! `ph setup <tool>`: tell an AI coding tool that `ph` exists, with one short
//! block in that tool's own instruction file. It shows the change first and
//! writes only with `--yes`; `--remove` takes the block out again.

use std::path::{Path, PathBuf};

const START: &str = "<!-- ph:start -->";
const END: &str = "<!-- ph:end -->";

/// The block every tool gets. Short on purpose: `ph help` carries the rest.
pub fn block() -> String {
    format!(
        "{START}\n## ph: control this Windows PC\n\
This PC has `ph` (PointHand). When the user asks you to do something on the screen \
(open an app or site, click, type, scroll, read what is shown), use it instead of asking them. \
Run `ph help` once to see the commands. Every command prints one line: ok/fail, the time, \
and what is in front now. Look with `ph see` (buttons and links) or `ph text` (words in a \
picture or video), act with `ph click`, `ph type`, `ph key`. `ph stop` stops motion at once.\n{END}\n"
    )
}

/// Where each tool reads its user-wide instructions.
pub fn target(tool: &str, home: &Path, cwd: &Path) -> Option<PathBuf> {
    Some(match tool.to_lowercase().as_str() {
        "claude" | "claude-code" => home.join(".claude").join("CLAUDE.md"),
        "codex" => home.join(".codex").join("AGENTS.md"),
        "gemini" => home.join(".gemini").join("GEMINI.md"),
        // Cursor keeps rules per project: this folder.
        "cursor" => cwd.join(".cursor").join("rules").join("ph.mdc"),
        _ => return None,
    })
}

/// The file's text with the ph block added (or replaced), or removed.
pub fn apply(current: &str, remove: bool) -> String {
    let without = match (current.find(START), current.find(END)) {
        (Some(a), Some(b)) if b > a => {
            let tail = &current[b + END.len()..];
            format!(
                "{}{}",
                &current[..a],
                tail.strip_prefix('\n').unwrap_or(tail)
            )
        }
        _ => current.to_string(),
    };
    if remove {
        return without;
    }
    let mut out = without;
    if !out.is_empty() && !out.ends_with("\n\n") {
        out.push_str(if out.ends_with('\n') { "\n" } else { "\n\n" });
    }
    out.push_str(&block());
    out
}

pub fn run(args: &[String]) -> i32 {
    let tool = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .cloned()
        .unwrap_or_default();
    let yes = args.iter().any(|a| a == "--yes");
    let remove = args.iter().any(|a| a == "--remove");
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_default();
    let cwd = std::env::current_dir().unwrap_or_default();
    let Some(file) = target(&tool, &home, &cwd) else {
        println!("fail · say which tool: ph setup claude|codex|gemini|cursor [--yes] [--remove]");
        return 1;
    };
    let current = std::fs::read_to_string(&file).unwrap_or_default();
    let next = apply(&current, remove);
    if next == current {
        println!(
            "ok · {} already {}",
            file.display(),
            if remove {
                "has no ph note"
            } else {
                "has the ph note"
            }
        );
        return 0;
    }
    if !yes {
        let what = if remove {
            "remove the ph note from"
        } else {
            "add this to the end of"
        };
        println!("ok · would {what} {}:", file.display());
        if !remove {
            print!("{}", block());
        }
        println!("run again with --yes to write it");
        return 0;
    }
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if !current.is_empty() {
        let _ = std::fs::write(file.with_extension("md.ph-yedek"), &current);
    }
    match std::fs::write(&file, next) {
        Ok(()) => {
            println!(
                "ok · {} {}",
                if remove {
                    "removed the ph note from"
                } else {
                    "added the ph note to"
                },
                file.display()
            );
            0
        }
        Err(e) => {
            println!("fail · could not write {}: {e}", file.display());
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_once_and_removes_cleanly() {
        let mine = "# My rules\nbe brief\n";
        let added = apply(mine, false);
        assert!(added.starts_with(mine));
        assert_eq!(added.matches(START).count(), 1);
        assert_eq!(apply(&added, false), added, "adding twice changes nothing");
        assert_eq!(apply(&added, true).trim_end(), mine.trim_end());
        assert_eq!(apply("", false), block());
    }

    #[test]
    fn knows_each_tool() {
        let (h, c) = (Path::new("H"), Path::new("C"));
        assert!(target("claude", h, c)
            .unwrap()
            .ends_with(".claude/CLAUDE.md"));
        assert!(target("codex", h, c).unwrap().ends_with(".codex/AGENTS.md"));
        assert!(target("cursor", h, c).unwrap().starts_with("C"));
        assert!(target("vim", h, c).is_none());
    }
}

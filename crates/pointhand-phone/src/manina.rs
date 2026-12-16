// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Finding the user's own Manina install (an optional phone agent under its
//! own licence). PointHand never bundles or downloads Manina; it only looks
//! for the `manina` command the user installed.

use std::path::PathBuf;

use crate::adb::Env;

/// POINTHAND_MANINA (a path, or "off"), then PATH, then the folder Manina's
/// Windows installer uses (%USERPROFILE%\\.manina\\bin).
pub fn locate_manina_in(env: &dyn Env, windows: bool) -> Option<PathBuf> {
    if let Some(set) = env.var("POINTHAND_MANINA") {
        let s = set.trim();
        if matches!(s.to_ascii_lowercase().as_str(), "off" | "0" | "false") {
            return None;
        }
        let p = PathBuf::from(s);
        return env.is_file(&p).then_some(p);
    }
    let names: &[&str] = if windows {
        &["manina.exe", "manina.cmd"]
    } else {
        &["manina"]
    };
    let mut dirs: Vec<PathBuf> = env
        .var("PATH")
        .map(|p| {
            p.split(if windows { ';' } else { ':' })
                .filter(|d| !d.trim().is_empty())
                .map(|d| PathBuf::from(d.trim_matches('"')))
                .collect()
        })
        .unwrap_or_default();
    if let Some(home) = env.var("USERPROFILE").or_else(|| env.var("HOME")) {
        dirs.push(PathBuf::from(home).join(".manina").join("bin"));
    }
    dirs.into_iter()
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
        .find(|p| env.is_file(p))
}

pub fn locate_manina() -> Option<PathBuf> {
    locate_manina_in(&crate::adb::OsEnv, cfg!(windows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};
    use std::path::Path;

    struct E(HashMap<&'static str, String>, HashSet<PathBuf>);
    impl Env for E {
        fn var(&self, n: &str) -> Option<String> {
            self.0.get(n).cloned()
        }
        fn is_file(&self, p: &Path) -> bool {
            self.1.contains(p)
        }
    }

    #[test]
    fn finds_the_installer_folder_and_respects_off() {
        let home = PathBuf::from("U")
            .join(".manina")
            .join("bin")
            .join("manina.cmd");
        let e = E(
            HashMap::from([("USERPROFILE", "U".to_string()), ("PATH", "X".to_string())]),
            HashSet::from([home.clone()]),
        );
        assert_eq!(locate_manina_in(&e, true), Some(home));
        let off = E(
            HashMap::from([("POINTHAND_MANINA", "off".to_string())]),
            HashSet::new(),
        );
        assert_eq!(locate_manina_in(&off, true), None);
        let none = E(HashMap::new(), HashSet::new());
        assert_eq!(locate_manina_in(&none, true), None);
    }
}

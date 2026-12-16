// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Which shell runs a command, and its exact command line.

use base64::Engine;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellKind {
    /// PowerShell 7 when installed, else Windows PowerShell 5.1.
    PowerShell,
    Cmd,
}

/// Prefix that makes output UTF-8.
const PS_UTF8: &str = "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $OutputEncoding = [System.Text.Encoding]::UTF8; ";

/// PowerShell's -EncodedCommand payload: UTF-16 LE, base64.
pub fn encode_ps(script: &str) -> String {
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Quote one argument for CreateProcessW (MSVC rules).
pub fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

/// The full command line. The command reaches PowerShell base64-encoded
/// (built here, after the policy check, so no quoting can change it) and
/// cmd through /d /s /c (no AutoRun, outer quotes stripped once).
pub fn command_line(kind: ShellKind, exe: &str, command: &str) -> String {
    match kind {
        ShellKind::PowerShell => format!(
            "{} -NoLogo -NoProfile -NonInteractive -EncodedCommand {}",
            quote_arg(exe),
            encode_ps(&format!("{PS_UTF8}{command}"))
        ),
        ShellKind::Cmd => format!("{} /d /s /c \"chcp 65001>nul & {command}\"", quote_arg(exe)),
    }
}

/// The program for a shell: pwsh.exe on PATH, else Windows PowerShell; cmd
/// from ComSpec.
pub fn executable(
    kind: ShellKind,
    env: &dyn Fn(&str) -> Option<String>,
    exists: &dyn Fn(&str) -> bool,
) -> String {
    let root = env("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    match kind {
        ShellKind::Cmd => env("ComSpec").unwrap_or_else(|| format!(r"{root}\System32\cmd.exe")),
        ShellKind::PowerShell => {
            let pwsh = env("PATH")
                .unwrap_or_default()
                .split(';')
                .filter(|d| !d.trim().is_empty())
                .map(|d| format!(r"{}\pwsh.exe", d.trim_end_matches('\\')))
                .find(|p| exists(p));
            pwsh.unwrap_or_else(|| {
                format!(r"{root}\System32\WindowsPowerShell\v1.0\powershell.exe")
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powershell_gets_an_encoded_script() {
        let line = command_line(
            ShellKind::PowerShell,
            r"C:\Program Files\PowerShell\7\pwsh.exe",
            "Get-Date",
        );
        assert!(line.starts_with("\"C:\\Program Files\\PowerShell\\7\\pwsh.exe\" -NoLogo -NoProfile -NonInteractive -EncodedCommand "));
        let b64 = line.rsplit(' ').next().unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap();
        let units: Vec<u16> = bytes
            .chunks(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        assert!(String::from_utf16(&units).unwrap().ends_with("; Get-Date"));
    }

    #[test]
    fn cmd_skips_autorun_and_uses_utf8() {
        assert_eq!(
            command_line(ShellKind::Cmd, r"C:\Windows\system32\cmd.exe", "dir /b"),
            "C:\\Windows\\system32\\cmd.exe /d /s /c \"chcp 65001>nul & dir /b\""
        );
    }

    #[test]
    fn quoting_follows_msvc_rules() {
        assert_eq!(quote_arg("plain"), "plain");
        assert_eq!(quote_arg("a b"), "\"a b\"");
        assert_eq!(quote_arg("say \"hi\""), "\"say \\\"hi\\\"\"");
        assert_eq!(
            quote_arg(r"C:\dir with space\"),
            "\"C:\\dir with space\\\\\""
        );
        assert_eq!(quote_arg(""), "\"\"");
    }

    #[test]
    fn picks_pwsh_when_installed() {
        let env = |k: &str| match k {
            "PATH" => Some(r"C:\Windows;C:\Program Files\PowerShell\7\".into()),
            "SystemRoot" => Some(r"C:\Windows".into()),
            _ => None,
        };
        let found = executable(ShellKind::PowerShell, &env, &|p| p.ends_with(r"7\pwsh.exe"));
        assert_eq!(found, r"C:\Program Files\PowerShell\7\pwsh.exe");
        let fallback = executable(ShellKind::PowerShell, &env, &|_| false);
        assert_eq!(
            fallback,
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"
        );
        assert_eq!(
            executable(ShellKind::Cmd, &env, &|_| false),
            r"C:\Windows\System32\cmd.exe"
        );
    }
}

// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! MCP run_command: one shell command, judged by PointHand's command policy
//! before it runs.
//!
//! POINTHAND_SHELL picks what MCP may run:
//! - off: the tool is not offered and every call is refused;
//! - readonly (default): only R0 commands (reads, version checks, git status);
//! - on: R0 and R1 run, R2 asks the person at the PC in a Windows dialog, R3
//!   is always refused.
//!
//! The dialog belongs to this process and carries the title prefix
//! pointhand_core::CONFIRM_TITLE_PREFIX, which PointHand's own input refuses
//! to target, so an agent can never click Yes for itself. No answer within
//! POINTHAND_SHELL_CONFIRM_S seconds (default 60) means no.

use std::path::PathBuf;
use std::time::Duration;

use pointhand_agent::paths::{normalize, Scope};
use pointhand_agent::policy::{Decision, Risk};
use pointhand_agent::user_policy::UserPolicy;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    ReadOnly,
    On,
}

impl Mode {
    pub fn parse(value: Option<&str>) -> Mode {
        match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("off") | Some("0") | Some("false") => Mode::Off,
            Some("on") | Some("1") | Some("true") => Mode::On,
            _ => Mode::ReadOnly,
        }
    }

    pub fn from_env() -> Mode {
        Mode::parse(std::env::var("POINTHAND_SHELL").ok().as_deref())
    }

    pub fn name(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::ReadOnly => "readonly",
            Mode::On => "on",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    PowerShell,
    Cmd,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    pub command: String,
    pub shell: Shell,
    /// None: the PointHand Workspace folder.
    pub cwd: Option<String>,
    pub timeout: Duration,
}

pub const MAX_COMMAND: usize = 8_000;
pub const DEFAULT_TIMEOUT_S: u64 = 120;
pub const MAX_TIMEOUT_S: u64 = 1_800;

impl Params {
    pub fn parse(p: &Value) -> Result<Params, String> {
        let command = p
            .get("command")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .ok_or("command is required")?;
        if command.len() > MAX_COMMAND {
            return Err(format!("command is longer than {MAX_COMMAND} characters"));
        }
        if command.contains('\0') {
            return Err("command contains a NUL character".into());
        }
        let shell = match p
            .get("shell")
            .and_then(Value::as_str)
            .unwrap_or("powershell")
        {
            "powershell" | "pwsh" => Shell::PowerShell,
            "cmd" => Shell::Cmd,
            other => return Err(format!("shell must be powershell or cmd, not {other}")),
        };
        let cwd = p
            .get("cwd")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(String::from);
        let secs = p
            .get("timeout_s")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_TIMEOUT_S)
            .clamp(1, MAX_TIMEOUT_S);
        Ok(Params {
            command: command.to_string(),
            shell,
            cwd,
            timeout: Duration::from_secs(secs),
        })
    }
}

/// What happens to a classified command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gate {
    Run,
    Confirm,
    Refuse(String),
}

pub fn gate(mode: Mode, d: &Decision) -> Gate {
    match (mode, d.risk) {
        (Mode::Off, _) => Gate::Refuse(
            "shell_off: run_command is turned off (POINTHAND_SHELL=off). Nothing ran.".into(),
        ),
        (_, Risk::R3) => Gate::Refuse(format!("refused: {} Nothing ran.", d.reason)),
        (Mode::ReadOnly, Risk::R0) | (Mode::On, Risk::R0 | Risk::R1) => Gate::Run,
        (Mode::ReadOnly, _) => Gate::Refuse(format!(
            "shell_readonly: this command is {} ({}) and MCP may only run reads. The user can set POINTHAND_SHELL=on to allow changes with confirmation. Nothing ran.",
            risk_name(d.risk),
            d.reason
        )),
        (Mode::On, _) => Gate::Confirm,
    }
}

pub fn risk_name(r: Risk) -> &'static str {
    match r {
        Risk::R0 => "R0",
        Risk::R1 => "R1",
        Risk::R2 => "R2",
        Risk::R3 => "R3",
    }
}

/// The working folder: the given one, or the PointHand Workspace folder.
pub fn resolve_cwd(
    cwd: Option<&str>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<String, String> {
    match cwd {
        Some(c) => {
            normalize(c, env).ok_or_else(|| format!("cwd {c} is not an absolute folder path"))
        }
        None => {
            let root = Scope::default()
                .roots
                .into_iter()
                .next()
                .unwrap_or_default();
            normalize(&root, env).ok_or_else(|| "the PointHand Workspace folder is unknown".into())
        }
    }
}

/// Classifies with the owner's Settings → Shell and Developer mode choices
/// (policy.json, read-only; defaults when missing or invalid).
pub fn classify(params: &Params, cwd: &str) -> Decision {
    classify_with(params, cwd, &UserPolicy::load())
}

pub fn classify_with(params: &Params, cwd: &str, policy: &UserPolicy) -> Decision {
    policy.classify_command(&params.command, cwd)
}

/// Developer mode relaxations go to the MCP client's log (stderr), masked.
pub fn log_relaxation(r: &pointhand_agent::devmode::Relaxation) {
    eprintln!(
        "pointhand: developer mode {}: {} relaxed {:?} to {:?}: {}",
        r.switch, r.rule, r.from, r.to, r.subject
    );
}

/// Dialog text: exactly what will run, where, and why it asks.
pub fn confirm_text(params: &Params, cwd: &str, d: &Decision) -> String {
    let mut command = params.command.clone();
    if command.chars().count() > 1_500 {
        command = command.chars().take(1_500).collect::<String>() + " …";
    }
    let shell = match params.shell {
        Shell::PowerShell => "PowerShell",
        Shell::Cmd => "cmd",
    };
    format!(
        "An MCP client wants to run this {shell} command:\n\n{command}\n\nFolder: {cwd}\nWhy PointHand asks: {}\n\nRun it? (No is the default. No answer means no.)\n\nBir MCP istemcisi bu komutu çalıştırmak istiyor. Çalıştırılsın mı?",
        d.reason
    )
}

pub fn confirm_timeout() -> Duration {
    let secs = std::env::var("POINTHAND_SHELL_CONFIRM_S")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(60)
        .clamp(5, 600);
    Duration::from_secs(secs)
}

pub fn decision_json(d: &Decision) -> Value {
    json!({ "risk": risk_name(d.risk), "rule": d.rule, "reason": d.reason })
}

/// The cwd as a folder that exists.
pub fn ensure_folder(cwd: &str, default_folder: bool) -> Result<PathBuf, String> {
    let p = PathBuf::from(cwd);
    if default_folder {
        std::fs::create_dir_all(&p).map_err(|e| format!("cannot create {cwd}: {e}"))?;
    }
    if !p.is_dir() {
        return Err(format!("cwd {cwd} is not a folder"));
    }
    Ok(p)
}

#[cfg(windows)]
pub use win::{ask_phone, run};

#[cfg(windows)]
mod win {
    use super::*;
    use pointhand_shell_host::runner::{self, End, RunSpec};
    use pointhand_shell_host::shells::ShellKind;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc;
    use std::time::Instant;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, MessageBoxW, PostMessageW, IDNO, IDYES, MB_DEFBUTTON2, MB_ICONWARNING,
        MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, WM_COMMAND,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    enum Answer {
        Yes,
        No,
        TimedOut,
        Stopped,
    }

    fn ask(text: &str) -> Answer {
        static N: AtomicU64 = AtomicU64::new(1);
        let title = format!(
            "{} #{}-{}",
            pointhand_core::CONFIRM_TITLE_PREFIX,
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        );
        let (tx, rx) = mpsc::channel();
        let t = title.clone();
        let body = text.to_string();
        std::thread::spawn(move || {
            let (wt, wb) = (wide(&t), wide(&body));
            // SAFETY: both strings outlive the call.
            let r = unsafe {
                MessageBoxW(
                    None,
                    PCWSTR(wb.as_ptr()),
                    PCWSTR(wt.as_ptr()),
                    MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND,
                )
            };
            let _ = tx.send(r == IDYES);
        });
        let deadline = Instant::now() + confirm_timeout();
        let answer = loop {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(true) => return Answer::Yes,
                Ok(false) => return Answer::No,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Answer::No,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if pointhand_core::is_stopped() {
                break Answer::Stopped;
            }
            if Instant::now() >= deadline {
                break Answer::TimedOut;
            }
        };
        // Close our dialog with No.
        let wt = wide(&title);
        // SAFETY: plain window lookup and a posted message.
        unsafe {
            if let Ok(h) = FindWindowW(PCWSTR::null(), PCWSTR(wt.as_ptr())) {
                let _ = PostMessageW(Some(h), WM_COMMAND, WPARAM(IDNO.0 as usize), LPARAM(0));
            }
        }
        let _ = rx.recv_timeout(Duration::from_secs(2));
        answer
    }

    /// The same Windows dialog, for phone actions.
    pub fn ask_phone(text: &str) -> pointhand_agent::phone_tools::Answer {
        use pointhand_agent::phone_tools::Answer as A;
        match ask(text) {
            Answer::Yes => A::Yes,
            Answer::No => A::No,
            Answer::TimedOut => A::TimedOut,
            Answer::Stopped => A::Stopped,
        }
    }

    pub fn run(params_json: &Value, mode: Mode) -> Result<Value, String> {
        let params = Params::parse(params_json)?;
        let env = |k: &str| std::env::var(k).ok();
        let cwd = resolve_cwd(params.cwd.as_deref(), &env)?;
        let decision = classify(&params, &cwd);
        let mut confirmed = false;
        match gate(mode, &decision) {
            Gate::Refuse(why) => return Err(why),
            Gate::Run => {}
            Gate::Confirm => match ask(&confirm_text(&params, &cwd, &decision)) {
                Answer::Yes => confirmed = true,
                Answer::No => return Err("rejected_by_user: the user said no. Nothing ran.".into()),
                Answer::TimedOut => {
                    return Err(
                        "confirmation_timeout: nobody answered the confirmation. Nothing ran."
                            .into(),
                    )
                }
                Answer::Stopped => return Err(pointhand_core::STOPPED_MESSAGE.into()),
            },
        }
        let folder = ensure_folder(&cwd, params.cwd.is_none())?;
        let shell = match params.shell {
            Shell::PowerShell => ShellKind::PowerShell,
            Shell::Cmd => ShellKind::Cmd,
        };
        let mut spec = RunSpec::new(shell, params.command.clone(), folder);
        spec.timeout = params.timeout;
        let outcome = runner::run(&spec, |_| {
            if pointhand_core::is_stopped() {
                runner::kill_all();
            }
        })?;
        let mut out = json!({
            "exit_code": outcome.exit_code,
            "end": outcome.end,
            "output": outcome.text,
            "truncated": outcome.truncated,
            "total_bytes": outcome.total_bytes,
            "duration_ms": outcome.duration_ms,
            "cwd": cwd,
            "policy": decision_json(&decision),
            "confirmed": confirmed,
        });
        if let End::WaitingForInput { .. } = outcome.end {
            out["note"] = json!("The command asked for input and was stopped. PointHand never answers prompts or types passwords; ask the user to run it themselves.");
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_owners_choices_apply_to_mcp_commands() {
        let p = Params {
            command: "Start-Process powershell -Verb RunAs".into(),
            shell: Shell::PowerShell,
            cwd: None,
            timeout: Duration::from_secs(5),
        };
        let mut policy = UserPolicy::default();
        assert_eq!(classify_with(&p, r"C:\", &policy).risk, Risk::R3);
        policy.dev.enabled = true;
        policy.dev.switches.allow_elevation = true;
        assert_eq!(classify_with(&p, r"C:\", &policy).risk, Risk::R2);
        let git = Params {
            command: "git status".into(),
            ..p
        };
        // Fluid runs git push directly in "on" mode; Careful asks.
        let push = Params {
            command: "git push origin main".into(),
            shell: Shell::PowerShell,
            cwd: None,
            timeout: Duration::from_secs(5),
        };
        let fluid = UserPolicy::default();
        assert_eq!(
            gate(Mode::On, &classify_with(&push, r"D:\p", &fluid)),
            Gate::Run
        );
        let careful = UserPolicy {
            autonomy: pointhand_agent::autonomy::Autonomy::CAREFUL,
            ..UserPolicy::default()
        };
        assert_eq!(
            gate(Mode::On, &classify_with(&push, r"D:\p", &careful)),
            Gate::Confirm
        );
        policy.shell.deny = vec!["git*".into()];
        assert_eq!(classify_with(&git, r"C:\", &policy).risk, Risk::R3);
    }
    use super::*;

    fn env(k: &str) -> Option<String> {
        match k {
            "USERPROFILE" => Some(r"C:\Users\ayse".into()),
            _ => None,
        }
    }

    fn d(risk: Risk) -> Decision {
        Decision {
            risk,
            rule: "test",
            reason: "because".into(),
        }
    }

    #[test]
    fn mode_defaults_to_readonly() {
        assert_eq!(Mode::parse(None), Mode::ReadOnly);
        assert_eq!(Mode::parse(Some("garbage")), Mode::ReadOnly);
        assert_eq!(Mode::parse(Some("OFF")), Mode::Off);
        assert_eq!(Mode::parse(Some(" on ")), Mode::On);
        assert_eq!(Mode::On.name(), "on");
    }

    #[test]
    fn gate_follows_mode_and_risk() {
        for r in [Risk::R0, Risk::R1, Risk::R2, Risk::R3] {
            assert!(
                matches!(gate(Mode::Off, &d(r)), Gate::Refuse(ref s) if s.starts_with("shell_off"))
            );
            assert!(
                matches!(gate(Mode::On, &d(Risk::R3)), Gate::Refuse(ref s) if s.starts_with("refused"))
            );
        }
        assert_eq!(gate(Mode::ReadOnly, &d(Risk::R0)), Gate::Run);
        assert!(
            matches!(gate(Mode::ReadOnly, &d(Risk::R1)), Gate::Refuse(ref s) if s.starts_with("shell_readonly"))
        );
        assert!(matches!(
            gate(Mode::ReadOnly, &d(Risk::R2)),
            Gate::Refuse(_)
        ));
        assert!(
            matches!(gate(Mode::ReadOnly, &d(Risk::R3)), Gate::Refuse(ref s) if s.starts_with("refused"))
        );
        assert_eq!(gate(Mode::On, &d(Risk::R0)), Gate::Run);
        assert_eq!(gate(Mode::On, &d(Risk::R1)), Gate::Run);
        assert_eq!(gate(Mode::On, &d(Risk::R2)), Gate::Confirm);
    }

    #[test]
    fn params_are_checked() {
        let p = Params::parse(&json!({"command": " git status "})).unwrap();
        assert_eq!(p.command, "git status");
        assert_eq!(p.shell, Shell::PowerShell);
        assert_eq!(p.timeout, Duration::from_secs(DEFAULT_TIMEOUT_S));
        let p = Params::parse(
            &json!({"command": "dir", "shell": "cmd", "cwd": "C:\\x", "timeout_s": 999999}),
        )
        .unwrap();
        assert_eq!(
            (p.shell, p.cwd.as_deref(), p.timeout.as_secs()),
            (Shell::Cmd, Some("C:\\x"), MAX_TIMEOUT_S)
        );
        assert!(Params::parse(&json!({})).is_err());
        assert!(Params::parse(&json!({"command": "  "})).is_err());
        assert!(Params::parse(&json!({"command": "x", "shell": "bash"})).is_err());
        assert!(Params::parse(&json!({"command": "a".repeat(MAX_COMMAND + 1)})).is_err());
        assert!(Params::parse(&json!({"command": "a\u{0}b"})).is_err());
        assert_eq!(
            Params::parse(&json!({"command": "x", "timeout_s": 0}))
                .unwrap()
                .timeout
                .as_secs(),
            1
        );
    }

    #[test]
    fn cwd_defaults_to_the_workspace() {
        let w = resolve_cwd(None, &env).unwrap();
        assert!(w.to_lowercase().contains("pointhand workspace"), "{w}");
        assert!(w.to_lowercase().starts_with(r"c:\users\ayse"), "{w}");
        assert!(resolve_cwd(Some("relative\\dir"), &env).is_err());
    }

    #[test]
    fn policy_is_applied_end_to_end() {
        let cwd = resolve_cwd(None, &env).unwrap();
        let read = classify(
            &Params::parse(&json!({"command": "git status"})).unwrap(),
            &cwd,
        );
        assert_eq!(gate(Mode::ReadOnly, &read), Gate::Run, "{read:?}");
        let elevate = classify(
            &Params::parse(&json!({"command": "Start-Process cmd -Verb RunAs"})).unwrap(),
            &cwd,
        );
        assert_eq!(elevate.risk, Risk::R3, "{elevate:?}");
        assert!(matches!(gate(Mode::On, &elevate), Gate::Refuse(_)));
        let del = classify(
            &Params::parse(&json!({"command": "Remove-Item C:\\Temp\\x.txt"})).unwrap(),
            &cwd,
        );
        assert_eq!(del.risk, Risk::R2, "{del:?}");
        assert_eq!(gate(Mode::On, &del), Gate::Confirm);
    }

    #[test]
    fn dialog_text_shows_command_folder_and_reason() {
        let p = Params::parse(&json!({"command": "npm install left-pad"})).unwrap();
        let t = confirm_text(&p, r"C:\w", &d(Risk::R2));
        assert!(
            t.contains("npm install left-pad")
                && t.contains(r"Folder: C:\w")
                && t.contains("because")
        );
        assert!(t.contains("No is the default"));
        let long = Params::parse(&json!({"command": "x".repeat(3000)})).unwrap();
        assert!(confirm_text(&long, "c", &d(Risk::R2)).contains(" …"));
    }

    #[test]
    fn missing_folder_is_refused() {
        let dir = std::env::temp_dir().join(format!("ph-rc-{}", std::process::id()));
        let s = dir.to_string_lossy().to_string();
        assert!(ensure_folder(&s, false).is_err());
        assert!(ensure_folder(&s, true).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

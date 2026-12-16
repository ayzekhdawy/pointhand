// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! The add-on's own decision for one run request. It classifies the command
//! itself (it never trusts the app's risk label): R3 is refused even with a
//! token, R2 needs a valid unused confirmation token, R0/R1 run.

use crate::proto::{Token, UsedNonces};
use pointhand_agent::paths::Scope;
use pointhand_agent::policy::{Decision, Risk};
use pointhand_agent::shell::{classify_command, ShellLists};

pub struct Request<'a> {
    pub command: &'a str,
    pub cwd: &'a str,
    pub task_id: Option<u64>,
    pub token: Option<&'a Token>,
}

pub fn classify(command: &str, cwd: &str) -> Decision {
    classify_command(command, cwd, &Scope::default(), &ShellLists::default())
}

/// Ok(decision) when the command may run.
pub fn admit(
    req: &Request,
    secret: &[u8],
    now: u64,
    used: &mut UsedNonces,
) -> Result<Decision, String> {
    let d = classify(req.command, req.cwd);
    admit_decided(d, req, secret, now, used)
}

pub fn admit_decided(
    d: Decision,
    req: &Request,
    secret: &[u8],
    now: u64,
    used: &mut UsedNonces,
) -> Result<Decision, String> {
    match d.risk {
        Risk::R3 => Err(format!("refused: {} Nothing ran.", d.reason)),
        Risk::R2 => match req.token {
            None => Err(format!(
                "confirmation_required: this command needs the user's approval ({}). Nothing ran.",
                d.reason
            )),
            Some(t) => {
                t.check(secret, req.command, req.cwd, req.task_id, now, used)?;
                Ok(d)
            }
        },
        Risk::R0 | Risk::R1 => Ok(d),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &[u8] = b"secret-secret-secret-secret-1234";
    const CWD: &str = r"C:\Users\x\Documents\PointHand Workspace";

    fn req<'a>(command: &'a str, token: Option<&'a Token>) -> Request<'a> {
        Request {
            command,
            cwd: CWD,
            task_id: Some(1),
            token,
        }
    }

    #[test]
    fn reads_run_without_a_token() {
        let mut used = UsedNonces::default();
        assert!(admit(&req("git status", None), S, 10, &mut used).is_ok());
    }

    #[test]
    fn r2_needs_a_valid_token_and_only_once() {
        let mut used = UsedNonces::default();
        let cmd = r"Remove-Item C:\Temp\a.txt";
        let e = admit(&req(cmd, None), S, 10, &mut used).unwrap_err();
        assert!(e.starts_with("confirmation_required"), "{e}");
        let t = Token::mint(S, cmd, CWD, Some(1), 10, 60);
        assert_eq!(
            admit(&req(cmd, Some(&t)), S, 12, &mut used).unwrap().risk,
            Risk::R2
        );
        assert!(admit(&req(cmd, Some(&t)), S, 13, &mut used)
            .unwrap_err()
            .starts_with("token_reused"));
        let other = Token::mint(
            b"not-the-paired-secret-0000000000",
            cmd,
            CWD,
            Some(1),
            10,
            60,
        );
        assert!(admit(&req(cmd, Some(&other)), S, 12, &mut used)
            .unwrap_err()
            .starts_with("token_invalid"));
        let old = Token::mint(S, cmd, CWD, Some(1), 10, 60);
        assert!(admit(&req(cmd, Some(&old)), S, 200, &mut used)
            .unwrap_err()
            .starts_with("token_expired"));
    }

    #[test]
    fn r3_is_refused_even_with_a_valid_token() {
        let mut used = UsedNonces::default();
        for cmd in [
            "Start-Process powershell -Verb RunAs",
            "Set-MpPreference -DisableRealtimeMonitoring $true",
            "vssadmin delete shadows /all",
        ] {
            let t = Token::mint(S, cmd, CWD, Some(1), 10, 60);
            let e = admit(&req(cmd, Some(&t)), S, 11, &mut used).unwrap_err();
            assert!(e.starts_with("refused"), "{cmd}: {e}");
        }
        assert!(used.is_empty(), "refusals never burn tokens");
    }
}

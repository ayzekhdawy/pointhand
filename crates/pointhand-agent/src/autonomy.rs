// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Autonomy (Settings → Agent): Fluid (default) or Careful.
//!
//! Fluid runs R2 actions directly (as R1) except the few rules listed in
//! policy/autonomy.toml (money, permanent deletes outside the PointHand
//! folders, administrator rights). Careful asks for every R2 action. R3 is
//! refused in both. The safety net in Fluid is the live caption, the action
//! log and P5 takeover (touching the mouse or keyboard pauses, double Escape
//! stops).

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::devmode::DevSwitches;
use crate::policy::{Decision, Risk};

const RULES: &str = include_str!("../policy/autonomy.toml");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutonomyMode {
    /// Just do the task; only money, permanent deletes outside the
    /// workspace and administrator rights still ask.
    #[default]
    Fluid,
    /// Ask before every R2 action.
    Careful,
}

/// "Always ask" switches: R2 categories that keep their confirmation card
/// in Fluid. They can only add cards, never remove one; Careful already
/// asks for every R2 action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AlwaysAsk {
    /// Pressing Enter or a new line in a messaging app (sending).
    pub messages: bool,
    /// Shell commands PointHand cannot tell are safe, and typing in terminals.
    pub shell: bool,
    /// Deleting files (to the Recycle Bin or inside the workspace).
    pub delete: bool,
    /// Creating or changing files outside the workspace.
    pub outside_files: bool,
    /// Stopping a running program.
    pub stop_programs: bool,
    /// Reading private files (browser data, keys, mail stores).
    pub private_files: bool,
    /// Opening applications.
    pub open_apps: bool,
    /// Sensitive buttons and shortcuts (send, buy, sign in, delete keys).
    pub sensitive: bool,
}

impl AlwaysAsk {
    pub const NONE: Self = Self {
        messages: false,
        shell: false,
        delete: false,
        outside_files: false,
        stop_programs: false,
        private_files: false,
        open_apps: false,
        sensitive: false,
    };

    /// The category of an R2 rule, if it has one.
    pub fn category(rule: &str) -> Option<&'static str> {
        Some(match rule {
            "enter_in_messaging" | "newline_in_messaging" => "messages",
            "terminal_typing"
            | "shell_ask"
            | "shell_unknown"
            | "shell_write_outside"
            | "shell_project_outside" => "shell",
            "delete" | "shell_delete_scope" | "delete_permanent_scope" => "delete",
            "file_outside_scope" => "outside_files",
            "process_stop" => "stop_programs",
            "private_read" => "private_files",
            "launch_app" => "open_apps",
            "sensitive_target" | "sensitive_chord" => "sensitive",
            _ => return None,
        })
    }

    /// Whether this switch set keeps the card for the rule.
    pub fn covers(&self, rule: &str) -> bool {
        match Self::category(rule) {
            Some("messages") => self.messages,
            Some("shell") => self.shell,
            Some("delete") => self.delete,
            Some("outside_files") => self.outside_files,
            Some("stop_programs") => self.stop_programs,
            Some("private_files") => self.private_files,
            Some("open_apps") => self.open_apps,
            Some("sensitive") => self.sensitive,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Autonomy {
    pub mode: AutonomyMode,
    pub always_ask: AlwaysAsk,
}

impl Autonomy {
    pub const FLUID: Self = Self {
        mode: AutonomyMode::Fluid,
        always_ask: AlwaysAsk::NONE,
    };
    pub const CAREFUL: Self = Self {
        mode: AutonomyMode::Careful,
        always_ask: AlwaysAsk::NONE,
    };

    pub fn is_fluid(&self) -> bool {
        self.mode == AutonomyMode::Fluid
    }
}

#[derive(Deserialize)]
struct RulesFile {
    still_ask: Vec<StillAskText>,
}

#[derive(Deserialize)]
struct StillAskText {
    rule: String,
    #[serde(default)]
    unless: String,
}

struct StillAsk {
    rule: String,
    unless: Option<&'static str>,
}

pub struct AutonomyRules {
    still: Vec<StillAsk>,
}

impl AutonomyRules {
    pub fn from_toml(text: &str) -> Result<Self, String> {
        let f: RulesFile = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut still = Vec::new();
        for s in f.still_ask {
            if s.rule.is_empty() {
                return Err("still_ask needs a rule".into());
            }
            let unless = if s.unless.is_empty() {
                None
            } else {
                Some(
                    DevSwitches::NAMES
                        .iter()
                        .copied()
                        .find(|n| *n == s.unless)
                        .ok_or_else(|| format!("unknown switch {}", s.unless))?,
                )
            };
            still.push(StillAsk {
                rule: s.rule,
                unless,
            });
        }
        Ok(Self { still })
    }

    pub fn standard() -> &'static Self {
        static R: OnceLock<AutonomyRules> = OnceLock::new();
        R.get_or_init(|| Self::from_toml(RULES).expect("built-in autonomy rules parse"))
    }

    /// Whether the rule is one Fluid still asks about (ignoring switches).
    pub fn is_listed(&self, rule: &str) -> bool {
        self.still.iter().any(|s| s.rule == rule)
    }

    /// Whether Fluid still shows a card for this rule with these switches.
    pub fn still_asks(&self, rule: &str, dev: &DevSwitches) -> bool {
        self.still
            .iter()
            .any(|s| s.rule == rule && s.unless.is_none_or(|u| dev.get(u) != Some(true)))
    }

    /// The decision under the chosen autonomy.
    pub fn apply(&self, d: Decision, autonomy: &Autonomy, dev: &DevSwitches) -> Decision {
        if !autonomy.is_fluid()
            || d.risk != Risk::R2
            || self.still_asks(d.rule, dev)
            || autonomy.always_ask.covers(d.rule)
        {
            return d;
        }
        let reason = if self.is_listed(d.rule) {
            format!("Fluid (Developer mode): {}", d.reason)
        } else {
            format!("Fluid: {}", d.reason)
        };
        Decision {
            risk: Risk::R1,
            rule: d.rule,
            reason,
        }
    }
}

/// Whether a decision should win a tie when parts of a command are combined,
/// so a chain never hides an action Fluid still asks about.
pub fn outranks(a: &Decision, b: &Decision) -> bool {
    let rules = AutonomyRules::standard();
    a.risk > b.risk || (a.risk == b.risk && rules.is_listed(a.rule) && !rules.is_listed(b.rule))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(risk: Risk, rule: &'static str) -> Decision {
        Decision {
            risk,
            rule,
            reason: "x".into(),
        }
    }

    const STILL: [&str; 6] = [
        "payment_window",
        "payment_target",
        "sensitive_field",
        "shell_delete",
        "delete_permanent",
        "shell_refuse",
    ];
    const RUNS_IN_FLUID: [&str; 16] = [
        "sensitive_target",
        "enter_in_messaging",
        "newline_in_messaging",
        "sensitive_chord",
        "terminal_typing",
        "shell_ask",
        "shell_write_outside",
        "shell_project_outside",
        "shell_unknown",
        "shell_delete_scope",
        "delete",
        "delete_permanent_scope",
        "file_outside_scope",
        "process_stop",
        "private_read",
        "launch_app",
    ];
    const REFUSED: [&str; 7] = [
        "password_field",
        "password_manager",
        "secure_desktop",
        "elevated_window",
        "shell_write_system",
        "system_write",
        "private_write",
    ];

    #[test]
    fn built_in_rules_parse_and_default_is_fluid() {
        let r = AutonomyRules::standard();
        for s in STILL {
            assert!(r.is_listed(s), "{s}");
        }
        assert_eq!(Autonomy::default(), Autonomy::FLUID);
        assert!(
            AutonomyRules::from_toml("[[still_ask]]\nrule = \"x\"\nunless = \"nope\"").is_err()
        );
    }

    #[test]
    fn fluid_runs_r2_and_careful_asks_for_each_rule() {
        let r = AutonomyRules::standard();
        let off = DevSwitches::default();
        for rule in RUNS_IN_FLUID {
            let f = r.apply(dec(Risk::R2, rule), &Autonomy::FLUID, &off);
            assert_eq!(f.risk, Risk::R1, "{rule} in Fluid");
            assert!(f.reason.starts_with("Fluid"));
            assert_eq!(
                r.apply(dec(Risk::R2, rule), &Autonomy::CAREFUL, &off).risk,
                Risk::R2,
                "{rule} in Careful"
            );
        }
    }

    #[test]
    fn money_permanent_deletes_and_elevation_still_ask_in_both_modes() {
        let r = AutonomyRules::standard();
        let off = DevSwitches::default();
        for rule in STILL {
            for a in [Autonomy::FLUID, Autonomy::CAREFUL] {
                assert_eq!(
                    r.apply(dec(Risk::R2, rule), &a, &off).risk,
                    Risk::R2,
                    "{rule} {a:?}"
                );
            }
        }
    }

    #[test]
    fn refused_stays_refused_and_r0_r1_are_untouched() {
        let r = AutonomyRules::standard();
        let all = DevSwitches {
            allow_elevation: true,
            shell_deletes: true,
            package_installs: true,
            live_screen_default: true,
            no_countdown: true,
            relax_allow_list: true,
            fluid_payments: true,
            elevation_no_card: true,
        };
        for rule in REFUSED.iter().chain(STILL.iter()) {
            assert_eq!(
                r.apply(dec(Risk::R3, rule), &Autonomy::FLUID, &all).risk,
                Risk::R3,
                "{rule}"
            );
        }
        assert_eq!(
            r.apply(dec(Risk::R1, "input"), &Autonomy::FLUID, &all).risk,
            Risk::R1
        );
        assert_eq!(
            r.apply(dec(Risk::R0, "read"), &Autonomy::CAREFUL, &all)
                .risk,
            Risk::R0
        );
    }

    #[test]
    fn developer_switches_lift_each_still_ask_rule_in_fluid_only() {
        let r = AutonomyRules::standard();
        type Set = fn(&mut DevSwitches);
        let cases: [(&str, Set); 6] = [
            ("payment_window", |d| d.fluid_payments = true),
            ("payment_target", |d| d.fluid_payments = true),
            ("sensitive_field", |d| d.fluid_payments = true),
            ("shell_delete", |d| d.shell_deletes = true),
            ("delete_permanent", |d| d.shell_deletes = true),
            ("shell_refuse", |d| d.elevation_no_card = true),
        ];
        for (rule, set) in cases {
            let mut dev = DevSwitches::default();
            set(&mut dev);
            let f = r.apply(dec(Risk::R2, rule), &Autonomy::FLUID, &dev);
            assert_eq!(f.risk, Risk::R1, "{rule}");
            assert!(f.reason.contains("Developer mode"));
            assert_eq!(
                r.apply(dec(Risk::R2, rule), &Autonomy::CAREFUL, &dev).risk,
                Risk::R2,
                "{rule} Careful"
            );
            // A different switch does not lift it.
            let other = DevSwitches {
                no_countdown: true,
                ..Default::default()
            };
            assert_eq!(
                r.apply(dec(Risk::R2, rule), &Autonomy::FLUID, &other).risk,
                Risk::R2
            );
        }
    }

    #[test]
    fn ties_prefer_rules_fluid_still_asks_about() {
        assert!(outranks(
            &dec(Risk::R2, "shell_delete"),
            &dec(Risk::R2, "shell_ask")
        ));
        assert!(!outranks(
            &dec(Risk::R2, "shell_ask"),
            &dec(Risk::R2, "shell_delete")
        ));
        assert!(outranks(
            &dec(Risk::R3, "shell_refuse"),
            &dec(Risk::R2, "shell_delete")
        ));
        assert!(!outranks(
            &dec(Risk::R2, "shell_ask"),
            &dec(Risk::R2, "shell_unknown")
        ));
    }

    #[test]
    fn always_ask_keeps_the_card_for_its_category_in_fluid() {
        let r = AutonomyRules::standard();
        let off = DevSwitches::default();
        let mut a = Autonomy::FLUID;
        a.always_ask.messages = true;
        for rule in ["enter_in_messaging", "newline_in_messaging"] {
            assert_eq!(
                r.apply(dec(Risk::R2, rule), &a, &off).risk,
                Risk::R2,
                "{rule}"
            );
        }
        // Other categories still run directly.
        assert_eq!(
            r.apply(dec(Risk::R2, "launch_app"), &a, &off).risk,
            Risk::R1
        );
        // Switches never lift a card or a refusal.
        assert_eq!(
            r.apply(dec(Risk::R3, "password_field"), &a, &off).risk,
            Risk::R3
        );
        assert_eq!(
            r.apply(dec(Risk::R2, "payment_window"), &Autonomy::FLUID, &off)
                .risk,
            Risk::R2
        );
    }

    #[test]
    fn every_fluid_rule_has_an_always_ask_category() {
        for rule in RUNS_IN_FLUID {
            assert!(AlwaysAsk::category(rule).is_some(), "{rule}");
            let all = AlwaysAsk {
                messages: true,
                shell: true,
                delete: true,
                outside_files: true,
                stop_programs: true,
                private_files: true,
                open_apps: true,
                sensitive: true,
            };
            let a = Autonomy {
                mode: AutonomyMode::Fluid,
                always_ask: all,
            };
            assert_eq!(
                AutonomyRules::standard()
                    .apply(dec(Risk::R2, rule), &a, &DevSwitches::default())
                    .risk,
                Risk::R2,
                "{rule}"
            );
        }
    }

    #[test]
    fn stored_autonomy_without_switches_still_parses() {
        let a: Autonomy = serde_json::from_str(r#"{"mode":"careful"}"#).unwrap();
        assert_eq!(a, Autonomy::CAREFUL);
        let a: Autonomy =
            serde_json::from_str(r#"{"mode":"fluid","always_ask":{"shell":true}}"#).unwrap();
        assert!(a.always_ask.shell && !a.always_ask.delete);
    }
}

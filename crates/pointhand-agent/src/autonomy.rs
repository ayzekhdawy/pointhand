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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Autonomy {
    pub mode: AutonomyMode,
}

impl Autonomy {
    pub const FLUID: Self = Self {
        mode: AutonomyMode::Fluid,
    };
    pub const CAREFUL: Self = Self {
        mode: AutonomyMode::Careful,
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
        if !autonomy.is_fluid() || d.risk != Risk::R2 || self.still_asks(d.rule, dev) {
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
}

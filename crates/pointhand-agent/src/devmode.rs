// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Developer mode: opt-in switches that relax the policy one step each.
//!
//! Everything is off by default. A switch only counts while the master
//! switch is on (DevMode::effective). The relaxations themselves live in
//! policy/dev-overlay.toml; this module loads it, applies it to a decision
//! and reports every relaxation to an observer (the app's command log).

use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::policy::{Decision, Risk};

const OVERLAY: &str = include_str!("../policy/dev-overlay.toml");

/// The individual switches. Field names are the switch names used in
/// dev-overlay.toml and in the saved settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DevSwitches {
    /// RunAs / runas / gsudo / sudo: refused (R3) becomes ask first (R2).
    pub allow_elevation: bool,
    /// Shell deletes outside Windows and private data run without asking.
    pub shell_deletes: bool,
    /// pip / npm installs run without asking.
    pub package_installs: bool,
    /// The live screen is on unless you turned it off yourself.
    pub live_screen_default: bool,
    /// The confirmation card's Allow button works at once (no 3 s countdown).
    pub no_countdown: bool,
    /// Apps outside your allowed apps ask first instead of being refused.
    pub relax_allow_list: bool,
    /// Fluid: payments and banking run without a confirmation card.
    pub fluid_payments: bool,
    /// Fluid: administrator rights (once allowed) run without PointHand's
    /// card; the Windows UAC prompt is still yours.
    pub elevation_no_card: bool,
}

impl DevSwitches {
    pub const NAMES: [&'static str; 8] = [
        "allow_elevation",
        "shell_deletes",
        "package_installs",
        "live_screen_default",
        "no_countdown",
        "relax_allow_list",
        "fluid_payments",
        "elevation_no_card",
    ];

    pub fn get(&self, name: &str) -> Option<bool> {
        Some(match name {
            "allow_elevation" => self.allow_elevation,
            "shell_deletes" => self.shell_deletes,
            "package_installs" => self.package_installs,
            "live_screen_default" => self.live_screen_default,
            "no_countdown" => self.no_countdown,
            "relax_allow_list" => self.relax_allow_list,
            "fluid_payments" => self.fluid_payments,
            "elevation_no_card" => self.elevation_no_card,
            _ => return None,
        })
    }

    pub fn any(&self) -> bool {
        Self::NAMES.iter().any(|n| self.get(n) == Some(true))
    }

    pub fn names_on(&self) -> Vec<&'static str> {
        Self::NAMES
            .iter()
            .copied()
            .filter(|n| self.get(n) == Some(true))
            .collect()
    }
}

/// The saved Developer mode settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DevMode {
    pub enabled: bool,
    pub switches: DevSwitches,
}

impl DevMode {
    /// The switches that apply: none while the master switch is off.
    pub fn effective(&self) -> DevSwitches {
        if self.enabled {
            self.switches
        } else {
            DevSwitches::default()
        }
    }

    /// Whether anything is relaxed right now (the minibar badge).
    pub fn active(&self) -> bool {
        self.effective().any()
    }

    /// A new setting from the Settings window: turning the master switch off
    /// restores every default at once.
    pub fn normalized(self) -> Self {
        if self.enabled {
            self
        } else {
            Self::default()
        }
    }
}

/// One relaxation, for the command log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relaxation {
    pub switch: &'static str,
    pub rule: &'static str,
    pub from: Risk,
    pub to: Risk,
    /// What was relaxed (a masked command or an app name).
    pub subject: String,
}

static OBSERVER: OnceLock<fn(&Relaxation)> = OnceLock::new();

/// Registers the function told about every relaxation (once per process).
pub fn set_observer(f: fn(&Relaxation)) {
    let _ = OBSERVER.set(f);
}

#[derive(Deserialize)]
struct OverlayFile {
    relax: Vec<RelaxText>,
}

#[derive(Deserialize)]
struct RelaxText {
    switch: String,
    rule: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    when: String,
    to: String,
}

struct Relax {
    switch: &'static str,
    rule: String,
    id: String,
    when: Option<Regex>,
    to: Risk,
}

pub struct Overlay {
    relax: Vec<Relax>,
}

fn risk_named(s: &str) -> Option<Risk> {
    match s {
        "R1" => Some(Risk::R1),
        "R2" => Some(Risk::R2),
        _ => None,
    }
}

/// The class one step below, if a relaxation to it is allowed at all.
fn one_step_below(r: Risk) -> Option<Risk> {
    match r {
        Risk::R3 => Some(Risk::R2),
        Risk::R2 => Some(Risk::R1),
        _ => None,
    }
}

fn label(switch: &str) -> &'static str {
    match switch {
        "allow_elevation" => "administrator rights ask first",
        "shell_deletes" => "deletes without asking",
        "package_installs" => "installs without asking",
        "relax_allow_list" => "apps outside the allow-list ask first",
        _ => "relaxed",
    }
}

impl Overlay {
    pub fn from_toml(text: &str) -> Result<Self, String> {
        let f: OverlayFile = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut relax = Vec::new();
        for r in f.relax {
            let switch = DevSwitches::NAMES
                .iter()
                .copied()
                .find(|n| *n == r.switch)
                .ok_or_else(|| format!("unknown switch {}", r.switch))?;
            let to = risk_named(&r.to).ok_or_else(|| format!("{}: to must be R1 or R2", r.rule))?;
            if r.rule.is_empty() {
                return Err(format!("{switch}: rule is required"));
            }
            let when = if r.when.is_empty() {
                None
            } else {
                Some(Regex::new(&format!("(?i){}", r.when)).map_err(|e| e.to_string())?)
            };
            relax.push(Relax {
                switch,
                rule: r.rule,
                id: r.id,
                when,
                to,
            });
        }
        Ok(Self { relax })
    }

    pub fn standard() -> &'static Self {
        static O: OnceLock<Overlay> = OnceLock::new();
        O.get_or_init(|| Self::from_toml(OVERLAY).expect("built-in Developer mode overlay parses"))
    }

    /// The decision, relaxed one step when an entry for an active switch
    /// matches. id is the matched shell rule's id ("" when none); text is
    /// the simple command or app name the decision is about.
    pub fn apply(&self, dev: &DevSwitches, d: Decision, id: &str, text: &str) -> Decision {
        if !dev.any() {
            return d;
        }
        let Some(r) = self.relax.iter().find(|r| {
            dev.get(r.switch) == Some(true)
                && r.rule == d.rule
                && (r.id.is_empty() || r.id == id)
                && r.when.as_ref().is_none_or(|w| w.is_match(text))
                && one_step_below(d.risk) == Some(r.to)
        }) else {
            return d;
        };
        let relaxed = Decision {
            risk: r.to,
            rule: d.rule,
            reason: format!("Developer mode ({}): {}", label(r.switch), d.reason),
        };
        if let Some(f) = OBSERVER.get() {
            f(&Relaxation {
                switch: r.switch,
                rule: d.rule,
                from: d.risk,
                to: r.to,
                subject: crate::shell::mask_command(text),
            });
        }
        relaxed
    }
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

    #[test]
    fn built_in_overlay_parses_and_only_names_known_switches() {
        let o = Overlay::standard();
        assert!(!o.relax.is_empty());
        for r in &o.relax {
            assert!(DevSwitches::NAMES.contains(&r.switch));
        }
        assert!(
            Overlay::from_toml("[[relax]]\nswitch = \"nope\"\nrule = \"x\"\nto = \"R1\"").is_err()
        );
        assert!(Overlay::from_toml(
            "[[relax]]\nswitch = \"shell_deletes\"\nrule = \"x\"\nto = \"R0\""
        )
        .is_err());
    }

    #[test]
    fn master_off_means_nothing_applies_and_normalizing_resets() {
        let mut m = DevMode::default();
        m.switches.shell_deletes = true;
        assert_eq!(m.effective(), DevSwitches::default());
        assert!(!m.active());
        assert_eq!(m.normalized(), DevMode::default());
        m.enabled = true;
        assert!(m.active());
        assert_eq!(m.normalized(), m);
        assert_eq!(m.effective().names_on(), vec!["shell_deletes"]);
    }

    #[test]
    fn relaxes_one_step_only_for_the_matching_switch() {
        let o = Overlay::standard();
        let on = DevSwitches {
            shell_deletes: true,
            ..Default::default()
        };
        let d = o.apply(&on, dec(Risk::R2, "shell_delete"), "", "remove-item a");
        assert_eq!(d.risk, Risk::R1);
        assert!(d.reason.starts_with("Developer mode"));
        // Wrong class (already R3 for some other reason): never two steps.
        assert_eq!(
            o.apply(&on, dec(Risk::R3, "shell_delete"), "", "x").risk,
            Risk::R3
        );
        // Another switch does not relax it.
        let other = DevSwitches {
            package_installs: true,
            ..Default::default()
        };
        assert_eq!(
            o.apply(&other, dec(Risk::R2, "shell_delete"), "", "x").risk,
            Risk::R2
        );
        // Unlisted rules are never relaxed.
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
        for rule in [
            "shell_write_system",
            "shell_write_private",
            "password_field",
            "elevated_window",
            "secure_desktop",
            "shell_deny_list",
        ] {
            assert_eq!(
                o.apply(&all, dec(Risk::R3, rule), "", "x").risk,
                Risk::R3,
                "{rule}"
            );
        }
        assert_eq!(
            o.apply(&all, dec(Risk::R3, "shell_refuse"), "defender", "x")
                .risk,
            Risk::R3
        );
    }

    #[test]
    fn the_when_pattern_limits_project_installs() {
        let o = Overlay::standard();
        let on = DevSwitches {
            package_installs: true,
            ..Default::default()
        };
        let d = |t: &str| {
            o.apply(&on, dec(Risk::R2, "shell_project_outside"), "", t)
                .risk
        };
        assert_eq!(d("npm install"), Risk::R1);
        assert_eq!(d("pnpm add lodash"), Risk::R1);
        assert_eq!(d("npm run build"), Risk::R2);
        assert_eq!(d("cargo build"), Risk::R2);
    }

    #[test]
    fn settings_json_round_trips_with_missing_fields_off() {
        let m: DevMode =
            serde_json::from_str("{\"enabled\":true,\"switches\":{\"no_countdown\":true}}")
                .unwrap();
        assert!(m.enabled && m.switches.no_countdown && !m.switches.allow_elevation);
        let back: DevMode = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(back, m);
        assert_eq!(
            serde_json::from_str::<DevMode>("{}").unwrap(),
            DevMode::default()
        );
    }
}

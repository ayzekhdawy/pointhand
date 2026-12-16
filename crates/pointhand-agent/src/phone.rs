// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Risk policy for phone actions.
//!
//! A phone action is judged like the same action on the desktop: the app in
//! front plays the window, the element under the finger plays the element,
//! and the desktop word lists, Fluid/Careful and Developer mode apply. Only
//! the Android package lists live in `policy/phone-rules.toml`.
//!
//! - **R0** phone_list_devices, phone_screenshot, phone_get_elements, phone_list_apps.
//! - **R1** taps, swipes, keys and typing.
//! - **R2** a tap on a send/delete/pay/share… element, Enter or a line break in a
//!   messaging app, typing into a terminal or a card/code field, opening an app,
//!   any input in a banking or payment app, a phone task whose goal names one of
//!   those actions.
//! - **R3** the lock screen, password fields, password managers, permission
//!   and install prompts, apps the user turned off.

use serde::Deserialize;
use serde_json::Value;

use pointhand_phone::phone::Foreground;
use pointhand_phone::ui::Target;

use crate::autonomy::{Autonomy, AutonomyRules};
use crate::devmode::DevSwitches;
use crate::policy::{fold, Decision, Policy, Risk};

pub const DEFAULT_PHONE_RULES: &str = include_str!("../policy/phone-rules.toml");

/// Phone tools that only read.
pub const READ_TOOLS: &[&str] = &[
    "phone_list_devices",
    "phone_screenshot",
    "phone_get_elements",
    "phone_list_apps",
];

/// Every phone tool the policy knows.
pub const PHONE_TOOLS: &[&str] = &[
    "phone_list_devices",
    "phone_screenshot",
    "phone_get_elements",
    "phone_list_apps",
    "phone_tap",
    "phone_long_press",
    "phone_swipe",
    "phone_type",
    "phone_key",
    "phone_launch_app",
    "phone_task",
];

pub fn is_phone_tool(tool: &str) -> bool {
    PHONE_TOOLS.contains(&tool)
}

#[derive(Deserialize)]
struct File {
    apps: Apps,
    targets: Targets,
}
#[derive(Deserialize)]
struct Apps {
    messaging: Vec<String>,
    terminals: Vec<String>,
    password_managers: Vec<String>,
    secure: Vec<String>,
    banking: Vec<String>,
    banking_name_parts: Vec<String>,
}
#[derive(Deserialize)]
struct Targets {
    permanent_delete_words: Vec<String>,
}

/// What the phone looks like when the action would run.
#[derive(Clone, Debug, Default)]
pub struct PhoneContext {
    /// The app in front and the lock screen; None when it could not be read.
    pub foreground: Option<Foreground>,
    /// The element under the finger (tap) or the focused field (typing).
    pub target: Option<Target>,
    /// Packages the user turned off for PointHand (Settings → Phones).
    pub blocked_packages: Vec<String>,
    pub dev: DevSwitches,
    /// Fluid or Careful; None means Careful.
    pub autonomy: Option<Autonomy>,
}

pub struct PhonePolicy {
    desktop: Policy,
    messaging: Vec<String>,
    terminals: Vec<String>,
    password_managers: Vec<String>,
    secure: Vec<String>,
    banking: Vec<String>,
    banking_parts: Vec<String>,
    permanent: Vec<String>,
}

fn lower(v: Vec<String>) -> Vec<String> {
    v.into_iter().map(|s| s.to_ascii_lowercase()).collect()
}

fn in_list(list: &[String], package: &str) -> bool {
    let p = package.to_ascii_lowercase();
    list.iter()
        .any(|e| p == *e || (p.starts_with(e.as_str()) && p[e.len()..].starts_with('.')))
}

fn d(risk: Risk, rule: &'static str, reason: impl Into<String>) -> Decision {
    Decision {
        risk,
        rule,
        reason: reason.into(),
    }
}

impl PhonePolicy {
    pub fn from_toml(text: &str, desktop: Policy) -> Result<Self, String> {
        let f: File = toml::from_str(text).map_err(|e| e.to_string())?;
        Ok(Self {
            desktop,
            messaging: lower(f.apps.messaging),
            terminals: lower(f.apps.terminals),
            password_managers: lower(f.apps.password_managers),
            secure: lower(f.apps.secure),
            banking: lower(f.apps.banking),
            banking_parts: lower(f.apps.banking_name_parts),
            permanent: f
                .targets
                .permanent_delete_words
                .iter()
                .map(|w| fold(w))
                .collect(),
        })
    }

    pub fn standard() -> Self {
        Self::from_toml(DEFAULT_PHONE_RULES, Policy::standard())
            .expect("built-in phone rules parse")
    }

    pub fn is_banking(&self, package: &str) -> bool {
        in_list(&self.banking, package)
            || package
                .to_ascii_lowercase()
                .split(['.', '_'])
                .any(|part| self.banking_parts.iter().any(|b| part.contains(b.as_str())))
    }

    pub fn is_messaging(&self, package: &str) -> bool {
        in_list(&self.messaging, package)
    }

    pub fn is_off_limits(&self, package: &str) -> bool {
        in_list(&self.password_managers, package) || in_list(&self.secure, package)
    }

    fn permanent_word(&self, text: &str) -> Option<String> {
        let t = fold(text);
        self.permanent
            .iter()
            .find(|w| t.contains(w.as_str()))
            .cloned()
    }

    /// The decision for a phone tool call, after Fluid/Careful.
    pub fn classify(&self, tool: &str, args: &Value, ctx: &PhoneContext) -> Decision {
        let base = self.classify_base(tool, args, ctx);
        match &ctx.autonomy {
            Some(a) => AutonomyRules::standard().apply(base, a, &ctx.dev),
            None => base,
        }
    }

    /// A sensitive word in text: money, permanent delete, or another R2 word.
    fn words(&self, text: &str, subject: &str) -> Option<Decision> {
        if let Some(w) = self.permanent_word(text) {
            return Some(d(
                Risk::R2,
                "delete_permanent",
                format!("{subject} can delete for good ({w})"),
            ));
        }
        let word = self.desktop.sensitive_word(text)?;
        let money = self.desktop.is_money_word(&word);
        Some(d(
            Risk::R2,
            if money {
                "payment_target"
            } else {
                "sensitive_target"
            },
            format!("{subject} can {word}"),
        ))
    }

    fn classify_base(&self, tool: &str, args: &Value, ctx: &PhoneContext) -> Decision {
        if READ_TOOLS.contains(&tool) {
            return d(Risk::R0, "read", "Reads the phone's screen or apps");
        }
        if !is_phone_tool(tool) {
            return d(
                Risk::R3,
                "unknown_tool",
                format!("{tool} is not a phone tool"),
            );
        }
        let text = args.get("text").and_then(Value::as_str).unwrap_or("");
        let key = args.get("key").and_then(Value::as_str).unwrap_or("");
        let fg = ctx.foreground.clone().unwrap_or_default();
        let wake_key = tool == "phone_key"
            && matches!(
                fold(key).as_str(),
                "wakeup" | "sleep" | "volume_up" | "volume_down" | "mute"
            );

        // R3: places PointHand never acts in.
        if fg.keyguard && !wake_key && tool != "phone_launch_app" && tool != "phone_task" {
            return d(
                Risk::R3,
                "phone_lock_screen",
                "PointHand never unlocks the phone: unlock it yourself first",
            );
        }
        if fg.keyguard && (tool == "phone_launch_app" || tool == "phone_task") {
            return d(
                Risk::R3,
                "phone_lock_screen",
                "The phone is locked: unlock it yourself first",
            );
        }
        let launch = args.get("package").and_then(Value::as_str).unwrap_or("");
        for (pkg, what) in [(fg.package.as_str(), "This app"), (launch, "That app")] {
            if pkg.is_empty() {
                continue;
            }
            if in_list(&self.password_managers, pkg) {
                return d(
                    Risk::R3,
                    "password_manager",
                    "Password managers and authenticators are off limits",
                );
            }
            if in_list(&self.secure, pkg) && !wake_key {
                return d(
                    Risk::R3,
                    "secure_desktop",
                    "Permission and install prompts are yours to answer",
                );
            }
            if ctx
                .blocked_packages
                .iter()
                .any(|b| b.eq_ignore_ascii_case(pkg))
            {
                return d(
                    Risk::R3,
                    "blocked_app",
                    format!("{what} ({pkg}) is turned off for PointHand"),
                );
            }
        }
        if let Some(t) = &ctx.target {
            if t.password && matches!(tool, "phone_tap" | "phone_long_press" | "phone_type") {
                return d(
                    Risk::R3,
                    "password_field",
                    "PointHand never touches password fields",
                );
            }
        }

        // R2: needs your confirmation (Fluid may run it with a caption).
        if tool == "phone_task" {
            let goal = args.get("goal").and_then(Value::as_str).unwrap_or("");
            let steps = args.get("steps").and_then(Value::as_str).unwrap_or("");
            let all = format!("{goal}\n{steps}");
            if let Some(dec) = self.words(&all, "This phone task") {
                return dec;
            }
            if !fg.package.is_empty() && self.is_banking(&fg.package) {
                return d(
                    Risk::R2,
                    "payment_window",
                    "A banking or payment app is open on the phone",
                );
            }
            return d(
                Risk::R1,
                "phone_task",
                "A phone task (each step is judged by its own rules)",
            );
        }
        if tool == "phone_launch_app" {
            if self.is_banking(launch) {
                return d(
                    Risk::R2,
                    "payment_window",
                    format!("Open {launch}, a banking or payment app"),
                );
            }
            return d(
                Risk::R2,
                "launch_app",
                format!("Open {launch} on the phone"),
            );
        }
        if !fg.package.is_empty() && self.is_banking(&fg.package) && !wake_key {
            return d(
                Risk::R2,
                "payment_window",
                format!("This looks like a banking or payment app ({})", fg.package),
            );
        }
        if tool == "phone_key" && fold(key) == "enter" {
            if self.is_messaging(&fg.package) {
                return d(
                    Risk::R2,
                    "enter_in_messaging",
                    "Enter can send this message",
                );
            }
            if in_list(&self.terminals, &fg.package) {
                return d(Risk::R2, "enter_in_terminal", "Enter runs the command");
            }
        }
        if tool == "phone_type" {
            if in_list(&self.terminals, &fg.package) {
                return d(
                    Risk::R2,
                    "terminal_typing",
                    "Typing into a terminal can run commands",
                );
            }
            if self.is_messaging(&fg.package) && (text.contains('\n') || text.contains('\r')) {
                return d(
                    Risk::R2,
                    "newline_in_messaging",
                    "A line break can send this message",
                );
            }
            if let Some(t) = &ctx.target {
                let field = format!("{} {}", t.name, t.resource_id);
                if self.desktop.is_sensitive_field(&field) {
                    return d(
                        Risk::R2,
                        "sensitive_field",
                        format!("\"{}\" looks like a card, code or account field", t.name),
                    );
                }
            }
        }
        if matches!(tool, "phone_tap" | "phone_long_press") {
            if let Some(t) = &ctx.target {
                let label = if t.name.is_empty() {
                    t.resource_id.clone()
                } else {
                    t.name.clone()
                };
                let subject = format!("\"{label}\"");
                if let Some(dec) = self.words(&label, &subject) {
                    return dec;
                }
                let id = t
                    .resource_id
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .replace('_', " ");
                if let Some(dec) = self.words(&id, &subject) {
                    return dec;
                }
            }
        }
        d(Risk::R1, "input", "Reversible input on the phone")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ctx(package: &str, name: &str) -> PhoneContext {
        PhoneContext {
            foreground: Some(Foreground {
                package: package.into(),
                ..Default::default()
            }),
            target: (!name.is_empty()).then(|| Target {
                role: "Button".into(),
                name: name.into(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }
    fn fluid(mut c: PhoneContext) -> PhoneContext {
        c.autonomy = Some(Autonomy::FLUID);
        c
    }
    fn careful(mut c: PhoneContext) -> PhoneContext {
        c.autonomy = Some(Autonomy::CAREFUL);
        c
    }
    fn rule(tool: &str, args: Value, c: &PhoneContext) -> (&'static str, Risk) {
        let dec = PhonePolicy::standard().classify(tool, &args, c);
        (dec.rule, dec.risk)
    }
    fn tap() -> Value {
        json!({"x": 10, "y": 10})
    }

    #[test]
    fn reads_and_plain_input() {
        let c = ctx("com.android.settings", "Wi-Fi");
        assert_eq!(rule("phone_screenshot", json!({}), &c), ("read", Risk::R0));
        assert_eq!(
            rule("phone_list_devices", json!({}), &c),
            ("read", Risk::R0)
        );
        assert_eq!(rule("phone_tap", tap(), &c), ("input", Risk::R1));
        assert_eq!(
            rule("phone_swipe", json!({"direction": "up"}), &c),
            ("input", Risk::R1)
        );
        assert_eq!(
            rule("phone_type", json!({"text": "wifi"}), &c),
            ("input", Risk::R1)
        );
        assert_eq!(
            rule("phone_key", json!({"key": "back"}), &c),
            ("input", Risk::R1)
        );
    }

    #[test]
    fn send_button_asks_in_careful_and_captions_in_fluid() {
        let c = ctx("com.whatsapp", "Gönder");
        assert_eq!(rule("phone_tap", tap(), &c), ("sensitive_target", Risk::R2));
        assert_eq!(
            rule("phone_tap", tap(), &careful(c.clone())),
            ("sensitive_target", Risk::R2)
        );
        assert_eq!(
            rule("phone_tap", tap(), &fluid(c)),
            ("sensitive_target", Risk::R1)
        );
        let send = ctx("com.google.android.apps.messaging", "Send SMS");
        assert_eq!(
            rule("phone_tap", tap(), &send),
            ("sensitive_target", Risk::R2)
        );
    }

    #[test]
    fn resource_id_counts_when_the_icon_has_no_label() {
        let mut c = ctx("com.whatsapp", "");
        c.target = Some(Target {
            role: "ImageButton".into(),
            resource_id: "com.whatsapp:id/send".into(),
            ..Default::default()
        });
        assert_eq!(rule("phone_tap", tap(), &c), ("sensitive_target", Risk::R2));
    }

    #[test]
    fn money_still_asks_in_fluid_unless_developer_switch() {
        let c = fluid(ctx("com.trendyol.android", "Siparişi Onayla"));
        assert_eq!(rule("phone_tap", tap(), &c), ("payment_target", Risk::R2));
        let pay = fluid(ctx("com.amazon.mShop.android.shopping", "Buy now"));
        assert_eq!(rule("phone_tap", tap(), &pay), ("payment_target", Risk::R2));
        let mut dev = pay.clone();
        dev.dev.fluid_payments = true;
        assert_eq!(rule("phone_tap", tap(), &dev), ("payment_target", Risk::R1));
    }

    #[test]
    fn banking_apps_ask_for_any_input_and_to_open() {
        let c = fluid(ctx("com.garanti.cepsubesi", "Hesaplarım"));
        assert_eq!(rule("phone_tap", tap(), &c), ("payment_window", Risk::R2));
        assert_eq!(
            rule("phone_swipe", json!({}), &c),
            ("payment_window", Risk::R2)
        );
        let home = fluid(ctx("com.android.launcher3", ""));
        assert_eq!(
            rule(
                "phone_launch_app",
                json!({"package": "com.akbank.android.apps.akbank_direkt"}),
                &home
            ),
            ("payment_window", Risk::R2)
        );
        assert_eq!(
            rule(
                "phone_launch_app",
                json!({"package": "tr.com.somebank.mobile"}),
                &home
            ),
            ("payment_window", Risk::R2),
            "a package name with 'bank' in it counts"
        );
        assert_eq!(
            rule(
                "phone_launch_app",
                json!({"package": "com.android.settings"}),
                &home
            ),
            ("launch_app", Risk::R1),
            "opening an ordinary app runs with a caption in Fluid"
        );
        assert_eq!(
            rule(
                "phone_launch_app",
                json!({"package": "com.android.settings"}),
                &careful(ctx("com.android.launcher3", ""))
            ),
            ("launch_app", Risk::R2)
        );
    }

    #[test]
    fn permanent_deletes_still_ask_in_fluid() {
        let c = fluid(ctx("com.google.android.apps.photos", "Delete permanently"));
        assert_eq!(rule("phone_tap", tap(), &c), ("delete_permanent", Risk::R2));
        let tr = fluid(ctx(
            "com.android.settings",
            "Tüm verileri sil (fabrika ayarlarına sıfırla)",
        ));
        assert_eq!(
            rule("phone_tap", tap(), &tr),
            ("delete_permanent", Risk::R2)
        );
        let soft = fluid(ctx("com.google.android.apps.photos", "Çöp kutusuna taşı"));
        assert_eq!(rule("phone_tap", tap(), &soft), ("input", Risk::R1));
        let del = fluid(ctx("com.google.android.apps.photos", "Sil"));
        assert_eq!(
            rule("phone_tap", tap(), &del),
            ("sensitive_target", Risk::R1)
        );
        assert_eq!(
            rule("phone_tap", tap(), &careful(ctx("x.y", "Sil"))),
            ("sensitive_target", Risk::R2)
        );
    }

    #[test]
    fn messaging_enter_and_line_breaks() {
        let c = ctx("com.whatsapp", "");
        assert_eq!(
            rule("phone_key", json!({"key": "enter"}), &c),
            ("enter_in_messaging", Risk::R2)
        );
        assert_eq!(
            rule("phone_type", json!({"text": "selam\n"}), &c),
            ("newline_in_messaging", Risk::R2)
        );
        assert_eq!(
            rule("phone_type", json!({"text": "selam"}), &c),
            ("input", Risk::R1)
        );
        assert_eq!(
            rule("phone_type", json!({"text": "ls"}), &ctx("com.termux", "")),
            ("terminal_typing", Risk::R2)
        );
    }

    #[test]
    fn card_and_code_fields() {
        let mut c = ctx("com.trendyol.android", "");
        c.target = Some(Target {
            role: "EditText".into(),
            name: "Kart numarası".into(),
            editable: true,
            ..Default::default()
        });
        assert_eq!(
            rule("phone_type", json!({"text": "4111"}), &fluid(c)),
            ("sensitive_field", Risk::R2)
        );
    }

    #[test]
    fn refused_places() {
        let mut locked = ctx("com.android.systemui", "");
        locked.foreground.as_mut().unwrap().keyguard = true;
        assert_eq!(
            rule("phone_tap", tap(), &locked),
            ("phone_lock_screen", Risk::R3)
        );
        assert_eq!(
            rule("phone_type", json!({"text": "1234"}), &locked),
            ("phone_lock_screen", Risk::R3)
        );
        assert_eq!(
            rule("phone_key", json!({"key": "wakeup"}), &locked).1,
            Risk::R1
        );
        assert_eq!(
            rule("phone_task", json!({"goal": "open settings"}), &locked).1,
            Risk::R3
        );
        let mut pw = ctx("com.whatsapp", "PIN");
        pw.target.as_mut().unwrap().password = true;
        assert_eq!(
            rule("phone_type", json!({"text": "x"}), &fluid(pw)),
            ("password_field", Risk::R3)
        );
        assert_eq!(
            rule("phone_tap", tap(), &ctx("com.x8bit.bitwarden", "")),
            ("password_manager", Risk::R3)
        );
        assert_eq!(
            rule(
                "phone_launch_app",
                json!({"package": "com.agilebits.onepassword"}),
                &ctx("", "")
            ),
            ("password_manager", Risk::R3)
        );
        assert_eq!(
            rule(
                "phone_tap",
                tap(),
                &ctx("com.google.android.permissioncontroller", "Allow")
            ),
            ("secure_desktop", Risk::R3)
        );
        let mut blocked = ctx("com.instagram.android", "");
        blocked.blocked_packages = vec!["com.instagram.android".into()];
        assert_eq!(
            rule("phone_tap", tap(), &fluid(blocked)),
            ("blocked_app", Risk::R3)
        );
    }

    #[test]
    fn developer_switches_never_lift_refusals() {
        let mut c = ctx("com.x8bit.bitwarden", "");
        c.dev = DevSwitches {
            allow_elevation: true,
            shell_deletes: true,
            package_installs: true,
            live_screen_default: true,
            no_countdown: true,
            relax_allow_list: true,
            fluid_payments: true,
            elevation_no_card: true,
        };
        c.autonomy = Some(Autonomy::FLUID);
        assert_eq!(rule("phone_tap", tap(), &c).1, Risk::R3);
    }

    #[test]
    fn phone_tasks_by_goal() {
        let c = fluid(ctx("com.android.launcher3", ""));
        assert_eq!(
            rule("phone_task", json!({"goal": "Turn on Wi-Fi"}), &c),
            ("phone_task", Risk::R1)
        );
        assert_eq!(
            rule(
                "phone_task",
                json!({"goal": "Send 'geliyorum' to Ayşe on WhatsApp"}),
                &careful(c.clone())
            ),
            ("sensitive_target", Risk::R2)
        );
        assert_eq!(
            rule("phone_task", json!({"goal": "Ayşe'ye mesaj gönder"}), &c),
            ("sensitive_target", Risk::R1),
            "sending runs with a caption in Fluid, like the desktop"
        );
        assert_eq!(
            rule("phone_task", json!({"goal": "Buy AirPods on Trendyol"}), &c),
            ("payment_target", Risk::R2)
        );
        assert_eq!(
            rule(
                "phone_task",
                json!({"goal": "Galeriyi kalıcı olarak temizle"}),
                &c
            ),
            ("delete_permanent", Risk::R2)
        );
    }

    #[test]
    fn package_lists_match_whole_segments() {
        let p = PhonePolicy::standard();
        assert!(p.is_messaging("com.whatsapp"));
        assert!(!p.is_messaging("com.whatsappx"));
        assert!(p.is_banking("com.google.android.apps.walletnfcrel"));
        assert!(!p.is_banking("com.android.settings"));
        assert!(p.is_off_limits("com.android.permissioncontroller"));
    }

    #[test]
    fn standard_rules_parse() {
        let _ = PhonePolicy::standard();
    }
}

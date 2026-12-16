// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Runs phone tools: picks the phone, reads what the action lands on, asks
//! the phone policy, asks the user when the policy says so, then acts.
//!
//! The MCP host and the app both call [`run_tool`]; they only differ in how
//! they ask the user ([`ToolEnv::confirm`]).

use std::sync::OnceLock;

use serde_json::{json, Value};

use pointhand_phone::phone::Foreground;
use pointhand_phone::ui::{self, Target};
use pointhand_phone::{AdbRunner, Phone, PhoneError};

use crate::autonomy::Autonomy;
use crate::devmode::DevSwitches;
use crate::phone::{PhoneContext, PhonePolicy};
use crate::policy::{fold, Decision, Risk};

/// The user's answer to a confirmation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    TimedOut,
    Stopped,
}

/// Settings and the way to ask the user, supplied by the caller.
pub struct ToolEnv<'a> {
    pub autonomy: Autonomy,
    pub dev: DevSwitches,
    pub blocked_packages: Vec<String>,
    /// Shows the confirmation (a Windows dialog for MCP, the card in the app).
    pub confirm: &'a dyn Fn(&str) -> Answer,
    /// Who asks, for the confirmation text ("An MCP client", "PointHand").
    pub asker: &'a str,
}

fn policy() -> &'static PhonePolicy {
    static P: OnceLock<PhonePolicy> = OnceLock::new();
    P.get_or_init(PhonePolicy::standard)
}

pub fn risk_name(r: Risk) -> &'static str {
    match r {
        Risk::R0 => "R0",
        Risk::R1 => "R1",
        Risk::R2 => "R2",
        Risk::R3 => "R3",
    }
}

fn decision_json(d: &Decision) -> Value {
    json!({ "risk": risk_name(d.risk), "rule": d.rule, "reason": d.reason })
}

fn err(e: PhoneError) -> String {
    e.to_string()
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn int_arg(args: &Value, key: &str) -> Option<i64> {
    args.get(key).and_then(Value::as_i64)
}

/// The element a text label names: an exact label first, then one that contains it.
fn find_by_text(nodes: &[ui::UiNode], text: &str) -> Option<(i64, i64)> {
    let want = fold(text);
    let visible = ui::visible_elements(nodes);
    let exact = visible.iter().find(|n| fold(n.label()) == want);
    let partial = || visible.iter().find(|n| fold(n.label()).contains(&want));
    exact.or_else(partial).map(|n| n.center())
}

fn element_json(n: &ui::UiNode) -> Value {
    let (cx, cy) = n.center();
    let mut v = json!({
        "index": n.index,
        "label": n.label(),
        "role": n.role(),
        "x": cx,
        "y": cy,
        "bounds": n.bounds,
    });
    let o = v.as_object_mut().expect("object");
    if !n.resource_id.is_empty() {
        o.insert("id".into(), Value::from(n.resource_id.clone()));
    }
    for (k, on) in [
        ("clickable", n.clickable),
        ("editable", n.editable()),
        ("focused", n.focused),
        ("password", n.password),
        ("scrollable", n.scrollable),
    ] {
        if on {
            o.insert(k.into(), Value::from(true));
        }
    }
    if !n.enabled {
        o.insert("disabled".into(), Value::from(true));
    }
    v
}

/// What the action is, in words, for the confirmation and the log.
fn describe(tool: &str, args: &Value, target: Option<&Target>) -> String {
    let on = target
        .filter(|t| !t.name.is_empty())
        .map(|t| format!(" on \"{}\"", t.name))
        .unwrap_or_default();
    match tool {
        "phone_tap" => format!("tap{on}"),
        "phone_long_press" => format!("long-press{on}"),
        "phone_swipe" => "swipe".to_string(),
        "phone_type" => {
            let text: String = str_arg(args, "text")
                .unwrap_or("")
                .chars()
                .take(300)
                .collect();
            format!("type \"{text}\"{on}")
        }
        "phone_key" => format!("press {}", str_arg(args, "key").unwrap_or("a key")),
        "phone_launch_app" => format!("open {}", str_arg(args, "package").unwrap_or("an app")),
        other => other.to_string(),
    }
}

/// The owner's choices a phone call is judged with.
#[derive(Clone, Debug, Default)]
pub struct PlanEnv {
    pub autonomy: Autonomy,
    pub dev: DevSwitches,
    pub blocked_packages: Vec<String>,
}

impl ToolEnv<'_> {
    fn plan_env(&self) -> PlanEnv {
        PlanEnv {
            autonomy: self.autonomy,
            dev: self.dev,
            blocked_packages: self.blocked_packages.clone(),
        }
    }
}

/// An action, judged and ready to run.
#[derive(Clone, Debug)]
pub struct Planned {
    pub tool: String,
    pub args: Value,
    pub serial: String,
    /// The app in front ("" when unknown).
    pub app: String,
    pub target: Option<Target>,
    pub point: Option<(i64, i64)>,
    pub decision: Decision,
    /// The action in words, for the card, the caption and the log.
    pub what: String,
}

impl Planned {
    /// The confirmation text for an R2 action.
    pub fn confirm_text(&self, asker: &str) -> String {
        let app = if self.app.is_empty() {
            "the phone"
        } else {
            self.app.as_str()
        };
        format!(
            "{asker} wants to {} in {app} on phone {}.\n\nWhy PointHand asks: {}\n\nAllow it? (No is the default. No answer means no.)\n\nTelefonda bu işlem yapılsın mı?",
            self.what, self.serial, self.decision.reason
        )
    }

    /// Whether the phone still shows what the user approved.
    pub fn same_target(&self, now: &Planned) -> bool {
        self.app == now.app
            && self.target.as_ref().map(|t| &t.name) == now.target.as_ref().map(|t| &t.name)
            && self.decision.rule == now.decision.rule
    }
}

/// A read's result, or an action to judge and run.
#[derive(Clone, Debug)]
pub enum Plan {
    Read(Value),
    Act(Box<Planned>),
}

/// Reads run here; actions are judged (nothing is done on the phone yet).
pub fn plan_tool<R: AdbRunner>(
    phone: &Phone<R>,
    tool: &str,
    args: &Value,
    env: &PlanEnv,
) -> Result<Plan, String> {
    if tool == "phone_list_devices" {
        let devices = phone.devices().map_err(err)?;
        let list: Vec<Value> = devices
            .iter()
            .map(|d| {
                let mut v = json!({
                    "serial": d.serial,
                    "name": d.name(),
                    "state": d.state,
                    "ready": d.ready(),
                    "wireless": d.wireless,
                });
                if d.state == "unauthorized" {
                    v["next"] =
                        Value::from("Unlock the phone and tap Allow on the USB debugging prompt");
                } else if d.state == "offline" {
                    v["next"] = Value::from("Reconnect the cable or turn USB debugging off and on");
                }
                v
            })
            .collect();
        let mut out = json!({ "devices": list });
        if devices.is_empty() {
            out["next"] = Value::from(PhoneError::NoDevice.to_string());
        }
        return Ok(Plan::Read(out));
    }

    let serial = phone.resolve(str_arg(args, "serial")).map_err(err)?;

    match tool {
        "phone_screenshot" => {
            let shot = phone.screenshot(&serial).map_err(err)?;
            let fg = phone.foreground(&serial).unwrap_or_default();
            return Ok(Plan::Read(json!({
                "serial": serial,
                "app": fg.package,
                "width": shot.width,
                "height": shot.height,
                "note": "x and y for phone_tap are pixels of this picture",
                "screenshot": { "png_base64": shot.base64(), "width": shot.width, "height": shot.height },
            })));
        }
        "phone_get_elements" => {
            let nodes = phone.ui_tree(&serial).map_err(err)?;
            let fg = phone.foreground(&serial).unwrap_or_default();
            let list: Vec<Value> = ui::visible_elements(&nodes)
                .into_iter()
                .take(300)
                .map(element_json)
                .collect();
            return Ok(Plan::Read(
                json!({ "serial": serial, "app": fg.package, "elements": list }),
            ));
        }
        "phone_list_apps" => {
            let all = args.get("all").and_then(Value::as_bool).unwrap_or(false);
            let apps = phone.packages(&serial, all).map_err(err)?;
            return Ok(Plan::Read(json!({ "serial": serial, "apps": apps })));
        }
        _ => {}
    }

    if !crate::phone::is_phone_tool(tool) || tool == "phone_task" {
        return Err(format!("{tool} is not a phone tool PointHand runs itself"));
    }

    // What the action lands on.
    let foreground: Option<Foreground> = phone.foreground(&serial).ok();
    let needs_tree = matches!(tool, "phone_tap" | "phone_long_press" | "phone_type");
    let nodes = if needs_tree {
        phone.ui_tree(&serial).ok()
    } else {
        None
    };
    let mut point: Option<(i64, i64)> = None;
    if matches!(tool, "phone_tap" | "phone_long_press") {
        point = match (
            int_arg(args, "x"),
            int_arg(args, "y"),
            str_arg(args, "text"),
        ) {
            (Some(x), Some(y), _) => Some((x, y)),
            (_, _, Some(text)) => {
                let found = nodes.as_deref().and_then(|n| find_by_text(n, text));
                Some(found.ok_or_else(|| {
                    format!("nothing labelled {text:?} is on the phone's screen (see phone_get_elements)")
                })?)
            }
            _ => return Err("give x and y, or text".into()),
        };
    }
    let target = match (tool, &nodes, point) {
        ("phone_type", Some(n), _) => ui::focused_target(n),
        (_, Some(n), Some((x, y))) => ui::target_at(n, x, y),
        _ => None,
    };
    let ctx = PhoneContext {
        foreground: foreground.clone(),
        target: target.clone(),
        blocked_packages: env.blocked_packages.clone(),
        dev: env.dev,
        autonomy: Some(env.autonomy),
    };
    let decision = policy().classify(tool, args, &ctx);
    let what = describe(tool, args, target.as_ref());
    eprintln!(
        "pointhand phone: {tool} on {serial}: {} {} ({})",
        risk_name(decision.risk),
        decision.rule,
        what
    );
    Ok(Plan::Act(Box::new(Planned {
        tool: tool.to_string(),
        args: args.clone(),
        serial,
        app: foreground.map(|f| f.package).unwrap_or_default(),
        target,
        point,
        decision,
        what,
    })))
}

/// Does a planned action on the phone. The caller has already refused R3
/// and asked the user about R2.
pub fn act<R: AdbRunner>(phone: &Phone<R>, p: &Planned) -> Result<Value, String> {
    let serial = p.serial.as_str();
    let args = &p.args;
    match p.tool.as_str() {
        "phone_tap" => {
            let (x, y) = p.point.ok_or("no point to tap")?;
            phone.tap(serial, x, y).map_err(err)?;
        }
        "phone_long_press" => {
            let (x, y) = p.point.ok_or("no point to press")?;
            let ms = int_arg(args, "ms").unwrap_or(700).clamp(300, 5_000) as u32;
            phone.long_press(serial, x, y, ms).map_err(err)?;
        }
        "phone_swipe" => {
            if let Some(dir) = str_arg(args, "direction") {
                let (w, h) = phone.screen_size(serial).map_err(err)?;
                phone.swipe_direction(serial, dir, w, h).map_err(err)?;
            } else {
                let get = |k: &str| {
                    int_arg(args, k).ok_or_else(|| {
                        format!("give direction, or x, y, to_x and to_y ({k} is missing)")
                    })
                };
                let ms = int_arg(args, "ms").unwrap_or(300).clamp(50, 5_000) as u32;
                phone
                    .swipe(
                        serial,
                        (get("x")?, get("y")?),
                        (get("to_x")?, get("to_y")?),
                        ms,
                    )
                    .map_err(err)?;
            }
        }
        "phone_type" => {
            let text = args.get("text").and_then(Value::as_str).unwrap_or("");
            if text.is_empty() {
                return Err("text is empty".into());
            }
            phone.type_text(serial, text).map_err(err)?;
        }
        "phone_key" => {
            phone
                .key(serial, str_arg(args, "key").unwrap_or(""))
                .map_err(err)?;
        }
        "phone_launch_app" => {
            phone
                .launch(serial, str_arg(args, "package").unwrap_or(""))
                .map_err(err)?;
        }
        other => return Err(format!("{other} is not a phone action")),
    }
    let mut out = json!({
        "ok": true,
        "serial": serial,
        "did": p.what,
        "decision": decision_json(&p.decision),
    });
    if p.decision.reason.starts_with("Fluid") {
        out["caption"] = Value::from(format!("PointHand: {}", p.what));
    }
    if let Some((x, y)) = p.point {
        out["x"] = Value::from(x);
        out["y"] = Value::from(y);
    }
    Ok(out)
}

/// The refusal text for an R3 decision.
pub fn refusal(d: &Decision) -> String {
    format!("refused: {}. Nothing was done on the phone.", d.reason)
}

/// Phone tools the in-app worker gets (phone_task stays with MCP clients).
pub const WORKER_PHONE_TOOLS: &[&str] = &[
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
];

/// A result as text for a model that reads text only: the picture is left out.
pub fn text_reply(mut v: Value) -> String {
    if let Some(shot) = v.get_mut("screenshot").and_then(Value::as_object_mut) {
        shot.remove("png_base64");
        if let Some(o) = v.as_object_mut() {
            o.insert(
                "note".into(),
                Value::from(
                    "The picture is not shown here; read the screen with phone_get_elements.",
                ),
            );
        }
    }
    v.to_string()
}

/// Runs one phone tool call and returns its JSON result, or a refusal.
pub fn run_tool<R: AdbRunner>(
    phone: &Phone<R>,
    tool: &str,
    args: &Value,
    env: &ToolEnv,
) -> Result<Value, String> {
    let p = match plan_tool(phone, tool, args, &env.plan_env())? {
        Plan::Read(v) => return Ok(v),
        Plan::Act(p) => p,
    };
    match p.decision.risk {
        Risk::R3 => return Err(refusal(&p.decision)),
        Risk::R2 => match (env.confirm)(&p.confirm_text(env.asker)) {
            Answer::Yes => {}
            Answer::No => {
                return Err("rejected_by_user: the user said no. Nothing was done on the phone.".into())
            }
            Answer::TimedOut => {
                return Err("confirmation_timeout: nobody answered the confirmation. Nothing was done on the phone.".into())
            }
            Answer::Stopped => {
                return Err("stopped: PointHand was stopped. Nothing was done on the phone.".into())
            }
        },
        Risk::R0 | Risk::R1 => {}
    }
    act(phone, &p)
}

/// Manina's run mode for a phone task the policy allowed: "ask" does nothing
/// that publishes, sends, pays or deletes; "auto" also sends, posts and
/// deletes what the goal names; "always" does all of it.
pub fn manina_mode(d: &Decision) -> &'static str {
    match d.rule {
        "payment_target" | "payment_window" => "always",
        "sensitive_target" | "delete_permanent" => "auto",
        _ => "ask",
    }
}

/// Judges a phone task (Manina) before it starts: refuses, asks the user,
/// or lets it run, and says which Manina mode fits. `phone` is None when no
/// Android phone can be read (an iPhone, or no adb).
pub fn gate_task<R: AdbRunner>(
    phone: Option<&Phone<R>>,
    args: &Value,
    env: &ToolEnv,
) -> Result<Value, String> {
    let goal = str_arg(args, "goal").unwrap_or("");
    if goal.is_empty() {
        return Err("goal is empty".into());
    }
    let android_serial = str_arg(args, "phone")
        .and_then(|p| p.strip_prefix("android:"))
        .map(str::to_string);
    let wants_iphone = str_arg(args, "phone")
        .is_some_and(|p| p.starts_with("iphone") || p.starts_with("simulator"));
    let foreground = match (phone, wants_iphone) {
        (Some(p), false) => p
            .resolve(android_serial.as_deref())
            .ok()
            .and_then(|s| p.foreground(&s).ok()),
        _ => None,
    };
    let ctx = PhoneContext {
        foreground,
        target: None,
        blocked_packages: env.blocked_packages.clone(),
        dev: env.dev,
        autonomy: Some(env.autonomy),
    };
    let decision = policy().classify("phone_task", args, &ctx);
    eprintln!(
        "pointhand phone: phone_task: {} {} ({goal})",
        risk_name(decision.risk),
        decision.rule
    );
    match decision.risk {
        Risk::R3 => {
            return Err(format!(
                "refused: {}. Nothing was done on the phone.",
                decision.reason
            ))
        }
        Risk::R2 => {
            let extra = match manina_mode(&decision) {
                "always" => "\n\nIf you allow it, Manina may pay or order as the goal says without asking again.",
                "auto" => "\n\nIf you allow it, Manina may send, post or delete what the goal names without asking again.",
                _ => "",
            };
            let text = format!(
                "{} wants Manina to do this on the phone:\n\n{goal}\n\nWhy PointHand asks: {}{extra}\n\nAllow it? (No is the default. No answer means no.)\n\nTelefonda bu görev yapılsın mı?",
                env.asker, decision.reason
            );
            match (env.confirm)(&text) {
                Answer::Yes => {}
                Answer::No => return Err("rejected_by_user: the user said no. Nothing was done on the phone.".into()),
                Answer::TimedOut => return Err("confirmation_timeout: nobody answered the confirmation. Nothing was done on the phone.".into()),
                Answer::Stopped => return Err("stopped: PointHand was stopped. Nothing was done on the phone.".into()),
            }
        }
        Risk::R0 | Risk::R1 => {}
    }
    let mut out = json!({
        "allowed": true,
        "mode": manina_mode(&decision),
        "decision": decision_json(&decision),
    });
    if decision.reason.starts_with("Fluid") {
        out["caption"] = Value::from(format!("PointHand → Manina: {goal}"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pointhand_phone::fake::{FakeAdb, SERIAL};
    use std::cell::Cell;

    fn run(
        adb: FakeAdb,
        tool: &str,
        args: Value,
        autonomy: Autonomy,
        answer: Answer,
    ) -> (Result<Value, String>, usize, Vec<String>) {
        let phone = Phone::new(adb);
        let asked = Cell::new(0usize);
        let confirm = |_: &str| {
            asked.set(asked.get() + 1);
            answer
        };
        let env = ToolEnv {
            autonomy,
            dev: DevSwitches::default(),
            blocked_packages: vec![],
            confirm: &confirm,
            asker: "An MCP client",
        };
        let r = run_tool(&phone, tool, &args, &env);
        (r, asked.get(), phone.adb.shell_calls())
    }

    #[test]
    fn lists_devices_and_reads_without_asking() {
        let (r, asked, calls) = run(
            FakeAdb::one_phone(),
            "phone_list_devices",
            json!({}),
            Autonomy::CAREFUL,
            Answer::No,
        );
        let v = r.unwrap();
        assert_eq!(v["devices"][0]["serial"], SERIAL);
        assert_eq!(v["devices"][0]["ready"], true);
        assert_eq!((asked, calls.len()), (0, 0));
        let (r, _, _) = run(
            FakeAdb::one_phone(),
            "phone_screenshot",
            json!({}),
            Autonomy::CAREFUL,
            Answer::No,
        );
        let v = r.unwrap();
        assert!(v["screenshot"]["png_base64"].as_str().unwrap().len() > 10);
        assert_eq!(v["app"], "com.whatsapp");
        let (r, _, _) = run(
            FakeAdb::one_phone(),
            "phone_get_elements",
            json!({}),
            Autonomy::CAREFUL,
            Answer::No,
        );
        let v = r.unwrap();
        let els = v["elements"].as_array().unwrap();
        assert!(els.iter().any(|e| e["label"] == "Gönder"));
        assert!(els.iter().any(|e| e["password"] == true));
    }

    #[test]
    fn send_tap_asks_in_careful_and_no_means_nothing_happens() {
        let (r, asked, calls) = run(
            FakeAdb::one_phone(),
            "phone_tap",
            json!({"x": 1000, "y": 2210}),
            Autonomy::CAREFUL,
            Answer::No,
        );
        assert!(r.unwrap_err().starts_with("rejected_by_user"));
        assert_eq!(asked, 1);
        assert!(calls.is_empty(), "{calls:?}");
        let (r, asked, calls) = run(
            FakeAdb::one_phone(),
            "phone_tap",
            json!({"x": 1000, "y": 2210}),
            Autonomy::CAREFUL,
            Answer::Yes,
        );
        assert_eq!(r.unwrap()["decision"]["rule"], "sensitive_target");
        assert_eq!(asked, 1);
        assert_eq!(calls, vec!["input tap 1000 2210"]);
    }

    #[test]
    fn send_tap_runs_with_a_caption_in_fluid() {
        let (r, asked, calls) = run(
            FakeAdb::one_phone(),
            "phone_tap",
            json!({"text": "Gönder"}),
            Autonomy::FLUID,
            Answer::No,
        );
        let v = r.unwrap();
        assert_eq!(asked, 0);
        assert!(v["caption"].as_str().unwrap().contains("Gönder"));
        assert_eq!(calls.len(), 1);
    }

    #[test]
    fn password_field_is_refused_even_in_fluid() {
        let (r, asked, calls) = run(
            FakeAdb::one_phone(),
            "phone_tap",
            json!({"x": 300, "y": 1500}),
            Autonomy::FLUID,
            Answer::Yes,
        );
        assert!(r.unwrap_err().starts_with("refused"));
        assert_eq!((asked, calls.len()), (0, 0));
    }

    #[test]
    fn banking_app_asks_even_in_fluid() {
        let adb = FakeAdb::one_phone().respond(
            "dumpsys window",
            "mCurrentFocus=Window{1 u0 com.garanti.cepsubesi/.Main}\n",
        );
        let (r, asked, calls) = run(
            adb,
            "phone_swipe",
            json!({"direction": "up"}),
            Autonomy::FLUID,
            Answer::TimedOut,
        );
        assert!(r.unwrap_err().starts_with("confirmation_timeout"));
        assert_eq!((asked, calls.len()), (1, 0));
    }

    #[test]
    fn typing_a_line_break_in_whatsapp_asks_in_careful() {
        let (r, asked, calls) = run(
            FakeAdb::one_phone(),
            "phone_type",
            json!({"text": "geliyorum\n"}),
            Autonomy::CAREFUL,
            Answer::Yes,
        );
        assert!(r.is_ok());
        assert_eq!(asked, 1);
        assert_eq!(calls, vec!["input text 'geliyorum'", "input keyevent 66"]);
        let (r, asked, _) = run(
            FakeAdb::one_phone(),
            "phone_type",
            json!({"text": "geliyorum"}),
            Autonomy::CAREFUL,
            Answer::No,
        );
        assert!(r.is_ok());
        assert_eq!(asked, 0);
    }

    #[test]
    fn lock_screen_is_refused() {
        let adb = FakeAdb::one_phone().respond(
            "dumpsys window",
            "mCurrentFocus=Window{1 u0 NotificationShade}\nmShowingLockscreen=true\n",
        );
        let (r, _, calls) = run(
            adb,
            "phone_type",
            json!({"text": "1234"}),
            Autonomy::FLUID,
            Answer::Yes,
        );
        assert!(r.unwrap_err().contains("never unlocks"));
        assert!(calls.is_empty());
    }

    #[test]
    fn launch_swipe_key() {
        let (r, asked, calls) = run(
            FakeAdb::one_phone(),
            "phone_launch_app",
            json!({"package": "com.android.settings"}),
            Autonomy::FLUID,
            Answer::No,
        );
        assert!(r.is_ok());
        assert_eq!(asked, 0);
        assert_eq!(
            calls,
            vec!["monkey -p com.android.settings -c android.intent.category.LAUNCHER 1"]
        );
        let (r, _, calls) = run(
            FakeAdb::one_phone(),
            "phone_swipe",
            json!({"direction": "up"}),
            Autonomy::FLUID,
            Answer::No,
        );
        assert!(r.is_ok());
        assert_eq!(calls, vec!["input swipe 540 1920 540 480 300"]);
        let (r, asked, _) = run(
            FakeAdb::one_phone(),
            "phone_key",
            json!({"key": "enter"}),
            Autonomy::CAREFUL,
            Answer::No,
        );
        assert!(r.unwrap_err().starts_with("rejected_by_user"));
        assert_eq!(asked, 1);
    }

    fn gate(
        adb: FakeAdb,
        args: Value,
        autonomy: Autonomy,
        answer: Answer,
    ) -> (Result<Value, String>, usize) {
        let phone = Phone::new(adb);
        let asked = Cell::new(0usize);
        let confirm = |_: &str| {
            asked.set(asked.get() + 1);
            answer
        };
        let env = ToolEnv {
            autonomy,
            dev: DevSwitches::default(),
            blocked_packages: vec![],
            confirm: &confirm,
            asker: "An MCP client",
        };
        let r = gate_task(Some(&phone), &args, &env);
        (r, asked.get())
    }

    #[test]
    fn task_gate_modes() {
        let launcher = || {
            FakeAdb::one_phone().respond(
                "dumpsys window",
                "mCurrentFocus=Window{1 u0 com.android.launcher3/.Launcher}\n",
            )
        };
        let (r, asked) = gate(
            launcher(),
            json!({"goal": "Turn on Wi-Fi"}),
            Autonomy::FLUID,
            Answer::No,
        );
        assert_eq!((r.unwrap()["mode"].clone(), asked), (json!("ask"), 0));
        let (r, asked) = gate(
            launcher(),
            json!({"goal": "Send 'geldim' to Ayşe"}),
            Autonomy::FLUID,
            Answer::No,
        );
        let v = r.unwrap();
        assert_eq!((v["mode"].clone(), asked), (json!("auto"), 0));
        assert!(v["caption"].is_string());
        let (r, asked) = gate(
            launcher(),
            json!({"goal": "Send 'geldim' to Ayşe"}),
            Autonomy::CAREFUL,
            Answer::No,
        );
        assert!(r.unwrap_err().starts_with("rejected_by_user"));
        assert_eq!(asked, 1);
        let (r, asked) = gate(
            launcher(),
            json!({"goal": "Buy the cheapest AirTag"}),
            Autonomy::FLUID,
            Answer::Yes,
        );
        assert_eq!((r.unwrap()["mode"].clone(), asked), (json!("always"), 1));
        let locked = FakeAdb::one_phone().respond("dumpsys window", "mShowingLockscreen=true\n");
        let (r, _) = gate(
            locked,
            json!({"goal": "Open Settings"}),
            Autonomy::FLUID,
            Answer::Yes,
        );
        assert!(r.unwrap_err().starts_with("refused"));
        let (r, _) = gate(
            FakeAdb::one_phone(),
            json!({"goal": ""}),
            Autonomy::FLUID,
            Answer::Yes,
        );
        assert!(r.is_err());
    }

    #[test]
    fn task_gate_for_iphone_judges_the_goal_only() {
        let (r, asked) = gate(
            FakeAdb::new(),
            json!({"goal": "Open Settings", "phone": "iphone"}),
            Autonomy::CAREFUL,
            Answer::No,
        );
        assert_eq!((r.unwrap()["mode"].clone(), asked), (json!("ask"), 0));
        let (r, asked) = gate(
            FakeAdb::new(),
            json!({"goal": "Delete all photos permanently", "phone": "iphone"}),
            Autonomy::FLUID,
            Answer::No,
        );
        assert!(r.is_err());
        assert_eq!(asked, 1, "permanent deletes ask even in Fluid");
    }

    #[test]
    fn no_phone_and_missing_text() {
        let adb = FakeAdb::new().respond("devices -l", "List of devices attached\n\n");
        let (r, _, _) = run(
            adb,
            "phone_tap",
            json!({"x": 1, "y": 1}),
            Autonomy::FLUID,
            Answer::Yes,
        );
        assert!(r.unwrap_err().contains("USB debugging"));
        let (r, _, _) = run(
            FakeAdb::one_phone(),
            "phone_tap",
            json!({"text": "Nonexistent"}),
            Autonomy::FLUID,
            Answer::Yes,
        );
        assert!(r.unwrap_err().contains("nothing labelled"));
    }
}

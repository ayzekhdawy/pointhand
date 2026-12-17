// SPDX-License-Identifier: Apache-2.0
//! What each `ph` command does, and how it reports what happened.
//!
//! Every answer is one short line: `ok <ms>ms · <what happened> · now: <app>
//! "<title>"`, or `fail <ms>ms · <why>`. The AI reads the result instead of
//! taking a screenshot.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use pointhand_core::Session;
use serde_json::{json, Value};

use crate::{motion, speech};

pub struct Job {
    pub args: Vec<String>,
    pub reply: Sender<String>,
}

/// One command name, aliases folded (Turkish and English).
pub fn canonical(word: &str) -> &'static str {
    match word.to_lowercase().as_str() {
        "state" | "durum" | "status" => "state",
        "windows" | "pencereler" => "windows",
        "see" | "gor" | "gör" | "look" => "see",
        "read" | "oku" => "read",
        "text" | "yazi" | "yazı" | "ocr" => "text",
        "tap" | "dokun" => "tap",
        "open" | "ac" | "aç" | "launch" => "open",
        "go" | "git" | "url" => "go",
        "focus" | "one" | "öne" => "focus",
        "click" | "tikla" | "tıkla" => "click",
        "type" | "yaz" => "type",
        "key" | "keys" | "tus" | "tuş" | "press" => "key",
        "close" | "kapat" => "close",
        "scroll" | "kaydir" | "kaydır" => "scroll",
        "faster" | "hizli" | "hızlı" | "hizlandir" | "hızlandır" => "faster",
        "slower" | "yavas" | "yavaş" | "yavaslat" | "yavaşlat" => "slower",
        "stop" | "dur" | "durdur" => "stop",
        "say" | "soyle" | "söyle" | "speak" => "say",
        "do" | "yap" => "do",
        "when" | "olunca" | "cikinca" | "çıkınca" => "when",
        "live" | "canli" | "canlı" => "live",
        "_clickif" => "_clickif",
        "_quit" => "_quit",
        "doctor" | "kontrol" => "doctor",
        _ => "",
    }
}

/// Commands that never wait for the desktop worker.
fn instant(cmd: &str, rest: &[String]) -> Option<String> {
    let t = Instant::now();
    let r = match cmd {
        "stop" => {
            let watched = WATCH.fetch_add(1, Ordering::SeqCst);
            let _ = watched;
            let moved = motion::stop();
            let spoke = speech::stop();
            Ok(match (moved, spoke) {
                (Some(m), _) => m,
                (None, true) => "speech stopped".into(),
                (None, false) => "nothing was running".into(),
            })
        }
        "faster" => motion::step(1),
        "slower" => motion::step(-1),
        "say" => speech::say(&rest.join(" ")),
        "live" => live(rest),
        "_quit" => {
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_millis(150));
                std::process::exit(0);
            });
            Ok("the old core is leaving".into())
        }
        _ => return None,
    };
    Some(line(t, r))
}

fn line(t: Instant, r: Result<String, String>) -> String {
    let ms = t.elapsed().as_millis();
    match r {
        Ok(s) => format!("ok {ms}ms · {s}\n"),
        Err(e) => format!("fail {ms}ms · {e}\n"),
    }
}

/// Splits `ph do "a; b; c"` into steps.
pub fn steps(script: &str) -> Vec<Vec<String>> {
    script
        .split([';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(split_words)
        .collect()
}

/// Splits one step into words; "double quotes" keep spaces.
pub fn split_words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in s.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Runs one request (all its steps) and returns the whole answer.
pub fn handle(args: Vec<String>, jobs: &Sender<Job>) -> String {
    let Some(first) = args.first() else {
        return "fail · no command; run `ph help`\n".into();
    };
    if canonical(first) == "do" {
        let mut out = String::new();
        for step in steps(&args[1..].join(" ")) {
            let answer = one(step, jobs);
            let failed = answer.starts_with("fail");
            out.push_str(&answer);
            if failed {
                out.push_str("fail · stopped the remaining steps\n");
                break;
            }
        }
        return out;
    }
    one(args, jobs)
}

fn one(args: Vec<String>, jobs: &Sender<Job>) -> String {
    let cmd = canonical(&args[0]);
    if cmd.is_empty() {
        return format!("fail · unknown command `{}`; run `ph help`\n", args[0]);
    }
    if let Some(answer) = instant(cmd, &args[1..]) {
        return answer;
    }
    if cmd == "when" {
        return watch(&args[1..], jobs.clone());
    }
    let (reply, answer) = channel();
    if jobs.send(Job { args, reply }).is_err() {
        return "fail · the desktop worker stopped\n".into();
    }
    answer
        .recv_timeout(Duration::from_secs(45))
        .unwrap_or_else(|_| {
            // the worker is stuck inside Windows; only a fresh core gets it back
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_millis(200));
                std::process::exit(3);
            });
            "fail · the desktop core was stuck for 45 s and restarts now; run the command again\n"
                .into()
        })
}

/// Each watch has a number; `ph stop` or a newer watch ends older ones.
/// While on, the frame around the screen stays lit, so the user sees PointHand is working.
static LIVE: AtomicBool = AtomicBool::new(false);

pub fn live_loop() {
    loop {
        if LIVE.load(Ordering::Relaxed) {
            pointhand_core::overlay_keep_alive();
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

fn live(rest: &[String]) -> Result<String, String> {
    let on = match rest.first().map(|w| w.to_lowercase()).as_deref() {
        None => !LIVE.load(Ordering::Relaxed),
        Some("on" | "ac" | "aç" | "acik" | "açık") => true,
        Some("off" | "kapat" | "kapali" | "kapalı") => false,
        Some(other) => return Err(format!("live on or live off, not {other:?}")),
    };
    LIVE.store(on, Ordering::Relaxed);
    Ok(if on {
        "frame stays lit"
    } else {
        "frame only while acting"
    }
    .into())
}

static WATCH: AtomicU64 = AtomicU64::new(0);
static WATCH_NOTE: Mutex<String> = Mutex::new(String::new());

/// `ph when "Atla|Reklamı atla|Skip" click [seconds]`: the core keeps looking
/// and clicks the first item whose name is, or starts with, one of the words
/// the moment it appears. Returns at once.
fn watch(rest: &[String], jobs: Sender<Job>) -> String {
    let t = Instant::now();
    let mut words: Vec<String> = rest.to_vec();
    let mut secs = 60u64;
    if let Some(last) = words.last() {
        if let Ok(n) = last.parse::<u64>() {
            secs = n.clamp(1, 600);
            words.pop();
        }
    }
    if words
        .last()
        .is_some_and(|w| matches!(w.to_lowercase().as_str(), "click" | "tikla" | "tıkla"))
    {
        words.pop();
    }
    let target = words.join(" ");
    if target.trim().is_empty() {
        return line(t, Err("when what? `ph when \"Atla|Skip\" click`".into()));
    }
    let id = WATCH.fetch_add(1, Ordering::SeqCst) + 1;
    *WATCH_NOTE.lock().unwrap() = format!("watching for \"{target}\"");
    let shown = target.clone();
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < deadline && WATCH.load(Ordering::SeqCst) == id {
            let (reply, answer) = channel();
            let job = Job {
                args: vec!["_clickif".into(), target.clone()],
                reply,
            };
            if jobs.send(job).is_err() {
                return;
            }
            let got = answer
                .recv_timeout(Duration::from_secs(20))
                .unwrap_or_default();
            if got.starts_with("ok") {
                *WATCH_NOTE.lock().unwrap() = format!("watch done: {}", got.trim());
                return;
            }
            std::thread::sleep(Duration::from_millis(400));
        }
        if WATCH.load(Ordering::SeqCst) == id {
            *WATCH_NOTE.lock().unwrap() = format!("watch ended: \"{target}\" did not appear");
        }
    });
    line(
        t,
        Ok(format!(
            "watching for \"{shown}\" up to {secs}s; clicks it when it appears · `ph stop` cancels"
        )),
    )
}

/// Whether `name` is one of the `|`-separated words, or starts with one.
pub fn name_matches(name: &str, words: &str) -> bool {
    let name = name.trim().to_lowercase();
    words
        .split('|')
        .map(|w| w.trim().to_lowercase())
        .filter(|w| !w.is_empty())
        .any(|w| name == w || name.starts_with(&format!("{w} ")))
}

/// The desktop worker: owns the session; runs one command at a time.
pub fn worker(queue: Receiver<Job>) {
    let _guard = pointhand_core::InputGuard::start();
    std::thread::spawn(pointhand_core::watch_stop_event);
    let mut session = match Session::new() {
        Ok(s) => s,
        Err(e) => {
            for job in queue {
                let _ = job.reply.send(format!("fail · desktop unavailable: {e}\n"));
            }
            return;
        }
    };
    let _overlay = pointhand_core::Overlay::start();
    for job in queue {
        let t = Instant::now();
        pointhand_core::clear_stop();
        let cmd = canonical(&job.args[0]);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            act(&mut session, cmd, &job.args[1..])
        }))
        .unwrap_or_else(|_| {
            Err("ph hit an internal error on this command; the core keeps running".into())
        });
        let _ = job.reply.send(line(t, result));
    }
}

fn call(s: &mut Session, method: &str, params: Value) -> Result<Value, String> {
    pointhand_core::execute(s, method, &params)
}

// ─── What is in front ──────────────────────────────────────────────────────

#[derive(Clone, PartialEq)]
struct Front {
    id: i64,
    app: String,
    title: String,
    rect: [i64; 4],
}

/// The front window, read straight from Windows (a few microseconds); the
/// full window list is only asked for when that fails.
fn front(s: &mut Session) -> Option<Front> {
    if let Some((id, app, title, rect)) = os::front_info() {
        return Some(Front {
            id,
            app: short_app(&app),
            title,
            rect,
        });
    }
    let id = os::front_window();
    let list = call(s, "list_windows", json!({})).ok()?;
    let w = list
        .as_array()?
        .iter()
        .find(|w| w["id"].as_i64() == Some(id))?;
    let rect = w["rect"].as_array().map(|r| {
        let v = |i: usize| r.get(i).and_then(Value::as_i64).unwrap_or(0);
        [v(0), v(1), v(2), v(3)]
    })?;
    Some(Front {
        id,
        app: short_app(w["app"].as_str().unwrap_or("")),
        title: w["title"].as_str().unwrap_or("").to_string(),
        rect,
    })
}

fn now(f: &Option<Front>) -> String {
    match f {
        Some(f) => format!("now: {} \"{}\"", f.app, f.title),
        None => "now: (desktop)".into(),
    }
}

/// Waits until the front window or its title changes from `before`, then
/// until the title holds still for a moment (a page finished loading).
fn settle(s: &mut Session, before: &Option<Front>, max: Duration) -> (Option<Front>, bool) {
    let t = Instant::now();
    let mut cur = front(s);
    while &cur == before && t.elapsed() < max {
        std::thread::sleep(Duration::from_millis(40));
        cur = front(s);
    }
    let changed = &cur != before;
    if changed {
        let mut still = Instant::now();
        while t.elapsed() < max && still.elapsed() < Duration::from_millis(350) {
            std::thread::sleep(Duration::from_millis(40));
            let next = front(s);
            if next != cur {
                cur = next;
                still = Instant::now();
            }
        }
    }
    (cur, changed)
}

/// "C:\\...\\chrome.exe" -> "chrome.exe".
pub fn short_app(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_string()
}

const BROWSERS: [&str; 4] = ["chrome", "msedge", "brave", "firefox"];

fn is_browser(f: &Option<Front>) -> bool {
    f.as_ref()
        .is_some_and(|f| BROWSERS.iter().any(|b| f.app.to_lowercase().contains(b)))
}

pub fn looks_like_url(s: &str) -> bool {
    let s = s.trim();
    s.starts_with("http://")
        || s.starts_with("https://")
        || (!s.contains(' ') && s.contains('.') && !s.ends_with(".exe") && !s.contains('\\'))
}

fn allowed(app: &str) -> bool {
    let list = std::env::var("POINTHAND_ALLOW").unwrap_or_default();
    let app = app.to_lowercase();
    list.split(',')
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .any(|t| t == app || t.trim_end_matches(".exe") == app.trim_end_matches(".exe"))
        || list.trim().is_empty()
}

// ─── Commands ──────────────────────────────────────────────────────────────

fn act(s: &mut Session, cmd: &str, rest: &[String]) -> Result<String, String> {
    let arg = rest.join(" ");
    match cmd {
        "state" => state(s),
        "windows" => windows(s),
        "see" => see(s, &arg),
        "read" => read(s),
        "doctor" => doctor(s),
        "text" => text(s, &arg),
        "tap" => tap(s, &arg),
        "open" => open(s, &arg),
        "go" => go(s, &arg),
        "focus" => focus(s, &arg),
        "click" => click(s, &arg),
        "type" => {
            if arg.is_empty() {
                return Err("type what? `ph type <text>`".into());
            }
            call(s, "type_text", json!({ "text": arg }))?;
            Ok(format!(
                "typed {} chars · {}",
                arg.chars().count(),
                now(&front(s))
            ))
        }
        "key" => {
            let before = front(s);
            call(s, "press_key", json!({ "key": arg }))?;
            let (after, _) = settle(s, &before, CLICK_SETTLE);
            Ok(format!("pressed {arg} · {}", now(&after)))
        }
        "close" => {
            let f = front(s).ok_or("nothing in front")?;
            if keeps_open(&f.app) && arg.trim() != "--force" {
                return Err(format!(
                    "{} is in front and ph does not close it on its own (it may be the AI's own window); bring the window to close to the front first, or `ph close --force`",
                    f.app
                ));
            }
            call(s, "close_window", json!({ "window_id": f.id }))?;
            let (after, _) = settle(s, &Some(f.clone()), Duration::from_millis(1500));
            Ok(format!("closed {} · {}", f.app, now(&after)))
        }
        "scroll" => scroll(s, rest),
        "_clickif" => {
            let (f, list) = items(s)?;
            let hit = list
                .iter()
                .find(|i| {
                    matches!(i.role.as_str(), "Button" | "Hyperlink") && name_matches(&i.name, &arg)
                })
                .ok_or("not there yet")?;
            let (index, name) = (hit.index, hit.name.clone());
            call(
                s,
                "quick_click",
                json!({ "window_id": f.id, "index": index }),
            )?;
            Ok(format!("clicked \"{name}\""))
        }
        _ => Err("unknown command".into()),
    }
}

fn state(s: &mut Session) -> Result<String, String> {
    let f = front(s);
    let count = call(s, "list_windows", json!({}))?
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|w| !w["title"].as_str().unwrap_or("").is_empty())
                .count()
        })
        .unwrap_or(0);
    let watch = WATCH_NOTE.lock().unwrap().clone();
    let watch = if watch.is_empty() {
        String::new()
    } else {
        format!(" · {watch}")
    };
    Ok(format!(
        "{} · {count} windows open · {}{watch}",
        now(&f),
        motion::status()
    ))
}

fn windows(s: &mut Session) -> Result<String, String> {
    let list = call(s, "list_windows", json!({}))?;
    let front_id = os::front_window();
    let rows: Vec<String> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|w| !w["title"].as_str().unwrap_or("").trim().is_empty())
        .take(25)
        .map(|w| {
            let mark = if w["id"].as_i64() == Some(front_id) {
                "*"
            } else {
                "-"
            };
            format!(
                "{mark} {} \"{}\"",
                short_app(w["app"].as_str().unwrap_or("")),
                w["title"].as_str().unwrap_or("")
            )
        })
        .collect();
    Ok(format!(
        "{} windows (* = front)\n{}",
        rows.len(),
        rows.join("\n")
    ))
}

/// One line of the accessibility tree: `[12] Hyperlink "name" ...`.
pub struct Item {
    pub index: i64,
    pub role: String,
    pub name: String,
}

pub fn parse_item(line: &str) -> Option<Item> {
    let line = line.trim_start();
    let rest = line.strip_prefix('[')?;
    let (index, rest) = rest.split_once(']')?;
    let index = index.parse().ok()?;
    let rest = rest.trim_start();
    let (role, rest) = rest.split_once(' ').unwrap_or((rest, ""));
    let name = rest
        .trim_start()
        .strip_prefix('"')
        .and_then(|r| r.split_once('"'))
        .map(|(n, _)| n.trim().to_string())
        .unwrap_or_default();
    Some(Item {
        index,
        role: role.to_string(),
        name,
    })
}

/// The front window's clickable items with names (scanned now).
fn items(s: &mut Session) -> Result<(Front, Vec<Item>), String> {
    let f = front(s).ok_or("nothing in front")?;
    let got = call(s, "quick_items", json!({ "window_id": f.id }))?;
    let list = got["items"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|r| Item {
                    index: r["index"].as_i64().unwrap_or(-1),
                    role: r["role"].as_str().unwrap_or("").to_string(),
                    name: r["name"].as_str().unwrap_or("").to_string(),
                })
                .collect()
        })
        .unwrap_or_default();
    Ok((f, list))
}

/// What `ph see` last showed: number -> name. A page can shift between `see`
/// and `click` (an ad loads in), so a click by number checks it still names the same thing.
static SHOWN: Mutex<Vec<(i64, String)>> = Mutex::new(Vec::new());

fn see(s: &mut Session, filter: &str) -> Result<String, String> {
    let (f, list) = items(s)?;
    *SHOWN.lock().unwrap() = list.iter().map(|i| (i.index, i.name.clone())).collect();
    let needle = filter.to_lowercase();
    let rows: Vec<String> = list
        .iter()
        .filter(|i| needle.is_empty() || i.name.to_lowercase().contains(&needle))
        .take(40)
        .map(|i| {
            let name: String = i.name.chars().take(90).collect();
            format!("{} {} \"{}\"", i.index, i.role, name)
        })
        .collect();
    Ok(format!(
        "{} · {} items (click with `ph click <number>`)\n{}",
        now(&Some(f)),
        rows.len(),
        rows.join("\n")
    ))
}

fn read(s: &mut Session) -> Result<String, String> {
    let f = front(s).ok_or("nothing in front")?;
    let state = call(
        s,
        "get_window_state",
        json!({ "window_id": f.id, "include_screenshot": false, "include_text": true }),
    )?;
    let a = &state["accessibility"];
    // the main text (an editor's content) first, then every named thing on screen
    let names = a["tree"]
        .as_str()
        .unwrap_or("")
        .lines()
        .filter_map(parse_item)
        .filter(|i| !i.name.is_empty())
        .map(|i| i.name)
        .collect::<Vec<_>>()
        .join(" | ");
    let text = match a["document_text"].as_str().map(str::trim) {
        Some(doc) if !doc.is_empty() => format!("{doc}\n{names}"),
        _ => names,
    };
    let short: String = text.chars().take(1500).collect();
    Ok(format!("{}\n{short}", now(&Some(f))))
}

fn open(s: &mut Session, target: &str) -> Result<String, String> {
    if target.is_empty() {
        return Err("open what? `ph open <app|url>`".into());
    }
    let before = front(s);
    if looks_like_url(target) {
        if is_browser(&before) {
            return go(s, target);
        }
        let url = if target.contains("://") {
            target.to_string()
        } else {
            format!("https://{target}")
        };
        call(s, "open_url", json!({ "url": url }))?;
    } else {
        call(s, "launch_app", json!({ "app": target }))?;
    }
    let (after, changed) = settle(s, &before, Duration::from_secs(8));
    if !changed {
        return Err(format!(
            "opened {target}, but nothing new came to the front · {}",
            now(&after)
        ));
    }
    Ok(format!("opened {target} · {}", now(&after)))
}

fn go(s: &mut Session, target: &str) -> Result<String, String> {
    if target.is_empty() {
        return Err("go where? `ph go <url or search words>`".into());
    }
    let before = front(s);
    if !is_browser(&before) {
        return open(
            s,
            &if looks_like_url(target) {
                target.to_string()
            } else {
                format!(
                    "https://www.google.com/search?q={}",
                    target.replace(' ', "+")
                )
            },
        );
    }
    call(s, "press_key", json!({ "key": "ctrl+l" }))?;
    call(s, "type_text", json!({ "text": target }))?;
    call(s, "press_key", json!({ "key": "enter" }))?;
    let (after, changed) = settle(s, &before, Duration::from_secs(8));
    let note = if changed {
        "page loaded"
    } else {
        "sent, page title did not change yet"
    };
    Ok(format!("went to {target} ({note}) · {}", now(&after)))
}

fn focus(s: &mut Session, query: &str) -> Result<String, String> {
    let list = call(s, "list_windows", json!({ "query": query }))?;
    let w = list
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|w| !w["title"].as_str().unwrap_or("").is_empty())
        })
        .ok_or(format!("no window with \"{query}\" in its title"))?;
    let id = w["id"].as_i64().unwrap_or(0);
    call(s, "activate_window", json!({ "window_id": id }))?;
    std::thread::sleep(Duration::from_millis(120));
    Ok(format!("focused · {}", now(&front(s))))
}

fn click(s: &mut Session, what: &str) -> Result<String, String> {
    let (f, list) = items(s)?;
    let index = match what.trim().parse::<i64>() {
        Ok(n) => resolve_number(n, &list)?,
        Err(_) => {
            let needle = what.to_lowercase();
            list.iter()
                .find(|i| i.name.to_lowercase().contains(&needle))
                .map(|i| i.index)
                .ok_or(format!("nothing named \"{what}\" in front; try `ph see`"))?
        }
    };
    let name = list
        .iter()
        .find(|i| i.index == index)
        .map(|i| i.name.chars().take(60).collect::<String>())
        .unwrap_or_default();
    let before = front(s);
    call(
        s,
        "quick_click",
        json!({ "window_id": f.id, "index": index }),
    )?;
    let (after, changed) = settle(s, &before, CLICK_SETTLE);
    let note = if changed {
        ""
    } else {
        " (window title unchanged)"
    };
    Ok(format!(
        "clicked {index} \"{name}\"{note} · {}",
        now(&after)
    ))
}

/// What works and what is missing, one line each.
fn doctor(s: &mut Session) -> Result<String, String> {
    let mut rows = Vec::new();
    let mark = |ok: bool| if ok { "ok  " } else { "MISSING" };
    let f = front(s);
    rows.push(format!("{} front window: {}", mark(f.is_some()), now(&f)));
    let allowed = |s: &mut Session, f: &Front| {
        call(s, "quick_items", json!({ "window_id": f.id }))
            .err()
            .is_none_or(|e| !e.contains("outside POINTHAND_ALLOW"))
    };
    if let Some(f) = f.as_ref().filter(|f| !allowed(s, f)) {
        rows.push(format!(
            "note see/click/text: not checked, {} is not on the allow list",
            f.app
        ));
    } else if let Some(f) = &f {
        let items = call(s, "quick_items", json!({ "window_id": f.id }));
        rows.push(match items {
            Ok(v) => format!(
                "ok   see/click: {} items in {}ms",
                v["items"].as_array().map_or(0, Vec::len),
                v["ms"]
            ),
            Err(e) => format!("MISSING see/click: {e}"),
        });
        let text = call(s, "read_text", json!({ "window_id": f.id }));
        rows.push(match text {
            Ok(v) => format!(
                "ok   text (on-device OCR): {} lines in {}ms",
                v["lines"].as_array().map_or(0, Vec::len),
                v["ms"]
            ),
            Err(e) => format!(
                "MISSING text: {e} (Settings > Time & language > Language: add the language's OCR)"
            ),
        });
    }
    rows.push(match crate::speech::voice_place() {
        Some(p) => format!("ok   say: {}", p.display()),
        None => {
            "note say (optional): no Turkish voice (piper\\ and voice-tr\\ next to ph.exe)".into()
        }
    });
    let allow = std::env::var("POINTHAND_ALLOW").unwrap_or_default();
    rows.push(if allow.trim().is_empty() {
        format!(
            "note allow list: empty, ph may act on every program ({})",
            crate::client::home().join("izin.txt").display()
        )
    } else {
        format!("ok   allow list: {}", allow.trim())
    });
    rows.push(format!("ok   build: {}", crate::client::build_id()));
    let missing = rows.iter().filter(|r| r.starts_with("MISSING")).count();
    Ok(format!("{} problem(s)\n{}", missing, rows.join("\n")))
}

/// Programs `ph close` leaves alone unless forced: the AI apps and terminals
/// that may be running ph itself.
pub fn keeps_open(app: &str) -> bool {
    const KEEP: [&str; 8] = [
        "claude.exe",
        "chatgpt.exe",
        "codex.exe",
        "cursor.exe",
        "code.exe",
        "windowsterminal.exe",
        "pwsh.exe",
        "powershell.exe",
    ];
    KEEP.contains(&app.to_lowercase().as_str())
}

/// How long a click waits for the window title to change before answering.
/// Short on purpose: the answer comes fast; `ph state` shows where it landed later.
const CLICK_SETTLE: Duration = Duration::from_millis(300);

/// A line `ph text` read: (text, x, y) relative to the window.
type ReadLine = (String, i64, i64);

/// What `ph text` last read, and in which window.
static READ: Mutex<(i64, Vec<ReadLine>)> = Mutex::new((0, Vec::new()));

/// Words the window shows, read from its pixels on this PC (for videos, pictures,
/// anything `ph see` cannot name). Numbered for `ph tap`.
fn text(s: &mut Session, filter: &str) -> Result<String, String> {
    let f = front(s).ok_or("nothing in front")?;
    let got = call(s, "read_text", json!({ "window_id": f.id }))?;
    let lines: Vec<ReadLine> = got["lines"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|r| {
                    let n = |k: &str| r[k].as_i64().unwrap_or(0);
                    (r["text"].as_str().unwrap_or("").to_string(), n("x"), n("y"))
                })
                .collect()
        })
        .unwrap_or_default();
    let needle = filter.to_lowercase();
    let rows: Vec<String> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| needle.is_empty() || l.0.to_lowercase().contains(&needle))
        .take(60)
        .map(|(i, l)| format!("{} \"{}\"", i + 1, l.0.chars().take(90).collect::<String>()))
        .collect();
    *READ.lock().unwrap() = (f.id, lines);
    Ok(format!(
        "{} · {} lines read in {}ms (tap with `ph tap <number>`)\n{}",
        now(&Some(f)),
        rows.len(),
        got["ms"].as_u64().unwrap_or(0),
        rows.join("\n")
    ))
}

/// Clicks a line `ph text` read, by number or by its words (reads again if needed).
fn tap(s: &mut Session, what: &str) -> Result<String, String> {
    let f = front(s).ok_or("nothing in front")?;
    let find = |read: &(i64, Vec<ReadLine>)| -> Option<ReadLine> {
        if read.0 != f.id {
            return None;
        }
        match what.trim().parse::<usize>() {
            Ok(n) => read.1.get(n.wrapping_sub(1)).cloned(),
            Err(_) => {
                let needle = what.to_lowercase();
                read.1
                    .iter()
                    .find(|l| l.0.to_lowercase().contains(&needle))
                    .cloned()
            }
        }
    };
    let mut hit = find(&READ.lock().unwrap());
    if hit.is_none() && what.trim().parse::<usize>().is_err() {
        text(s, "")?;
        hit = find(&READ.lock().unwrap());
    }
    let (name, x, y) = hit.ok_or(format!("no \"{what}\" on screen; try `ph text`"))?;
    let before = front(s);
    call(
        s,
        "click",
        json!({ "window_id": f.id, "x": x, "y": y, "motion": "instant" }),
    )?;
    let (after, _) = settle(s, &before, CLICK_SETTLE);
    Ok(format!("tapped \"{name}\" · {}", now(&after)))
}

/// The number to click now for the item `ph see` showed as `n`.
fn resolve_number(n: i64, list: &[Item]) -> Result<i64, String> {
    let shown = SHOWN
        .lock()
        .unwrap()
        .iter()
        .find(|(i, _)| *i == n)
        .map(|(_, name)| name.clone());
    let Some(name) = shown else { return Ok(n) };
    if list.iter().any(|i| i.index == n && i.name == name) {
        return Ok(n);
    }
    list.iter()
        .find(|i| i.name == name)
        .map(|i| i.index)
        .ok_or(format!(
            "the page changed: \"{name}\" is gone; run `ph see` again"
        ))
}

fn scroll(s: &mut Session, rest: &[String]) -> Result<String, String> {
    let mut down = true;
    let mut speed = None;
    for w in rest {
        match w.to_lowercase().as_str() {
            "down" | "asagi" | "aşağı" => down = true,
            "up" | "yukari" | "yukarı" => down = false,
            n => {
                if let Ok(v) = n.parse::<usize>() {
                    speed = Some(v);
                }
            }
        }
    }
    let f = front(s).ok_or("nothing in front to scroll")?;
    if !allowed(&f.app) {
        return Err(format!("{} is not in the allow list", f.app));
    }
    let [l, t, r, b] = f.rect;
    let at = (((l + r) / 2) as i32, ((t + b) / 2 + (b - t) / 8) as i32);
    let what = motion::start(f.id as isize, at, down, speed);
    Ok(format!(
        "{what} · {} · `ph faster`, `ph slower`, `ph stop`",
        now(&Some(f))
    ))
}

/// (id, program path, title, [left, top, right, bottom]) of a window.
type FrontInfo = (i64, String, String, [i64; 4]);

#[cfg(windows)]
mod os {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, RECT};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    };
    pub fn front_window() -> i64 {
        unsafe { GetForegroundWindow().0 as i64 }
    }
    /// (id, program path, title, [left, top, right, bottom]) of the front window.
    pub fn front_info() -> Option<super::FrontInfo> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.0.is_null() {
                return None;
            }
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(hwnd, &mut buf).max(0) as usize;
            let title = String::from_utf16_lossy(&buf[..n]);
            let mut r = RECT::default();
            GetWindowRect(hwnd, &mut r).ok()?;
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut path = [0u16; 1024];
            let mut len = path.len() as u32;
            let named = QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &mut len,
            );
            let _ = CloseHandle(process);
            named.ok()?;
            let app = String::from_utf16_lossy(&path[..len as usize]);
            let rect = [r.left as i64, r.top as i64, r.right as i64, r.bottom as i64];
            Some((hwnd.0 as i64, app, title, rect))
        }
    }
}

#[cfg(not(windows))]
mod os {
    pub fn front_window() -> i64 {
        0
    }
    pub fn front_info() -> Option<super::FrontInfo> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_spares_the_ai_window() {
        assert!(keeps_open("Claude.exe"));
        assert!(keeps_open("WindowsTerminal.exe"));
        assert!(!keeps_open("notepad.exe"));
    }

    #[test]
    fn aliases_fold() {
        assert_eq!(canonical("aç"), "open");
        assert_eq!(canonical("KAYDIR"), "scroll");
        assert_eq!(canonical("hızlı"), "faster");
        assert_eq!(canonical("dur"), "stop");
        assert_eq!(canonical("nope"), "");
    }

    #[test]
    fn do_splits_steps_and_quotes() {
        let s = steps("open chrome; go youtube.com ;type \"merhaba dünya\"");
        assert_eq!(s.len(), 3);
        assert_eq!(s[0], vec!["open", "chrome"]);
        assert_eq!(s[2], vec!["type", "merhaba dünya"]);
    }

    #[test]
    fn reads_tree_lines() {
        let i = parse_item("    [42] Hyperlink \"Lofi müzik - 2 saat\" value=\"x\"").unwrap();
        assert_eq!(
            (i.index, i.role.as_str(), i.name.as_str()),
            (42, "Hyperlink", "Lofi müzik - 2 saat")
        );
        let j = parse_item("[3] Pane").unwrap();
        assert_eq!((j.index, j.name.as_str()), (3, ""));
        assert!(parse_item("no index").is_none());
    }

    #[test]
    fn click_by_number_follows_the_item_when_the_page_shifts() {
        let item = |index, name: &str| Item {
            index,
            role: "Hyperlink".into(),
            name: name.into(),
        };
        *SHOWN.lock().unwrap() = vec![(175, "Video".into())];
        // an ad came in: the video is now 184, 175 is something else
        let now = vec![item(175, ""), item(184, "Video")];
        assert_eq!(resolve_number(175, &now), Ok(184));
        assert!(resolve_number(175, &[item(175, "Reklam")]).is_err());
        assert_eq!(resolve_number(9, &now), Ok(9)); // never shown: taken as is
    }

    #[test]
    fn watch_words_match_whole_names() {
        assert!(name_matches("Atla", "Atla|Reklamı atla"));
        assert!(name_matches("Reklamı atla", "Atla|Reklamı atla"));
        assert!(name_matches("Skip Ad", "skip"));
        assert!(!name_matches("Gezinmeyi atla", "Atla|Reklamı atla"));
    }

    #[test]
    fn urls_vs_apps() {
        assert!(looks_like_url("youtube.com"));
        assert!(looks_like_url("https://x.y/z"));
        assert!(!looks_like_url("chrome"));
        assert!(!looks_like_url("notepad.exe"));
        assert!(!looks_like_url("hava durumu"));
        assert_eq!(
            short_app(r"C:\Program Files\Google\chrome.exe"),
            "chrome.exe"
        );
    }
}

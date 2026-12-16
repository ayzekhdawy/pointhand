// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Settings → Integrations: connect PointHand's MCP server to Claude
//! Desktop, Claude Code, Cursor, VS Code, Windsurf and Grok.
//!
//! - A client's own CLI is used when it has one (claude, grok), except in
//!   the Store build, which never runs other programs.
//! - Otherwise the client's config file is changed: a backup
//!   "<name>.pointhand-backup-<unix time>" is kept, only the "pointhand"
//!   entry is touched, the file is written atomically, and a file that is
//!   not valid JSON/TOML is left alone (the UI offers Copy config instead).
//! - Entries PointHand wrote carry "_pointhand": {"managed": true, ...}
//!   (TOML: a "# Managed by PointHand" comment). Only those are updated or
//!   removed; an entry the user wrote themselves is never overwritten.
//! - Before connecting, the bundled pointhand-mcp.exe must answer an MCP
//!   initialize + tools/list handshake.
//!
//! Config locations (checked against each client's documentation, 2026-12):
//! - Claude Desktop: %APPDATA%\Claude\claude_desktop_config.json, or the
//!   Microsoft Store package's LocalCache\Roaming\Claude folder.
//!   https://modelcontextprotocol.io/docs/develop/connect-local-servers
//! - Claude Code: claude mcp add --scope user. https://code.claude.com/docs/en/mcp
//! - Cursor: ~/.cursor/mcp.json. https://cursor.com/docs/context/mcp
//! - VS Code (Copilot): $COPILOT_HOME/mcp-config.json or
//!   ~/.copilot/mcp-config.json, "mcpServers".
//!   https://code.visualstudio.com/docs/copilot/reference/mcp-configuration
//! - Windsurf: ~/.config/devin/mcp_config.json (current), or the older
//!   ~/.codeium/windsurf/mcp_config.json when only that folder exists.
//!   https://docs.windsurf.com/windsurf/cascade/mcp
//! - Grok: grok mcp add, or ~/.grok/config.toml [mcp_servers.pointhand].
//!   https://docs.grok.com/build/features/mcp-servers

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

pub const NAME: &str = "pointhand";
pub const MARKER: &str = "_pointhand";
const TOML_MARK: &str = "# Managed by PointHand";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const SKILL: &str = include_str!("../../../skills/pointhand/SKILL.md");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientId {
    ClaudeDesktop,
    ClaudeCode,
    Cursor,
    VsCode,
    Windsurf,
    Grok,
}

pub const CLIENTS: [ClientId; 6] = [
    ClientId::ClaudeDesktop,
    ClientId::ClaudeCode,
    ClientId::Cursor,
    ClientId::VsCode,
    ClientId::Windsurf,
    ClientId::Grok,
];

impl ClientId {
    pub fn title(self) -> &'static str {
        match self {
            ClientId::ClaudeDesktop => "Claude Desktop",
            ClientId::ClaudeCode => "Claude Code",
            ClientId::Cursor => "Cursor",
            ClientId::VsCode => "VS Code",
            ClientId::Windsurf => "Windsurf",
            ClientId::Grok => "Grok App / Grok CLI",
        }
    }

    pub fn docs(self) -> &'static str {
        match self {
            ClientId::ClaudeDesktop => {
                "https://modelcontextprotocol.io/docs/develop/connect-local-servers"
            }
            ClientId::ClaudeCode => "https://code.claude.com/docs/en/mcp",
            ClientId::Cursor => "https://cursor.com/docs/context/mcp",
            ClientId::VsCode => {
                "https://code.visualstudio.com/docs/copilot/reference/mcp-configuration"
            }
            ClientId::Windsurf => "https://docs.windsurf.com/windsurf/cascade/mcp",
            ClientId::Grok => "https://docs.grok.com/build/features/mcp-servers",
        }
    }

    fn cli(self) -> Option<&'static str> {
        match self {
            ClientId::ClaudeCode => Some("claude"),
            ClientId::Grok => Some("grok"),
            _ => None,
        }
    }

    fn restart_hint(self) -> &'static str {
        match self {
            ClientId::ClaudeDesktop => "Quit Claude Desktop from its tray icon and open it again.",
            ClientId::ClaudeCode => "Start a new Claude Code session.",
            ClientId::Cursor => "Cursor picks it up in a moment; reload the window if it does not.",
            ClientId::VsCode => "Reload the VS Code window.",
            ClientId::Windsurf => "Refresh the MCP list in Windsurf, or restart it.",
            ClientId::Grok => "Start a new Grok session (or press r in the MCP tab).",
        }
    }

    /// Where the skill goes, for clients that read skills from a folder.
    fn skill_dir(self, home: &Path) -> Option<PathBuf> {
        match self {
            ClientId::ClaudeCode | ClientId::ClaudeDesktop => {
                Some(home.join(".claude").join("skills").join(NAME))
            }
            ClientId::Grok => Some(home.join(".grok").join("skills").join(NAME)),
            _ => None,
        }
    }
}

// ─── Locations ──────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// A JSON object with the servers under this key.
    Json(&'static str),
    Toml,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub path: PathBuf,
    pub format: Format,
}

/// The folders a target is computed from (from the environment, or set by
/// tests).
#[derive(Clone, Debug, Default)]
pub struct Dirs {
    pub home: PathBuf,
    pub appdata: PathBuf,
    pub localappdata: PathBuf,
    pub copilot_home: Option<PathBuf>,
}

impl Dirs {
    pub fn from_env() -> Option<Self> {
        let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
        let home = var("USERPROFILE").or_else(|| var("HOME"))?;
        Some(Self {
            appdata: var("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming")),
            localappdata: var("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData").join("Local")),
            copilot_home: var("COPILOT_HOME"),
            home,
        })
    }
}

fn claude_desktop_path(d: &Dirs) -> PathBuf {
    // The Microsoft Store build keeps %APPDATA% in its package folder.
    if let Ok(entries) = std::fs::read_dir(d.localappdata.join("Packages")) {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with("Claude_") {
                let dir = e.path().join("LocalCache").join("Roaming").join("Claude");
                if dir.is_dir() {
                    return dir.join("claude_desktop_config.json");
                }
            }
        }
    }
    d.appdata.join("Claude").join("claude_desktop_config.json")
}

fn windsurf_path(d: &Dirs) -> PathBuf {
    let current = d.home.join(".config").join("devin");
    let older = d.home.join(".codeium").join("windsurf");
    if !current.is_dir() && older.is_dir() {
        older.join("mcp_config.json")
    } else {
        current.join("mcp_config.json")
    }
}

/// The config file for a client; None when it is CLI-only (Claude Code).
pub fn target(id: ClientId, d: &Dirs) -> Option<Target> {
    let json = |path: PathBuf| {
        Some(Target {
            path,
            format: Format::Json("mcpServers"),
        })
    };
    match id {
        ClientId::ClaudeDesktop => json(claude_desktop_path(d)),
        ClientId::ClaudeCode => None,
        ClientId::Cursor => json(d.home.join(".cursor").join("mcp.json")),
        ClientId::VsCode => json(
            d.copilot_home
                .clone()
                .unwrap_or_else(|| d.home.join(".copilot"))
                .join("mcp-config.json"),
        ),
        ClientId::Windsurf => json(windsurf_path(d)),
        ClientId::Grok => Some(Target {
            path: d.home.join(".grok").join("config.toml"),
            format: Format::Toml,
        }),
    }
}

/// Whether the client looks installed: its config folder exists.
fn installed(id: ClientId, d: &Dirs) -> bool {
    match id {
        ClientId::ClaudeCode => d.home.join(".claude").is_dir() || find_cli("claude").is_some(),
        _ => target(id, d)
            .and_then(|t| t.path.parent().map(Path::is_dir))
            .unwrap_or(false),
    }
}

// ─── Entries ────────────────────────────────────────────────────────────────

pub fn entry(exe: &str, env: &Map<String, Value>) -> Value {
    let mut e = json!({ "command": exe, "args": [] });
    if !env.is_empty() {
        e["env"] = Value::Object(env.clone());
    }
    e[MARKER] = json!({ "managed": true, "version": VERSION });
    e
}

pub fn is_managed(v: &Value) -> bool {
    v.get(MARKER)
        .and_then(|m| m.get("managed"))
        .and_then(Value::as_bool)
        == Some(true)
}

const CONFLICT: &str =
    "A \"pointhand\" entry you added yourself is already there. Remove it, or use Copy config.";
const INVALID: &str =
    "This config file is not valid, so PointHand left it alone. Fix it, or use Copy config.";

/// A JSON value that keeps object keys in file order (serde_json's own
/// Value sorts them), so a config file only changes where PointHand's
/// entry is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum OVal {
    Null,
    Bool(bool),
    Num(serde_json::Number),
    Str(String),
    Arr(Vec<OVal>),
    Obj(IndexMap<String, OVal>),
}

type Obj = IndexMap<String, OVal>;

fn parse_object(text: Option<&str>) -> Result<Obj, String> {
    match text.map(str::trim) {
        None | Some("") => Ok(Obj::new()),
        Some(t) => match serde_json::from_str::<OVal>(t) {
            Ok(OVal::Obj(o)) => Ok(o),
            _ => Err(INVALID.to_string()),
        },
    }
}

fn to_value(v: &OVal) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// PointHand's entry with its keys in a readable order.
fn ordered(v: &Value) -> OVal {
    let mut o = Obj::new();
    if let Value::Object(m) = v {
        for k in ["command", "args", "env", MARKER] {
            if let Some(x) = m.get(k) {
                o.insert(
                    k.into(),
                    serde_json::from_value(x.clone()).unwrap_or(OVal::Null),
                );
            }
        }
        for (k, x) in m {
            if !o.contains_key(k) {
                o.insert(
                    k.clone(),
                    serde_json::from_value(x.clone()).unwrap_or(OVal::Null),
                );
            }
        }
    }
    OVal::Obj(o)
}

fn render(top: Obj) -> Result<String, String> {
    serde_json::to_string_pretty(&OVal::Obj(top))
        .map(|s| s + "\n")
        .map_err(|e| e.to_string())
}

/// Adds or updates PointHand's entry. Everything else keeps its order.
pub fn merge_json(text: Option<&str>, key: &str, new: &Value) -> Result<String, String> {
    let mut top = parse_object(text)?;
    let servers = top
        .entry(key.to_string())
        .or_insert_with(|| OVal::Obj(Obj::new()));
    let OVal::Obj(servers) = servers else {
        return Err(INVALID.into());
    };
    if let Some(old) = servers.get(NAME) {
        if !is_managed(&to_value(old)) {
            return Err(CONFLICT.into());
        }
    }
    servers.insert(NAME.into(), ordered(new));
    render(top)
}

/// Removes PointHand's managed entry; None when there is nothing to remove.
pub fn remove_json(text: Option<&str>, key: &str) -> Result<Option<String>, String> {
    let mut top = parse_object(text)?;
    let Some(OVal::Obj(servers)) = top.get_mut(key) else {
        return Ok(None);
    };
    if !servers.get(NAME).is_some_and(|v| is_managed(&to_value(v))) {
        return Ok(None);
    }
    servers.shift_remove(NAME);
    render(top).map(Some)
}

/// The command of PointHand's managed entry, if there is one.
pub fn managed_command_json(text: Option<&str>, key: &str) -> Option<String> {
    let top: Value = serde_json::from_str(text?).ok()?;
    let e = top.get(key)?.get(NAME)?;
    is_managed(e)
        .then(|| e.get("command").and_then(Value::as_str).map(str::to_string))
        .flatten()
}

fn toml_doc(text: Option<&str>) -> Result<toml_edit::DocumentMut, String> {
    text.unwrap_or("")
        .parse::<toml_edit::DocumentMut>()
        .map_err(|_| INVALID.to_string())
}

fn toml_managed(t: &toml_edit::Table) -> bool {
    t.decor()
        .prefix()
        .and_then(|p| p.as_str())
        .is_some_and(|p| p.contains(TOML_MARK))
}

pub fn merge_toml(
    text: Option<&str>,
    exe: &str,
    env: &Map<String, Value>,
) -> Result<String, String> {
    let mut doc = toml_doc(text)?;
    let servers = doc
        .entry("mcp_servers")
        .or_insert(toml_edit::table())
        .as_table_mut()
        .ok_or(INVALID)?;
    servers.set_implicit(true);
    if let Some(old) = servers.get(NAME) {
        if !old.as_table().is_some_and(toml_managed) {
            return Err(CONFLICT.into());
        }
    }
    let mut t = toml_edit::Table::new();
    t.insert("command", toml_edit::value(exe));
    t.insert("args", toml_edit::value(toml_edit::Array::new()));
    if !env.is_empty() {
        let mut it = toml_edit::InlineTable::new();
        for (k, v) in env {
            it.insert(k, v.as_str().unwrap_or_default().into());
        }
        t.insert("env", toml_edit::value(it));
    }
    t.decor_mut().set_prefix(format!(
        "\n{TOML_MARK} {VERSION}. Settings → Integrations in PointHand removes it.\n"
    ));
    servers.insert(NAME, toml_edit::Item::Table(t));
    Ok(doc.to_string())
}

pub fn remove_toml(text: Option<&str>) -> Result<Option<String>, String> {
    let mut doc = toml_doc(text)?;
    let Some(servers) = doc.get_mut("mcp_servers").and_then(|i| i.as_table_mut()) else {
        return Ok(None);
    };
    if !servers
        .get(NAME)
        .and_then(|i| i.as_table())
        .is_some_and(toml_managed)
    {
        return Ok(None);
    }
    servers.remove(NAME);
    Ok(Some(doc.to_string()))
}

pub fn managed_command_toml(text: Option<&str>) -> Option<String> {
    let doc = toml_doc(text).ok()?;
    let t = doc.get("mcp_servers")?.as_table()?.get(NAME)?.as_table()?;
    toml_managed(t)
        .then(|| {
            t.get("command")
                .and_then(|c| c.as_str())
                .map(str::to_string)
        })
        .flatten()
}

// ─── Files ──────────────────────────────────────────────────────────────────

pub fn backup_path(path: &Path, stamp: u64) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!("{name}.pointhand-backup-{stamp}"))
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn read_opt(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Could not read {}: {e}", path.display())),
    }
}

fn write_atomic(path: &Path, contents: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!("{name}.pointhand-tmp"));
    std::fs::write(&tmp, contents).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// Changes a config file through `change` (None = leave it). Keeps a backup
/// of the old file and returns its path.
pub fn edit_file(
    path: &Path,
    change: impl FnOnce(Option<&str>) -> Result<Option<String>, String>,
) -> Result<Option<PathBuf>, String> {
    let old = read_opt(path)?;
    let Some(new) = change(old.as_deref())? else {
        return Ok(None);
    };
    let backup = match &old {
        Some(text) => {
            let b = backup_path(path, now_secs());
            std::fs::write(&b, text).map_err(|e| e.to_string())?;
            Some(b)
        }
        None => None,
    };
    write_atomic(path, &new)?;
    Ok(backup)
}

fn file_connect(
    t: &Target,
    exe: &str,
    env: &Map<String, Value>,
) -> Result<Option<PathBuf>, String> {
    edit_file(&t.path, |old| match t.format {
        Format::Json(key) => merge_json(old, key, &entry(exe, env)).map(Some),
        Format::Toml => merge_toml(old, exe, env).map(Some),
    })
}

fn file_disconnect(t: &Target) -> Result<Option<PathBuf>, String> {
    edit_file(&t.path, |old| match t.format {
        Format::Json(key) => remove_json(old, key),
        Format::Toml => remove_toml(old),
    })
}

fn file_command(t: &Target) -> Option<String> {
    let text = read_opt(&t.path).ok().flatten();
    match t.format {
        Format::Json(key) => managed_command_json(text.as_deref(), key),
        Format::Toml => managed_command_toml(text.as_deref()),
    }
}

// ─── CLIs ───────────────────────────────────────────────────────────────────

/// A client CLI on PATH (claude.exe, or the npm claude.cmd).
fn find_cli(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for ext in ["exe", "cmd"] {
            let p = dir.join(format!("{name}.{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.stdin(Stdio::null())
}

fn run_cli(cli: &Path, args: &[String]) -> Result<String, String> {
    let out = quiet(&mut Command::new(cli))
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        Ok(text)
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(err
            .lines()
            .last()
            .unwrap_or("the command failed")
            .to_string())
    }
}

/// The arguments that add PointHand with a client's CLI.
pub fn cli_add_args(id: ClientId, exe: &str, env: &Map<String, Value>) -> Vec<String> {
    let mut a: Vec<String> = vec!["mcp".into(), "add".into()];
    if id == ClientId::ClaudeCode {
        a.extend(["--scope".into(), "user".into()]);
        for (k, v) in env {
            a.extend([
                "-e".into(),
                format!("{k}={}", v.as_str().unwrap_or_default()),
            ]);
        }
    }
    a.extend([NAME.into(), "--".into(), exe.into()]);
    a
}

pub fn cli_remove_args(id: ClientId) -> Vec<String> {
    let mut a: Vec<String> = vec!["mcp".into(), "remove".into()];
    if id == ClientId::ClaudeCode {
        a.extend(["--scope".into(), "user".into()]);
    }
    a.push(NAME.into());
    a
}

/// Whether the client's CLI lists a PointHand entry that runs our exe.
fn cli_has_ours(id: ClientId, cli: &Path) -> bool {
    let args: Vec<String> = match id {
        ClientId::ClaudeCode => vec!["mcp".into(), "get".into(), NAME.into()],
        _ => vec!["mcp".into(), "list".into(), "--json".into()],
    };
    run_cli(cli, &args).is_ok_and(|out| out.to_ascii_lowercase().contains("pointhand-mcp"))
}

/// The CLI to use for a client, if any. The Store build never runs one.
fn usable_cli(id: ClientId) -> Option<PathBuf> {
    if crate::updater::channel() == "store" {
        return None;
    }
    find_cli(id.cli()?)
}

// ─── Handshake ──────────────────────────────────────────────────────────────

/// Starts the server, sends initialize + tools/list, and returns how many
/// tools it lists.
pub fn handshake(exe: &Path, env: &Map<String, Value>) -> Result<usize, String> {
    let mut cmd = Command::new(exe);
    quiet(&mut cmd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env("POINTHAND_OVERLAY", "0");
    for (k, v) in env {
        cmd.env(k, v.as_str().unwrap_or_default());
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start {}: {e}", exe.display()))?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let (tx, rx) = std::sync::mpsc::channel::<Value>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });
    let messages = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "pointhand-settings", "version": VERSION}
        }}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    ];
    let mut result = Err("The MCP server did not answer in time".to_string());
    for m in &messages {
        if writeln!(stdin, "{m}").is_err() {
            result = Err("The MCP server closed early".into());
        }
    }
    let _ = stdin.flush();
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(v) if v.get("id") == Some(&json!(2)) => {
                result = v
                    .pointer("/result/tools")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .ok_or_else(|| "The MCP server answered without tools".to_string());
                break;
            }
            Ok(_) => continue,
            Err(_) => break,
        }
    }
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    result
}

// ─── Commands ───────────────────────────────────────────────────────────────

/// The bundled pointhand-mcp.exe (installer resources/mcp).
fn mcp_exe(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    // Store (MSIX): the app execution alias is a stable path across updates;
    // the package folder changes with every version.
    if crate::updater::channel() == "store" {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let alias = store_alias(Path::new(&local));
            if alias.exists() {
                return Ok(alias);
            }
        }
    }
    let exe = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("mcp")
        .join("pointhand-mcp.exe");
    if exe.is_file() {
        Ok(exe)
    } else {
        Err(
            "This build does not include pointhand-mcp.exe. Use Copy config with your own path."
                .into(),
        )
    }
}

/// The pointhand-mcp.exe app execution alias the MSIX package declares.
pub fn store_alias(localappdata: &Path) -> PathBuf {
    localappdata
        .join("Microsoft")
        .join("WindowsApps")
        .join("pointhand-mcp.exe")
}

/// POINTHAND_ALLOW from Settings → Agent → Allowed apps ("only" mode).
fn server_env() -> Map<String, Value> {
    let mut env = Map::new();
    if let Some(allow) = crate::apps_settings::current().allow_env() {
        env.insert("POINTHAND_ALLOW".into(), Value::String(allow));
    }
    env
}

#[derive(Debug, Serialize)]
pub struct IntegrationStatus {
    pub id: ClientId,
    pub name: &'static str,
    pub installed: bool,
    pub connected: bool,
    /// "cli", "file" or "copy".
    pub method: &'static str,
    pub path: Option<String>,
    pub docs: &'static str,
    pub skill: bool,
}

fn status_of(id: ClientId, d: &Dirs) -> IntegrationStatus {
    let cli = usable_cli(id);
    let t = target(id, d);
    let (method, connected) = match (&cli, &t) {
        (Some(c), _) => ("cli", cli_has_ours(id, c)),
        (None, Some(t)) => ("file", file_command(t).is_some()),
        (None, None) => ("copy", false),
    };
    IntegrationStatus {
        id,
        name: id.title(),
        installed: installed(id, d) || cli.is_some(),
        connected,
        method,
        path: t.map(|t| t.path.display().to_string()),
        docs: id.docs(),
        skill: id.skill_dir(&d.home).is_some(),
    }
}

#[tauri::command]
pub async fn integrations_status() -> Result<Vec<IntegrationStatus>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let d = Dirs::from_env().ok_or("no home folder")?;
        Ok(CLIENTS.iter().map(|id| status_of(*id, &d)).collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Debug, Serialize)]
pub struct Connected {
    pub tools: usize,
    pub backup: Option<String>,
    pub restart_hint: &'static str,
}

fn install_skill(id: ClientId, home: &Path) -> Result<(), String> {
    let Some(dir) = id.skill_dir(home) else {
        return Ok(());
    };
    let file = dir.join("SKILL.md");
    edit_file(&file, |old| {
        Ok((old != Some(SKILL)).then(|| SKILL.to_string()))
    })
    .map(|_| ())
}

fn connect_blocking(exe: PathBuf, id: ClientId, skill: bool) -> Result<Connected, String> {
    let d = Dirs::from_env().ok_or("no home folder")?;
    let env = server_env();
    let tools = handshake(&exe, &env)?;
    let exe_s = exe.display().to_string();
    let backup = if let Some(cli) =
        usable_cli(id).filter(|_| id == ClientId::ClaudeCode || env.is_empty())
    {
        // Replace an earlier PointHand entry; leave anyone else's alone.
        if cli_has_ours(id, &cli) {
            let _ = run_cli(&cli, &cli_remove_args(id));
        }
        run_cli(&cli, &cli_add_args(id, &exe_s, &env))?;
        None
    } else if let Some(t) = target(id, &d) {
        file_connect(&t, &exe_s, &env)?
    } else {
        return Err(format!(
            "{} has no config file PointHand can change. Use Copy config.",
            id.title()
        ));
    };
    if skill {
        install_skill(id, &d.home)?;
    }
    Ok(Connected {
        tools,
        backup: backup.map(|b| b.display().to_string()),
        restart_hint: id.restart_hint(),
    })
}

#[tauri::command]
pub async fn integration_connect(
    app: tauri::AppHandle,
    id: ClientId,
    skill: bool,
) -> Result<Connected, String> {
    let exe = mcp_exe(&app)?;
    tauri::async_runtime::spawn_blocking(move || connect_blocking(exe, id, skill))
        .await
        .map_err(|e| e.to_string())?
}

fn disconnect_blocking(id: ClientId, d: &Dirs) -> Result<(), String> {
    if let Some(cli) = usable_cli(id) {
        if cli_has_ours(id, &cli) {
            run_cli(&cli, &cli_remove_args(id))?;
        }
    }
    if let Some(t) = target(id, d) {
        file_disconnect(&t)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn integration_disconnect(id: ClientId) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let d = Dirs::from_env().ok_or("no home folder")?;
        disconnect_blocking(id, &d)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The config to paste by hand: JSON for most clients, TOML for Grok.
pub fn snippet(id: ClientId, exe: &str, env: &Map<String, Value>) -> String {
    if id == ClientId::Grok {
        let mut s = format!(
            "[mcp_servers.{NAME}]\ncommand = {}\nargs = []\n",
            toml_edit::value(exe)
        );
        if !env.is_empty() {
            s.push_str(&format!("\n[mcp_servers.{NAME}.env]\n"));
            for (k, v) in env {
                s.push_str(&format!(
                    "{k} = {}\n",
                    toml_edit::value(v.as_str().unwrap_or_default())
                ));
            }
        }
        return s;
    }
    let mut e = json!({ "command": exe, "args": [] });
    if !env.is_empty() {
        e["env"] = Value::Object(env.clone());
    }
    serde_json::to_string_pretty(&json!({ "mcpServers": { NAME: e } })).unwrap_or_default()
}

#[tauri::command]
pub fn integration_snippet(app: tauri::AppHandle, id: ClientId) -> String {
    let exe = mcp_exe(&app)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| r"C:\path\to\pointhand-mcp.exe".into());
    snippet(id, &exe, &server_env())
}

/// After an update or reinstall to another folder: point PointHand's file
/// entries at the current exe.
pub fn refresh_paths(app: &tauri::AppHandle) {
    let Ok(exe) = mcp_exe(app) else {
        return;
    };
    let Some(d) = Dirs::from_env() else {
        return;
    };
    let exe_s = exe.display().to_string();
    for id in CLIENTS {
        let Some(t) = target(id, &d) else { continue };
        if let Some(cmd) = file_command(&t) {
            if cmd != exe_s {
                let _ = file_connect(&t, &exe_s, &server_env());
            }
        }
    }
}

/// Uninstall: remove PointHand's entries from every client. Files keep their
/// other entries; backups stay where they are.
pub fn remove_all() {
    let Some(d) = Dirs::from_env() else {
        return;
    };
    for id in CLIENTS {
        if let Err(e) = disconnect_blocking(id, &d) {
            eprintln!("pointhand: could not remove the {} entry: {e}", id.title());
        }
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
use super::*;

fn env_allow() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("POINTHAND_ALLOW".into(), json!("notepad.exe"));
    m
}

fn tmp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ph-integ-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn json_merge_keeps_other_servers_and_their_order() {
    let old = r#"{"theme":"dark","mcpServers":{"zeta":{"command":"z"},"alpha":{"command":"a"}},"after":1}"#;
    let out = merge_json(
        Some(old),
        "mcpServers",
        &entry("C:\\PH\\pointhand-mcp.exe", &Map::new()),
    )
    .unwrap();
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["theme"], "dark");
    assert_eq!(v["after"], 1);
    assert_eq!(v["mcpServers"]["zeta"]["command"], "z");
    assert_eq!(
        v["mcpServers"]["pointhand"]["command"],
        "C:\\PH\\pointhand-mcp.exe"
    );
    assert!(is_managed(&v["mcpServers"]["pointhand"]));
    // Key order is kept: theme before mcpServers before after; zeta before alpha.
    let (t, m, a) = (
        out.find("theme").unwrap(),
        out.find("mcpServers").unwrap(),
        out.find("after").unwrap(),
    );
    assert!(t < m && m < a);
    assert!(out.find("zeta").unwrap() < out.find("alpha").unwrap());
}

#[test]
fn json_merge_creates_a_file_and_carries_the_marker_and_env() {
    let out = merge_json(None, "mcpServers", &entry("x.exe", &env_allow())).unwrap();
    let v: Value = serde_json::from_str(&out).unwrap();
    let e = &v["mcpServers"]["pointhand"];
    assert_eq!(e["env"]["POINTHAND_ALLOW"], "notepad.exe");
    assert_eq!(e[MARKER]["managed"], true);
    assert_eq!(e[MARKER]["version"], VERSION);
}

#[test]
fn json_never_overwrites_a_users_own_entry_or_an_invalid_file() {
    let mine = r#"{"mcpServers":{"pointhand":{"command":"node","args":["my.js"]}}}"#;
    assert!(
        merge_json(Some(mine), "mcpServers", &entry("x.exe", &Map::new()))
            .unwrap_err()
            .contains("yourself")
    );
    assert_eq!(remove_json(Some(mine), "mcpServers").unwrap(), None);
    assert!(merge_json(
        Some("{ not json"),
        "mcpServers",
        &entry("x.exe", &Map::new())
    )
    .unwrap_err()
    .contains("not valid"));
    assert!(merge_json(Some("[1,2]"), "mcpServers", &entry("x.exe", &Map::new())).is_err());
}

#[test]
fn json_update_and_remove_touch_only_the_managed_entry() {
    let first = merge_json(
        Some(r#"{"mcpServers":{"other":{"command":"o"}}}"#),
        "mcpServers",
        &entry("old.exe", &Map::new()),
    )
    .unwrap();
    assert_eq!(
        managed_command_json(Some(&first), "mcpServers").as_deref(),
        Some("old.exe")
    );
    let second = merge_json(Some(&first), "mcpServers", &entry("new.exe", &Map::new())).unwrap();
    assert_eq!(
        managed_command_json(Some(&second), "mcpServers").as_deref(),
        Some("new.exe")
    );
    let removed = remove_json(Some(&second), "mcpServers").unwrap().unwrap();
    let v: Value = serde_json::from_str(&removed).unwrap();
    assert!(v["mcpServers"].get("pointhand").is_none());
    assert_eq!(v["mcpServers"]["other"]["command"], "o");
    assert_eq!(remove_json(Some(&removed), "mcpServers").unwrap(), None);
}

#[test]
fn toml_merge_marks_updates_and_removes_only_its_table() {
    let old = "model = \"grok-4\"\n\n[mcp_servers.fs]\ncommand = \"npx\"\n";
    let out = merge_toml(Some(old), "C:\\PH\\pointhand-mcp.exe", &env_allow()).unwrap();
    assert!(out.contains(TOML_MARK));
    assert!(out.contains("model = \"grok-4\""));
    assert!(out.contains("[mcp_servers.fs]"));
    assert_eq!(
        managed_command_toml(Some(&out)).as_deref(),
        Some("C:\\PH\\pointhand-mcp.exe")
    );
    let again = merge_toml(Some(&out), "D:\\new.exe", &Map::new()).unwrap();
    assert_eq!(
        managed_command_toml(Some(&again)).as_deref(),
        Some("D:\\new.exe")
    );
    let gone = remove_toml(Some(&again)).unwrap().unwrap();
    assert!(!gone.contains("pointhand"));
    assert!(gone.contains("[mcp_servers.fs]"));
    let mine = "[mcp_servers.pointhand]\ncommand = \"node\"\n";
    assert!(merge_toml(Some(mine), "x.exe", &Map::new()).is_err());
    assert_eq!(remove_toml(Some(mine)).unwrap(), None);
    assert!(merge_toml(Some("[[broken"), "x.exe", &Map::new()).is_err());
}

#[test]
fn edit_file_backs_up_writes_atomically_and_leaves_invalid_files() {
    let d = tmp_dir("edit");
    let p = d.join("mcp.json");
    // New file: no backup.
    let b = edit_file(&p, |old| {
        merge_json(old, "mcpServers", &entry("a.exe", &Map::new())).map(Some)
    })
    .unwrap();
    assert!(b.is_none());
    assert!(p.is_file());
    // Existing file: a backup with the old text.
    let before = std::fs::read_to_string(&p).unwrap();
    let b = edit_file(&p, |old| {
        merge_json(old, "mcpServers", &entry("b.exe", &Map::new())).map(Some)
    })
    .unwrap()
    .unwrap();
    assert!(b
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("mcp.json.pointhand-backup-"));
    assert_eq!(std::fs::read_to_string(&b).unwrap(), before);
    assert!(!d.join("mcp.json.pointhand-tmp").exists());
    // Invalid file: refused, untouched, no backup.
    let bad = d.join("bad.json");
    std::fs::write(&bad, "{oops").unwrap();
    assert!(edit_file(&bad, |old| merge_json(
        old,
        "mcpServers",
        &entry("a.exe", &Map::new())
    )
    .map(Some))
    .is_err());
    assert_eq!(std::fs::read_to_string(&bad).unwrap(), "{oops");
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn targets_follow_each_clients_documented_location() {
    let d = tmp_dir("dirs");
    let dirs = Dirs {
        home: d.join("home"),
        appdata: d.join("roaming"),
        localappdata: d.join("local"),
        copilot_home: None,
    };
    let path = |id| target(id, &dirs).map(|t| t.path);
    assert_eq!(
        path(ClientId::ClaudeDesktop),
        Some(
            d.join("roaming")
                .join("Claude")
                .join("claude_desktop_config.json")
        )
    );
    assert_eq!(path(ClientId::ClaudeCode), None);
    assert_eq!(
        path(ClientId::Cursor),
        Some(d.join("home").join(".cursor").join("mcp.json"))
    );
    assert_eq!(
        path(ClientId::VsCode),
        Some(d.join("home").join(".copilot").join("mcp-config.json"))
    );
    assert_eq!(
        path(ClientId::Windsurf),
        Some(
            d.join("home")
                .join(".config")
                .join("devin")
                .join("mcp_config.json")
        )
    );
    assert_eq!(target(ClientId::Grok, &dirs).unwrap().format, Format::Toml);
    // The older Windsurf folder is used when only it exists.
    std::fs::create_dir_all(d.join("home").join(".codeium").join("windsurf")).unwrap();
    assert_eq!(
        path(ClientId::Windsurf),
        Some(
            d.join("home")
                .join(".codeium")
                .join("windsurf")
                .join("mcp_config.json")
        )
    );
    // Claude Desktop from the Microsoft Store.
    let pkg = d
        .join("local")
        .join("Packages")
        .join("Claude_abc123")
        .join("LocalCache")
        .join("Roaming")
        .join("Claude");
    std::fs::create_dir_all(&pkg).unwrap();
    assert_eq!(
        path(ClientId::ClaudeDesktop),
        Some(pkg.join("claude_desktop_config.json"))
    );
    // COPILOT_HOME wins for VS Code.
    let dirs2 = Dirs {
        copilot_home: Some(d.join("cp")),
        ..dirs.clone()
    };
    assert_eq!(
        target(ClientId::VsCode, &dirs2).map(|t| t.path),
        Some(d.join("cp").join("mcp-config.json"))
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn cli_arguments_and_snippets() {
    let add = cli_add_args(
        ClientId::ClaudeCode,
        "C:\\PH\\pointhand-mcp.exe",
        &env_allow(),
    );
    assert_eq!(
        add,
        [
            "mcp",
            "add",
            "--scope",
            "user",
            "-e",
            "POINTHAND_ALLOW=notepad.exe",
            "pointhand",
            "--",
            "C:\\PH\\pointhand-mcp.exe"
        ]
    );
    assert_eq!(
        cli_add_args(ClientId::Grok, "x.exe", &Map::new()),
        ["mcp", "add", "pointhand", "--", "x.exe"]
    );
    assert_eq!(
        cli_remove_args(ClientId::ClaudeCode),
        ["mcp", "remove", "--scope", "user", "pointhand"]
    );
    let j: Value = serde_json::from_str(&snippet(ClientId::Cursor, "x.exe", &env_allow())).unwrap();
    assert_eq!(
        j["mcpServers"]["pointhand"]["env"]["POINTHAND_ALLOW"],
        "notepad.exe"
    );
    assert!(j["mcpServers"]["pointhand"].get(MARKER).is_none());
    let t = snippet(ClientId::Grok, "C:\\PH\\pointhand-mcp.exe", &env_allow());
    let doc: toml_edit::DocumentMut = t.parse().unwrap();
    assert_eq!(
        doc["mcp_servers"]["pointhand"]["command"].as_str(),
        Some("C:\\PH\\pointhand-mcp.exe")
    );
    assert_eq!(
        doc["mcp_servers"]["pointhand"]["env"]["POINTHAND_ALLOW"].as_str(),
        Some("notepad.exe")
    );
}

#[test]
fn skill_is_written_once_with_consent() {
    let d = tmp_dir("skill");
    install_skill(ClientId::ClaudeCode, &d).unwrap();
    let f = d
        .join(".claude")
        .join("skills")
        .join("pointhand")
        .join("SKILL.md");
    assert_eq!(std::fs::read_to_string(&f).unwrap(), SKILL);
    install_skill(ClientId::ClaudeCode, &d).unwrap();
    assert_eq!(
        std::fs::read_dir(f.parent().unwrap()).unwrap().count(),
        1,
        "no backup when unchanged"
    );
    install_skill(ClientId::Cursor, &d).unwrap();
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn store_builds_point_clients_at_the_execution_alias() {
    let p = store_alias(Path::new("C:\\Users\\me\\AppData\\Local"));
    assert!(
        p.ends_with("Microsoft/WindowsApps/pointhand-mcp.exe")
            || p.ends_with("Microsoft\\WindowsApps\\pointhand-mcp.exe")
    );
}

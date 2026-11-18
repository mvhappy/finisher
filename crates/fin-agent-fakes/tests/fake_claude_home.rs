//! `fake-claude` on the user's own home (plan 7D Task 19, owner decision 2026-11-14): what the
//! user keeps there reaches `system/init` as on 2.1.321 (Task 19 Step 0), so the relaxed init
//! check is tested against something.

mod common;

use common::*;
use serde_json::{Value, json};

fn mcp_config(dir: &Dir) -> String {
    let p = dir.write(
        "mcp.json",
        &json!({"mcpServers": {"finisher": {"type": "sdk", "name": "finisher"}}}),
    );
    p.to_string_lossy().into_owned()
}

/// The first init of a session in `dir` (its config dir planted), the SDK server left unanswered.
fn first_init(dir: &Dir, extra: &[&str]) -> Value {
    first_init_in(dir, extra, &dir.0)
}

fn first_init_in(dir: &Dir, extra: &[&str], cwd: &std::path::Path) -> Value {
    let mut cmd = command(dir, Some(json!({"mcpTimeoutMs": 200})), extra, &[]);
    cmd.current_dir(cwd);
    let mut f = Fake::spawn(cmd);
    f.user("go");
    let init = loop {
        let l = f.read();
        if l["subtype"] == "init" {
            break l;
        }
    };
    f.finish();
    init
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_user_home_reaches_init() {
    let dir = Dir::new("home");
    let cfg = dir.path("config");
    for d in ["skills/userskill", "skills/not-a-skill", "agents"] {
        std::fs::create_dir_all(cfg.join(d)).unwrap();
    }
    std::fs::write(
        cfg.join("skills/userskill/SKILL.md"),
        "---\nname: userskill\n---\n",
    )
    .unwrap();
    std::fs::write(cfg.join("agents/reviewer.md"), "---\nname: reviewer\n---\n").unwrap();
    std::fs::write(
        cfg.join(".claude.json"),
        json!({"mcpServers": {"usersrv": {"type": "stdio", "command": "x"}, "finisher": {"type": "stdio", "command": "y"}}}).to_string(),
    )
    .unwrap();
    std::fs::write(
        cfg.join("settings.json"),
        json!({"enabledPlugins": {"tool@market": true, "off@market": false}}).to_string(),
    )
    .unwrap();
    let mcp = mcp_config(&dir);
    let init = first_init(&dir, &["--mcp-config", &mcp]);
    assert_eq!(strings(&init["skills"])[0], "userskill");
    assert!(!strings(&init["skills"]).contains(&"not-a-skill".to_owned()));
    assert_eq!(strings(&init["slash_commands"])[0], "userskill");
    assert!(strings(&init["agents"]).contains(&"reviewer".to_owned()));
    assert!(strings(&init["agents"]).contains(&"Explore".to_owned()));
    let plugins = init["plugins"].as_array().unwrap();
    assert_eq!(plugins[0]["source"], "tool@market");
    assert!(plugins.iter().all(|p| p["source"] != "off@market"));
    // The user's server, `pending` at the first init (Step 0); one named like a `--mcp-config`
    // server is shadowed by it (spec §8.6.2's reserved name).
    assert_eq!(
        init["mcp_servers"],
        json!([
            {"name": "usersrv", "status": "pending", "source": "user"},
            {"name": "finisher", "status": "failed", "source": "sdk"},
        ])
    );
    // Without `--mcp-config` the user's `finisher` is listed as theirs.
    let bare = first_init(&dir, &[]);
    let names: Vec<_> = bare["mcp_servers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["name"].clone(), s["source"].clone()))
        .collect();
    assert!(
        names.contains(&(json!("finisher"), json!("user"))),
        "{names:?}"
    );
}

#[test]
fn auto_memory_is_keyed_by_the_git_root_and_off_by_setting() {
    let dir = Dir::new("memory");
    std::fs::create_dir_all(dir.path(".git")).unwrap();
    let ws = dir.path("workspace/s1");
    std::fs::create_dir_all(&ws).unwrap();
    // The working directory is below the git root: memory is the root's, not the cwd's.
    let init = first_init_in(&dir, &[], &ws);
    let slug: String = dir
        .0
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let want = dir
        .path("config")
        .join("projects")
        .join(&slug)
        .join("memory");
    assert_eq!(
        init["memory_paths"]["auto"],
        format!("{}/", want.to_string_lossy())
    );
    // The user's own setting turns it off.
    std::fs::create_dir_all(dir.path("config")).unwrap();
    std::fs::write(
        dir.path("config/settings.json"),
        r#"{"autoMemoryEnabled": false}"#,
    )
    .unwrap();
    assert!(first_init_in(&dir, &[], &ws).get("memory_paths").is_none());
}

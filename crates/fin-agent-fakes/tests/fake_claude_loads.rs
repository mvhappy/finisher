//! `fake-claude` loads what a real CLI would from the paths it is given and reports every
//! planted canary it read (plan 7D Task 14: the matrix of Task 0 Step 3; Task 19 Step 0: the
//! project's memory files and `.mcp.json` follow `--setting-sources`).

mod common;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use common::{BASE_ARGS, BIN, Dir};
use serde_json::Value;

/// A planted tree: the user's home (signed in), a separate config dir, and a project whose
/// workspace is the working directory.
struct Planted {
    dir: Dir,
}

impl Planted {
    fn new() -> Planted {
        let p = Planted {
            dir: Dir::new("loads"),
        };
        for (rel, tag) in [
            ("CLAUDE.md", "above_memory"),
            ("p/CLAUDE.md", "project_memory"),
            ("p/CLAUDE.local.md", "project_local_memory"),
            ("p/AGENTS.md", "project_agents"),
            ("p/.claude/settings.json", "project_settings_above"),
            ("p/workspace/s1/CLAUDE.md", "workspace_memory"),
            ("p/workspace/s1/AGENTS.md", "workspace_agents"),
            ("p/workspace/s1/.claude/settings.json", "project_settings"),
            (
                "p/workspace/s1/.claude/settings.local.json",
                "local_settings",
            ),
            ("p/workspace/s1/.claude/CLAUDE.md", "dot_claude_memory"),
            ("p/workspace/s1/CLAUDE.local.md", "workspace_local_memory"),
            ("p/workspace/s1/.mcp.json", "project_mcp"),
            ("p/.mcp.json", "project_mcp_above"),
            ("home/.claude/settings.json", "home_settings"),
            ("home/.claude/CLAUDE.md", "home_memory"),
            ("home/.claude.json", "home_state"),
        ] {
            p.plant(rel, tag);
        }
        // The sign-in holds a credential, not a canary; the config dir is empty.
        p.write("home/.claude/.credentials.json", "{}");
        std::fs::create_dir_all(p.path("cfg")).unwrap();
        p
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path(rel)
    }

    fn write(&self, rel: &str, text: &str) {
        let f = self.path(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }

    fn plant(&self, rel: &str, tag: &str) {
        self.write(rel, &format!("{{\"note\": \"FIN_CANARY_{tag}\"}}"));
    }

    /// Runs the fake in the workspace with `args` and `env` (nothing else), stdin closed;
    /// returns the canaries it reports and every load it made.
    fn run(&self, args: &[&str], env: &[(&str, PathBuf)]) -> (BTreeSet<String>, Vec<Value>) {
        let observed = self.path("observed.json");
        let _ = std::fs::remove_file(&observed);
        let mut cmd = Command::new(BIN);
        cmd.args(BASE_ARGS)
            .args(args)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("FAKE_CLAUDE_OBSERVED", &observed)
            .current_dir(self.path("p/workspace/s1"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        for (k, v) in env {
            cmd.env(k, v);
        }
        // A freshly copied binary can be briefly busy; this one is cargo's own.
        let status = cmd.status().expect("run fake-claude");
        assert!(status.code().is_some(), "{status:?}");
        let raw = std::fs::read_to_string(&observed).unwrap();
        let rec = serde_json::from_str::<Vec<Value>>(&raw)
            .unwrap()
            .pop()
            .unwrap();
        let canaries = rec["canaries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                c["canary"]
                    .as_str()
                    .unwrap()
                    .trim_start_matches("FIN_CANARY_")
                    .to_owned()
            })
            .collect();
        (canaries, rec["loads"].as_array().unwrap().clone())
    }
}

fn set(tags: &[&str]) -> BTreeSet<String> {
    tags.iter().map(|t| (*t).to_owned()).collect()
}

/// Where each applying load came from (`cwd`, `config`, `home`, ...), without repeats.
fn places(loads: &[Value]) -> BTreeSet<String> {
    applied(loads)
        .map(|l| l["where"].as_str().unwrap().to_owned())
        .collect()
}

/// The loads the flags let apply (their content is used when the file is there).
fn applied(loads: &[Value]) -> impl Iterator<Item = &Value> {
    loads.iter().filter(|l| l["applies"] == true)
}

/// The attempts the flags did not apply: `(op, where, file, status)`.
fn attempted(loads: &[Value]) -> Vec<(String, String, String, Value)> {
    loads
        .iter()
        .filter(|l| l["applies"] == false)
        .map(|l| {
            let s = |k: &str| l[k].as_str().unwrap().to_owned();
            (s("op"), s("where"), s("file"), l["status"].clone())
        })
        .collect()
}

/// The `.claude/` subdirectories Task 0 saw the CLI list in the working directory and every
/// parent (plan 7D Facts, `--setting-sources`).
const LISTED: [&str; 5] = ["agents", "commands", "output-styles", "skills", "workflows"];

/// What Task 0 recorded for `--setting-sources user` and `--restricted` alike: the working
/// directory's two settings files read (not applied), `.claude/<listed>` listed in the working
/// directory and in every parent up to `/`.
fn assert_task0_attempts(p: &Planted, loads: &[Value]) {
    let got = attempted(loads);
    let reads: Vec<_> = got.iter().filter(|a| a.0 == "read").collect();
    assert_eq!(
        reads
            .iter()
            .map(|a| (a.1.as_str(), a.2.as_str(), a.3.clone()))
            .collect::<Vec<_>>(),
        vec![
            ("cwd", ".claude/settings.json", serde_json::json!("ok")),
            (
                "cwd",
                ".claude/settings.local.json",
                serde_json::json!("ok")
            ),
        ],
        "{loads:#?}"
    );
    let depth = p.path("p/workspace/s1").ancestors().count();
    for n in 0..depth {
        let at = if n == 0 {
            "cwd".to_owned()
        } else {
            format!("cwd+{n}")
        };
        for sub in LISTED {
            let file = format!(".claude/{sub}");
            assert!(
                got.iter()
                    .any(|a| a.0 == "list" && a.1 == at && a.2 == file),
                "{at} {file} not listed: {loads:#?}"
            );
        }
    }
    assert_eq!(got.len(), reads.len() + depth * LISTED.len(), "{loads:#?}");
}

#[test]
fn a_bare_launch_loads_every_planted_source() {
    let p = Planted::new();
    let (got, _) = p.run(&[], &[("HOME", p.path("home"))]);
    // Memory files up the tree, the project's settings and `.mcp.json`, the user's settings,
    // memory and state in `$HOME/.claude`: all of it, and nothing of the sign-in home.
    assert_eq!(
        got,
        set(&[
            "above_memory",
            "project_memory",
            "project_local_memory",
            "project_agents",
            "project_settings_above",
            "workspace_memory",
            "workspace_local_memory",
            "workspace_agents",
            "dot_claude_memory",
            "project_settings",
            "local_settings",
            "project_mcp",
            "project_mcp_above",
            "home_settings",
            "home_memory",
            "home_state",
        ])
    );
}

#[test]
fn finishers_launch_lets_nothing_planted_through() {
    let p = Planted::new();
    // The flags and environment Finisher gives since plan 7D Task 19: the user's own home as
    // `HOME` (no `CLAUDE_CONFIG_DIR`), `--setting-sources user`, no `--strict-mcp-config`, no
    // `CLAUDE_CODE_DISABLE_CLAUDE_MDS` (verified on 2.1.321, Task 19 Step 0).
    let env = [("HOME", p.path("home"))];
    let (got, loads) = p.run(&["--setting-sources", "user"], &env);
    // The user's own configuration applies; nothing the workspace, the project or a parent holds.
    assert_eq!(
        got,
        set(&["home_settings", "home_memory", "home_state"]),
        "{loads:#?}"
    );
    assert_eq!(places(&loads), set(&["config", "home"]), "{loads:#?}");
    let files: BTreeSet<&str> = applied(&loads)
        .map(|l| l["file"].as_str().unwrap())
        .collect();
    assert_eq!(
        files,
        [
            ".claude.json",
            ".credentials.json",
            "CLAUDE.md",
            "settings.json"
        ]
        .into()
    );
    // ... also with `enableAllProjectMcpServers: true` in the user's settings (Step 0, run B).
    p.write(
        "home/.claude/settings.json",
        "{\"enableAllProjectMcpServers\": true, \"note\": \"FIN_CANARY_home_settings\"}",
    );
    let (again, _) = p.run(&["--setting-sources", "user"], &env);
    assert_eq!(again, got);
    // ... while the reads Task 0 saw are still attempted (the workspace's planted settings are
    // read, not applied), and the parents' `.claude/` listed.
    assert_task0_attempts(&p, &loads);
}

#[test]
fn restricted_reads_no_configuration_but_the_state_and_the_sign_in() {
    let p = Planted::new();
    let env = [
        ("HOME", p.path("home")),
        ("CLAUDE_CONFIG_DIR", p.path("cfg")),
        ("CLAUDE_CODE_DISABLE_CLAUDE_MDS", PathBuf::from("1")),
    ];
    let (got, loads) = p.run(&["--restricted"], &env);
    assert_eq!(got, set(&[]));
    assert_eq!(applied(&loads).count(), 2, "{loads:#?}");
    assert_eq!(places(&loads), set(&["config"]));
    assert_task0_attempts(&p, &loads);
}

#[cfg(unix)]
#[test]
fn a_denied_attempt_is_recorded_and_the_cli_carries_on() {
    use std::os::unix::fs::PermissionsExt;
    let p = Planted::new();
    // The project's `.claude/` (a parent of the workspace) holds a skill; the workspace's own
    // settings file is refused: the way the sandbox's `deny_read` shows.
    p.plant("p/.claude/skills/x/SKILL.md", "project_skill");
    let skills = p.path("p/.claude/skills");
    let settings = p.path("p/workspace/s1/.claude/settings.json");
    for f in [&skills, &settings] {
        std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o000)).unwrap();
    }
    if std::fs::read(&settings).is_ok() {
        return; // root reads anything
    }
    let env = [
        ("HOME", p.path("home")),
        ("CLAUDE_CONFIG_DIR", p.path("cfg")),
        ("CLAUDE_CODE_DISABLE_CLAUDE_MDS", PathBuf::from("1")),
    ];
    let (got, loads) = p.run(&["--setting-sources", "user", "--strict-mcp-config"], &env);
    std::fs::set_permissions(&skills, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(got, set(&[]));
    let denied = serde_json::json!({"unreadable": "PermissionDenied"});
    let got = attempted(&loads);
    let find = |op: &str, at: &str, file: &str| {
        got.iter()
            .find(|a| a.0 == op && a.1 == at && a.2 == file)
            .map(|a| a.3.clone())
    };
    assert_eq!(
        find("read", "cwd", ".claude/settings.json"),
        Some(denied.clone())
    );
    assert_eq!(
        find("read", "cwd", ".claude/settings.local.json"),
        Some("ok".into())
    );
    assert_eq!(find("list", "cwd+2", ".claude/skills"), Some(denied));
    assert_eq!(
        find("list", "cwd+2", ".claude/agents"),
        Some("absent".into())
    );
}

#[test]
fn each_switch_turns_off_its_own_sources() {
    let p = Planted::new();
    let home = [("HOME", p.path("home"))];
    // `CLAUDE_CODE_DISABLE_CLAUDE_MDS=1` alone: every memory file is unread, settings still load.
    let mut env = home.to_vec();
    env.push(("CLAUDE_CODE_DISABLE_CLAUDE_MDS", PathBuf::from("1")));
    let (got, _) = p.run(&[], &env);
    assert_eq!(
        got,
        set(&[
            "project_settings_above",
            "project_settings",
            "local_settings",
            "project_mcp",
            "project_mcp_above",
            "home_settings",
            "home_state"
        ])
    );
    // `--setting-sources user` alone (Task 19 Step 0): the project's and local settings, its
    // memory files and every `.mcp.json` are unread; the user's own load.
    let (got, _) = p.run(&["--setting-sources", "user"], &home);
    for no in [
        "project_settings",
        "local_settings",
        "project_mcp",
        "project_mcp_above",
        "project_memory",
        "workspace_memory",
        "workspace_local_memory",
        "dot_claude_memory",
        "workspace_agents",
    ] {
        assert!(!got.contains(no), "{no}");
    }
    assert!(got.contains("home_settings") && got.contains("home_memory"));
    // `--setting-sources user,project`: the project's memory and `.mcp.json`, not `local`'s.
    let (got, _) = p.run(&["--setting-sources", "user,project"], &home);
    assert!(got.contains("project_mcp") && got.contains("workspace_memory"));
    assert!(!got.contains("workspace_local_memory") && !got.contains("local_settings"));
    // `--strict-mcp-config` alone: `.mcp.json` is unread.
    let (got, _) = p.run(&["--strict-mcp-config"], &home);
    assert!(!got.contains("project_mcp") && got.contains("project_settings"));
}

#[cfg(unix)]
#[test]
fn an_unreadable_file_is_reported_not_loaded() {
    use std::os::unix::fs::PermissionsExt;
    let p = Planted::new();
    let f = p.path("p/CLAUDE.md");
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&f).is_ok() {
        return; // root reads anything
    }
    let (got, loads) = p.run(&[], &[("HOME", p.path("home"))]);
    assert!(!got.contains("project_memory"));
    let hit = loads
        .iter()
        .find(|l| l["where"] == "cwd+2" && l["file"] == "CLAUDE.md")
        .unwrap();
    assert_eq!(hit["status"]["unreadable"], "PermissionDenied");
    assert_eq!(hit["applies"], true);
}

#[test]
fn a_bare_launch_applies_what_it_reads() {
    let p = Planted::new();
    let (_, loads) = p.run(&[], &[("HOME", p.path("home"))]);
    let hit = loads
        .iter()
        .find(|l| l["op"] == "read" && l["where"] == "cwd" && l["file"] == ".claude/settings.json")
        .unwrap();
    assert_eq!(
        (&hit["status"], &hit["applies"]),
        (&"ok".into(), &true.into())
    );
    // `--setting-sources user`: the same read, attempted and read, does not apply.
    let (got, loads) = p.run(&["--setting-sources", "user"], &[("HOME", p.path("home"))]);
    let hit = loads
        .iter()
        .find(|l| l["op"] == "read" && l["where"] == "cwd" && l["file"] == ".claude/settings.json")
        .unwrap();
    assert_eq!(
        (&hit["status"], &hit["applies"]),
        (&"ok".into(), &false.into())
    );
    assert!(!got.contains("project_settings"));
}

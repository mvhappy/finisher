//! The CLI's own home as 2.1.321 finds it (plan 7D Task 19 Step 0): the configuration directory
//! is `$CLAUDE_CONFIG_DIR`, else `$HOME/.claude`; the state file `.claude.json` is inside it
//! when the variable is set, else `$HOME/.claude.json`. What the user keeps there reaches every
//! session (the owner decision of 2026-11-14), so the fake lists it in `system/init` as the
//! real CLI does: the user's skills (`<config>/skills/<name>/SKILL.md`), subagent definitions
//! (`<config>/agents/<name>.md`), MCP servers (`.claude.json` `mcpServers`, `source: "user"`,
//! `pending` at the first init, Step 0; one named like a `--mcp-config` server is shadowed by
//! it) and plugins (`settings.json` `enabledPlugins`). A sign-in is `<config>/.credentials.json`
//! (the Linux file store).

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// `$CLAUDE_CONFIG_DIR`, else `$HOME/.claude`.
pub fn config_dir() -> Option<PathBuf> {
    env_path("CLAUDE_CONFIG_DIR").or_else(|| env_path("HOME").map(|h| h.join(".claude")))
}

/// `$CLAUDE_CONFIG_DIR/.claude.json`, else `$HOME/.claude.json` (Step 0, run Eg).
pub fn state_file() -> Option<PathBuf> {
    match env_path("CLAUDE_CONFIG_DIR") {
        Some(c) => Some(c.join(".claude.json")),
        None => env_path("HOME").map(|h| h.join(".claude.json")),
    }
}

/// Whether the home holds a sign-in (`<config>/.credentials.json`).
pub fn signed_in() -> bool {
    config_dir().is_some_and(|c| c.join(".credentials.json").is_file())
}

fn json_file(p: &Path) -> Value {
    std::fs::read_to_string(p)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null)
}

/// The names of `dir`'s entries that `keep` accepts, sorted (`keep` maps an entry to its name).
fn names(dir: &Path, keep: impl Fn(&Path) -> Option<String>) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| keep(&e.path()))
        .collect();
    out.sort();
    out
}

/// The user's skills: `<config>/skills/<name>/SKILL.md`.
pub fn skills() -> Vec<String> {
    let Some(c) = config_dir() else { return vec![] };
    names(&c.join("skills"), |p| {
        p.join("SKILL.md")
            .is_file()
            .then(|| p.file_name()?.to_str().map(str::to_owned))?
    })
}

/// The user's subagent definitions: `<config>/agents/<name>.md`.
pub fn agents() -> Vec<String> {
    let Some(c) = config_dir() else { return vec![] };
    names(&c.join("agents"), |p| {
        (p.extension()? == "md").then(|| p.file_stem()?.to_str().map(str::to_owned))?
    })
}

/// The user's settings file (`<config>/settings.json`), or null.
pub fn user_settings() -> Value {
    config_dir().map_or(Value::Null, |c| json_file(&c.join("settings.json")))
}

/// The user's MCP servers in `init.mcp_servers` order, less those `shadowed` names
/// (`--mcp-config`'s win).
pub fn mcp_servers(shadowed: &[String]) -> Vec<Value> {
    let Some(f) = state_file() else { return vec![] };
    let Value::Object(servers) = json_file(&f)["mcpServers"].clone() else {
        return vec![];
    };
    servers
        .keys()
        .filter(|n| !shadowed.contains(n))
        .map(|n| json!({"name": n, "status": "pending", "source": "user"}))
        .collect()
}

/// The user's enabled plugins (`settings.json` `enabledPlugins: {"<name>@<market>": true}`).
pub fn plugins() -> Vec<Value> {
    let Some(c) = config_dir() else { return vec![] };
    let Value::Object(on) = user_settings()["enabledPlugins"].clone() else {
        return vec![];
    };
    on.iter()
        .filter(|(_, v)| **v == Value::Bool(true))
        .map(|(k, _)| {
            let name = k.split('@').next().unwrap_or(k);
            json!({"name": name, "path": c.join("plugins").join(name).to_string_lossy(), "source": k})
        })
        .collect()
}

/// The folder auto memory is keyed by: the nearest ancestor of `cwd` holding `.git` (Step 0:
/// `memory_paths.auto` is `<config>/projects/<encoded git root>/memory/`), else `cwd`.
pub fn memory_root(cwd: &Path) -> PathBuf {
    cwd.ancestors()
        .find(|d| d.join(".git").exists())
        .unwrap_or(cwd)
        .to_path_buf()
}

/// `p` as 2.1.321 names a folder under `projects/`: every character but `[A-Za-z0-9]` as `-`.
pub fn encode(p: &Path) -> String {
    p.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

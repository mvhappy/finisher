//! Plan 7G Task 1: the flag contract of the 7G commands (Decisions 1–2), the codes 7G reserves,
//! and the size of the map. Every later 7G task adds its command to `TABLE` below; a row of
//! `registry_agent.rs` that the table does not list fails here.

mod support;

use std::collections::BTreeSet;

use serde_json::Value;
use support::{fin, real_tempdir, repo_root};

/// One 7G command: what the registry must say and what the flag guard must do with it.
struct Row {
    name: &'static str,
    /// A project write through `tx.commit`.
    write: bool,
    /// Changes anything at all.
    mutates: bool,
    /// Listed in `flag_guard::PLANS_DRY_RUN` (a non-write that plans its own dry run).
    plans_dry_run: bool,
    /// `flag_guard::honours_idem_key`: `--idem-key`/`FIN_CALL` is sent on.
    honours_idem_key: bool,
}

const fn row(
    name: &'static str,
    write: bool,
    mutates: bool,
    plans_dry_run: bool,
    honours_idem_key: bool,
) -> Row {
    Row {
        name,
        write,
        mutates,
        plans_dry_run,
        honours_idem_key,
    }
}

/// Decisions 1 and 2: `apply` and `asset.update` are project writes (they plan, so they honour
/// `--dry-run` and `--idem-key`); `workspace.gc` and `note` change something else, and
/// `workspace.gc` lists what it would delete under `--dry-run`; the rest read.
const TABLE: &[Row] = &[
    row("apply", true, true, false, true),
    row("asset.update", true, true, false, true),
    row("workspace.gc", false, true, true, false),
    row("workspace.ls", false, false, false, false),
    row("note", false, true, false, false),
    row("context", false, false, false, false),
    row("budget", false, false, false, false),
    row("guide", false, false, false, false),
];

fn source(rel: &str) -> String {
    std::fs::read_to_string(repo_root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The string literals of `const <name>: &[&str] = &[ … ];` in `text`, comments left out.
fn str_list(text: &str, name: &str) -> Vec<String> {
    let start = text
        .find(&format!("const {name}: &[&str] = &["))
        .unwrap_or_else(|| panic!("no const {name}"));
    let body = &text[start..];
    let body = &body[..body
        .find("];")
        .unwrap_or_else(|| panic!("{name} does not end"))];
    body.lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .flat_map(|l| {
            l.split('"')
                .skip(1)
                .step_by(2)
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect()
}

fn registry() -> Value {
    let (_guard, dir) = real_tempdir();
    let r = fin(&dir, &dir, &["schema", "--registry"]);
    assert_eq!(r.code, 0, "{}", r.stdout);
    r.json
}

/// The commands `registry_agent.rs` declares (`name: "…"` of each row).
fn declared_rows() -> BTreeSet<String> {
    source("crates/fin/src/registry_agent.rs")
        .lines()
        .filter_map(|l| l.trim().strip_prefix("name: \""))
        .filter_map(|l| l.split('"').next())
        .map(str::to_string)
        .collect()
}

#[test]
fn new_7g_rows_flags() {
    let reg = registry();
    let commands = reg["commands"].as_array().unwrap();
    let guard = source("crates/fin/src/flag_guard.rs");
    let plans = str_list(&guard, "PLANS_DRY_RUN");
    let no_key = str_list(&guard, "NO_IDEM_KEY");

    // A row of the 7G registry table the flag table does not know fails.
    for name in declared_rows() {
        assert!(
            TABLE.iter().any(|r| r.name == name),
            "{name} is in registry_agent.rs but not in cli_7g_flags.rs TABLE: add its row"
        );
    }
    let mut checked = 0;
    for r in TABLE {
        let Some(c) = commands.iter().find(|c| c["name"] == r.name) else {
            continue; // not built yet: its task adds the command, the row is checked from then
        };
        checked += 1;
        assert_eq!(c["write"], r.write, "{}: write", r.name);
        assert_eq!(c["mutates"], r.mutates, "{}: mutates", r.name);
        assert_eq!(
            plans.iter().any(|p| p == r.name),
            r.plans_dry_run,
            "{}: PLANS_DRY_RUN",
            r.name
        );
        let honours = r.write && !no_key.iter().any(|p| p == r.name);
        assert_eq!(honours, r.honours_idem_key, "{}: honours_idem_key", r.name);
    }
    eprintln!(
        "7G rows present in the registry: {checked} of {}",
        TABLE.len()
    );
    // A write's flags only make sense for a command that mutates.
    for r in TABLE {
        assert!(!r.write || r.mutates, "{}: a write mutates", r.name);
        assert!(
            !r.plans_dry_run || (!r.write && r.mutates),
            "{}: plans_dry_run is for non-write mutators",
            r.name
        );
    }
}

#[test]
fn codes_reserved() {
    let agent = source("crates/fin/src/output_codes_agent.rs");
    let validation = str_list(&agent, "AGENT_VALIDATION_CODES");
    let ts = source("apps/finisherd/src/console/exit-codes.ts");
    for code in ["ASSET_UPDATE_INVALID", "GUIDE_TOPIC_UNKNOWN"] {
        assert!(
            validation.iter().any(|c| c == code),
            "{code}: exit 3 in output_codes_agent.rs"
        );
        assert!(
            ts.contains(&format!("\"{code}\"")),
            "{code}: in console/exit-codes.ts"
        );
    }
}

#[test]
fn map_margin_recorded() {
    let (_guard, dir) = real_tempdir();
    let run = fin(&dir, &dir, &[]);
    assert_eq!(run.code, 0, "{}", run.stdout);
    let tokens = run.stdout.len() / 4;
    // The number `TASKS.md` records as the map's margin under 1,500 tokens.
    eprintln!(
        "map: {} chars, {tokens} tokens (chars/4), margin {}",
        run.stdout.len(),
        1500 - tokens as i64
    );
    assert!(tokens < 1500, "map is {tokens} tokens");
}

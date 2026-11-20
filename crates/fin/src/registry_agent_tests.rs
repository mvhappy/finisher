//! `registry_agent.rs`'s unit tests: the flag contract of the 7G commands (plan 7G Decisions 1
//! and 2). Every later 7G task adds its command to `AGENT7G_COMMANDS` and its row to `TABLE`
//! below; a row the table does not list fails here, however the registry file builds it.

use super::*;
use crate::{flag_guard, registry};

/// One 7G command: what its registry row must say and what the flag guard must do with it.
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

/// The flags a registry row must carry for its table row.
fn check(c: &Command, r: &Row) {
    assert_eq!(c.write, r.write, "{}: write", c.name);
    assert_eq!(c.mutates, r.mutates, "{}: mutates", c.name);
    assert_eq!(
        flag_guard::PLANS_DRY_RUN.contains(&c.name),
        r.plans_dry_run,
        "{}: PLANS_DRY_RUN",
        c.name
    );
    assert_eq!(
        flag_guard::honours_idem_key(c),
        r.honours_idem_key,
        "{}: honours_idem_key",
        c.name
    );
}

/// Each row of `AGENT7G_COMMANDS` is in the table and says what the table says; and each table
/// row, wherever its command is registered (`asset.update` may sit beside `asset.add` in
/// `registry.rs`), is checked once its task adds it. Rows not built yet are skipped.
#[test]
fn new_7g_rows_flags() {
    for c in AGENT7G_COMMANDS {
        let r = TABLE.iter().find(|r| r.name == c.name).unwrap_or_else(|| {
            panic!(
                "{} is in AGENT7G_COMMANDS but not in registry_agent_tests.rs TABLE: add its row",
                c.name
            )
        });
        check(c, r);
    }
    for r in TABLE {
        if let Some(c) = registry::commands().find(|c| c.name == r.name) {
            check(c, r);
        }
    }
}

/// The table itself is coherent, and a name in it is a 7G command only once.
#[test]
fn the_table_makes_sense() {
    for (i, r) in TABLE.iter().enumerate() {
        // A write's flags only make sense for a command that mutates.
        assert!(!r.write || r.mutates, "{}: a write mutates", r.name);
        assert!(
            !r.plans_dry_run || (!r.write && r.mutates),
            "{}: plans_dry_run is for non-write mutators",
            r.name
        );
        assert_eq!(
            r.honours_idem_key, r.write,
            "{}: only a write honours a key",
            r.name
        );
        assert!(
            TABLE[..i].iter().all(|o| o.name != r.name),
            "{}: listed twice",
            r.name
        );
    }
}

/// The 7G rows are chained into the registry (`commands()`), once each.
#[test]
fn rows_are_in_the_registry_once() {
    for c in AGENT7G_COMMANDS {
        let n = registry::commands().filter(|r| r.name == c.name).count();
        assert_eq!(n, 1, "{}: in registry::commands() {n} times", c.name);
    }
}

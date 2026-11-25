//! The flag contract of the 7G commands (plan 7G Decisions 1 and 2): what each one's registry row
//! (in its feature module, `registry/<feature>.rs`) and the flag guard must say.

use super::Command;
use crate::{flag_guard, registry};

/// One 7G command: what its registry row must say and what the flag guard must do with it.
struct Row {
    name: &'static str,
    /// A project write through `tx.commit`.
    write: bool,
    /// Changes anything at all.
    mutates: bool,
    /// Marked `Mark::PlansDryRun` (a non-write that plans its own dry run).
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
        c.has(crate::registry::Mark::PlansDryRun),
        r.plans_dry_run,
        "{}: Mark::PlansDryRun",
        c.name
    );
    assert_eq!(
        flag_guard::honours_idem_key(c),
        r.honours_idem_key,
        "{}: honours_idem_key",
        c.name
    );
}

/// Each table row's command is registered once and says what the table says.
#[test]
fn new_7g_rows_flags() {
    for r in TABLE {
        let rows: Vec<&Command> = registry::commands().filter(|c| c.name == r.name).collect();
        assert_eq!(rows.len(), 1, "{}: in registry::commands() once", r.name);
        check(rows[0], r);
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

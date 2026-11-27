//! What a row brings with it (arch D54 Task 6, #230): adding a command is its feature module
//! (plus its handler and output type); everything else that lists commands is checked here
//! against the rows.

use std::collections::BTreeSet;

use super::commands;

/// `batch` and `apply` type each step by its command (`edit_out.rs`'s `steps!`): that list is
/// exactly the composable rows, so a new composable command cannot go untyped there.
#[test]
fn steps_are_the_composable_rows() {
    let composable: BTreeSet<&str> = commands()
        .filter(|c| c.composable)
        .map(|c| c.name)
        .collect();
    let steps: BTreeSet<&str> = crate::commands::edit::out::STEP_CMDS
        .iter()
        .copied()
        .collect();
    let missing: Vec<_> = composable.difference(&steps).collect();
    let extra: Vec<_> = steps.difference(&composable).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "steps! (commands/edit_out.rs) and the composable rows differ: missing {missing:?}, \
         extra {extra:?}"
    );
    assert_eq!(
        crate::commands::edit::out::STEP_CMDS.len(),
        steps.len(),
        "steps! lists a command twice"
    );
}

/// Every row has a sample (the parse, flag-guard and `--idem-key` tests run it); exactly the
/// composable rows have round-trip examples (`every_composable_command_round_trips` runs them).
#[test]
fn rows_carry_their_samples_and_examples() {
    for c in commands() {
        assert!(!c.sample.trim().is_empty(), "{}: no sample", c.name);
        assert_eq!(
            !c.examples.is_empty(),
            c.composable,
            "{}: a composable row has examples, any other none",
            c.name
        );
    }
}

/// Review O3 (8C Task 20b): `analysis.run` submits jobs and may start model downloads, so it is
/// an `act` (mutates), as `models.fetch` is; never a write or composable.
#[test]
fn analysis_run_mutates() {
    let row = commands()
        .find(|c| c.name == "analysis.run")
        .expect("analysis.run");
    assert!(row.mutates && !row.write && !row.composable);
}

//! Command names across versions (#727): name sets never merge or split (`repointed`), and the
//! alias window (`window`): no spelling of a living command dropped, a running one retired only
//! in a higher major (0.x: minor), a retired one never revived, no rename without an alias.

use fin_plugin_api::CommandContribution;
use fin_plugin_api::command_history::{
    ChangeReason, NameSet, may_retire, prev_sets, repointed, sets_of, window,
};
use semver::Version;
use serde_json::json;

/// Commands as `(name, [(alias, state)])`.
fn cmds(list: &[(&str, &[(&str, &str)])]) -> Vec<CommandContribution> {
    list.iter()
        .map(|(name, aliases)| {
            serde_json::from_value(json!({
                "name": name, "title": "t", "args": { "type": "object" },
                "aliases": aliases.iter().map(|(n, s)| json!({ "name": n, "state": s })).collect::<Vec<_>>(),
            }))
            .unwrap()
        })
        .collect()
}

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

/// `(reason, name, command)` of `window` from `prev` at `pv` to `next` at `nv`.
fn changes(
    pv: &str,
    prev: &[(&str, &[(&str, &str)])],
    nv: &str,
    next: &[(&str, &[(&str, &str)])],
    history: bool,
) -> Vec<(ChangeReason, String, String)> {
    let sets = sets_of([cmds(prev).as_slice()]);
    window(
        &v(pv),
        &prev_sets(&cmds(prev)),
        &v(nv),
        &cmds(next),
        history.then_some(sets.as_slice()),
    )
    .into_iter()
    .map(|c| (c.reason, c.name, c.command))
    .collect()
}

#[test]
fn sets_join_a_command_s_names_across_versions() {
    let v1 = cmds(&[("tidy", &[]), ("sort", &[])]);
    let v2 = cmds(&[("sweep", &[("tidy", "live")]), ("sort", &[])]);
    let sets = sets_of([v1.as_slice(), v2.as_slice()]);
    assert_eq!(sets.len(), 2);
    let sweep = sets.iter().find(|s| s.command == "sweep").unwrap();
    assert_eq!(
        sweep
            .spellings
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["sweep", "tidy"]
    );
}

#[test]
fn a_spelling_never_moves_to_another_command() {
    let sets = sets_of([cmds(&[("a", &[("z", "live")]), ("c", &[])]).as_slice()]);
    // Unchanged, a rename keeping its alias, a new command: nothing moves.
    assert!(repointed(&sets, &cmds(&[("a", &[("z", "live")]), ("c", &[])])).is_empty());
    assert!(repointed(&sets, &cmds(&[("b", &[("a", "live"), ("z", "retired")])])).is_empty());
    assert!(repointed(&sets, &cmds(&[("a", &[]), ("new", &[])])).is_empty());
    // `z` given to `c` (joins two sets).
    let moved = repointed(&sets, &cmds(&[("a", &[]), ("c", &[("z", "live")])]));
    assert_eq!(
        moved
            .iter()
            .map(|m| (m.name.as_str(), m.command.as_str(), m.was.as_str()))
            .collect::<Vec<_>>(),
        [("z", "c", "a")]
    );
    // `z` given to a new command while `a` keeps its set (splits it).
    let moved = repointed(&sets, &cmds(&[("a", &[]), ("d", &[("z", "live")])]));
    assert_eq!((moved[0].name.as_str(), moved[0].was.as_str()), ("z", "a"));
    // `z` as a command of its own (splits it too), and `c` folded into `a` (joins two sets).
    assert_eq!(
        repointed(&sets, &cmds(&[("a", &[]), ("z", &[])]))[0].name,
        "z"
    );
    let moved = repointed(&sets, &cmds(&[("a", &[("c", "retired")])]));
    assert_eq!((moved[0].name.as_str(), moved[0].was.as_str()), ("c", "c"));
    // The set's own command holds it even when listed second.
    let moved = repointed(&sets, &cmds(&[("d", &[("z", "live")]), ("a", &[])]));
    assert_eq!(moved[0].command, "d");
    // No history: nothing to compare.
    assert!(repointed(&[NameSet::default()], &cmds(&[("a", &[])])).is_empty());
}

#[test]
fn retiring_needs_a_higher_major_or_in_0x_minor() {
    assert!(may_retire(&v("1.4.0"), &v("2.0.0")));
    assert!(!may_retire(&v("1.4.0"), &v("1.5.0")));
    assert!(may_retire(&v("0.3.2"), &v("0.4.0")));
    assert!(may_retire(&v("0.3.2"), &v("1.0.0")));
    assert!(!may_retire(&v("0.3.2"), &v("0.3.3")));
}

#[test]
fn the_window() {
    use ChangeReason::*;
    let s = |r, n: &str, c: &str| (r, n.to_string(), c.to_string());
    let tidy: &[(&str, &[(&str, &str)])] = &[("tidy", &[("clean", "live"), ("neat", "retired")])];
    // A rename keeping the old name live, and retiring a live alias at a major: fine.
    assert!(
        changes(
            "1.0.0",
            tidy,
            "1.1.0",
            &[(
                "sweep",
                &[("tidy", "live"), ("clean", "live"), ("neat", "retired")]
            )],
            true
        )
        .is_empty()
    );
    assert!(
        changes(
            "1.0.0",
            tidy,
            "2.0.0",
            &[("tidy", &[("clean", "retired"), ("neat", "retired")])],
            true
        )
        .is_empty()
    );
    // Retiring in a minor, dropping an alias, reviving a retired one.
    assert_eq!(
        changes(
            "1.0.0",
            tidy,
            "1.1.0",
            &[("tidy", &[("clean", "retired")])],
            true
        ),
        [s(RetiredEarly, "clean", "tidy"), s(Dropped, "neat", "tidy")]
    );
    assert_eq!(
        changes(
            "1.0.0",
            tidy,
            "2.0.0",
            &[("tidy", &[("clean", "live"), ("neat", "live")])],
            true
        ),
        [s(Revived, "neat", "tidy")]
    );
    // A rename dropping the old name (the set lives on through `clean`), and renaming into a
    // retired alias in a minor.
    assert_eq!(
        changes(
            "1.0.0",
            tidy,
            "1.1.0",
            &[("sweep", &[("clean", "live"), ("neat", "retired")])],
            true
        ),
        [s(Dropped, "tidy", "sweep")]
    );
    assert_eq!(
        changes(
            "0.2.0",
            tidy,
            "0.2.1",
            &[(
                "sweep",
                &[("tidy", "retired"), ("clean", "live"), ("neat", "retired")]
            )],
            true
        ),
        [s(RetiredEarly, "tidy", "sweep")]
    );
    // A plain rename: with the history (the publish gate) it is `noAlias`; a removal alone is not.
    let plain: &[(&str, &[(&str, &str)])] = &[("tidy", &[])];
    assert_eq!(
        changes("1.0.0", plain, "1.1.0", &[("sweep", &[])], true),
        [s(NoAlias, "tidy", "sweep")]
    );
    assert!(changes("1.0.0", plain, "1.1.0", &[("sweep", &[])], false).is_empty());
    assert!(
        changes(
            "1.0.0",
            &[("tidy", &[]), ("sort", &[])],
            "1.1.0",
            &[("sort", &[])],
            true
        )
        .is_empty()
    );
}

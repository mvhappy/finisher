//! Command names across versions (#727): name sets never merge or split (`repointed`), and the
//! alias window (`window`): no spelling of a living command dropped, a running one retired only
//! in a higher major (0.x: minor), a retired one never revived, no rename without an alias,
//! and at the publish gate a removal only where a retire is, declared or not (#747).

use fin_plugin_api::CommandContribution;
use std::collections::BTreeSet;

use fin_plugin_api::command_history::{
    ChangeReason, Gate, NameSet, may_retire, prev_sets, renamed_refusal, repointed, sets_of, window,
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
    removing(pv, prev, nv, next, history.then_some(&[]))
}

/// [`changes`] at the publish gate (`Some`), with the commands declared removed.
fn removing(
    pv: &str,
    prev: &[(&str, &[(&str, &str)])],
    nv: &str,
    next: &[(&str, &[(&str, &str)])],
    removes: Option<&[&str]>,
) -> Vec<(ChangeReason, String, String)> {
    let sets = sets_of([cmds(prev).as_slice()]);
    let removes: Option<BTreeSet<String>> =
        removes.map(|r| r.iter().map(|s| s.to_string()).collect());
    window(
        &v(pv),
        &prev_sets(&cmds(prev)),
        &v(nv),
        &cmds(next),
        removes.as_ref().map(|removes| Gate {
            history: &sets,
            removes,
        }),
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
    // A plain rename: with the history (the publish gate) it is `noAlias`, in a minor also a
    // removal too early (#747); a removal alone in a major is not refused.
    let plain: &[(&str, &[(&str, &str)])] = &[("tidy", &[])];
    assert_eq!(
        changes("1.0.0", plain, "2.0.0", &[("sweep", &[])], true),
        [s(NoAlias, "tidy", "sweep")]
    );
    assert_eq!(
        changes("1.0.0", plain, "1.1.0", &[("sweep", &[])], true),
        [s(NoAlias, "tidy", "sweep"), s(RemovedEarly, "tidy", "tidy")]
    );
    assert!(changes("1.0.0", plain, "1.1.0", &[("sweep", &[])], false).is_empty());
    let two: &[(&str, &[(&str, &str)])] = &[("tidy", &[]), ("sort", &[])];
    assert!(changes("1.0.0", two, "2.0.0", &[("sort", &[])], true).is_empty());
    assert!(changes("0.3.0", two, "0.4.0", &[("sort", &[])], true).is_empty());
}

#[test]
fn removals_are_held_to_the_retire_window_and_may_be_declared() {
    use ChangeReason::*;
    let s = |r, n: &str, c: &str| (r, n.to_string(), c.to_string());
    let prev: &[(&str, &[(&str, &str)])] = &[("tidy", &[("clean", "live")]), ("sort", &[])];
    let swept: &[(&str, &[(&str, &str)])] = &[("sort", &[]), ("sweep", &[])];
    // Declared in a major: neither a rename without an alias nor early.
    assert!(removing("1.0.0", prev, "2.0.0", swept, Some(&["tidy"])).is_empty());
    assert!(removing("0.3.0", prev, "0.4.0", swept, Some(&["tidy"])).is_empty());
    // Declared in a minor or patch: too early, declared or not.
    for nv in ["1.1.0", "1.0.1", "0.3.1"] {
        let pv = if nv.starts_with('0') {
            "0.3.0"
        } else {
            "1.0.0"
        };
        assert_eq!(
            removing(pv, prev, nv, swept, Some(&["tidy"])),
            [s(RemovedEarly, "tidy", "tidy")],
            "{nv}"
        );
    }
    // A plain removal (no new command) in a minor is too early; in a major it passes.
    let sorted: &[(&str, &[(&str, &str)])] = &[("sort", &[])];
    assert_eq!(
        removing("1.0.0", prev, "1.1.0", sorted, Some(&[])),
        [s(RemovedEarly, "tidy", "tidy")]
    );
    assert!(removing("1.0.0", prev, "2.0.0", sorted, Some(&[])).is_empty());
    // Undeclared in a major while a new command appears: still `noAlias`.
    assert_eq!(
        removing("1.0.0", prev, "2.0.0", swept, Some(&[])),
        [s(NoAlias, "tidy", "sweep")]
    );
    // The wrong set: a declared command that did not go (still there, or never there), and the
    // one that went stays undeclared.
    assert_eq!(
        removing("1.0.0", prev, "2.0.0", swept, Some(&["sort", "nope"])),
        [
            s(NoAlias, "tidy", "sweep"),
            s(NotRemoved, "nope", "nope"),
            s(NotRemoved, "sort", "sort"),
        ]
    );
    // An alias is not the command: `clean` names `tidy`, which is what is declared.
    assert_eq!(
        removing("1.0.0", prev, "2.0.0", swept, Some(&["clean"])),
        [s(NoAlias, "tidy", "sweep"), s(NotRemoved, "clean", "clean")]
    );
    // The host's plan holds no removal (no gate): nothing changes for updates already published.
    assert!(removing("1.0.0", prev, "1.0.1", sorted, None).is_empty());
}

#[test]
fn the_fix_offers_both_remedies() {
    let refusal = |pv: &str, nv: &str, next: &[(&str, &[(&str, &str)])]| {
        let prev: &[(&str, &[(&str, &str)])] = &[("tidy", &[])];
        let sets = sets_of([cmds(prev).as_slice()]);
        let none = BTreeSet::new();
        let changes = window(
            &v(pv),
            &prev_sets(&cmds(prev)),
            &v(nv),
            &cmds(next),
            Some(Gate {
                history: &sets,
                removes: &none,
            }),
        );
        renamed_refusal("@acme/tool", nv, pv, &changes)
    };
    let r = refusal("1.0.0", "2.0.0", &[("sweep", &[])]);
    assert!(r.fix.contains("alias"), "{}", r.fix);
    assert!(r.fix.contains("--removes <name>"), "{}", r.fix);
    assert_eq!(
        r.message,
        "@acme/tool 2.0.0 renames tidy to sweep without an alias against 1.0.0"
    );
    let r = refusal("1.0.0", "1.1.0", &[]);
    assert_eq!(r.details["changes"][0]["reason"], "removedEarly");
    assert!(r.fix.contains("higher major version"), "{}", r.fix);
    assert!(r.fix.contains("--removes <name>"), "{}", r.fix);
}

#[test]
fn a_full_spelling_declared_removed_is_told_to_use_the_bare_name() {
    let prev = cmds(&[("tidy", &[])]);
    let sets = sets_of([prev.as_slice()]);
    let removes: BTreeSet<String> = ["plugin:@acme/tool/tidy".to_string()].into();
    let changes = window(
        &v("1.0.0"),
        &prev_sets(&prev),
        &v("2.0.0"),
        &[],
        Some(Gate {
            history: &sets,
            removes: &removes,
        }),
    );
    let r = renamed_refusal("@acme/tool", "2.0.0", "1.0.0", &changes);
    assert_eq!(r.details["changes"][0]["reason"], "notRemoved");
    assert!(r.fix.contains("bare command name"), "{}", r.fix);
}

#[test]
fn file_commands_join_the_name_history() {
    // File commands share the command namespace (8L Decision 1): the host's and the registry's
    // record of a plugin's names holds them, without aliases, beside its commands.
    let manifest = json!({
        "version": "1.2.0",
        "contributes": {
            "commands": [{ "name": "tidy", "title": "t", "args": { "type": "object" } }],
            "fileCommands": [
                { "name": "import-srt", "title": "t", "direction": "import",
                  "accepts": ["application/x-subrip"], "args": { "type": "object" } },
                { "name": "export-edl", "title": "t", "direction": "export",
                  "produces": ["text/x-edl"], "args": { "type": "object" } }
            ]
        }
    });
    let (version, commands) =
        fin_plugin_api::command_history::commands_of_manifest(manifest.to_string().as_bytes())
            .unwrap();
    assert_eq!(version, v("1.2.0"));
    let names: Vec<&str> = commands.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["tidy", "import-srt", "export-edl"]);
    assert!(commands.iter().all(|c| c.aliases.is_empty()));
    // Their names form sets as a command's do: a later version offering `import-srt` as the
    // alias of another command would merge two sets, which is refused.
    let sets = sets_of([commands.as_slice()]);
    let next = cmds(&[("tidy", &[("import-srt", "live")])]);
    let moved = repointed(&sets, &next);
    assert_eq!(moved.len(), 1, "{moved:?}");
}

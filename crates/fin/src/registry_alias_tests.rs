use std::collections::BTreeMap;
use std::ffi::OsString;

use serde_json::{Value, json};

use super::*;
use crate::registry::{Command, commands};

const fn row(name: &'static str, group: &'static str, aliases: &'static [Alias]) -> Command {
    Command {
        ord: 0,
        name,
        group,
        args: "",
        summary: "",
        write: false,
        mutates: false,
        composable: false,
        schema: || Value::Null,
        id: None,
        aliases,
        output: crate::registry_output::Output::Untyped,
        marks: &[],
        sample: "",
        examples: &[],
    }
}

/// `item.insert` was `clip.put` (live) and, before that, `clip.place` (retired); `look` has a
/// one-word alias `peek`.
const ROWS: &[Command] = &[
    row(
        "item.insert",
        "item",
        &[
            Alias {
                name: "clip.put",
                state: AliasState::Live,
            },
            Alias {
                name: "clip.place",
                state: AliasState::Retired,
            },
        ],
    ),
    row("item.delete", "item", &[]),
    row(
        "look",
        "read",
        &[Alias {
            name: "peek",
            state: AliasState::Live,
        }],
    ),
];

fn argv(line: &str) -> Vec<OsString> {
    std::iter::once("fin")
        .chain(line.split_whitespace())
        .map(OsString::from)
        .collect()
}

fn text(args: &[OsString]) -> String {
    args.iter()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

fn rewrite(line: &str) -> Result<(String, Option<Value>), fin_core::CoreError> {
    let cli = crate::commands::lines::command_line();
    rewrite_in(ROWS, &cli, &argv(line)).map(|(args, notice)| (text(&args), notice))
}

#[test]
fn resolve_names_current_live_retired_and_unknown() {
    assert!(
        matches!(resolve_in(ROWS, "item.insert"), Resolved::Current(c) if c.name == "item.insert")
    );
    assert!(matches!(
        resolve_in(ROWS, "clip.put"),
        Resolved::Alias(c, a) if c.name == "item.insert" && a.name == "clip.put"
    ));
    assert!(matches!(
        resolve_in(ROWS, "clip.place"),
        Resolved::Retired(c, a) if c.name == "item.insert" && a.name == "clip.place"
    ));
    assert!(matches!(
        resolve_in(ROWS, "clip.nothing"),
        Resolved::Unknown
    ));
}

#[test]
fn a_live_alias_is_rewritten_across_groups() {
    let (line, notice) = rewrite("clip put --track t1 --at 0").unwrap();
    assert_eq!(line, "item insert --track t1 --at 0");
    assert_eq!(
        notice,
        Some(json!({ "command": "clip.put", "use": "item.insert" }))
    );
    // A one-word alias becomes the current words.
    let (line, notice) = rewrite("peek --at 1s").unwrap();
    assert_eq!(line, "look --at 1s");
    assert_eq!(notice.unwrap()["use"], "look");
}

#[test]
fn global_flags_before_the_words_are_kept() {
    for (given, want) in [
        ("--branch b clip put", "--branch b item insert"),
        ("--branch=b clip put", "--branch=b item insert"),
        (
            "--dry-run --timeline tl1 clip put",
            "--dry-run --timeline tl1 item insert",
        ),
        (
            "--project p --idem-key k peek",
            "--project p --idem-key k look",
        ),
        // A flag value that spells a command is a value, not the command.
        ("--branch clip put", "--branch clip put"),
    ] {
        let (line, _) = rewrite(given).unwrap();
        assert_eq!(line, want, "{given}");
    }
}

#[test]
fn current_unknown_and_quoted_words_are_left_alone() {
    for line in [
        "item insert --track t1",
        "item delete c1",
        "clip nothing",
        "-- clip put",
        "",
        "look clip put",
    ] {
        assert_eq!(rewrite(line).unwrap(), (line.to_string(), None), "{line}");
    }
}

#[test]
fn a_retired_alias_is_command_retired_with_the_new_words() {
    let e = rewrite("--branch b clip place --track t1").unwrap_err();
    assert_eq!(e.code, "COMMAND_RETIRED");
    assert_eq!(
        e.details,
        json!({ "command": "clip.place", "use": "item.insert" })
    );
    assert!(
        e.fix.as_deref().unwrap().contains("fin item insert"),
        "{e:?}"
    );
    assert_eq!(
        crate::output::exit_code("COMMAND_RETIRED", None),
        crate::output::USAGE
    );
}

#[test]
fn ids_default_to_names() {
    for c in commands() {
        assert_eq!(
            c.id(),
            c.name,
            "{} states an id before the first release",
            c.name
        );
    }
    let renamed = Command {
        id: Some("clip.insert"),
        ..row("item.insert", "item", &[])
    };
    assert_eq!(renamed.id(), "clip.insert");
}

/// Every spelling (an id, a current name, an alias, live or retired) belongs to exactly one
/// id, the fixture's aliases included.
#[test]
fn names_have_one_owner() {
    let mut owner: BTreeMap<&str, &str> = BTreeMap::new();
    let mut claim = |spelling: &'static str, id: &'static str| {
        if let Some(other) = owner.insert(spelling, id) {
            assert_eq!(other, id, "{spelling} is owned by {other} and {id}");
        }
    };
    for c in commands() {
        claim(c.id(), c.id());
        claim(c.name, c.id());
        for a in c.aliases.iter().chain(fixture::aliases_of(c.name)) {
            claim(a.name, c.id());
        }
    }
}

#[test]
fn aliases_never_in_the_map() {
    let map = crate::map::map().to_string();
    let help = crate::commands::schema::help("track").unwrap().to_string();
    for c in commands() {
        for a in c.aliases.iter().chain(fixture::aliases_of(c.name)) {
            let words = a.name.replace('.', " ");
            assert!(
                !map.contains(&words) && !map.contains(a.name),
                "{} in the map",
                a.name
            );
            assert!(!help.contains(a.name), "{} in fin help", a.name);
        }
    }
    assert!(
        !fixture::aliases_of("track.add").is_empty(),
        "the fixture names track.add"
    );
}

/// The parse an alias run reports (`fin-args-hash`, the journal's name) is the current
/// command's: the rewrite happens before clap.
#[test]
fn an_alias_run_hashes_as_the_current_name() {
    let cli = crate::commands::lines::command_line();
    let describe = |args: Vec<OsString>| {
        let mut cmd = cli.clone();
        let m = cmd.try_get_matches_from_mut(args).unwrap();
        crate::diag::parse_hash_of(&cmd, &m)
    };
    let rows: &[Command] = &[Command {
        aliases: &[Alias {
            name: "lane.add",
            state: AliasState::Live,
        }],
        ..row("track.add", "track", &[])
    }];
    let (rewritten, _) = rewrite_in(rows, &cli, &argv("--branch b lane add --kind video")).unwrap();
    assert_eq!(
        describe(rewritten),
        describe(argv("--branch b track add --kind video"))
    );
}

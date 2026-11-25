//! `lines.rs`: a `{cmd, args}` line means what the command line means (plan 7G Task 2).

use std::ffi::OsString;

use fin_core::CoreError;
use serde_json::{Value, json};

use super::*;
use crate::commands::{Globals, Write, input};
use crate::registry;

fn shell(words: &[&str]) -> Vec<OsString> {
    std::iter::once("fin")
        .chain(words.iter().copied())
        .map(OsString::from)
        .collect()
}

/// The write a shell command line holds, with the global flags it was given.
fn shell_call(words: &[&str]) -> Result<(Write, Globals), CoreError> {
    let cli = crate::parse(shell(words))?;
    let cmd = cli.command.expect("a command");
    let step = Write::from_cmd(cmd).map_err(|c| CoreError::new("NOT_A_WRITE", format!("{c:?}")))?;
    Ok((step, cli.globals))
}

fn shell_write(words: &[&str]) -> Result<Write, CoreError> {
    shell_call(words).map(|(step, _)| step)
}

fn line_of(cmd: &str, args: Value) -> Result<Line, CoreError> {
    parse(1, cmd, &args, None)
}

fn line(cmd: &str, args: Value) -> Result<Write, CoreError> {
    line_of(cmd, args).map(|l| l.step)
}

fn words(cmd: &str, args: Value) -> Result<Vec<String>, CoreError> {
    argv(&command_line(), cmd, args.as_object().unwrap(), 1)
}

fn refused<T: std::fmt::Debug>(r: Result<T, CoreError>) -> CoreError {
    match r {
        Ok(w) => panic!("accepted: {w:?}"),
        Err(e) => {
            assert_eq!(e.code, "USAGE", "{e:?}");
            e
        }
    }
}

#[test]
fn positional_order_from_clap() {
    let flags = json!({ "track": "t1", "at": "after:c1", "asset": "a1", "dur": "2s" });
    assert_eq!(
        words("clip.insert", flags).unwrap(),
        [
            "fin",
            "clip",
            "insert",
            "--asset=a1",
            "--at=after:c1",
            "--dur=2s",
            "--track=t1"
        ]
    );
    // Keys come sorted (`effect`, `index`, `item`); positionals go in clap's index order.
    let args = json!({ "effect": "fx1", "index": 0, "item": "c1" });
    assert_eq!(
        words("effect.move", args.clone()).unwrap(),
        ["fin", "effect", "move", "--index=0", "--", "c1", "fx1"]
    );
    let a = line("effect.move", args).unwrap();
    let b = shell_write(&["effect", "move", "c1", "fx1", "--index", "0"]).unwrap();
    assert_eq!(input(&a), input(&b));
    let merge = line("caption.merge", json!({ "with": "cap2", "item": "cap1" })).unwrap();
    assert_eq!(
        input(&merge)["args"],
        json!({ "item": "cap1", "with": "cap2" })
    );
    // A later positional without an earlier one would shift into its place: refused.
    let e = refused(line("effect.move", json!({ "effect": "fx1", "index": 0 })));
    assert_eq!(e.details["field"], "item", "{e:?}");
}

#[test]
fn serde_and_clap_names_join() {
    let cli = command_line();
    let composable: Vec<_> = registry::commands().filter(|c| c.composable).collect();
    assert!(composable.len() > 40, "{}", composable.len());
    for c in composable {
        let leaf = leaf(&cli, c.name).unwrap_or_else(|| panic!("{}: no clap command", c.name));
        let props = properties(c.name);
        assert!(!props.is_empty(), "{}", c.name);
        for p in &props {
            let n = own_args(leaf)
                .filter(|a| serde_name(a, &props).as_deref() == Some(p.as_str()))
                .count();
            assert_eq!(n, 1, "{}: property {p} joins {n} clap arguments", c.name);
            assert!(!GLOBAL_KEYS.contains(&p.as_str()), "{}: {p}", c.name);
            assert!(
                p != "timeline" || c.name == "timeline.remove",
                "{}: {p}",
                c.name
            );
        }
        for a in own_args(leaf) {
            // Options are written `--long=value`, and nothing splits a value at a delimiter.
            assert!(
                a.is_positional() || a.get_long().is_some(),
                "{}: {} has no long name",
                c.name,
                a.get_id()
            );
            assert!(
                a.get_value_delimiter().is_none(),
                "{}: {} splits values",
                c.name,
                a.get_id()
            );
            // A value written as its own word may start with `-` only when the argument takes
            // exactly that many: with a range, clap would take a flag-like word as one more.
            if !a.is_positional()
                && a.is_allow_hyphen_values_set()
                && let Some(n) = a.get_num_args().filter(|n| n.max_values() > 1)
            {
                assert_eq!(
                    n.min_values(),
                    n.max_values(),
                    "{}: {} takes hyphen values and a range",
                    c.name,
                    a.get_id()
                );
            }
            let name = serde_name(a, &props);
            assert!(
                name.is_some(),
                "{}: clap argument {} joins no property",
                c.name,
                a.get_id()
            );
        }
    }
}

#[test]
fn booleans_true_bare_false_omitted() {
    let base = json!({ "between": ["c1", "c2"], "dur": "1s" });
    let mut on = base.clone();
    on["noLinked"] = json!(true);
    let mut off = base.clone();
    off["noLinked"] = json!(false);
    assert!(
        words("transition.set", on)
            .unwrap()
            .contains(&"--no-linked".to_string())
    );
    let w = words("transition.set", off).unwrap();
    assert!(!w.iter().any(|a| a.starts_with("--no-linked")), "{w:?}");
    // A switch takes a boolean only; a value argument takes a boolean's text.
    let mut bad = base;
    bad["noLinked"] = json!("yes");
    let e = refused(line("transition.set", bad));
    assert_eq!(e.details["field"], "noLinked", "{e:?}");
    let mute = line(
        "track.set",
        json!({ "target": "t1", "path": "mute", "value": true }),
    )
    .unwrap();
    assert_eq!(input(&mute)["args"]["value"], "true");
}

#[test]
fn arrays_repeat_flags() {
    let set = json!({ "item": "cap1", "style": "st1", "set": ["size=40", "color=#fff"] });
    let w = words("caption.style", set.clone()).unwrap();
    assert_eq!(w[3..5], ["--set=size=40", "--set=color=#fff"], "{w:?}");
    assert_eq!(
        input(&line("caption.style", set).unwrap())["args"]["set"],
        json!(["size=40", "color=#fff"])
    );
    // A flag taking two values at once is given once, with both.
    let w = words(
        "transition.set",
        json!({ "between": ["c1", "c2"], "dur": "1s" }),
    )
    .unwrap();
    assert_eq!(w[3..6], ["--between", "c1", "c2"], "{w:?}");
    // An array for a one-value argument is refused, not spread.
    let e = refused(line("clip.delete", json!({ "clip": ["c1", "c2"] })));
    assert_eq!(e.details["field"], "clip", "{e:?}");
}

#[test]
fn multi_value_positional() {
    let args = json!({ "items": ["c1", "img1", "g1"] });
    assert_eq!(
        words("item.link", args.clone()).unwrap(),
        ["fin", "item", "link", "--", "c1", "img1", "g1"]
    );
    let a = line("item.link", args).unwrap();
    let b = shell_write(&["item", "link", "c1", "img1", "g1"]).unwrap();
    assert_eq!(input(&a), input(&b));
}

#[test]
fn defaults_left_to_clap() {
    assert_eq!(
        words("clip.delete", json!({ "clip": "c1" })).unwrap(),
        ["fin", "clip", "delete", "--", "c1"]
    );
    let w = line("clip.delete", json!({ "clip": "c1" })).unwrap();
    assert_eq!(input(&w)["args"], json!({ "clip": "c1" }));
    let Write::ClipDelete(d) = w else { panic!() };
    assert!(d.mode.is_none());
    // `null` is the key left out.
    let n = line("clip.delete", json!({ "clip": "c1", "mode": null })).unwrap();
    assert_eq!(input(&n)["args"], json!({ "clip": "c1" }));
}

#[test]
fn structured_value_refused_unless_json_arg() {
    let e = refused(line(
        "clip.trim",
        json!({ "clip": "c1", "start": { "s": 1 } }),
    ));
    assert_eq!(e.details["field"], "start", "{e:?}");
    assert_eq!(e.details["reason"], "structured", "{e:?}");
    let e = refused(line("item.link", json!({ "items": [["c1"], "c2"] })));
    assert_eq!(e.details["reason"], "structured", "{e:?}");
    // A JSON argument takes it serialised (no composable command has one yet: `review decide`).
    let cli = command_line();
    let expect = own_args(leaf(&cli, "review.decide").unwrap())
        .find(|a| a.get_id() == "expect")
        .unwrap();
    assert_eq!(
        values(expect, "expect", &json!({ "a": [1] }), 1).unwrap(),
        ["{\"a\":[1]}"]
    );
}

#[test]
fn unknown_arg_refused() {
    let e = refused(parse(
        3,
        "clip.trim",
        &json!({ "clip": "c1", "start": "+1s", "strat": "x" }),
        None,
    ));
    assert_eq!(e.details["line"], 3, "{e:?}");
    assert_eq!(e.details["field"], "strat", "{e:?}");
    assert_eq!(e.details["cmd"], "clip.trim", "{e:?}");
    // The clap id of a renamed field is not its JSON name (`in`, not `source_in`).
    let e = refused(line(
        "clip.insert",
        json!({ "track": "t1", "at": "0", "asset": "a1", "dur": "1s", "source_in": "1s" }),
    ));
    assert_eq!(e.details["field"], "source_in", "{e:?}");
    let e = refused(parse(2, "clip.trim", &json!(["c1"]), None));
    assert_eq!(e.details["line"], 2, "{e:?}");
}

#[test]
fn global_flag_in_line_refused() {
    assert_eq!(
        GLOBAL_KEYS,
        ["project", "branch", "idemKey", "dryRun", "seenRev"]
    );
    for key in ["branch", "idemKey", "dryRun", "project", "seenRev"] {
        let mut args = json!({ "clip": "c1" });
        args[key] = json!(if key == "dryRun" {
            json!(true)
        } else {
            json!("x")
        });
        let e = refused(parse(4, "clip.delete", &args, None));
        assert_eq!(e.details["field"], key, "{e:?}");
        assert_eq!(e.details["reason"], "globalFlag", "{e:?}");
        assert_eq!(e.details["line"], 4, "{e:?}");
    }
    // A command's own argument of that name is its own.
    let w = line("timeline.remove", json!({ "timeline": "tl2" })).unwrap();
    assert_eq!(input(&w)["args"], json!({ "timeline": "tl2" }));
}

#[test]
fn non_composable_refused() {
    for (cmd, args) in [
        ("undo", json!({})),
        ("merge", json!({ "branch": "b" })),
        ("checkpoint", json!({ "name": "x" })),
        ("try", json!({})),
        ("branch.new", json!({ "name": "b" })),
        ("review.request", json!({ "title": "t" })),
        ("asset.reprobe", json!({ "asset": "a1" })),
        ("track.ls", json!({})),
    ] {
        let e = refused(parse(5, cmd, &args, None));
        assert_eq!(e.details["reason"], "notComposable", "{cmd}: {e:?}");
        assert_eq!(e.details["cmd"], cmd, "{e:?}");
        assert_eq!(e.details["line"], 5, "{e:?}");
    }
    // Refused by the registry before its args are read (not by a later parse error).
    for args in [
        json!({ "nope": true }),
        json!({ "to": { "x": 1 } }),
        json!({ "branch": "b" }),
    ] {
        let e = refused(parse(6, "undo", &args, None));
        assert_eq!(e.details["reason"], "notComposable", "{args}: {e:?}");
    }
    let e = refused(line("clip.nope", json!({})));
    assert_eq!(e.details["cmd"], "clip.nope", "{e:?}");
}

/// The registry's `composable` rows are exactly the commands a `Write` holds: each command's
/// sample line (`tests/fixtures/registry-samples.txt`) parses, and `Write::from_cmd` takes it
/// exactly when the row says composable.
#[test]
fn composable_equals_write_enum() {
    let samples: Vec<&str> = include_str!("../../tests/fixtures/registry-samples.txt")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect();
    let commands: Vec<_> = registry::commands().collect();
    assert_eq!(samples.len(), commands.len());
    for (sample, c) in samples.iter().zip(commands) {
        let words: Vec<&str> = sample.split_whitespace().collect();
        let Ok(cli) = crate::parse(shell(&words)) else {
            assert!(
                !c.composable,
                "{}: its sample {sample:?} does not parse",
                c.name
            );
            continue;
        };
        let held = cli.command.map(Write::from_cmd).is_some_and(|w| w.is_ok());
        assert_eq!(held, c.composable, "{}: Write holds it: {held}", c.name);
    }
}

#[test]
fn values_keep_their_grammar() {
    let slip = line("item.slip", json!({ "item": "c2", "delta": "+2s" })).unwrap();
    assert_eq!(input(&slip)["args"]["delta"], "+2s");
    let back = line("item.slip", json!({ "item": "c2", "delta": "-2s" })).unwrap();
    assert_eq!(input(&back)["args"]["delta"], "-2s");
    let at = json!({ "track": "t1", "at": "after:c12", "asset": "a1", "dur": "1s" });
    assert!(
        words("clip.insert", at.clone())
            .unwrap()
            .contains(&"--at=after:c12".to_string())
    );
    assert_eq!(
        input(&line("clip.insert", at).unwrap())["args"]["at"],
        "after:c12"
    );
    let text = line(
        "caption.set-text",
        json!({ "item": "cap1", "text": "w:3..w:9" }),
    )
    .unwrap();
    assert_eq!(input(&text)["args"]["text"], "w:3..w:9");
    // A value that looks like a flag stays a value.
    let dash = line(
        "caption.set-text",
        json!({ "item": "cap1", "text": "--dry-run" }),
    )
    .unwrap();
    assert_eq!(input(&dash)["args"]["text"], "--dry-run");
    let trim = line("clip.trim", json!({ "clip": "c1", "start": "--branch=x" }));
    assert_eq!(input(&trim.unwrap())["args"]["start"], "--branch=x");
}

#[path = "lines_round_trip_tests.rs"]
mod round_trip;

#[path = "lines_examples_tests.rs"]
mod examples;

/// An array outside an argument's value count, or a value that would read as a flag, is
/// refused: no element of a line can become a flag (review: `--between a b --no-linked`).
#[test]
fn arity_and_flag_like_values_refused() {
    let between = |b: Value| json!({ "between": b, "dur": "1s" });
    for (b, reason) in [
        (json!(["c1", "c2", "--no-linked"]), "arity"),
        (json!(["c1"]), "arity"),
        (json!(["c1", "--no-linked"]), "flagLike"),
        (json!(["c1", "--project=/x"]), "flagLike"),
        (json!(["--timeline=tl9", "c2"]), "flagLike"),
        (json!(["c1", "-x"]), "flagLike"),
    ] {
        let e = refused(line("transition.set", between(b.clone())));
        assert_eq!(e.details["field"], "between", "{b}: {e:?}");
        assert_eq!(e.details["reason"], reason, "{b}: {e:?}");
        assert_eq!(e.details["line"], 1, "{b}: {e:?}");
    }
    let e = refused(line("item.link", json!({ "items": ["c1"] })));
    assert_eq!(e.details["reason"], "arity", "{e:?}");
    assert!(e.message.contains("at least 2"), "{e:?}");
    assert!(!e.message.contains(&usize::MAX.to_string()), "{e:?}");
    let e = refused(line("transition.set", between(json!(["a", "b", "c"]))));
    assert!(e.message.contains("exactly 2"), "{e:?}");
    // A scalar is one value: below a multi-value argument's minimum too.
    for (cmd, args) in [
        ("transition.set", between(json!("c1"))),
        ("item.link", json!({ "items": "c1" })),
    ] {
        let e = refused(line(cmd, args));
        assert_eq!(e.details["reason"], "arity", "{cmd}: {e:?}");
        assert_eq!(e.details["min"], 2, "{cmd}: {e:?}");
    }
    // After `--` and in `--flag=value` a leading dash is a value.
    let t = line("clip.trim", json!({ "clip": "c1", "start": "-1s" })).unwrap();
    assert_eq!(input(&t)["args"]["start"], "-1s");
    let s = line(
        "caption.set-text",
        json!({ "item": "cap1", "text": "-x --y" }),
    )
    .unwrap();
    assert_eq!(input(&s)["args"]["text"], "-x --y");
}

#[test]
fn null_inside_an_array_refused() {
    let e = refused(line("item.link", json!({ "items": ["c1", null] })));
    assert_eq!(e.details["reason"], "null", "{e:?}");
    assert!(e.message.contains("null"), "{e:?}");
}

/// `timeline` in a line selects that line's timeline, as `fin --timeline <tl> <cmd>` does; a
/// command's own `timeline` argument stays its own.
#[test]
fn timeline_per_line() {
    let l = line_of(
        "marker.add",
        json!({ "at": "1s", "label": "x", "timeline": "tl2" }),
    )
    .unwrap();
    assert_eq!(l.timeline.as_deref(), Some("tl2"));
    let (step, g) = shell_call(&[
        "--timeline",
        "tl2",
        "marker",
        "add",
        "--at",
        "1s",
        "--label",
        "x",
    ])
    .unwrap();
    assert_eq!(input(&l.step), input(&step));
    assert_eq!(g.timeline.as_deref(), Some("tl2"));
    let plain = line_of("marker.add", json!({ "at": "1s", "label": "x" })).unwrap();
    assert_eq!(plain.timeline, None);
    let e = refused(line(
        "marker.add",
        json!({ "at": "1s", "label": "x", "timeline": ["tl2"] }),
    ));
    assert_eq!(e.details["field"], "timeline", "{e:?}");
    // `null` is the key left out, here too.
    let null = line_of(
        "marker.add",
        json!({ "at": "1s", "label": "x", "timeline": null }),
    )
    .unwrap();
    assert_eq!(null.timeline, None);
    let own = line_of("timeline.remove", json!({ "timeline": "tl2" })).unwrap();
    assert_eq!(own.timeline, None);
    assert_eq!(input(&own.step)["args"], json!({ "timeline": "tl2" }));
}

/// `fin timeline remove tl2` names the timeline it removes, not the one commands act on: the
/// shell call's globals carry no `--timeline` (they used to, through a shared clap id).
#[test]
fn timeline_remove_sets_no_outer_timeline() {
    let (_, g) = shell_call(&["timeline", "remove", "tl2"]).unwrap();
    assert_eq!(g.timeline, None);
}

/// No subcommand argument shares a clap id with a global flag: clap would propagate its value
/// up as that global (`timeline remove <timeline>` once filled `--timeline`).
#[test]
fn no_argument_shares_a_global_id() {
    fn walk(c: &clap::Command, globals: &[String], path: &str) {
        for a in c.get_arguments().filter(|a| !a.is_global_set()) {
            assert!(
                !globals.iter().any(|g| g == a.get_id().as_str()),
                "{path}: argument {} shares a global's id",
                a.get_id()
            );
        }
        for s in c.get_subcommands() {
            walk(s, globals, &format!("{path} {}", s.get_name()));
        }
    }
    let cli = command_line();
    let globals: Vec<String> = cli
        .get_arguments()
        .filter(|a| a.is_global_set())
        .map(|a| a.get_id().to_string())
        .collect();
    assert!(globals.iter().any(|g| g == "outer_timeline"), "{globals:?}");
    walk(&cli, &globals, "fin");
}

/// Under an agent credential, a line's file arguments are confined as the command line's are.
#[test]
fn line_paths_confined() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = std::fs::canonicalize(tmp.path()).unwrap();
    let workspace = dir.join("workspace").join("s1");
    std::fs::create_dir_all(&workspace).unwrap();
    crate::agent_paths::TEST_ROOTS
        .with(|r| *r.borrow_mut() = Some((workspace.clone(), dir.clone())));
    let args = json!({ "track": "t7", "words": "/etc/x.json", "style": "s" });
    let refusal = parse(9, "caption.import", &args, None);
    let inside = json!({ "track": "t7", "words": workspace.join("w.json").display().to_string(), "style": "s" });
    let allowed = parse(9, "caption.import", &inside, None);
    crate::agent_paths::TEST_ROOTS.with(|r| *r.borrow_mut() = None);
    let e = refusal.map(|l| input(&l.step)).expect_err("confined");
    assert_eq!(e.code, "PATH_NOT_ALLOWED", "{e:?}");
    assert_eq!(e.details["line"], 9, "{e:?}");
    assert!(allowed.is_ok(), "{:?}", allowed.err());
}

/// The import step confines its files itself too (as `asset add` does), whatever built it.
#[test]
fn caption_import_plan_confines_its_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = std::fs::canonicalize(tmp.path()).unwrap();
    let workspace = dir.join("workspace").join("s1");
    std::fs::create_dir_all(&workspace).unwrap();
    let outside = dir.parent().unwrap().join("x.json");
    let backend = round_trip::Recording::blank();
    for (words, srt) in [
        (Some(outside.display().to_string()), None),
        (None, Some("/etc/x.srt".to_string())),
    ] {
        let step = Write::Edit(crate::commands::Edit::Caption(
            super::super::caption::CaptionCmd::Import(super::super::caption::ImportArgs {
                track: "t7".into(),
                words,
                srt,
                style: "s".into(),
                at: None,
            }),
        ));
        crate::agent_paths::TEST_ROOTS
            .with(|r| *r.borrow_mut() = Some((workspace.clone(), dir.clone())));
        let mut b = crate::commands::Builder::new(&backend, &Globals::default()).unwrap();
        let r = crate::commands::plan(&mut b, &step, None);
        crate::agent_paths::TEST_ROOTS.with(|r| *r.borrow_mut() = None);
        let e = r.expect_err("confined");
        assert_eq!(e.code, "PATH_NOT_ALLOWED", "{e:?}");
    }
}

/// Arch D47 review: `transition set` without `--kind` on a cut that has a transition keeps its
/// kind; a pack's is then refused by the op (`notYet`), never silently replaced by a dissolve.
#[test]
fn transition_set_without_a_kind_keeps_the_cuts_kind() {
    use crate::commands::transition::{SetArgs, TransitionCmd};
    let backend = round_trip::Recording::edited(|p| {
        p.timelines[0].tracks[0].transitions.push(
            serde_json::from_value(json!({ "id": "tr9", "between": ["c1", "c2"],
                                           "kind": "@acme/fx:wipe", "duration": "1" }))
            .unwrap(),
        );
    });
    let step = Write::Edit(crate::commands::Edit::Transition(TransitionCmd::Set(
        SetArgs {
            between: vec!["c1".into(), "c2".into()],
            kind: None,
            set: Vec::new(),
            dur: "2s".into(),
            curve: None,
            no_linked: true,
        },
    )));
    let mut b = crate::commands::Builder::new(&backend, &Globals::default()).unwrap();
    let e = crate::commands::plan(&mut b, &step, None).expect_err("a pack kind is not yet");
    assert_eq!(
        (e.code.as_str(), &e.details["reason"], &e.details["kind"]),
        ("INVALID_OP", &json!("notYet"), &json!("@acme/fx:wipe")),
        "{e:?}"
    );
}

//! `fin @<id> <command>`: the line's split, a lost run, and the lookup of a command by an old
//! name (#727).

use super::*;

fn split_str(line: &str) -> Option<Result<Invocation, CoreError>> {
    let args: Vec<OsString> = line.split(' ').map(OsString::from).collect();
    split(&args)
}

#[test]
fn split_finds_the_plugin_after_fin_flags() {
    assert!(split_str("fin clip insert --track t1").is_none());
    assert!(split_str("fin --project p view").is_none());
    let inv = split_str("fin --project p @a/b --dry-run go --x 1 --branch dev --y")
        .unwrap()
        .unwrap();
    assert_eq!(inv.project, Some(PathBuf::from("p")));
    assert_eq!(inv.branch.as_deref(), Some("dev"));
    assert!(inv.dry_run);
    assert_eq!(inv.id, "@a/b");
    assert_eq!(inv.command.as_deref(), Some("go"));
    assert_eq!(inv.args, ["--x", "1", "--y"]);
    let bare = split_str("fin @a/b").unwrap().unwrap();
    assert_eq!(bare.command, None);
    assert_eq!(
        split_str("fin @a/b go --idem-key k")
            .unwrap()
            .unwrap_err()
            .code,
        "USAGE"
    );
    assert_eq!(
        split_str("fin @a/b go --branch").unwrap().unwrap_err().code,
        "USAGE"
    );
    // A refused flag before the id is still refused once the line is a plugin's.
    let early = split_str("fin --timeline tl1 @a/b go")
        .unwrap()
        .unwrap_err();
    assert_eq!(early.details["flag"], "--timeline");
    // A command's flags follow the command word.
    let before = split_str("fin @a/b --x 1 go").unwrap().unwrap_err();
    assert_eq!(before.details["flag"], "--x");
    // `--help` after the id is help, wherever it stands.
    assert!(split_str("fin @a/b --help").unwrap().unwrap().help);
    assert!(split_str("fin @a/b go -h").unwrap().unwrap().help);
    assert!(split_str("fin @a/b -h go --x").unwrap().unwrap().help);
    // After a command's first word it is a value, not help.
    let value = split_str("fin @a/b go --label -h").unwrap().unwrap();
    assert_eq!(
        (value.help, value.args),
        (false, vec!["--label".to_string(), "-h".to_string()])
    );
}

#[test]
fn a_lost_writing_run_may_have_run() {
    let e = || RunFailure {
        error: Box::new(CoreError::new("SERVER_TIMEOUT", "late").with_details(json!({}))),
        sent: true,
    };
    let lost_write = lost(e(), "plugin:@a/b/go", true, false);
    assert_eq!(lost_write.details["name"], "plugin:@a/b/go");
    assert_eq!(lost_write.details["mayHaveRun"], true);
    assert!(lost_write.fix.unwrap().contains("may have run"));
    // A read-only command or a dry run committed nothing: the error stays as it was.
    assert!(lost(e(), "n", false, false).details.get("name").is_none());
    assert!(lost(e(), "n", true, true).details.get("name").is_none());
    // A refusal is not a lost answer.
    let refused = RunFailure {
        error: Box::new(CoreError::new("PLUGIN_TX_INVALID", "x").with_details(json!({}))),
        sent: true,
    };
    assert!(
        lost(refused, "n", true, false)
            .details
            .get("name")
            .is_none()
    );
}

#[test]
fn a_run_that_never_connected_did_not_run() {
    // A connection that never opened is SERVER_UNAVAILABLE too, but nothing was sent.
    let unsent = RunFailure {
        error: Box::new(CoreError::new("SERVER_UNAVAILABLE", "no server").with_details(json!({}))),
        sent: false,
    };
    let e = lost(unsent, "plugin:@a/b/go", true, false);
    assert_eq!(
        (e.message.as_str(), e.details.get("mayHaveRun"), e.fix),
        ("no server", None, None)
    );
}

#[test]
fn a_conflict_is_fins_conflict() {
    let e = answer(
        json!({ "outcome": "conflict", "rev": 4, "ops": [] }),
        "plugin:@a/b/go",
    )
    .unwrap_err();
    assert_eq!(
        (
            e.code.as_str(),
            crate::output::exit_code(&e.code, e.class.as_deref())
        ),
        ("CONFLICT", 4)
    );
    assert_eq!(e.details["rev"], 4);
    // An answer fin cannot decode is still the server's answer.
    assert_eq!(
        answer(json!({ "odd": 1 }), "n").unwrap(),
        json!({ "odd": 1 })
    );
}

/// An agent caller's large `data` (8J Task 3, spec fc §6.3 M3): `fin` decodes the handle and
/// prints it as the server sent it, `spilled` or `truncated` in place of `data`.
#[test]
fn a_spilled_or_truncated_answer_is_printed_as_its_handle() {
    for v in [
        json!({ "outcome": "data", "spilled": { "file": "plugin-data/look-01j0.json", "bytes": 20000 } }),
        json!({ "outcome": "data", "truncated": true, "bytes": 20000 }),
    ] {
        let decoded = serde_json::from_value::<PluginCommandRunResult>(v.clone());
        assert!(decoded.is_ok(), "{v}: {decoded:?}");
        assert_eq!(answer(v.clone(), "plugin:@a/b/look").unwrap(), v);
    }
    // A handle with more than its fields is no handle.
    let odd = json!({ "outcome": "data", "spilled": { "file": "f", "bytes": 1, "path": "/x" } });
    assert!(serde_json::from_value::<PluginCommandRunResult>(odd).is_err());
}

#[test]
fn ids_and_names() {
    assert_eq!(id_of("@acme/tools@1.2.0"), "@acme/tools");
    assert_eq!(id_of("@acme/tools"), "@acme/tools");
    assert_eq!(name_of("@acme/tools", "go"), "plugin:@acme/tools/go");
}

/// A line naming an old name finds its command (#727): the server answers for its state.
#[test]
fn an_old_name_finds_its_command() {
    let list: PluginCommandList = serde_json::from_value(json!({ "digest": "d", "commands": [{
        "name": "plugin:@a/b/edit", "plugin": "@a/b@1.0.0", "command": "edit", "title": "t",
        "args": { "type": "object" }, "writes": true, "timeoutS": 10,
        "aliases": [{ "name": "change", "state": "live" }, { "name": "modify", "state": "retired" }],
    }]}))
    .unwrap();
    for n in ["edit", "change", "modify"] {
        let name = format!("plugin:@a/b/{n}");
        assert_eq!(
            info_of(&list, &name).map(|c| c.command.as_str()),
            Some("edit")
        );
    }
    assert!(info_of(&list, "plugin:@a/b/other").is_none());
    assert!(info_of(&list, "plugin:@a/c/change").is_none());
}

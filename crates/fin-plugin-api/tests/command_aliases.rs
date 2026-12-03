//! Command aliases in plugin manifests (arch D54 for `plugin:` names, #550): a command lists its
//! old names as `aliases: [{name, state: live | retired}]`, omitted when empty; each is in the
//! command grammar, every command name and alias has one owner in the plugin (`aliasCollision`),
//! a command lists at most 16 live ones (retired ones do not count, #727); the field is the host feature `field:commands[].aliases`, so a
//! host without it refuses the pack instead of dropping the aliases.

use crate::support;

use fin_plugin_api::features::{COMMAND_ALIASES, LEGACY_MINORS, legacy_features};
use fin_plugin_api::{
    CommandAlias, CommandAliasState, Invalid, MAX_COMMAND_ALIASES, Manifest, SourceClass,
    ValidateCtx, host_features,
};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture, reasons, set};

const FIELD: &str = "field:commands[].aliases";

fn command(name: &str, aliases: Value) -> Value {
    let mut c = json!({ "name": name, "title": "cmd.tidy", "args": { "type": "object", "additionalProperties": false } });
    if !aliases.is_null() {
        c["aliases"] = aliases;
    }
    c
}

/// A code plugin with `commands`, requiring the kind and the field.
fn plugin(commands: Value) -> Value {
    let v = set(
        fixture("code-node"),
        "/contributes",
        json!({ "commands": commands }),
    );
    let v = set(v, "/messages", json!("i18n"));
    let v = set(v, "/locales", json!(["en"]));
    set(v, "/requires", json!(["kind:commands", FIELD]))
}

fn files() -> MemFiles {
    MemFiles::full().with("i18n/en.json", br#"{"cmd.tidy": "Tidy"}"#)
}

fn run(v: &Value) -> Result<Manifest, Vec<Invalid>> {
    check_with(v, &files(), &ctx(SourceClass::Registry))
}

fn errors(v: &Value) -> Vec<Invalid> {
    run(v).unwrap_err()
}

#[test]
fn aliases_parse_with_their_state_and_round_trip() {
    let v = plugin(json!([command(
        "tidy",
        json!([{ "name": "clean", "state": "live" }, { "name": "neat", "state": "retired" }])
    )]));
    let m = run(&v).unwrap();
    let c = &m.contributes.commands[0];
    assert_eq!(
        c.aliases,
        vec![
            CommandAlias {
                name: "clean".into(),
                state: CommandAliasState::Live
            },
            CommandAlias {
                name: "neat".into(),
                state: CommandAliasState::Retired
            },
        ]
    );
    let back = serde_json::to_value(&m).unwrap();
    assert_eq!(
        back["contributes"]["commands"][0]["aliases"],
        json!([{ "name": "clean", "state": "live" }, { "name": "neat", "state": "retired" }])
    );
}

#[test]
fn no_aliases_is_omitted_and_needs_no_feature() {
    let mut v = plugin(json!([command("tidy", Value::Null)]));
    v["requires"] = json!(["kind:commands"]);
    let m = run(&v).unwrap();
    let back = serde_json::to_value(&m).unwrap();
    assert!(back["contributes"]["commands"][0].get("aliases").is_none());
    // An empty list is the same as none: omitted, and no feature to require.
    let mut v = plugin(json!([command("tidy", json!([]))]));
    v["requires"] = json!(["kind:commands"]);
    let back = serde_json::to_value(run(&v).unwrap()).unwrap();
    assert!(back["contributes"]["commands"][0].get("aliases").is_none());
}

#[test]
fn an_alias_has_a_name_and_a_known_state_only() {
    for bad in [
        json!([{ "name": "clean" }]),
        json!([{ "name": "clean", "state": "dead" }]),
        json!([{ "name": "clean", "state": "live", "until": "2.0.0" }]),
        json!(["clean"]),
    ] {
        let v = plugin(json!([command("tidy", bad.clone())]));
        let errs = errors(&v);
        assert_eq!(errs.len(), 1, "{bad}: {errs:?}");
        assert_eq!(errs[0].code, "PLUGIN_MANIFEST_INVALID", "{bad}");
    }
}

#[test]
fn an_alias_is_in_the_command_grammar() {
    let v = plugin(json!([command(
        "tidy",
        json!([{ "name": "Clean", "state": "live" }, { "name": "ok-1", "state": "retired" }])
    )]));
    let errs = errors(&v);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("commandName"));
    assert_eq!(
        errs[0].path(),
        Some("/contributes/commands/0/aliases/0/name")
    );
}

#[test]
fn every_name_and_alias_has_one_owner() {
    // Its own name.
    let v = plugin(json!([command(
        "tidy",
        json!([{ "name": "tidy", "state": "live" }])
    )]));
    let errs = errors(&v);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("aliasCollision"));
    assert_eq!(
        errs[0].path(),
        Some("/contributes/commands/0/aliases/0/name")
    );
    assert_eq!(errs[0].details["name"], json!("tidy"));
    assert_eq!(
        errs[0].details["owner"],
        json!("/contributes/commands/0/name")
    );

    // Another command's name, whichever comes first.
    let v = plugin(json!([
        command("tidy", json!([{ "name": "sort", "state": "retired" }])),
        command("sort", Value::Null),
    ]));
    let errs = errors(&v);
    assert_eq!(reasons(Err(errs.clone())), vec!["aliasCollision"]);
    assert_eq!(
        errs[0].path(),
        Some("/contributes/commands/0/aliases/0/name")
    );
    assert_eq!(
        errs[0].details["owner"],
        json!("/contributes/commands/1/name")
    );

    // Another command's alias.
    let v = plugin(json!([
        command("tidy", json!([{ "name": "clean", "state": "live" }])),
        command("sort", json!([{ "name": "clean", "state": "retired" }])),
    ]));
    let errs = errors(&v);
    assert_eq!(reasons(Err(errs.clone())), vec!["aliasCollision"]);
    assert_eq!(
        errs[0].path(),
        Some("/contributes/commands/1/aliases/0/name")
    );
    assert_eq!(
        errs[0].details["owner"],
        json!("/contributes/commands/0/aliases/0/name")
    );

    // The same alias twice on one command.
    let v = plugin(json!([command(
        "tidy",
        json!([{ "name": "clean", "state": "live" }, { "name": "clean", "state": "retired" }])
    )]));
    let errs = errors(&v);
    assert_eq!(reasons(Err(errs.clone())), vec!["aliasCollision"]);
    assert_eq!(
        errs[0].path(),
        Some("/contributes/commands/0/aliases/1/name")
    );

    // Two commands of one name stay `duplicateCommand`.
    let v = plugin(json!([
        command("tidy", Value::Null),
        command("tidy", Value::Null)
    ]));
    assert_eq!(reasons(run(&v)), vec!["duplicateCommand"]);
}

/// At most 16 live aliases; retired ones do not count (#727: a retired alias stays for ever).
#[test]
fn a_command_lists_at_most_sixteen_live_aliases() {
    assert_eq!(MAX_COMMAND_ALIASES, 16);
    let list = |live: usize, retired: usize| -> Value {
        (0..live + retired)
            .map(|i| {
                let state = if i < live { "live" } else { "retired" };
                json!({ "name": format!("old-{i}"), "state": state })
            })
            .collect()
    };
    assert!(run(&plugin(json!([command("tidy", list(16, 0))]))).is_ok());
    assert!(run(&plugin(json!([command("tidy", list(16, 40))]))).is_ok());
    let errs = errors(&plugin(json!([command("tidy", list(17, 3))])));
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("tooManyAliases"));
    assert_eq!(errs[0].path(), Some("/contributes/commands/0/aliases"));
    assert_eq!(errs[0].details["count"], json!(17));
    assert_eq!(errs[0].details["max"], json!(16));
}

#[test]
fn the_field_is_a_derivable_host_feature_without_a_legacy_row() {
    assert_eq!(COMMAND_ALIASES.id().as_str(), FIELD);
    assert!(host_features().contains(&COMMAND_ALIASES.id()));
    assert!(!LEGACY_MINORS.iter().any(|(_, f)| *f == COMMAND_ALIASES));
    // Used but not required: undeclared.
    let mut v = plugin(json!([command(
        "tidy",
        json!([{ "name": "clean", "state": "live" }])
    )]));
    v["requires"] = json!(["kind:commands"]);
    let errs = errors(&v);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("featureUndeclared"));
    assert_eq!(errs[0].details["features"], json!([FIELD]));
    // A legacy manifest (no `requires`) using it: undeclared too.
    v.as_object_mut().unwrap().remove("requires");
    v["hostApi"] = json!("^1.6");
    let errs = errors(&v);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("featureUndeclared"));
    assert_eq!(errs[0].details["features"], json!([FIELD]));
}

#[test]
fn a_host_without_the_feature_refuses_rather_than_drops() {
    let v = plugin(json!([command(
        "tidy",
        json!([{ "name": "clean", "state": "live" }])
    )]));
    // A host that has commands but not the field (the 1.6 baseline, as a host built before #550).
    let mut older: ValidateCtx = ctx(SourceClass::Registry);
    older.features = legacy_features(6);
    assert!(
        older
            .features
            .contains(&fin_plugin_api::FeatureId::parse("kind:commands").unwrap())
    );
    let errs = check_with(&v, &files(), &older).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].code, "PLUGIN_HOST_API");
    assert_eq!(errs[0].details["missing"], json!([FIELD]));
}

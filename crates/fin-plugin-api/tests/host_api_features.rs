//! Host-API feature ids (arch D39, #300): every catalogue row the host has built and every host
//! method it serves has one id (`<area>:<name>`); a manifest with `requires` declares the
//! derivable features it uses and is refused `PLUGIN_HOST_API {range, host, missing}` by a host
//! that lacks one it requires; a manifest without `requires` is a legacy 1.x manifest, checked as
//! before: its `hostApi` admits no host older than the features it uses (audit PLUG-4,
//! `PLUGIN_MANIFEST_INVALID {reason: hostApiTooLow}` over the frozen [`LEGACY_MINORS`]).

use crate::support;

use std::collections::BTreeSet;

use fin_plugin_api::contribution::consumable;
use fin_plugin_api::features::{
    Feature, FeatureId, HOST_FEATURES, LEGACY_MINORS, MAX_FEATURE_ID_BYTES, PENDING_FEATURES,
    host_features, legacy_features,
};
use fin_plugin_api::protocol::HostMethod;
use fin_plugin_api::protocol::calls::{RESERVED_METHODS, reserved_method};
use fin_plugin_api::{ContributionKind, SourceClass, Stability};
use serde_json::{Value, json};
use support::{MemFiles, check, check_with, ctx, fixture, reasons, set};

fn hooks(on_timeout: Option<&str>) -> Value {
    let mut h = json!({ "event": "PreCommand", "handler": "lint" });
    if let Some(t) = on_timeout {
        h["onTimeout"] = json!(t);
    }
    let v = set(
        fixture("code-node"),
        "/contributes",
        json!({ "hooks": [h] }),
    );
    set(
        v,
        "/permissions",
        json!([{ "perm": "hooks:observe", "hooks": ["PreCommand"] }]),
    )
}

const TIDY: &str = r#"{ "name": "tidy", "title": "cmd.tidy", "args": { "type": "object", "additionalProperties": false } }"#;

fn commands() -> Value {
    let tidy: Value = serde_json::from_str(TIDY).unwrap();
    let v = set(
        fixture("code-node"),
        "/contributes",
        json!({ "commands": [tidy] }),
    );
    let v = set(v, "/messages", json!("i18n"));
    set(v, "/locales", json!(["en"]))
}

fn templates() -> Value {
    set(
        fixture("content-pack"),
        "/contributes",
        json!({ "formatTemplates": ["templates/reel.json"] }),
    )
}

fn files() -> MemFiles {
    MemFiles::full()
        .with("templates/reel.json", br#"{"name": "reel"}"#)
        .with("i18n/en.json", br#"{"cmd.tidy": "Tidy"}"#)
}

fn run(v: &Value) -> Vec<String> {
    reasons(check_with(v, &files(), &ctx(SourceClass::Registry)))
}

fn id(s: &str) -> FeatureId {
    FeatureId::parse(s).unwrap_or_else(|e| panic!("{s}: {e}"))
}

fn ids(list: &[&str]) -> BTreeSet<FeatureId> {
    list.iter().map(|s| id(s)).collect()
}

// --- The table -------------------------------------------------------------------------------

#[test]
fn feature_ids_follow_the_grammar() {
    for ok in [
        "kind:commands",
        "kind:ui.panels",
        "field:hooks[].onTimeout",
        "field:formatTemplates[].video.encoder",
        "call:media.pcm",
        "call:log",
        "model:asset.update",
        "wire:ringNotify",
        // An area this host does not know parses (a newer pack on an older host).
        "future:thing",
    ] {
        assert_eq!(id(ok).as_str(), ok);
    }
    let long = format!("kind:a{}", "b".repeat(MAX_FEATURE_ID_BYTES - 6));
    assert_eq!(long.len(), MAX_FEATURE_ID_BYTES);
    assert!(FeatureId::parse(&long).is_ok());
    for bad in [
        "",
        "kind",
        "kind:",
        ":commands",
        "Kind:commands",
        "k1nd:commands",
        "kind:Commands",
        "kind:1st",
        "kind:a-b",
        "kind:a b",
        "kind:a:b",
        "kind:é",
        &format!("{long}c"),
    ] {
        assert!(FeatureId::parse(bad).is_err(), "{bad:?}");
    }
    assert_eq!(id("call:media.pcm").area(), "call");
    assert_eq!(id("call:media.pcm").name(), "media.pcm");
}

#[test]
fn every_consumed_kind_and_served_method_has_one_id() {
    let host = host_features();
    let rows: Vec<FeatureId> = HOST_FEATURES.iter().map(|f| f.id()).collect();
    // Unique, and each one in the grammar.
    assert_eq!(
        rows.iter().collect::<BTreeSet<_>>().len(),
        rows.len(),
        "{rows:?}"
    );
    for r in &rows {
        assert!(FeatureId::parse(r.as_str()).is_ok(), "{r}");
    }
    assert_eq!(rows.iter().cloned().collect::<BTreeSet<_>>(), host);
    // `kind:` and `call:` ids derive from the key or the method's name.
    for kind in consumable(&host) {
        let n = HOST_FEATURES
            .iter()
            .filter(|f| **f == Feature::Kind(kind))
            .count();
        assert_eq!(n, 1, "{kind:?}");
        assert_eq!(
            Feature::Kind(kind).id().as_str(),
            format!("kind:{}", kind.key())
        );
    }
    // Every typed method has one id: in the host's table once it is served, else in
    // `PENDING_FEATURES` with the batch that serves it (never both).
    for m in HostMethod::ALL {
        let n = HOST_FEATURES
            .iter()
            .chain(PENDING_FEATURES.iter().map(|(f, _)| f))
            .filter(|f| **f == Feature::Call(m))
            .count();
        assert_eq!(n, 1, "{m:?}");
        assert_eq!(Feature::Call(m).id().as_str(), format!("call:{}", m.name()));
    }
    // A kind the host does not consume has no id yet (its batch adds it).
    for kind in ContributionKind::ALL {
        let consumed = consumable(&host).contains(&kind);
        assert_eq!(
            host.contains(&Feature::Kind(kind).id()),
            consumed,
            "{kind:?}"
        );
    }
}

#[test]
fn the_host_announces_the_built_rows() {
    // Ten kinds (8J Task 9's `roles`, Task 10's `prompts`, Task 11's `skills` and 8L Task 7's
    // `fileCommands` among them) and 8K's fourteen UI kinds, seven fields, twelve methods (8C Task
    // 16's four and 8K Task 9's three among them) and the model bump 1.5 was taken for (7G Task 9).
    assert_eq!(
        host_features(),
        ids(&[
            "kind:fontCatalogs",
            "kind:captionStyles",
            "kind:commands",
            "kind:hooks",
            "kind:formatTemplates",
            "kind:analyzers",
            "kind:roles",
            // 8J Task 10: saved prompts from packs.
            "kind:prompts",
            // 8J Task 11: a manifest's `skills`.
            "kind:skills",
            // 8L Task 7: file commands (the publish direction's field waits for Task 10).
            "kind:fileCommands",
            // 8K Task 7: every `ui.*` kind but `ui.panels` (Task 17's).
            "kind:ui.surfaces",
            "kind:ui.inspectors",
            "kind:ui.overlays",
            "kind:ui.railItems",
            "kind:ui.menus",
            "kind:ui.keybindings",
            "kind:ui.keymaps",
            "kind:ui.themes",
            "kind:ui.layouts",
            "kind:ui.handles",
            "kind:ui.tools",
            "kind:ui.overlays.clip",
            "kind:ui.editors",
            "kind:ui.surfaces.cards",
            "field:hooks[].onTimeout",
            "field:formatTemplates[].video.encoder",
            "field:analyzers[].artifact.qualified",
            "field:analyzers[].artifactSchema",
            "field:commands[].aliases",
            "field:models[].languages",
            // 8K Task 1: a manifest's `preview` list.
            "field:preview",
            // 8K Task 5: command fields and surface `revealable`.
            "field:commands[].audience",
            "field:commands[].category",
            "field:commands[].icon",
            "field:commands[].input",
            "field:ui.surfaces[].revealable",
            "call:project.snapshot",
            "call:project.view",
            "call:net.fetch",
            "call:net.read",
            "call:log",
            "call:media.pcm",
            "call:analysis.get",
            "call:analysis.find",
            "call:job.submit",
            // 8K Task 9: the plugin UI host calls.
            "call:ui.state.set",
            "call:ui.notify",
            "call:ui.reveal",
            "model:asset.update",
            "model:asset.location",
            "model:asset.contentHash",
            "model:asset.hash",
            "model:item.generator",
            "model:transition.params",
            "model:transition.kind.qualified",
            "model:captionstyle.safeArea",
            "model:captionstyle.origin",
            "model:style.setSafeArea",
            "model:track.closeRange",
            // #720: the host reads a `tx` result's `minSchemaVersion`.
            "wire:tx.minSchemaVersion",
            "model:mask.add",
            "model:mask.update",
            "model:mask.move",
            "model:mask.drop",
            "model:common.masks",
            // Model schema 14 (6E Task 28, OD2d): `item.relink`.
            "model:item.relink",
            // Model schema 15 (sub-project 9 O19): the content language.
            "model:project.setContentLanguage",
            "model:project.contentLanguage",
        ])
    );
}

#[test]
fn the_analysis_methods_are_hosted_not_pending() {
    // 8C Task 16 serves the methods `fin-plugin-api` types for analysis: they moved out of
    // `PENDING_FEATURES` into the host's table, announced and validated against; no method is
    // pending (a pending kind, 8L's `fileCommands` until its Task 7, is not a call).
    assert!(
        PENDING_FEATURES
            .iter()
            .all(|(f, _)| !matches!(f, Feature::Call(_))),
        "{PENDING_FEATURES:?}"
    );
    for m in [
        "call:media.pcm",
        "call:analysis.get",
        "call:analysis.find",
        "call:job.submit",
    ] {
        assert!(host_features().contains(&id(m)), "{m}");
    }
}

#[test]
fn requiring_an_unserved_method_is_host_api() {
    // A pack that requires a method the host does not serve (a reserved one) is refused at
    // validation (install, enable, `fin-plugin validate`), as the host would answer the call
    // `featureMissing`.
    for m in ["call:media.frames", "call:media.file", "call:secret.grant"] {
        let v = requiring(commands(), &["kind:commands", m]);
        let errs = check_with(&v, &files(), &ctx(SourceClass::Registry)).unwrap_err();
        assert_eq!(errs.len(), 1, "{m}: {errs:?}");
        assert_eq!(errs[0].code, "PLUGIN_HOST_API");
        assert_eq!(errs[0].details["missing"], json!([m]));
    }
}

#[test]
fn host_features_equal_the_legacy_baseline() {
    // The kinds and fields this host has are those of the legacy 1.6 baseline: nothing was added
    // or dropped by giving them ids. The legacy table has no call or model rows. Features added
    // after the freeze have no legacy row (#313's qualified artifact kinds).
    let host = host_features();
    let post_freeze = ids(&[
        "kind:prompts",
        "kind:skills",
        "field:analyzers[].artifact.qualified",
        "field:analyzers[].artifactSchema",
        "field:commands[].aliases",
        "field:models[].languages",
        "field:preview",
        // 8L Task 7: after the freeze, so no legacy row.
        "kind:fileCommands",
        "field:commands[].audience",
        "field:commands[].category",
        "field:commands[].icon",
        "field:commands[].input",
        "field:ui.surfaces[].revealable",
        // 8J Task 9: a pack's roles, reached only through `requires`.
        "kind:roles",
        // 8K Task 7: every `ui.*` kind but `ui.panels` (Task 17's).
        "kind:ui.surfaces",
        "kind:ui.inspectors",
        "kind:ui.overlays",
        "kind:ui.railItems",
        "kind:ui.menus",
        "kind:ui.keybindings",
        "kind:ui.keymaps",
        "kind:ui.themes",
        "kind:ui.layouts",
        "kind:ui.handles",
        "kind:ui.tools",
        "kind:ui.overlays.clip",
        "kind:ui.editors",
        "kind:ui.surfaces.cards",
    ]);
    let kinds_and_fields: BTreeSet<FeatureId> = host
        .iter()
        .filter(|f| matches!(f.area(), "kind" | "field") && !post_freeze.contains(*f))
        .cloned()
        .collect();
    assert_eq!(
        kinds_and_fields,
        legacy_features(fin_plugin_api::HOST_API.1)
    );
    assert!(
        LEGACY_MINORS
            .iter()
            .all(|(_, f)| matches!(f, Feature::Kind(_) | Feature::Field(_)))
    );
    // 1.0's kinds, then one minor at a time, frozen (no row ever lands here again).
    assert_eq!(
        legacy_features(0),
        ids(&["kind:fontCatalogs", "kind:captionStyles"])
    );
    assert_eq!(
        legacy_features(3),
        ids(&[
            "kind:fontCatalogs",
            "kind:captionStyles",
            "kind:commands",
            "kind:hooks",
            "kind:formatTemplates",
            "field:hooks[].onTimeout",
        ])
    );
    assert_eq!(legacy_features(4), legacy_features(5));
    assert!(LEGACY_MINORS.iter().all(|(m, _)| *m <= 6));
}

#[test]
fn reserved_methods_name_their_future_ids() {
    for m in RESERVED_METHODS {
        assert!(HostMethod::from_name(m).is_none(), "{m}");
        let f = reserved_method(m).expect("reserved");
        assert_eq!(f.as_str(), format!("call:{m}"));
        assert!(!host_features().contains(&f), "{f}");
    }
    assert_eq!(reserved_method("log"), None);
    assert_eq!(reserved_method("nope"), None);
}

#[test]
fn consumable_answers_from_the_feature_set() {
    use ContributionKind as K;
    assert_eq!(
        consumable(&legacy_features(0)),
        [K::FontCatalogs, K::CaptionStyles]
    );
    assert_eq!(
        consumable(&legacy_features(1)),
        [K::FontCatalogs, K::CaptionStyles, K::Commands]
    );
    // The legacy kinds, 8J's agent content, 8L's file commands and the `ui.*` kinds 8K Task 7
    // serves (every one but `ui.panels`), in the kind table's order.
    let before_ui = [
        K::FontCatalogs,
        K::CaptionStyles,
        K::Commands,
        K::Hooks,
        K::Skills,
        K::Prompts,
        K::Roles,
        K::Analyzers,
        K::FormatTemplates,
        K::FileCommands,
    ];
    let host: Vec<_> = ContributionKind::ALL
        .into_iter()
        .filter(|k| before_ui.contains(k) || (k.key().starts_with("ui.") && *k != K::UiPanels))
        .collect();
    assert_eq!(host.len(), 24);
    assert_eq!(consumable(&host_features()), host);
    // Calls, fields and unknown ids consume nothing.
    assert!(consumable(&ids(&["call:log", "field:hooks[].onTimeout", "kind:nope"])).is_empty());
    assert_eq!(consumable(&ids(&["kind:skills"])), [K::Skills]);
}

// --- Manifests with `requires` -----------------------------------------------------------------

/// `v` declaring `requires`.
fn requiring(v: Value, list: &[&str]) -> Value {
    set(v, "/requires", json!(list))
}

#[test]
fn a_used_feature_missing_from_requires_is_undeclared() {
    // Every derivable feature, the 1.0 kinds included, is listed; the error names all missing,
    // sorted, at `/requires`.
    let v = requiring(fixture("content-pack"), &["kind:captionStyles"]);
    let errs = check(&v).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].code, "PLUGIN_MANIFEST_INVALID");
    assert_eq!(errs[0].reason(), Some("featureUndeclared"));
    assert_eq!(errs[0].path(), Some("/requires"));
    assert_eq!(errs[0].details["features"], json!(["kind:fontCatalogs"]));
    let v = requiring(fixture("content-pack"), &[]);
    let errs = check(&v).unwrap_err();
    assert_eq!(
        errs[0].details["features"],
        json!(["kind:captionStyles", "kind:fontCatalogs"])
    );
    // Listed in any order: valid.
    let v = requiring(
        fixture("content-pack"),
        &["kind:fontCatalogs", "kind:captionStyles"],
    );
    assert_eq!(reasons(check(&v)), Vec::<String>::new());
    // Fields: `hooks[].onTimeout`.
    let v = requiring(hooks(Some("allow")), &["kind:hooks"]);
    let errs = check_with(&v, &files(), &ctx(SourceClass::Registry)).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(
        errs[0].details["features"],
        json!(["field:hooks[].onTimeout"])
    );
    let v = requiring(
        hooks(Some("allow")),
        &["kind:hooks", "field:hooks[].onTimeout"],
    );
    assert_eq!(run(&v), Vec::<String>::new());
    // Commands.
    let v = requiring(commands(), &[]);
    assert_eq!(run(&v), ["featureUndeclared"]);
    assert_eq!(
        run(&requiring(commands(), &["kind:commands"])),
        Vec::<String>::new()
    );
}

#[test]
fn requires_skips_the_legacy_range_rule() {
    // A pack with `requires` is checked by ids and its range: `^1.0` with hooks and `onTimeout`
    // listed is valid (a legacy one would be `hostApiTooLow`).
    let v = set(hooks(Some("block")), "/hostApi", json!("^1.0"));
    assert_eq!(run(&v), ["hostApiTooLow"]);
    let v = requiring(v, &["kind:hooks", "field:hooks[].onTimeout"]);
    assert_eq!(run(&v), Vec::<String>::new());
    let v = requiring(
        set(templates(), "/hostApi", json!("*")),
        &["kind:formatTemplates"],
    );
    assert_eq!(run(&v), Vec::<String>::new());
}

#[test]
fn a_template_encoder_must_be_declared() {
    let files = MemFiles::full().with(
        "templates/reel.json",
        br#"{"name": "reel", "video": {"codec": "h264", "encoder": "software"}}"#,
    );
    let v = requiring(templates(), &["kind:formatTemplates"]);
    let errs = check_with(&v, &files, &ctx(SourceClass::Registry)).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("featureUndeclared"));
    assert_eq!(
        errs[0].details["features"],
        json!(["field:formatTemplates[].video.encoder"])
    );
    let v = requiring(
        templates(),
        &[
            "kind:formatTemplates",
            "field:formatTemplates[].video.encoder",
        ],
    );
    assert!(check_with(&v, &files, &ctx(SourceClass::Registry)).is_ok());
}

#[test]
fn calls_wire_and_model_ids_are_voluntary() {
    // Not derivable: a code plugin need not list the methods it calls, and may list them.
    let v = requiring(commands(), &["kind:commands"]);
    assert_eq!(run(&v), Vec::<String>::new());
    let v = requiring(
        commands(),
        &[
            "kind:commands",
            "call:project.snapshot",
            "call:log",
            "model:asset.update",
        ],
    );
    assert_eq!(run(&v), Vec::<String>::new());
}

#[test]
fn a_required_feature_the_host_lacks_is_host_api() {
    // A made-up later method: missing, as is an id of an area the host has never heard of.
    let v = requiring(
        commands(),
        &["kind:commands", "call:media.frames", "future:thing"],
    );
    let errs = check_with(&v, &files(), &ctx(SourceClass::Registry)).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    let e = &errs[0];
    assert_eq!(e.code, "PLUGIN_HOST_API");
    assert_eq!(e.details["wanted"], json!("^1.0"));
    assert_eq!(
        e.details["host"],
        json!(fin_plugin_api::host_api().to_string())
    );
    assert_eq!(
        e.details["missing"],
        json!(["call:media.frames", "future:thing"])
    );
    // An older host (announcing the 1.2 baseline) lacks `onTimeout`.
    let c = fin_plugin_api::ValidateCtx {
        features: legacy_features(2),
        ..ctx(SourceClass::Registry)
    };
    let v = requiring(
        hooks(Some("allow")),
        &["kind:hooks", "field:hooks[].onTimeout"],
    );
    let errs = check_with(&v, &files(), &c).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(
        errs[0].details["missing"],
        json!(["field:hooks[].onTimeout"])
    );
}

#[test]
fn a_range_outside_the_host_is_host_api_with_and_without_missing() {
    let v = requiring(
        set(commands(), "/hostApi", json!("^2.0")),
        &["kind:commands"],
    );
    let errs = check_with(&v, &files(), &ctx(SourceClass::Registry)).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].code, "PLUGIN_HOST_API");
    assert_eq!(
        errs[0].details,
        json!({ "wanted": "^2.0", "host": fin_plugin_api::host_api().to_string() })
            .as_object()
            .unwrap()
            .clone()
    );
    // The full semver match stays: `^1.7` and `=1.3.0` leave a 1.6 host out.
    for r in ["^1.7", "=1.3.0"] {
        let v = requiring(set(commands(), "/hostApi", json!(r)), &["kind:commands"]);
        let errs = check_with(&v, &files(), &ctx(SourceClass::Registry)).unwrap_err();
        assert_eq!(
            errs.iter().map(|e| e.code.as_str()).collect::<Vec<_>>(),
            ["PLUGIN_HOST_API"],
            "{r}"
        );
    }
    // Both: one error with both.
    let v = requiring(
        set(commands(), "/hostApi", json!("^2.0")),
        &["kind:commands", "call:media.frames"],
    );
    let errs = check_with(&v, &files(), &ctx(SourceClass::Registry)).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].details["wanted"], json!("^2.0"));
    assert_eq!(errs[0].details["missing"], json!(["call:media.frames"]));
}

#[test]
fn incompatible_is_the_validators_host_api_error() {
    // #428: registry search marks a listing with what `incompatible` says, the function the
    // validator's `PLUGIN_HOST_API` is made from: the same details and message.
    let host = fin_plugin_api::host_api();
    let features = host_features();
    let cases: [(&str, Option<&[&str]>); 5] = [
        ("^1.0", Some(&["kind:commands"])),
        ("^2.0", Some(&["kind:commands"])),
        ("^1.0", Some(&["kind:commands", "call:media.frames"])),
        ("^2.0", Some(&["kind:commands", "call:media.frames"])),
        ("^2.0", None),
    ];
    for (range, requires) in cases {
        let mut v = set(commands(), "/hostApi", json!(range));
        if let Some(list) = requires {
            v = requiring(v, list);
        }
        let want = check_with(&v, &files(), &ctx(SourceClass::Registry))
            .err()
            .and_then(|errs| errs.into_iter().find(|e| e.code == "PLUGIN_HOST_API"));
        let req: Option<Vec<FeatureId>> = requires.map(|l| l.iter().map(|s| id(s)).collect());
        let got = fin_plugin_api::incompatible(
            &semver::VersionReq::parse(range).unwrap(),
            req.as_deref(),
            &host,
            &features,
        );
        match (want, got) {
            (None, None) => {}
            (Some(e), Some(i)) => {
                assert_eq!(
                    serde_json::to_value(&i).unwrap(),
                    Value::Object(e.details.clone()),
                    "{range} {requires:?}"
                );
                assert_eq!(i.message(), e.message, "{range} {requires:?}");
            }
            (want, got) => panic!("{range} {requires:?}: validator {want:?}, shared {got:?}"),
        }
    }
}

#[test]
fn requires_entries_are_checked() {
    // Grammar at `/requires/<i>` (`featureId`), a repeat at its second index (`duplicateFeature`).
    let v = requiring(
        commands(),
        &["kind:commands", "Kind:Bad", "call:log", "call:log"],
    );
    let errs = check_with(&v, &files(), &ctx(SourceClass::Registry)).unwrap_err();
    let got: Vec<_> = errs
        .iter()
        .map(|e| {
            (
                e.reason().unwrap_or(&e.code).to_string(),
                e.path().map(str::to_string),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("featureId".to_string(), Some("/requires/1".to_string())),
            (
                "duplicateFeature".to_string(),
                Some("/requires/3".to_string())
            ),
        ],
        "{errs:?}"
    );
    // Not a string: a schema error.
    let v = set(commands(), "/requires", json!([1]));
    assert_eq!(run(&v), ["schema"]);
    // Absent, `[]` and `null` side by side: absent is legacy, `[]` the new mode, and an
    // explicit `null` is a schema error (never read as absent, which would pick legacy).
    let absent = check(&fixture("content-pack")).unwrap();
    assert_eq!(absent.requires, None);
    let empty = requiring(fixture("content-pack"), &[]);
    assert_eq!(reasons(check(&empty)), ["featureUndeclared"]);
    let null = set(fixture("content-pack"), "/requires", Value::Null);
    let errs = check(&null).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("schema"));
    assert!(errs[0].message.contains("requires"), "{}", errs[0].message);
    // The generated schema has no null either.
    let schema = serde_json::to_value(schemars::schema_for!(fin_plugin_api::Manifest)).unwrap();
    assert_eq!(
        schema["properties"]["requires"]["type"],
        json!("array"),
        "{}",
        schema["properties"]["requires"]
    );
    // Absent and present-empty differ: absent is legacy.
    let m = check(&fixture("content-pack")).unwrap();
    assert_eq!(m.requires, None);
    let v = requiring(
        fixture("content-pack"),
        &["kind:captionStyles", "kind:fontCatalogs"],
    );
    let m = check(&v).unwrap();
    assert_eq!(m.requires.as_deref().map(<[FeatureId]>::len), Some(2));
    // It round-trips as written (order kept).
    assert_eq!(
        serde_json::to_value(&m).unwrap()["requires"],
        json!(["kind:captionStyles", "kind:fontCatalogs"])
    );
}

#[test]
fn an_unconsumed_kind_names_its_feature() {
    // `rubrics` is not consumed: `PLUGIN_CONTRIBUTION_UNSUPPORTED {kind, hostApi, feature}`, and
    // a pack requiring its id is missing it.
    let v = set(fixture("content-pack"), "/contributes/rubrics", json!([]));
    let errs = check(&v).unwrap_err();
    let e = errs
        .iter()
        .find(|e| e.code == "PLUGIN_CONTRIBUTION_UNSUPPORTED")
        .expect("unsupported");
    assert_eq!(e.details["feature"], json!("kind:rubrics"));
    let v = requiring(
        v,
        &["kind:fontCatalogs", "kind:captionStyles", "kind:rubrics"],
    );
    let mut codes: Vec<_> = check(&v)
        .unwrap_err()
        .into_iter()
        .map(|e| (e.code, e.details.get("missing").cloned()))
        .collect();
    codes.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        codes,
        [
            ("PLUGIN_CONTRIBUTION_UNSUPPORTED".to_string(), None),
            ("PLUGIN_HOST_API".to_string(), Some(json!(["kind:rubrics"]))),
        ]
    );
    // Not listed: undeclared besides.
    let v = set(fixture("content-pack"), "/contributes/rubrics", json!([]));
    let v = requiring(v, &["kind:fontCatalogs", "kind:captionStyles"]);
    let r = reasons(check(&v));
    assert!(r.contains(&"featureUndeclared".to_string()), "{r:?}");
}

#[test]
fn ui_kinds_consumable_but_panels() {
    // 8K Task 7 serves every `ui.*` kind but `ui.panels` (Task 17's): each has its `kind:` row in
    // the host's table, and a pack contributing one (listed in `preview` and required) validates.
    // `ui.panels` stays typed and pending, refused with its own id.
    let host = host_features();
    let ui = ContributionKind::ALL
        .into_iter()
        .filter(|k| k.key().starts_with("ui."));
    for kind in ui {
        let key = kind.key();
        let id = Feature::Kind(kind).id();
        assert_eq!(kind.stability(), Stability::Preview, "{key}");
        let v = set(
            fixture("content-pack"),
            "/contributes/ui",
            support::ui_contributes(key),
        );
        let v = set(v, "/preview", json!([key]));
        let v = requiring(
            v,
            &[
                "kind:fontCatalogs",
                "kind:captionStyles",
                id.as_str(),
                "field:preview",
            ],
        );
        if kind == ContributionKind::UiPanels {
            assert!(!host.contains(&id));
            assert!(
                PENDING_FEATURES
                    .iter()
                    .any(|(f, batch)| *f == Feature::Kind(kind) && *batch == "8K Task 17")
            );
            let errs = check(&v).unwrap_err();
            let e = errs
                .iter()
                .find(|e| e.code == "PLUGIN_CONTRIBUTION_UNSUPPORTED")
                .unwrap_or_else(|| panic!("{errs:?}"));
            assert_eq!(e.details["kind"], json!(key));
            assert_eq!(e.details["feature"], json!(id.as_str()));
        } else {
            assert!(host.contains(&id), "{key}");
            assert!(check(&v).is_ok(), "{key}: {:?}", check(&v));
        }
    }
}

// --- Legacy manifests (no `requires`): as before ------------------------------------------------

#[test]
fn a_range_admitting_a_host_below_a_used_feature_is_too_low() {
    for (v, minor, feature) in [
        (commands(), 1, "commands"),
        (hooks(None), 2, "hooks"),
        (hooks(Some("allow")), 3, "hooks[].onTimeout"),
        (templates(), 3, "formatTemplates"),
    ] {
        for low in [
            "^1.0",
            ">=1.0",
            "~1.0",
            "1",
            "*",
            "=1.0.0",
            ">=0.9",
            ">=1.0.5, <1.4",
        ]
        .iter()
        .chain(if minor >= 2 { &["^1.1"][..] } else { &[][..] })
        .chain(if minor >= 3 {
            &["^1.2", "~1.2.4"][..]
        } else {
            &[][..]
        }) {
            let v = set(v.clone(), "/hostApi", json!(low));
            let errs = check_with(&v, &files(), &ctx(SourceClass::Registry)).unwrap_err();
            // A range that also leaves this host out is `PLUGIN_HOST_API` besides.
            let errs: Vec<_> = errs
                .iter()
                .filter(|e| e.code != "PLUGIN_HOST_API")
                .collect();
            assert_eq!(errs.len(), 1, "{low} {feature}: {errs:?}");
            let e = errs[0];
            assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID", "{low}");
            assert_eq!(e.reason(), Some("hostApiTooLow"), "{low}");
            assert_eq!(e.path(), Some("/hostApi"));
            assert_eq!(e.details["needs"], json!(format!("1.{minor}.0")), "{low}");
            assert!(
                e.details["features"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(feature)),
                "{low}: {e:?}"
            );
        }
        for ok in [
            format!("^1.{minor}"),
            format!(">=1.{minor}"),
            format!(">=1.{minor}.0, <2"),
        ] {
            let v = set(v.clone(), "/hostApi", json!(ok));
            assert_eq!(run(&v), Vec::<String>::new(), "{ok} {feature}");
        }
    }
    // A 1.0 pack that uses only 1.0 kinds is fine at `^1.0`.
    assert!(check(&fixture("content-pack")).is_ok());
}

#[test]
fn legacy_host_api_outcomes() {
    // Today's `PLUGIN_HOST_API` outcomes of a legacy manifest, as a table: `(range, refused)`.
    for (range, refused) in [
        ("^1.0", false),
        ("^1.6", false),
        (">=1.0, <2", false),
        ("*", false),
        ("^1.7", true),
        ("=1.3.0", true),
        ("^2.0", true),
        ("<1.0", true),
    ] {
        let v = set(fixture("content-pack"), "/hostApi", json!(range));
        let errs = check(&v).err().unwrap_or_default();
        let host: Vec<_> = errs
            .iter()
            .filter(|e| e.code == "PLUGIN_HOST_API")
            .collect();
        assert_eq!(host.len(), usize::from(refused), "{range}: {errs:?}");
        if let Some(e) = host.first() {
            // `{range, host}` only: a legacy manifest requires no ids.
            assert_eq!(e.details.len(), 2, "{range}: {e:?}");
            assert_eq!(e.details["wanted"], json!(range));
        }
    }
}

#[test]
fn the_highest_minor_used_decides() {
    // Hooks (1.2) with `onTimeout` (1.3) and commands (1.1): 1.3 is needed; at `^1.2` the
    // error names only what 1.2 lacks.
    let mut v = hooks(Some("block"));
    v["contributes"]["commands"] = json!([serde_json::from_str::<Value>(TIDY).unwrap()]);
    v["messages"] = json!("i18n");
    v["locales"] = json!(["en"]);
    let v = set(v, "/hostApi", json!("^1.2"));
    let errs = check_with(&v, &files(), &ctx(SourceClass::Registry)).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].details["needs"], json!("1.3.0"));
    assert_eq!(errs[0].details["features"], json!(["hooks[].onTimeout"]));
    assert_eq!(errs[0].details["admits"], json!("1.2.0"));
}

#[test]
fn the_legacy_table_matches_consumable() {
    // Every kind the legacy baseline adds after 1.0 is in the table at the minor that adds it,
    // and every kind in the table is consumed from that minor and not before. A kind added after
    // the freeze (8J Task 9's `roles`, Task 10's `prompts`, Task 11's `skills`, 8K Task 7's
    // `ui.*` kinds but `ui.panels`, 8L Task 7's `fileCommands`) has no row: a manifest reaches it
    // only through `requires`.
    let post_freeze: Vec<_> = ContributionKind::ALL
        .into_iter()
        .filter(|k| {
            matches!(
                k,
                ContributionKind::Roles
                    | ContributionKind::Prompts
                    | ContributionKind::Skills
                    | ContributionKind::FileCommands
            ) || (k.key().starts_with("ui.") && *k != ContributionKind::UiPanels)
        })
        .collect();
    let host = fin_plugin_api::HOST_API.1;
    for kind in ContributionKind::ALL {
        let first = (0..=host).find(|m| consumable(&legacy_features(*m)).contains(&kind));
        let listed = LEGACY_MINORS.iter().find_map(|(m, f)| match f {
            Feature::Kind(k) if *k == kind => Some(*m),
            _ => None,
        });
        assert_eq!(listed, first, "{kind:?}");
        if post_freeze.contains(&kind) {
            assert_eq!(first, None, "{kind:?}");
        }
        assert_eq!(
            consumable(&host_features()).contains(&kind),
            first.is_some() || post_freeze.contains(&kind),
            "{kind:?}"
        );
    }
}

#[test]
fn every_built_in_effect_kind_is_reserved() {
    // Audit PLUG-7: each of `fin-core`'s built-in kinds has a row, so a new built-in cannot land
    // without one; today's rows bind every pack (no feature), a later built-in's binds only a
    // manifest that requires the feature adding it.
    use fin_plugin_api::effect_kinds::{RESERVED_EFFECT_KINDS, reserved_by};
    for kind in fin_core::params::effect_kinds() {
        let row = RESERVED_EFFECT_KINDS.iter().find(|(_, k)| k == kind);
        assert!(
            row.is_some(),
            "built-in effect kind {kind} has no RESERVED_EFFECT_KINDS row"
        );
        assert!(reserved_by(&[], kind), "{kind}");
        assert!(reserved_by(&[id("kind:commands")], kind), "{kind}");
    }
    assert_eq!(
        RESERVED_EFFECT_KINDS.len(),
        fin_core::params::effect_kinds().len()
    );
    // Every feature a row names is one this host has.
    for (f, k) in RESERVED_EFFECT_KINDS {
        if let Some(f) = f {
            assert!(host_features().contains(&id(f)), "{k}: {f}");
        }
    }
    assert!(!reserved_by(&[], "glow"));
}

#[test]
fn pack_template_with_encoder_needs_the_new_host_api() {
    // 6E Task 32: a template's `video.encoder` (`auto` or `software`) is a field host 1.6 added;
    // an older host refuses it as an unknown field, so a legacy pack that sets it in any of its
    // templates declares ^1.6. Leaving it out keeps 1.3 enough.
    let files = |encoder: Option<&str>| {
        let mut t = json!({ "name": "reel", "video": { "codec": "h264" } });
        if let Some(e) = encoder {
            t["video"]["encoder"] = json!(e);
        }
        MemFiles::full()
            .with("templates/plain.json", br#"{"name": "plain"}"#)
            .with("templates/reel.json", t.to_string().as_bytes())
    };
    let pack = |host: &str| {
        let v = set(
            fixture("content-pack"),
            "/contributes",
            json!({ "formatTemplates": ["templates/plain.json", "templates/reel.json"] }),
        );
        set(v, "/hostApi", json!(host))
    };
    let errs = |host: &str, encoder: Option<&str>| {
        check_with(&pack(host), &files(encoder), &ctx(SourceClass::Registry))
            .err()
            .unwrap_or_default()
            .into_iter()
            .filter(|e| e.code != "PLUGIN_HOST_API")
            .collect::<Vec<_>>()
    };
    for encoder in ["software", "auto"] {
        for low in ["^1.3", "^1.4", "^1.5", ">=1.3, <2"] {
            let errs = errs(low, Some(encoder));
            assert_eq!(errs.len(), 1, "{low} {encoder}: {errs:?}");
            assert_eq!(errs[0].reason(), Some("hostApiTooLow"), "{low}");
            assert_eq!(errs[0].details["needs"], json!("1.6.0"), "{low}");
            assert_eq!(
                errs[0].details["features"],
                json!(["formatTemplates[].video.encoder"]),
                "{low}"
            );
        }
        let ok = errs("^1.6", Some(encoder));
        assert!(ok.is_empty(), "{encoder}: {ok:?}");
    }
    let ok = errs("^1.3", None);
    assert!(ok.is_empty(), "{ok:?}");
    assert!(
        LEGACY_MINORS.contains(&(6, Feature::Field("formatTemplates[].video.encoder"))),
        "{LEGACY_MINORS:?}"
    );
}

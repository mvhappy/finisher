//! The `fileCommands` contribution (plan 8L Task 1, Decisions 1–2; fc §3.11): a file command
//! imports, exports or publishes a file through a cold `plugin.file` job. `import` and `publish`
//! accept media types and `export` produces them, each from the host's closed table
//! (`media_types`); names share the plugin's command namespace (`nameTaken`); each direction
//! needs its permission. The kind is consumable because the host announces `kind:fileCommands`
//! (Task 7); a publish command's field `field:fileCommands[].direction.publish` is derived (a
//! manifest using it must require it) but not announced until Task 10, so the tests that
//! validate a publish command use a feature set holding it.

use crate::support;

use std::collections::BTreeSet;

use fin_plugin_api::features::{DERIVED_FIELDS, FeatureId, HOST_FEATURES, PENDING_FEATURES};
use fin_plugin_api::manifest::{FileCommandContribution, FileDirection};
use fin_plugin_api::media_types::{self, MEDIA_TYPES};
use fin_plugin_api::{
    ContributionKind, Invalid, Manifest, SourceClass, ValidateCtx, host_features,
};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture, remove, set};

const KIND: &str = "kind:fileCommands";
const PUBLISH_FIELD: &str = "field:fileCommands[].direction.publish";

/// A code plugin with one file command of each direction, the permissions they need, and a
/// command `tidy` (so a name collision has something to collide with).
fn plugin() -> Value {
    let v = set(fixture("code-node"), "/messages", json!("i18n"));
    let v = set(v, "/locales", json!(["en"]));
    let v = set(
        v,
        "/requires",
        json!([
            "kind:commands",
            "field:commands[].aliases",
            KIND,
            PUBLISH_FIELD
        ]),
    );
    // Commands are a 1.1 kind: a legacy (no `requires`) variant must not admit 1.0.
    let v = set(v, "/hostApi", json!("^1.6"));
    let v = set(
        v,
        "/permissions",
        json!([
            { "perm": "project:read" },
            { "perm": "project:write" },
            { "perm": "net", "origins": ["https://upload.example.org"] }
        ]),
    );
    set(
        v,
        "/contributes",
        json!({
            "commands": [
                { "name": "tidy", "title": "cmd.tidy", "args": { "type": "object", "additionalProperties": false },
                  "aliases": [{ "name": "clean", "state": "live" }, { "name": "neat", "state": "retired" }] }
            ],
            "fileCommands": [
                {
                    "name": "import-srt",
                    "title": "file.importSrt",
                    "direction": "import",
                    "accepts": ["application/x-subrip", "text/vtt"],
                    "args": {
                        "type": "object",
                        "properties": {
                            "offsetMs": { "type": "integer", "description": "file.arg.offset" }
                        },
                        "additionalProperties": false
                    }
                },
                {
                    "name": "export-edl",
                    "title": "file.exportEdl",
                    "direction": "export",
                    "produces": ["text/x-edl"],
                    "args": { "type": "object", "additionalProperties": false },
                    "timeoutS": 120
                },
                {
                    "name": "publish-mp4",
                    "title": "file.publish",
                    "direction": "publish",
                    "accepts": ["video/mp4"],
                    "args": { "type": "object", "additionalProperties": false }
                }
            ]
        }),
    )
}

fn files() -> MemFiles {
    let en = json!({
        "cmd.tidy": "Tidy",
        "file.importSrt": "Import SRT",
        "file.exportEdl": "Export EDL",
        "file.publish": "Publish",
        "file.arg.offset": "Offset",
    });
    MemFiles::full().with("i18n/en.json", en.to_string().as_bytes())
}

/// This host's features plus the publish direction's field (what Task 10 announces).
fn with_feature() -> ValidateCtx<'static> {
    let mut features: BTreeSet<FeatureId> = host_features();
    features.insert(FeatureId::parse(PUBLISH_FIELD).unwrap());
    ValidateCtx {
        features,
        ..ctx(SourceClass::Registry)
    }
}

fn run(v: &Value) -> Result<Manifest, Vec<Invalid>> {
    check_with(v, &files(), &with_feature())
}

/// The `PLUGIN_MANIFEST_INVALID` errors, as `(path, reason)`; panics on any other code.
fn invalid(v: &Value) -> Vec<(String, String)> {
    run(v)
        .unwrap_err()
        .iter()
        .map(|e| {
            assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID", "{e:?}");
            (
                e.path().unwrap().to_string(),
                e.reason().unwrap().to_string(),
            )
        })
        .collect()
}

fn one(v: &Value) -> Invalid {
    let errs = run(v).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    errs.into_iter().next().unwrap()
}

const IMPORT: &str = "/contributes/fileCommands/0";
const EXPORT: &str = "/contributes/fileCommands/1";
const PUBLISH: &str = "/contributes/fileCommands/2";

#[test]
fn file_command_parses_and_round_trips() {
    let m = run(&plugin()).unwrap();
    let fc = m.contributes.file_commands.as_ref().unwrap();
    assert_eq!(fc.len(), 3);
    assert_eq!(
        fc[1],
        FileCommandContribution {
            name: "export-edl".into(),
            title: "file.exportEdl".into(),
            direction: FileDirection::Export,
            accepts: None,
            produces: Some(vec!["text/x-edl".into()]),
            args: serde_json::from_value(
                json!({ "type": "object", "additionalProperties": false })
            )
            .unwrap(),
            timeout_s: Some(120),
        }
    );
    assert_eq!(fc[0].direction, FileDirection::Import);
    assert_eq!(fc[2].direction, FileDirection::Publish);
    assert_eq!(fc[0].timeout_s, None);
    assert!(
        m.contributes
            .kinds()
            .contains(&ContributionKind::FileCommands)
    );
    // It serialises back unchanged: absent options stay absent.
    assert_eq!(
        serde_json::to_value(&m).unwrap()["contributes"]["fileCommands"],
        plugin()["contributes"]["fileCommands"]
    );
    // Present but empty is still the kind (refused by presence where it is not consumed).
    let empty: Manifest =
        serde_json::from_value(set(plugin(), "/contributes/fileCommands", json!([]))).unwrap();
    assert_eq!(empty.contributes.file_commands.as_deref(), Some(&[][..]));
    assert!(
        empty
            .contributes
            .kinds()
            .contains(&ContributionKind::FileCommands)
    );
    assert_eq!(
        serde_json::to_value(&empty).unwrap()["contributes"]["fileCommands"],
        json!([])
    );
    // Unknown fields are refused at parse.
    let typo = set(plugin(), &format!("{IMPORT}/accept"), json!(["text/vtt"]));
    assert!(serde_json::from_value::<Manifest>(typo).is_err());
}

#[test]
fn import_needs_accepts_and_refuses_produces() {
    let v = remove(plugin(), &format!("{IMPORT}/accepts"));
    assert_eq!(
        invalid(&v),
        [(format!("{IMPORT}/accepts"), "acceptsRequired".to_string())]
    );
    let v = set(plugin(), &format!("{IMPORT}/accepts"), json!([]));
    assert_eq!(
        invalid(&v),
        [(format!("{IMPORT}/accepts"), "acceptsRequired".to_string())]
    );
    let v = set(
        plugin(),
        &format!("{IMPORT}/produces"),
        json!(["text/x-edl"]),
    );
    assert_eq!(
        invalid(&v),
        [(format!("{IMPORT}/produces"), "producesRefused".to_string())]
    );
    // Publish follows import's rule.
    let v = set(
        plugin(),
        &format!("{PUBLISH}/produces"),
        json!(["video/mp4"]),
    );
    assert_eq!(
        invalid(&v),
        [(format!("{PUBLISH}/produces"), "producesRefused".to_string())]
    );
    let v = remove(plugin(), &format!("{PUBLISH}/accepts"));
    assert_eq!(
        invalid(&v),
        [(format!("{PUBLISH}/accepts"), "acceptsRequired".to_string())]
    );
}

#[test]
fn export_needs_produces() {
    let v = remove(plugin(), &format!("{EXPORT}/produces"));
    assert_eq!(
        invalid(&v),
        [(format!("{EXPORT}/produces"), "producesRequired".to_string())]
    );
    let v = set(plugin(), &format!("{EXPORT}/accepts"), json!(["text/vtt"]));
    assert_eq!(
        invalid(&v),
        [(format!("{EXPORT}/accepts"), "acceptsRefused".to_string())]
    );
}

#[test]
fn unknown_media_type_refused() {
    let v = set(
        plugin(),
        &format!("{IMPORT}/accepts"),
        json!(["application/x-subrip", "text/x-nope"]),
    );
    let e = one(&v);
    assert_eq!(e.reason(), Some("mediaType"));
    assert_eq!(e.path(), Some(&*format!("{IMPORT}/accepts/1")));
    assert_eq!(e.details["mediaType"], "text/x-nope");
    // A listed type twice.
    let v = set(
        plugin(),
        &format!("{EXPORT}/produces"),
        json!(["text/x-edl", "text/x-edl"]),
    );
    let e = one(&v);
    assert_eq!(e.reason(), Some("duplicateMediaType"));
    assert_eq!(e.path(), Some(&*format!("{EXPORT}/produces/1")));
    assert_eq!(e.details["mediaType"], "text/x-edl");
    // More than 16 is refused once for the list (17 distinct table types).
    let many: Vec<&str> = MEDIA_TYPES.iter().map(|(t, _)| *t).take(17).collect();
    assert_eq!(many.len(), 17);
    let v = set(plugin(), &format!("{IMPORT}/accepts"), json!(many));
    let e = one(&v);
    assert_eq!(e.reason(), Some("tooManyMediaTypes"));
    assert_eq!(e.details["count"], 17);
    assert_eq!(e.details["max"], 16);
    // Case matters: the table is lowercase.
    let v = set(
        plugin(),
        &format!("{PUBLISH}/accepts"),
        json!(["Video/MP4"]),
    );
    assert_eq!(one(&v).reason(), Some("mediaType"));
}

#[test]
fn name_collides_with_command_refused() {
    for taken in ["tidy", "clean", "neat"] {
        let v = set(plugin(), &format!("{EXPORT}/name"), json!(taken));
        let e = one(&v);
        assert_eq!(e.reason(), Some("nameTaken"), "{taken}");
        assert_eq!(e.path(), Some(&*format!("{EXPORT}/name")));
        assert_eq!(e.details["name"], taken);
        assert!(
            e.details["owner"]
                .as_str()
                .unwrap()
                .starts_with("/contributes/commands/0/"),
            "{e:?}"
        );
    }
    // Two file commands of one name.
    let v = set(plugin(), &format!("{EXPORT}/name"), json!("import-srt"));
    assert_eq!(
        invalid(&v),
        [(format!("{EXPORT}/name"), "duplicateFileCommand".to_string())]
    );
    // The command grammar.
    let v = set(plugin(), &format!("{EXPORT}/name"), json!("Export EDL"));
    assert_eq!(
        invalid(&v),
        [(format!("{EXPORT}/name"), "commandName".to_string())]
    );
}

#[test]
fn import_without_project_write_refused() {
    // `project:read` serves export, not import.
    let v = set(
        plugin(),
        "/permissions",
        json!([
            { "perm": "project:read" },
            { "perm": "net", "origins": ["https://upload.example.org"] }
        ]),
    );
    let e = one(&v);
    assert_eq!(e.reason(), Some("permissionMissing"));
    assert_eq!(e.path(), Some(&*format!("{IMPORT}/direction")));
    assert_eq!(e.details["needs"], "project:write");
    // Import reads the snapshot held for it too (Decision 5), so `project:write` alone is not
    // enough either.
    let only_import = |perms: Value| {
        let v = set(plugin(), "/permissions", perms);
        let fc = v["contributes"]["fileCommands"][0].clone();
        set(v, "/contributes/fileCommands", json!([fc]))
    };
    assert_eq!(
        only_import(json!([]))["contributes"]["fileCommands"][0]["direction"],
        "import"
    );
    assert!(
        run(&only_import(
            json!([{ "perm": "project:read" }, { "perm": "project:write" }])
        ))
        .is_ok()
    );
    let e = one(&only_import(json!([{ "perm": "project:write" }])));
    assert_eq!(e.reason(), Some("permissionMissing"));
    assert_eq!(e.details["needs"], "project:read");
    let missing: Vec<_> = run(&only_import(json!([])))
        .unwrap_err()
        .iter()
        .map(|e| e.details["needs"].clone())
        .collect();
    assert_eq!(missing, [json!("project:read"), json!("project:write")]);
    // Export needs `project:read`, which `project:write` does not imply (a plugin's
    // `project.snapshot` needs `project:read`, `plugins/host/rights.ts`).
    let only_export = |perms: Value| {
        let v = set(plugin(), "/permissions", perms);
        let fc = v["contributes"]["fileCommands"][1].clone();
        set(v, "/contributes/fileCommands", json!([fc]))
    };
    assert!(run(&only_export(json!([{ "perm": "project:read" }]))).is_ok());
    for perms in [json!([]), json!([{ "perm": "project:write" }])] {
        let e = one(&only_export(perms));
        assert_eq!(e.reason(), Some("permissionMissing"));
        assert_eq!(e.path(), Some("/contributes/fileCommands/0/direction"));
        assert_eq!(e.details["needs"], "project:read");
    }
}

#[test]
fn publish_without_net_refused() {
    let v = set(
        plugin(),
        "/permissions",
        json!([{ "perm": "project:read" }, { "perm": "project:write" }]),
    );
    let e = one(&v);
    assert_eq!(e.reason(), Some("permissionMissing"));
    assert_eq!(e.path(), Some(&*format!("{PUBLISH}/direction")));
    assert_eq!(e.details["needs"], "net");
}

#[test]
fn timeout_args_and_messages_checked() {
    for bad in [0, 3601] {
        let v = set(plugin(), &format!("{EXPORT}/timeoutS"), json!(bad));
        assert_eq!(
            invalid(&v),
            [(
                format!("{EXPORT}/timeoutS"),
                "fileCommandTimeout".to_string()
            )]
        );
    }
    let v = set(plugin(), &format!("{EXPORT}/timeoutS"), json!(3600));
    assert!(run(&v).is_ok());
    let v = set(
        plugin(),
        &format!("{EXPORT}/args"),
        json!({ "type": "string" }),
    );
    assert_eq!(
        invalid(&v),
        [(format!("{EXPORT}/args"), "argsSchema".to_string())]
    );
    // The title and the args' descriptions are message keys in the `en` catalogue.
    let r = check_with(
        &plugin(),
        &MemFiles::full().with("i18n/en.json", br#"{"cmd.tidy": "Tidy"}"#),
        &with_feature(),
    );
    let missing: Vec<String> = r
        .unwrap_err()
        .iter()
        .filter(|e| e.reason() == Some("messageKeyMissing"))
        .map(|e| e.path().unwrap().to_string())
        .collect();
    assert_eq!(
        missing,
        [
            format!("{IMPORT}/title"),
            format!("{IMPORT}/args/properties/offsetMs/description"),
            format!("{EXPORT}/title"),
            format!("{PUBLISH}/title"),
        ]
    );
}

/// A host that does not announce `kind:fileCommands` (an older one), the publish field aside.
fn without_kind() -> ValidateCtx<'static> {
    let mut c = with_feature();
    c.features.remove(&FeatureId::parse(KIND).unwrap());
    c
}

/// `plugin()` less its publish command and the field's id: what this host accepts today.
fn no_publish() -> Value {
    let mut commands = plugin()["contributes"]["fileCommands"].clone();
    commands.as_array_mut().unwrap().truncate(2);
    let v = set(plugin(), "/contributes/fileCommands", commands);
    set(
        v,
        "/requires",
        json!(["kind:commands", "field:commands[].aliases", KIND]),
    )
}

#[test]
fn unsupported_without_feature() {
    // The host announces the kind (Task 7), no longer pending; against a host that does not
    // (an older one) the kind is refused by presence, as every unconsumed kind, and none of its
    // entries is checked.
    assert!(host_features().contains(&FeatureId::parse(KIND).unwrap()));
    assert!(
        PENDING_FEATURES
            .iter()
            .all(|(f, _)| f.id().as_str() != KIND)
    );
    let bad = set(
        plugin(),
        &format!("{IMPORT}/accepts"),
        json!(["text/x-nope"]),
    );
    for v in [plugin(), bad] {
        let errs = check_with(&v, &files(), &without_kind()).unwrap_err();
        let unsupported: Vec<&Invalid> = errs
            .iter()
            .filter(|e| e.code == "PLUGIN_CONTRIBUTION_UNSUPPORTED")
            .collect();
        assert_eq!(unsupported.len(), 1, "{errs:?}");
        assert_eq!(unsupported[0].details["kind"], "fileCommands");
        assert_eq!(unsupported[0].details["feature"], KIND);
        // Requiring the kind also says the host lacks it; nothing else is reported.
        let codes: Vec<&str> = errs.iter().map(|e| e.code.as_str()).collect();
        assert_eq!(
            codes,
            ["PLUGIN_HOST_API", "PLUGIN_CONTRIBUTION_UNSUPPORTED"],
            "{errs:?}"
        );
        assert_eq!(errs[0].details["missing"], json!([KIND]));
    }
}

#[test]
fn consumable_with_feature() {
    let m = run(&plugin()).unwrap();
    assert_eq!(
        m.contributes.kinds(),
        [ContributionKind::Commands, ContributionKind::FileCommands]
    );
    // This host (Task 7): the kind is announced, so a manifest of import and export commands
    // validates against its own feature set, no publish field needed.
    let m = check_with(&no_publish(), &files(), &ctx(SourceClass::Registry)).unwrap();
    assert_eq!(m.contributes.file_commands.as_ref().unwrap().len(), 2);
    // The kind is derived: a manifest that does not require it is told to.
    let v = set(
        no_publish(),
        "/requires",
        json!(["kind:commands", "field:commands[].aliases"]),
    );
    let errs = check_with(&v, &files(), &ctx(SourceClass::Registry)).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("featureUndeclared"));
    assert_eq!(errs[0].details["features"], json!([KIND]));
}

#[test]
fn publish_without_requires_is_feature_undeclared() {
    // The direction's field is derived: a manifest with a publish command that requires the kind
    // but not the field is told to require it.
    let v = set(
        plugin(),
        "/requires",
        json!(["kind:commands", "field:commands[].aliases", KIND]),
    );
    let e = one(&v);
    assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID");
    assert_eq!(e.reason(), Some("featureUndeclared"));
    assert_eq!(e.path(), Some("/requires"));
    assert_eq!(e.details["features"], json!([PUBLISH_FIELD]));
    // A legacy manifest (no `requires`) is told to require what the host it is validated for
    // announces (`ctx.features`, as `fin-plugin validate --features` widens it): here the field
    // too; a host without the field leaves it out.
    let legacy = remove(plugin(), "/requires");
    let e = one(&legacy);
    assert_eq!(e.reason(), Some("featureUndeclared"));
    assert_eq!(
        e.details["features"],
        json!(["field:commands[].aliases", PUBLISH_FIELD, KIND])
    );
    let plain = ctx(SourceClass::Registry);
    let errs = check_with(&legacy, &files(), &plain).unwrap_err();
    let e = errs
        .iter()
        .find(|e| e.reason() == Some("featureUndeclared"))
        .unwrap();
    assert_eq!(
        e.details["features"],
        json!(["field:commands[].aliases", KIND])
    );
    // Import and export commands use no such field.
    assert!(run(&no_publish()).is_ok());
    // It is a derived field with its use test, and not announced (Task 10).
    assert!(
        DERIVED_FIELDS
            .iter()
            .any(|f| f.id().as_str() == PUBLISH_FIELD)
    );
}

#[test]
fn publish_refused_until_task_10() {
    // The publish direction is typed and validated, but this host does not announce its field:
    // a manifest requiring it (it must, to use it) is `PLUGIN_HOST_API {missing}`.
    assert!(
        !HOST_FEATURES
            .iter()
            .any(|f| f.id().as_str() == PUBLISH_FIELD)
    );
    let errs = check_with(&plugin(), &files(), &ctx(SourceClass::Registry)).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].code, "PLUGIN_HOST_API");
    assert_eq!(errs[0].details["missing"], json!([PUBLISH_FIELD]));
}

#[test]
fn media_type_table_extensions_unique() {
    let mut seen = BTreeSet::new();
    let mut types = BTreeSet::new();
    for (t, exts) in MEDIA_TYPES {
        assert!(types.insert(*t), "{t} listed twice");
        assert!(media_types::is_media_type(t));
        assert_eq!(media_types::extensions(t), Some(*exts));
        assert!(!exts.is_empty(), "{t} has no extension");
        for e in *exts {
            assert!(
                !e.is_empty()
                    && e.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()),
                "{t}: extension {e:?} is not lowercase without a dot"
            );
            assert!(seen.insert(*e), "extension {e} maps to two types");
            assert_eq!(media_types::type_of_extension(e), Some(*t));
        }
    }
    for (t, e) in [
        ("text/vtt", "vtt"),
        ("application/x-subrip", "srt"),
        ("text/x-edl", "edl"),
        ("application/x-fcpxml", "fcpxml"),
        ("application/x-otio+json", "otio"),
        ("video/mp4", "mp4"),
        ("video/quicktime", "mov"),
        ("audio/wav", "wav"),
        ("image/png", "png"),
        ("application/json", "json"),
    ] {
        assert!(media_types::extensions(t).unwrap().contains(&e), "{t}");
    }
    assert!(!media_types::is_media_type("text/x-nope"));
    assert_eq!(media_types::extensions("text/x-nope"), None);
    assert_eq!(media_types::type_of_extension("MP4"), None);
    assert_eq!(media_types::type_of_extension(".mp4"), None);
}

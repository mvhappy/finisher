//! The refusal-only pre-read (#742, plugins §5.3): a manifest the strict parse refuses is first
//! read for its own `hostApi` and `requires`, so a field this host lacks reads as
//! `PLUGIN_HOST_API` (the details of the one compatibility check), not as a schema error. A
//! missing feature beats a schema error; with `requires` met the schema error stands.

use crate::support;

use fin_plugin_api::{SourceClass, ValidateCtx, host_features};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture, set};

/// The content pack with `requires` and a field no host has typed (`contributes.commands[]`
/// would be schema-checked; a top-level key is refused by `deny_unknown_fields`).
fn with_new_field(requires: Value) -> Value {
    let v = set(fixture("content-pack"), "/requires", requires);
    set(v, "/screenshots", json!([{ "file": "shots/one.png" }]))
}

fn dev() -> ValidateCtx<'static> {
    ctx(SourceClass::Dev)
}

#[test]
fn a_missing_feature_beats_a_schema_error() {
    let v = with_new_field(json!([
        "field:screenshots",
        "kind:captionStyles",
        "kind:fontCatalogs"
    ]));
    let errs = check_with(&v, &MemFiles::full(), &dev()).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].code, "PLUGIN_HOST_API", "{errs:?}");
    assert_eq!(errs[0].details["missing"], json!(["field:screenshots"]));
    assert_eq!(
        errs[0].details["host"],
        json!(fin_plugin_api::host_api().to_string())
    );
    assert!(
        errs[0].message.contains("field:screenshots"),
        "{}",
        errs[0].message
    );
}

#[test]
fn a_too_new_host_api_beats_a_schema_error() {
    let v = set(
        with_new_field(json!(["kind:captionStyles"])),
        "/hostApi",
        json!("^9.0"),
    );
    let errs = check_with(&v, &MemFiles::full(), &dev()).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].code, "PLUGIN_HOST_API", "{errs:?}");
    assert!(errs[0].details.get("missing").is_none(), "{errs:?}");
    // A legacy manifest (no `requires`) is read by its range alone.
    let legacy = set(
        set(fixture("content-pack"), "/hostApi", json!("^9.0")),
        "/screenshots",
        json!([]),
    );
    let errs = check_with(&legacy, &MemFiles::full(), &dev()).unwrap_err();
    assert_eq!(errs[0].code, "PLUGIN_HOST_API", "{errs:?}");
}

#[test]
fn with_requires_met_the_schema_error_stands() {
    // Every required id is this host's: the unknown field is a schema error, as before.
    let v = with_new_field(json!(["kind:captionStyles", "kind:fontCatalogs"]));
    let errs = check_with(&v, &MemFiles::full(), &dev()).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].code, "PLUGIN_MANIFEST_INVALID", "{errs:?}");
    assert_eq!(errs[0].details["reason"], "schema");
    // A host that has the feature: still the schema error (the field is unknown to its types).
    let mut features = host_features();
    features.insert(fin_plugin_api::FeatureId::parse("field:screenshots").unwrap());
    let newer = ValidateCtx { features, ..dev() };
    let v = with_new_field(json!(["field:screenshots", "kind:captionStyles"]));
    let errs = check_with(&v, &MemFiles::full(), &newer).unwrap_err();
    assert_eq!(errs[0].code, "PLUGIN_MANIFEST_INVALID", "{errs:?}");
}

#[test]
fn the_pre_read_is_lenient_and_refusal_only() {
    // A `hostApi` that is not a range, or a `requires` that is not a list, says nothing: the
    // schema error stands.
    for (what, v) in [
        (
            "range",
            set(
                with_new_field(json!(["call:nope"])),
                "/hostApi",
                json!("one"),
            ),
        ),
        (
            "hostApi",
            set(with_new_field(json!(["call:nope"])), "/hostApi", json!(1)),
        ),
        ("not json", json!("not an object")),
    ] {
        let errs = check_with(&v, &MemFiles::full(), &dev()).unwrap_err();
        assert_eq!(errs[0].code, "PLUGIN_MANIFEST_INVALID", "{what}: {errs:?}");
    }
    // A `requires` that is not a list is ignored; the range alone then decides.
    let v = with_new_field(json!("call:nope"));
    let errs = check_with(&v, &MemFiles::full(), &dev()).unwrap_err();
    assert_eq!(errs[0].code, "PLUGIN_MANIFEST_INVALID", "{errs:?}");
    // Non-string entries are skipped, the rest still read.
    let v = with_new_field(json!([1, "call:nope"]));
    let errs = check_with(&v, &MemFiles::full(), &dev()).unwrap_err();
    assert_eq!(errs[0].code, "PLUGIN_HOST_API", "{errs:?}");
    assert_eq!(errs[0].details["missing"], json!(["call:nope"]));
    // A manifest that parses is validated as before.
    let ok = set(
        fixture("content-pack"),
        "/requires",
        json!(["kind:captionStyles", "kind:fontCatalogs"]),
    );
    assert!(check_with(&ok, &MemFiles::full(), &dev()).is_ok());
}

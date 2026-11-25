//! The manifest freeze (#742, plugins §6.1, first-class §3.14): every field the manifest schema
//! has is either one of the first release's (the committed list `fixtures/manifest-fields.txt`)
//! or covered by a host-API feature id, a `field:` id for a field (`field:commands[].aliases`
//! covers `contributes.commands[].aliases` and what is under it) or a `kind:` id for a whole
//! new contribution kind. An older host refuses a manifest with a field it lacks as
//! `PLUGIN_HOST_API {missing}` only when the field has an id the manifest must `require`, so a
//! field added without one fails here: give it a `field:` id (`features.rs`), or, if it ships
//! in the first release, add it to the list. `pnpm gates` runs this test.

use std::collections::BTreeSet;

use fin_plugin_api::Manifest;
use fin_plugin_api::features::{Feature, HOST_FEATURES, PENDING_FEATURES};
use serde_json::Value;

const FROZEN: &str = include_str!("fixtures/manifest-fields.txt");

/// Every field path of the manifest schema: `hostApi`, `contributes.commands[].aliases`; `[]`
/// for an array's items, `*` for a map's values. Variants of one place merge into one path.
fn schema_paths(schema: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    walk(schema, schema, "", &mut Vec::new(), &mut out);
    out
}

fn walk(root: &Value, s: &Value, at: &str, stack: &mut Vec<String>, out: &mut BTreeSet<String>) {
    let Some(obj) = s.as_object() else { return };
    if let Some(r) = obj.get("$ref").and_then(Value::as_str) {
        // `#/$defs/Name`; a type that contains itself is walked once per path.
        if stack.iter().any(|x| x == r) {
            return;
        }
        let name = r.rsplit('/').next().unwrap_or_default();
        if let Some(def) = root.pointer(&format!("/$defs/{name}")) {
            stack.push(r.to_string());
            walk(root, def, at, stack, out);
            stack.pop();
        }
    }
    let join = |k: &str| {
        if at.is_empty() {
            k.to_string()
        } else {
            format!("{at}.{k}")
        }
    };
    if let Some(props) = obj.get("properties").and_then(Value::as_object) {
        for (k, v) in props {
            let p = join(k);
            out.insert(p.clone());
            walk(root, v, &p, stack, out);
        }
    }
    if let Some(items) = obj.get("items") {
        walk(root, items, &format!("{at}[]"), stack, out);
    }
    if let Some(extra) = obj.get("additionalProperties").filter(|v| v.is_object()) {
        walk(root, extra, &join("*"), stack, out);
    }
    for key in ["oneOf", "anyOf", "allOf", "prefixItems"] {
        for v in obj.get(key).and_then(Value::as_array).into_iter().flatten() {
            walk(root, v, at, stack, out);
        }
    }
}

/// The paths a feature id covers, with what is under them: `field:<x>` covers `contributes.<x>`
/// (a kind's field) and `<x>` (a top-level one); `kind:<key>` covers `contributes.<key>`.
fn covered_roots(features: impl IntoIterator<Item = Feature>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for f in features {
        let id = f.id();
        match id.area() {
            "field" => {
                out.insert(format!("contributes.{}", id.name()));
                out.insert(id.name().to_string());
            }
            "kind" => {
                out.insert(format!("contributes.{}", id.name()));
            }
            _ => {}
        }
    }
    out
}

fn under(path: &str, root: &str) -> bool {
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|rest| rest.starts_with('.') || rest.starts_with("[]"))
}

/// The schema's paths that are neither frozen nor covered: a frozen path is never covered by a
/// kind id (a first-release kind's new field needs its own `field:` id).
fn unlisted(
    paths: &BTreeSet<String>,
    frozen: &BTreeSet<String>,
    roots: &BTreeSet<String>,
) -> Vec<String> {
    paths
        .iter()
        .filter(|p| !frozen.contains(*p))
        .filter(|p| !roots.iter().any(|r| !frozen.contains(r) && under(p, r)))
        .cloned()
        .collect()
}

fn frozen() -> BTreeSet<String> {
    FROZEN
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect()
}

fn all_features() -> Vec<Feature> {
    HOST_FEATURES
        .iter()
        .copied()
        .chain(PENDING_FEATURES.iter().map(|(f, _)| *f))
        .collect()
}

fn manifest_paths() -> BTreeSet<String> {
    let schema = serde_json::to_value(schemars::schema_for!(Manifest)).unwrap();
    schema_paths(&schema)
}

#[test]
fn every_manifest_field_after_the_freeze_has_a_feature_id() {
    let paths = manifest_paths();
    let frozen = frozen();
    let missing = unlisted(&paths, &frozen, &covered_roots(all_features()));
    assert!(
        missing.is_empty(),
        "manifest fields added after the freeze without a `field:` feature id (features.rs), \
         so an older host would refuse them as a schema error, not PLUGIN_HOST_API: {missing:?}"
    );
    // The list stays exact: a frozen field the schema no longer has is a removal (a major).
    let gone: Vec<&String> = frozen.difference(&paths).collect();
    assert!(
        gone.is_empty(),
        "frozen fields no longer in the schema: {gone:?}"
    );
}

#[test]
fn the_gate_catches_an_unlisted_field_and_accepts_one_with_an_id() {
    let frozen = frozen();
    let mut paths = manifest_paths();
    // A new field of a first-release kind, and a new top-level field.
    paths.insert("contributes.commands[].icon".into());
    paths.insert("screenshots".into());
    paths.insert("screenshots[].file".into());
    let roots = covered_roots(all_features());
    assert_eq!(
        unlisted(&paths, &frozen, &roots),
        [
            "contributes.commands[].icon",
            "screenshots",
            "screenshots[].file"
        ]
    );
    // Each with its `field:` id, it passes.
    let with = covered_roots(all_features().into_iter().chain([
        Feature::Field("commands[].icon"),
        Feature::Field("screenshots"),
    ]));
    assert!(unlisted(&paths, &frozen, &with).is_empty());
    // A first-release kind's id does not cover a new field of it.
    assert!(roots.contains("contributes.commands"));
    // The aliases (#550) are after the freeze and pass by `field:commands[].aliases`.
    assert!(paths.contains("contributes.commands[].aliases"));
    assert!(!frozen.contains("contributes.commands[].aliases"));
}

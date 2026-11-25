//! The manifest freeze (#742, plugins §6.1, first-class §3.14): every field the manifest schema
//! has, and every value of a field with a closed set of values (an enum or a tag: `kind`,
//! `runtime.type`, `permissions[].perm`), is either one of the first release's (the committed
//! list `fixtures/manifest-fields.txt`) or covered by a host-API feature id the manifest must
//! `require`: a `field:` id for a field (`field:commands[].aliases` covers
//! `contributes.commands[].aliases` and what is under it) or a value (`field:<path>.<value>`), or
//! a `kind:` id for a whole new contribution kind. An older host refuses a manifest with a field
//! or value it lacks as `PLUGIN_HOST_API {missing}` only then, so one added without an id fails
//! here: give it a `field:` id (`features.rs`, in `DERIVED_FIELDS` with its use test), or list it
//! on purpose. A `field:` id counts only when validation derives it (`DERIVED_FIELDS`): one in
//! the host's table that names a manifest field or value but is not derived fails too.
//! `pnpm gates` runs this test.

use std::collections::{BTreeMap, BTreeSet};

use fin_plugin_api::Manifest;
use fin_plugin_api::features::{DERIVED_FIELDS, Feature, HOST_FEATURES, PENDING_FEATURES};
use serde_json::Value;

const FROZEN: &str = include_str!("fixtures/manifest-fields.txt");

/// Every entry of the manifest schema: each field path (`hostApi`,
/// `contributes.commands[].aliases`; `[]` for an array's items, `*` for a map's values), and
/// each value of a closed set as `<path>=<value>` (`runtime.type=node`). Variants of one place
/// merge into one path.
fn schema_entries(schema: &Value) -> BTreeSet<String> {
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
    if !at.is_empty() {
        let consts = obj.get("const").into_iter();
        let enums = obj
            .get("enum")
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        for v in consts.chain(enums).filter_map(Value::as_str) {
            out.insert(format!("{at}={v}"));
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

/// The paths a feature covers, with what is under them: `field:<x>` covers `contributes.<x>` (a
/// kind's field or value) and `<x>` (a top-level one); `kind:<key>` covers `contributes.<key>`.
fn roots_of(f: Feature) -> Vec<String> {
    let id = f.id();
    match id.area() {
        "field" => vec![format!("contributes.{}", id.name()), id.name().to_string()],
        "kind" => vec![format!("contributes.{}", id.name())],
        _ => Vec::new(),
    }
}

/// The roots of the features that cover: the derived `field:` ids and every kind.
fn covered_roots(fields: &[Feature], all: &[Feature]) -> BTreeSet<String> {
    let kinds = all.iter().filter(|f| f.id().area() == "kind");
    fields
        .iter()
        .chain(kinds)
        .copied()
        .flat_map(roots_of)
        .collect()
}

/// An entry as a path a root may cover: a value `<path>=<v>` is `<path>.<v>`.
fn as_path(entry: &str) -> String {
    entry.replacen('=', ".", 1)
}

fn under(path: &str, root: &str) -> bool {
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|rest| rest.starts_with('.') || rest.starts_with("[]"))
}

/// The schema's entries that are neither frozen nor covered: a frozen path is never covered by a
/// kind id (a first-release kind's new field needs its own `field:` id).
fn unlisted(
    entries: &BTreeSet<String>,
    frozen: &BTreeSet<String>,
    roots: &BTreeSet<String>,
) -> Vec<String> {
    entries
        .iter()
        .filter(|e| !frozen.contains(*e))
        .filter(|e| {
            let p = as_path(e);
            !roots.iter().any(|r| !frozen.contains(r) && under(&p, r))
        })
        .cloned()
        .collect()
}

/// The fixture's entries: a path per line, or `<path>=<v>|<v>…` for its frozen values.
fn frozen() -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for l in FROZEN.lines().map(str::trim) {
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        match l.split_once('=') {
            Some((path, values)) => out.extend(values.split('|').map(|v| format!("{path}={v}"))),
            None => {
                out.insert(l.to_string());
            }
        }
    }
    out
}

/// `entries` as the fixture writes them: paths, then each path's values on one line.
fn render(entries: &[String]) -> String {
    let mut values: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut lines = Vec::new();
    for e in entries {
        match e.split_once('=') {
            Some((p, v)) => values.entry(p).or_default().push(v),
            None => lines.push(e.clone()),
        }
    }
    lines.extend(
        values
            .into_iter()
            .map(|(p, v)| format!("{p}={}", v.join("|"))),
    );
    lines.join("\n")
}

fn all_features() -> Vec<Feature> {
    HOST_FEATURES
        .iter()
        .copied()
        .chain(PENDING_FEATURES.iter().map(|(f, _)| *f))
        .collect()
}

fn manifest_entries() -> BTreeSet<String> {
    let schema = serde_json::to_value(schemars::schema_for!(Manifest)).unwrap();
    schema_entries(&schema)
}

#[test]
fn every_manifest_field_and_value_after_the_freeze_has_a_feature_id() {
    let entries = manifest_entries();
    let frozen = frozen();
    let roots = covered_roots(DERIVED_FIELDS, &all_features());
    let missing = unlisted(&entries, &frozen, &roots);
    assert!(
        missing.is_empty(),
        "manifest fields or values added after the freeze without a derived `field:` feature \
         id (features.rs), so an older host would refuse them as a schema error, not \
         PLUGIN_HOST_API; as the fixture writes them:\n{}",
        render(&missing)
    );
    // The list stays exact: a frozen field or value the schema no longer has is a removal (a major).
    let gone: Vec<&String> = frozen.difference(&entries).collect();
    assert!(
        gone.is_empty(),
        "frozen entries no longer in the schema: {gone:?}"
    );
}

#[test]
fn a_field_id_that_names_a_manifest_field_is_derived() {
    // A `field:` id counts only if validation derives it from the manifest (`featureUndeclared`):
    // otherwise a manifest may use the field without requiring it, and an older host refuses
    // it as a schema error after all.
    let entries: Vec<String> = manifest_entries().iter().map(|e| as_path(e)).collect();
    let underived: Vec<String> = all_features()
        .into_iter()
        .filter(|f| f.id().area() == "field" && !DERIVED_FIELDS.contains(f))
        .filter(|f| {
            roots_of(*f)
                .iter()
                .any(|r| entries.iter().any(|e| under(e, r)))
        })
        .map(|f| f.id().to_string())
        .collect();
    assert!(
        underived.is_empty(),
        "field ids naming manifest fields that validation does not derive (add them to \
         DERIVED_FIELDS with a use test): {underived:?}"
    );
    // Every derived one is the host's (or pending).
    let all = all_features();
    assert!(DERIVED_FIELDS.iter().all(|f| all.contains(f)));
}

#[test]
fn the_gate_catches_an_unlisted_field_or_value_and_accepts_one_with_an_id() {
    let frozen = frozen();
    let mut entries = manifest_entries();
    // A new field of a first-release kind, a new top-level field, and a new runtime type.
    for e in [
        "contributes.commands[].icon",
        "screenshots",
        "screenshots[].file",
        "runtime.type=python",
    ] {
        entries.insert(e.into());
    }
    let all = all_features();
    let roots = covered_roots(DERIVED_FIELDS, &all);
    assert_eq!(
        unlisted(&entries, &frozen, &roots),
        [
            "contributes.commands[].icon",
            "runtime.type=python",
            "screenshots",
            "screenshots[].file"
        ]
    );
    // Each with its derived `field:` id, it passes.
    let mut fields = DERIVED_FIELDS.to_vec();
    fields.extend([
        Feature::Field("commands[].icon"),
        Feature::Field("screenshots"),
        Feature::Field("runtime.type.python"),
    ]);
    assert!(unlisted(&entries, &frozen, &covered_roots(&fields, &all)).is_empty());
    // A first-release kind's id does not cover a new field of it.
    assert!(roots.contains("contributes.commands"));
    // The aliases (#550) are after the freeze and pass by `field:commands[].aliases`.
    assert!(entries.contains("contributes.commands[].aliases"));
    assert!(!frozen.contains("contributes.commands[].aliases"));
    // The values of the first release are frozen.
    assert!(frozen.contains("runtime.type=node") && frozen.contains("kind=code"));
}

//! A code plugin with UI contributions, on a host that consumes every UI kind (as plan 8K
//! Task 7's will), for the UI tests of Task 3 on: only the UI checks answer.

use fin_plugin_api::features::{Feature, PREVIEW};
use fin_plugin_api::{ContributionKind, Invalid, Manifest, SourceClass, ValidateCtx};
use serde_json::{Value, json};

use super::{MemFiles, check_with, ctx, fixture, set};

/// The `ui.*` kinds `ui` (a `contributes.ui` value) contributes, read from the JSON as written.
pub fn ui_kinds(ui: &Value) -> Vec<String> {
    let mut kinds = Vec::new();
    for (key, v) in ui.as_object().into_iter().flatten() {
        if v.is_null() {
            continue;
        }
        let sub = match key.as_str() {
            "surfaces" => "cards",
            "overlays" => "clip",
            k => {
                kinds.push(format!("ui.{k}"));
                continue;
            }
        };
        let members = || {
            v.as_object()
                .into_iter()
                .flatten()
                .filter(|(_, x)| !x.is_null())
        };
        if members().any(|(k, _)| k != sub) {
            kinds.push(format!("ui.{key}"));
        }
        if members().any(|(k, _)| k == sub) {
            kinds.push(format!("ui.{key}.{sub}"));
        }
    }
    kinds
}

/// `@acme/glue` (code) with `commands` and `ui`, requiring what it uses and listing its preview
/// kinds, with the `en` catalogue at `i18n/`.
pub fn pack(commands: Value, ui: Value) -> Value {
    let v = set(
        fixture("code-node"),
        "/contributes",
        json!({ "commands": commands, "ui": ui }),
    );
    let mut v = set(v, "/messages", json!("i18n"));
    v = set(v, "/locales", json!(["en"]));
    let preview = ui_kinds(&v["contributes"]["ui"]);
    let mut requires: Vec<String> = std::iter::once("commands".to_string())
        .chain(preview.iter().cloned())
        .map(|k| format!("kind:{k}"))
        .collect();
    if !preview.is_empty() {
        v = set(v, "/preview", json!(preview));
        requires.push(PREVIEW.id().to_string());
    }
    set(v, "/requires", json!(requires))
}

/// The package with every key of `keys` in its `en` catalogue.
pub fn files(keys: &[&str]) -> MemFiles {
    let en: serde_json::Map<String, Value> =
        keys.iter().map(|k| (k.to_string(), json!("x"))).collect();
    MemFiles::full().with("i18n/en.json", Value::Object(en).to_string().as_bytes())
}

/// A host that consumes every UI kind.
pub fn host() -> ValidateCtx<'static> {
    let mut c = ctx(SourceClass::Registry);
    c.features.extend(
        ContributionKind::ALL
            .iter()
            .filter(|k| k.key().starts_with("ui."))
            .map(|k| Feature::Kind(*k).id()),
    );
    c
}

pub fn run(v: &Value, keys: &[&str]) -> Result<Manifest, Vec<Invalid>> {
    check_with(v, &files(keys), &host())
}

/// The one error `v` fails with.
pub fn only(v: &Value, keys: &[&str]) -> Invalid {
    let errs = run(v, keys).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:#?}");
    errs.into_iter().next().unwrap()
}

/// `PLUGIN_MANIFEST_INVALID` at `path` with `reason`, the only error.
pub fn refused(v: &Value, keys: &[&str], path: &str, reason: &str) -> Invalid {
    let e = only(v, keys);
    assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID", "{e:?}");
    assert_eq!((e.path(), e.reason()), (Some(path), Some(reason)), "{e:?}");
    e
}

/// The values of a unit enum's schema (`{"enum": [...]}` or `oneOf` of consts).
pub fn enum_values(schema: Value) -> Vec<String> {
    let strs = |e: &Value| -> Vec<String> {
        e.as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect()
    };
    if let Some(e) = schema.get("enum") {
        return strs(e);
    }
    // Documented variants are each their own `oneOf` entry (a `const`, or an `enum` of several).
    schema
        .get("oneOf")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("no variants: {schema}"))
        .iter()
        .flat_map(|v| match (v.get("const"), v.get("enum")) {
            (Some(c), _) => vec![c.as_str().unwrap().to_string()],
            (None, Some(e)) => strs(e),
            _ => panic!("no const: {v}"),
        })
        .collect()
}

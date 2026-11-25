//! `registry_output`'s unit tests: the check, the schemas it exports and the ratchet.

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::*;
use crate::registry::commands;

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Sample {
    id: String,
    #[serde(default)]
    inner: Option<Inner>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Always {
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required)]
    tx_id: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Inner {
    n: u32,
}

fn shape(o: Output) -> Shape {
    match o {
        Output::Document(s) | Output::Lines(s) => s,
        _ => panic!("not typed"),
    }
}

#[test]
fn check_takes_a_value_of_its_type() {
    let s = shape(output_of::<Sample>());
    assert_eq!((s.check)(&json!({ "id": "a" })), Ok(()));
    assert_eq!(
        (s.check)(&json!({ "id": "a", "inner": { "n": 1 } })),
        Ok(())
    );
}

#[test]
fn check_refuses_an_unknown_key_at_any_depth() {
    let s = shape(output_of::<Sample>());
    let top = (s.check)(&json!({ "id": "a", "extra": 1 })).unwrap_err();
    assert!(top.contains("extra"), "{top}");
    let deep = (s.check)(&json!({ "id": "a", "inner": { "n": 1, "deeper": 2 } })).unwrap_err();
    assert!(deep.contains("deeper"), "{deep}");
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Stamped {
    created_at: UnixMs,
}

#[test]
fn a_timestamp_is_ms_and_says_so() {
    let s = shape(output_of::<Stamped>());
    assert_eq!(
        (s.check)(&json!({ "createdAt": 1_764_000_000_000u64 })),
        Ok(())
    );
    let secs = (s.check)(&json!({ "createdAt": 1_764_000_000u64 })).unwrap_err();
    assert!(secs.contains("seconds"), "{secs}");
    let schema = (s.schema)();
    assert_eq!(
        schema["properties"]["createdAt"]["format"], "unix-ms",
        "{schema}"
    );
}

#[test]
fn a_nullable_key_always_emitted_is_required_in_schema_and_check() {
    let s = shape(output_of::<Always>());
    assert_eq!((s.check)(&json!({ "txId": null })), Ok(()));
    assert_eq!((s.check)(&json!({ "txId": "t" })), Ok(()));
    let missing = (s.check)(&json!({})).unwrap_err();
    assert!(missing.contains("txId"), "{missing}");
    let schema = (s.schema)();
    assert_eq!(schema["required"], json!(["txId"]), "{schema}");
}

#[test]
fn check_refuses_a_wrong_type_and_a_missing_key() {
    let s = shape(output_of::<Sample>());
    assert!((s.check)(&json!({ "id": 3 })).is_err());
    assert!((s.check)(&json!({})).is_err());
}

#[test]
fn check_takes_a_deprecated_notice_and_validates_it() {
    let s = shape(output_of::<Sample>());
    let notice = json!({ "command": "old.name", "use": "new.name" });
    assert_eq!(
        (s.check)(&json!({ "id": "a", "deprecated": notice })),
        Ok(())
    );
    let bad = (s.check)(&json!({ "id": "a", "deprecated": { "command": "x" } })).unwrap_err();
    assert!(bad.contains("deprecated"), "{bad}");
    let extra = json!({ "command": "x", "use": "y", "until": "never" });
    assert!((s.check)(&json!({ "id": "a", "deprecated": extra })).is_err());
}

#[test]
fn a_document_schema_declares_deprecated_and_is_open() {
    let schema = (shape(output_of::<Sample>()).schema)();
    let d = &schema["properties"]["deprecated"];
    assert_eq!(d["type"], "object", "{schema}");
    assert!(d["properties"]["command"].is_object(), "{schema}");
    assert!(d["properties"]["use"].is_object(), "{schema}");
    let required = schema["required"].as_array().cloned().unwrap_or_default();
    assert!(!required.contains(&json!("deprecated")), "{schema}");
    assert!(!closed(&schema), "{schema}");
}

#[test]
fn lines_of_checks_each_line_and_carries_no_notice() {
    let s = shape(lines_of::<Inner>());
    assert_eq!((s.check)(&json!({ "n": 1 })), Ok(()));
    assert!((s.check)(&json!({ "n": 1, "bogus": true })).is_err());
    // A streamed answer carries no `deprecated` (Task 1 point 3 (ii)).
    let notice = json!({ "command": "a", "use": "b" });
    assert!((s.check)(&json!({ "n": 1, "deprecated": notice })).is_err());
    let schema = (s.schema)();
    assert_eq!(schema["x-stream"], "jsonl", "{schema}");
    assert!(schema["properties"].get("deprecated").is_none(), "{schema}");
}

/// Whether `v` says `additionalProperties: false` anywhere.
fn closed(v: &Value) -> bool {
    match v {
        Value::Object(m) => {
            m.get("additionalProperties") == Some(&json!(false)) || m.values().any(closed)
        }
        Value::Array(a) => a.iter().any(closed),
        _ => false,
    }
}

/// Every object schema with properties in `v` says `additionalProperties: false` (its Rust
/// type refuses unknown keys), `$defs` included.
fn all_closed(v: &Value, at: &str, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            if m.contains_key("properties") && m.get("additionalProperties") != Some(&json!(false))
            {
                out.push(at.to_string());
            }
            for (k, x) in m {
                all_closed(x, &format!("{at}/{k}"), out);
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                all_closed(x, &format!("{at}/{i}"), out);
            }
        }
        _ => {}
    }
}

/// Definitions that take unknown keys although an output names them: another crate's own
/// types inside a strict store type, which the output uses whole (#325 review B1).
const OPEN_DEFS: &[&str] = &[
    // `fin_core`'s, in `fin-store`'s `RecoverGroup` and `ReviewPlan`.
    "/$defs/Conflict",
    // `fin-store`'s, in its `ReviewPlan`'s heads.
    "/$defs/Generation",
    // `fin_core`'s worker diagnostics (`events::payloads`), in `fin media probe`'s `media`.
    "/$defs/JobEncoder",
];

#[test]
fn every_output_type_refuses_unknown_keys() {
    let mut open = Vec::new();
    for c in commands() {
        if let Output::Document(s) | Output::Lines(s) = c.output {
            let mut here = Vec::new();
            all_closed(&(s.raw)(), "", &mut here);
            here.retain(|at| !OPEN_DEFS.contains(&at.as_str()));
            open.extend(here.into_iter().map(|at| format!("{}: {at}", c.id())));
        }
    }
    assert!(
        open.is_empty(),
        "these objects take unknown keys (add #[serde(deny_unknown_fields)]): {open:#?}"
    );
}

#[test]
fn exported_schemas_never_close_an_object() {
    let all = outputs();
    assert_eq!(all["version"], 1);
    assert!(!closed(&all), "{all}");
}

/// An object, or a union (`anyOf`/`oneOf`, schemars' untagged enum) whose every branch is one,
/// a `$ref` branch resolved in `$defs`: a document that may carry `deprecated`.
fn is_object_document(schema: &Value) -> bool {
    let object = |b: &Value| {
        let b = match b["$ref"].as_str().and_then(|r| r.strip_prefix("#/$defs/")) {
            Some(name) => &schema["$defs"][name],
            None => b,
        };
        b["type"] == "object"
    };
    if schema["type"] == "object" {
        return true;
    }
    let branches = schema["anyOf"].as_array().or(schema["oneOf"].as_array());
    branches.is_some_and(|bs| !bs.is_empty() && bs.iter().all(object))
}

#[test]
fn every_success_document_is_an_object() {
    for c in commands() {
        if let Output::Document(s) = c.output {
            assert!(is_object_document(&(s.schema)()), "{}", c.id());
        }
    }
}

/// A command with several shapes (`--dry-run`, `--no-wait`) declares an untagged enum.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
enum Several {
    Done(Sample),
    Queued {
        #[serde(rename = "jobId")]
        job_id: String,
    },
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
enum NotAllObjects {
    Done(Sample),
    Name(String),
}

#[test]
fn a_union_of_objects_is_an_object_document() {
    let several = (shape(output_of::<Several>()).schema)();
    assert!(several.get("properties").is_none(), "{several}");
    assert!(is_object_document(&several), "{several}");
    let mixed = (shape(output_of::<NotAllObjects>()).schema)();
    assert!(!is_object_document(&mixed), "{mixed}");
}

#[test]
fn a_union_document_declares_deprecated_on_every_object_branch() {
    let schema = (shape(output_of::<Several>()).schema)();
    let branches = schema["anyOf"].as_array().or(schema["oneOf"].as_array());
    let branches = branches.unwrap_or_else(|| panic!("a union: {schema}"));
    assert_eq!(branches.len(), 2, "{schema}");
    for b in branches {
        let notice = &b["properties"]["deprecated"];
        assert_eq!(notice["required"], json!(["command", "use"]), "{schema}");
    }
    // A shared definition is left alone: it may be used where no notice can appear.
    assert!(
        schema["$defs"]["Sample"]["properties"]
            .get("deprecated")
            .is_none(),
        "{schema}"
    );
    let s = shape(output_of::<Several>());
    let notice = json!({ "command": "lane.add", "use": "track.add" });
    assert_eq!(
        (s.check)(&json!({ "jobId": "j", "deprecated": notice })),
        Ok(())
    );
    assert_eq!(
        (s.check)(&json!({ "id": "a", "deprecated": notice })),
        Ok(())
    );
    assert!((s.check)(&json!({ "jobId": "j", "extra": 1 })).is_err());
}

#[test]
fn the_export_has_every_typed_command_and_the_plugin_pattern() {
    let all = outputs();
    let keys: BTreeSet<&str> = all["outputs"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    for c in commands() {
        let typed = matches!(c.output, Output::Document(_) | Output::Lines(_));
        assert_eq!(keys.contains(c.id()), typed, "{}", c.id());
    }
    let plugin = &all["outputs"][crate::registry_rpcs_edit::PLUGIN_COMMAND];
    assert_eq!(plugin["x-dynamic"], true, "{all}");
    for k in ["status", "context", "budget"] {
        assert!(keys.contains(k), "{k} is a worked example (plan Task 3.2)");
    }
}

#[test]
fn the_output_of_an_untyped_command_says_so() {
    let c = crate::registry::find("schema.param").unwrap();
    let s = schema_of_output(c);
    assert_eq!(s["x-untyped"], true, "{s}");
    assert_eq!(s["title"], "schema.param");
}

#[test]
fn schema_answers_a_dynamic_shape() {
    // `fin schema <cmd>` answers the JSON Schema of the command it names (#571 item 1), so the
    // envelope check does not read its JSON Schema keywords (`deprecated`) as fin's.
    let c = crate::registry::find("schema").unwrap();
    assert!(matches!(c.output, Output::Dynamic));
    let s = schema_of_output(c);
    assert_eq!(s["x-dynamic"], true, "{s}");
    assert_eq!(s["title"], "schema");
}

/// The ids listed in `tests/data/untyped-outputs.txt` (one per line, `#` comments).
fn listed() -> BTreeSet<&'static str> {
    include_str!("../tests/data/untyped-outputs.txt")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

#[test]
fn untyped_only_where_listed() {
    let listed = listed();
    for c in commands() {
        match c.output {
            Output::Untyped => assert!(
                listed.contains(c.id()),
                "{} has no declared output and is not in tests/data/untyped-outputs.txt: a new command declares its output",
                c.id()
            ),
            _ => assert!(
                !listed.contains(c.id()),
                "{} declares its output: remove it from tests/data/untyped-outputs.txt",
                c.id()
            ),
        }
    }
    let ids: BTreeSet<&str> = commands().map(|c| c.id()).collect();
    for l in &listed {
        assert!(
            ids.contains(l),
            "untyped-outputs.txt lists {l}, which is no command"
        );
    }
}

#[test]
fn the_untyped_list_is_sorted_without_duplicates() {
    let lines: Vec<&str> = include_str!("../tests/data/untyped-outputs.txt")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    let mut sorted = lines.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(lines, sorted);
}

/// A part that is a store type refusing unknown keys is that type, not a `Value` (#325
/// review B1): its schema is exported and the check holds the store's fields.
#[test]
fn strict_store_parts_are_their_types() {
    for (id, def) in [
        ("project.recover", "RecoverGroup"),
        ("review.show", "ReviewPlan"),
    ] {
        let s = schema_of_output(crate::registry::find(id).unwrap());
        assert!(s["$defs"].get(def).is_some(), "{id} lacks {def}: {s}");
    }
}

/// A principal's `projects` and `branches` are lists of ids, `["*"]` every one
/// (`PrincipalSchema`, #571): a bare `"*"` no longer reads.
#[test]
fn principal_reach_is_a_list() {
    use crate::commands::schema::out::Principal;
    let p = |projects: Value| {
        serde_json::from_value::<Principal>(json!({
            "kind": "agent", "id": "a", "scopes": [], "projects": projects, "branches": ["*"], "human": false
        }))
    };
    assert!(p(json!(["*"])).is_ok());
    assert!(p(json!(["p1"])).is_ok());
    assert!(p(json!("*")).is_err());
}

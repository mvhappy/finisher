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

#[test]
fn every_output_type_refuses_unknown_keys() {
    for c in commands() {
        if let Output::Document(s) | Output::Lines(s) = c.output {
            let mut open = Vec::new();
            all_closed(&(s.raw)(), "", &mut open);
            assert!(
                open.is_empty(),
                "{}: these objects take unknown keys (add #[serde(deny_unknown_fields)]): {open:?}",
                c.id()
            );
        }
    }
}

#[test]
fn exported_schemas_never_close_an_object() {
    let all = outputs();
    assert_eq!(all["version"], 1);
    assert!(!closed(&all), "{all}");
}

#[test]
fn every_success_document_is_an_object() {
    for c in commands() {
        if let Output::Document(s) = c.output {
            assert_eq!((s.schema)()["type"], "object", "{}", c.id());
        }
    }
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
    let c = crate::registry::find("clip.insert").unwrap();
    let s = schema_of_output(c);
    assert_eq!(s["x-untyped"], true, "{s}");
    assert_eq!(s["title"], "clip.insert");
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

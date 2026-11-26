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
    #[schemars(required, transform = crate::registry_output::or_null)]
    tx_id: Option<String>,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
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
    assert_eq!((s.check)(&json!({ "txId": null, "inner": null })), Ok(()));
    assert_eq!(
        (s.check)(&json!({ "txId": "t", "inner": { "n": 1 } })),
        Ok(())
    );
    let missing = (s.check)(&json!({ "inner": null })).unwrap_err();
    assert!(missing.contains("txId"), "{missing}");
    let schema = (s.schema)();
    assert_eq!(schema["required"], json!(["txId", "inner"]), "{schema}");
    // Required and still nullable (#571 item 7): a type gains "null".
    assert_eq!(
        schema["properties"]["txId"]["type"],
        json!(["string", "null"]),
        "{schema}"
    );
    assert_eq!(
        schema["properties"]["inner"]["type"],
        json!(["object", "null"]),
        "{schema}"
    );
}

#[test]
fn or_null_admits_null_as_an_option_does() {
    let mut reference = schemars::json_schema!({ "$ref": "#/$defs/Inner" });
    or_null(&mut reference);
    assert_eq!(
        reference.to_value(),
        json!({ "anyOf": [{ "$ref": "#/$defs/Inner" }, { "type": "null" }] })
    );
    let mut constant = schemars::json_schema!({ "const": "a" });
    or_null(&mut constant);
    assert_eq!(constant.to_value(), json!({ "enum": ["a", null] }));
    let mut listed = schemars::json_schema!({ "type": ["string", "integer"], "enum": ["a", 1] });
    or_null(&mut listed);
    assert_eq!(
        listed.to_value(),
        json!({ "type": ["string", "integer", "null"], "enum": ["a", 1, null] })
    );
    let mut nullable =
        schemars::json_schema!({ "anyOf": [{ "type": "string" }, { "type": "null" }] });
    let before = nullable.clone();
    or_null(&mut nullable);
    assert_eq!(nullable, before);
}

/// The attributes of each field (the `#[…]` lines before it) in `src`.
fn field_attrs(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for line in src.lines().map(str::trim) {
        if line.starts_with("#[") {
            cur.push_str(line);
        } else if !line.starts_with("//") && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    out
}

/// Every always-sent nullable key is both halves (#571 item 7): the check's `nullable` (a
/// missing key is refused, `null` taken) with the schema's `required` plus `or_null` (the key is
/// required and admits `null`), never one without the other, in every source of `fin`.
#[test]
fn every_always_sent_nullable_key_is_required_and_nullable_in_both() {
    let check = "deserialize_with = \"crate::registry_output::nullable\"";
    let schema = "#[schemars(required, transform = crate::registry_output::or_null)]";
    // The schema half by reference (#740): a type's reference or `null` (`ref_or_null`), marked
    // `x-stored` for a stored type (`stored_or_null`).
    let by_ref = |a: &str| {
        [
            "stored_or_null::<",
            "ref_or_null::<",
            "stored_probe_or_null\"",
        ]
        .iter()
        .any(|f| {
            a.contains(&format!(
                "#[schemars(required, schema_with = \"crate::registry_output::{f}"
            ))
        })
    };
    let mut files = vec![std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")];
    let (mut seen, mut bad) = (0, Vec::new());
    while let Some(p) = files.pop() {
        if p.is_dir() {
            files.extend(std::fs::read_dir(&p).unwrap().map(|e| e.unwrap().path()));
            continue;
        }
        if p.extension().is_none_or(|e| e != "rs") || p.ends_with("registry_output.rs") {
            continue;
        }
        let src = std::fs::read_to_string(&p).unwrap();
        for attrs in field_attrs(&src) {
            let (c, s) = (
                attrs.contains(check),
                attrs.contains(schema) || by_ref(&attrs),
            );
            let required = attrs.contains("schemars(required");
            seen += usize::from(c);
            if c != s || (required && !s) {
                bad.push(format!("{}: {attrs}", p.display()));
            }
        }
    }
    assert!(seen > 50, "found only {seen} always-sent nullable keys");
    assert!(
        bad.is_empty(),
        "fields with one half only:\n{}",
        bad.join("\n")
    );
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
    // `fin_core`'s journal `events::Actor` (a stored shape: its reads stay tolerant), the
    // schema of a `ReviewPlan` entry's `actor` (#571).
    "/$defs/Actor",
    // `fin-store`'s, in its `ReviewPlan`'s heads.
    "/$defs/Generation",
    // `fin_core`'s worker diagnostics (`events::payloads`), in `fin media probe`'s `media`.
    "/$defs/JobEncoder",
    // `fin_core`'s model and history types an output echoes as they are (#740: typed, no longer
    // `Value`): a set's interpolation, mask, safe area and font source, an asset's location and
    // audio, a history result's placements, a record's `via`, an embedded error.
    "/$defs/AssetLocation",
    "/$defs/AssetRoot",
    "/$defs/AudioInfo",
    "/$defs/Cause",
    "/$defs/CoreError",
    "/$defs/FontSource",
    "/$defs/Interp",
    "/$defs/Landed",
    "/$defs/Mask",
    "/$defs/Placement",
    "/$defs/SafeArea",
    "/$defs/Via",
    // `fin-store`'s status and reports as the server sends them (#740): `project status`, the
    // lease, read-only reason and font entries of `status`, `project verify|rebuild|compact`.
    "/$defs/BranchStatus",
    "/$defs/Busy",
    "/$defs/Check",
    "/$defs/CompactReport",
    "/$defs/CompactionStatus",
    "/$defs/FontFailed",
    "/$defs/FontFetching",
    "/$defs/FontMissing",
    "/$defs/FontsSummary",
    "/$defs/LeaseState",
    "/$defs/PendingCompaction",
    "/$defs/ProjectStatusView",
    "/$defs/QuarantineSummary",
    "/$defs/ReadOnly",
    "/$defs/RebuildReport",
    "/$defs/StatusWarning",
    "/$defs/VerifyReport",
];

/// The definitions a stored reference (`x-stored`, #740) reaches: a stored type and every
/// definition it uses. They are fin-core's, as the producer stores them; their reads stay
/// tolerant, so they are not this check's.
fn stored_defs(schema: &Value) -> std::collections::BTreeSet<String> {
    fn refs(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                if let Some(r) = m.get("$ref").and_then(Value::as_str)
                    && let Some(n) = r.strip_prefix("#/$defs/")
                {
                    out.push(n.to_string());
                }
                m.values().for_each(|x| refs(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| refs(x, out)),
            _ => {}
        }
    }
    fn marked(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                if m.get("x-stored") == Some(&json!(true)) {
                    refs(v, out);
                }
                m.values().for_each(|x| marked(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| marked(x, out)),
            _ => {}
        }
    }
    let mut todo = Vec::new();
    marked(schema, &mut todo);
    let mut seen = std::collections::BTreeSet::new();
    while let Some(n) = todo.pop() {
        if seen.insert(n.clone()) {
            refs(&schema["$defs"][&n], &mut todo);
        }
    }
    seen
}

#[test]
fn every_output_type_refuses_unknown_keys() {
    let mut open = Vec::new();
    for c in commands() {
        if let Output::Document(s) | Output::Lines(s) = c.output {
            let mut here = Vec::new();
            let raw = (s.raw)();
            all_closed(&raw, "", &mut here);
            let stored = stored_defs(&raw);
            here.retain(|at| {
                let def = at
                    .strip_prefix("/$defs/")
                    .map(|r| r.split('/').next().unwrap_or(r));
                !OPEN_DEFS
                    .iter()
                    .any(|d| at == d || at.starts_with(&format!("{d}/")))
                    && !def.is_some_and(|d| stored.contains(d))
            });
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

/// A read answering one of several objects (#688, as `look` and `listen` do).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum ReadUnion {
    Shown(Box<Shown>),
    Queued { rev: u64, job: String },
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Shown {
    rev: u64,
    inner: Inner,
}

/// `with_read_keys` on a union: `since` on each object branch, inline or by `$ref`, and with
/// `rev` a required `rev` there too; `Since`'s definitions join the union's.
#[test]
fn read_keys_go_on_every_branch_of_a_union() {
    for rev in [false, true] {
        let mut schema = raw::<ReadUnion>();
        with_read_keys(&mut schema, rev);
        let branches = schema["oneOf"].as_array().or(schema["anyOf"].as_array());
        let branches = branches.unwrap_or_else(|| panic!("a union: {schema}"));
        assert_eq!(branches.len(), 2, "{schema}");
        for b in branches {
            assert!(b["properties"]["since"].is_object(), "{b}");
            assert_eq!(
                b["properties"].get("rev").is_some(),
                rev || b.get("$ref").is_none(),
                "{b}"
            );
            let required = b["required"].as_array().into_iter().flatten();
            assert_eq!(
                required.filter(|r| *r == "rev").count() > 0,
                rev || b.get("$ref").is_none(),
                "{b}"
            );
        }
        assert!(schema["$defs"]["SeenNotice"].is_object(), "{schema}");
    }
    let s = shape(read_output_of::<ReadUnion>());
    let since =
        json!({ "fromRev": 1, "throughRev": 2, "others": [], "othersTotal": 0, "lines": [] });
    let shown = json!({ "kind": "shown", "rev": 2, "inner": { "n": 1 } });
    assert_eq!((s.check)(&shown), Ok(()));
    let mut with = shown.clone();
    with["since"] = since.clone();
    assert_eq!((s.check)(&with), Ok(()));
    let mut queued = json!({ "kind": "queued", "rev": 2, "job": "j", "since": since });
    assert_eq!((s.check)(&queued), Ok(()));
    queued["since"]["lines"] = json!(1);
    assert!((s.check)(&queued).unwrap_err().contains("since"));
}

//! The catalogue's own rules (#323): unique codes, the code grammar, the append-only ledger
//! (`tests/data/classes.txt`) and the shrink-only list of untyped codes (`tests/data/untyped.txt`).

use std::collections::BTreeMap;

use fin_core::{CoreError, Details};
use fin_errors::{Class, Entry, entries};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

fn data(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// Every ledger line is a row with that class; every row is a line; the file is sorted and
/// holds each code once (what `export_catalogue -- --ledger` writes).
#[test]
fn ledger_holds() {
    let text = data("classes.txt");
    let rows: BTreeMap<&str, Class> = entries().map(|e| (e.code, e.class)).collect();
    let mut lines = Vec::new();
    for line in text.lines() {
        let (code, class) = line
            .split_once('\t')
            .unwrap_or_else(|| panic!("not CODE<TAB>class: {line:?}"));
        let class: Class = class.parse().unwrap();
        match rows.get(code) {
            None => panic!("no row for {code} (the ledger never loses a code: retire it instead)"),
            Some(c) if *c != class => {
                panic!("{code} changed class: {class} in the ledger, {c} in its row")
            }
            Some(_) => {}
        }
        lines.push(code);
    }
    let mut sorted = lines.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(
        lines, sorted,
        "classes.txt is not sorted or repeats a code: run `cargo run -p fin-errors --example export_catalogue -- --ledger`"
    );
    for code in rows.keys() {
        assert!(
            lines.binary_search(code).is_ok(),
            "{code} has no ledger line: run `cargo run -p fin-errors --example export_catalogue -- --ledger`"
        );
    }
}

#[test]
fn codes_are_unique_across_features() {
    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    for e in entries() {
        if let Some(first) = seen.insert(e.code, e.feature) {
            panic!(
                "{} is declared twice: in {first} and in {}",
                e.code, e.feature
            );
        }
    }
    assert!(
        seen.len() > 300,
        "the catalogue holds every code ({} rows)",
        seen.len()
    );
}

#[test]
fn codes_match_the_grammar() {
    for e in entries() {
        let mut chars = e.code.chars();
        let first = chars.next().is_some_and(|c| c.is_ascii_uppercase());
        let rest = chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
        assert!(first && rest, "{} does not match ^[A-Z][A-Z0-9_]*$", e.code);
    }
}

/// A row with `Open` details is a line of `untyped.txt`, and every line there is such a row:
/// the list only shrinks as details get their types (Task 4); a new code is never `Open`.
#[test]
fn open_details_only_where_listed() {
    let text = data("untyped.txt");
    let listed: Vec<&str> = text.lines().collect();
    let mut sorted = listed.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(
        listed, sorted,
        "untyped.txt is not sorted or repeats a code"
    );
    let rows: BTreeMap<&str, &Entry> = entries().map(|e| (e.code, e)).collect();
    for code in &listed {
        match rows.get(code) {
            None => panic!("untyped.txt lists {code}, which no row declares"),
            Some(e) if !e.open => {
                panic!("untyped.txt lists {code}, whose details are typed: delete the line")
            }
            Some(_) => {}
        }
    }
    for e in rows.values() {
        assert!(
            !e.open || listed.binary_search(&e.code).is_ok(),
            "{}'s details are Open but untyped.txt does not list it: a new code declares its details type",
            e.code
        );
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct SampleDetails {
    reason: String,
    at_frame: u32,
}

impl Details for SampleDetails {
    const CODE: &'static str = "SAMPLE_REFUSED";
}

const SAMPLE: Entry = Entry::typed::<SampleDetails>("core", Class::Validation);

/// A typed row's `check` takes what its own type serialises and refuses an undeclared field; an
/// `Open` row takes any object and nothing else.
#[test]
fn check_accepts_and_refuses() {
    assert_eq!(SAMPLE.code, "SAMPLE_REFUSED");
    const { assert!(!SAMPLE.open) };
    let e = CoreError::typed(
        "refused",
        &SampleDetails {
            reason: "tooShort".into(),
            at_frame: 3,
        },
    );
    assert_eq!(e.code, "SAMPLE_REFUSED");
    assert_eq!(e.details, json!({"reason": "tooShort", "atFrame": 3}));
    assert_eq!((SAMPLE.check)(&e.details), Ok(()));
    let err = (SAMPLE.check)(&json!({"reason": "tooShort", "atFrame": 3, "extra": 1})).unwrap_err();
    assert!(err.contains("extra"), "{err}");
    assert!((SAMPLE.check)(&json!({"reason": "tooShort"})).is_err());

    let open = fin_errors::find("INTERNAL").unwrap();
    assert!(open.open);
    assert_eq!((open.check)(&json!({"anything": [1, 2]})), Ok(()));
    assert!((open.check)(&json!([1])).is_err());
}

#[test]
fn class_of_an_unknown_code_is_internal() {
    assert_eq!(fin_errors::class_of("NO_SUCH_CODE_EVER"), Class::Internal);
    assert_eq!(fin_errors::class_of("SCOPE_DENIED"), Class::Denied);
    assert_eq!(fin_errors::class_of("SCOPE_DENIED").exit(), 7);
}

/// The export (`examples/export_catalogue.rs`): every row once, sorted by code, with its class
/// name, feature and details schema; a typed row's details are a `$ref` into `$defs`.
#[test]
fn export_is_sorted_and_complete() {
    let doc = fin_errors::catalogue();
    assert_eq!(doc["version"], 1);
    let codes = doc["codes"].as_array().unwrap();
    assert_eq!(codes.len(), entries().count());
    let names: Vec<&str> = codes.iter().map(|c| c["code"].as_str().unwrap()).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted);
    let internal = codes.iter().find(|c| c["code"] == "INTERNAL").unwrap();
    assert_eq!(internal["class"], "internal");
    assert_eq!(internal["feature"], "core");
    assert_eq!(
        internal["details"],
        json!({"type": "object", "additionalProperties": true})
    );
    assert!(internal.get("retired").is_none());
    let conflict = codes.iter().find(|c| c["code"] == "CONFLICT").unwrap();
    assert_eq!(
        conflict["details"],
        json!({"$ref": "#/$defs/ConflictDetails"})
    );

    let typed = fin_errors::catalogue_of(&[SAMPLE]);
    assert_eq!(
        typed["codes"][0]["details"],
        json!({"$ref": "#/$defs/SampleDetails"})
    );
    assert_eq!(
        typed["$defs"]["SampleDetails"]["required"],
        json!(["reason", "atFrame"])
    );
    assert_eq!(
        fin_errors::catalogue().to_string(),
        doc.to_string(),
        "deterministic"
    );
}

/// The objects of `schema` (and of every `$defs` entry it reaches) that do not set
/// `additionalProperties: false`, by JSON pointer from the row.
fn lax_objects(
    schema: &Value,
    defs: &Value,
    at: &str,
    seen: &mut Vec<String>,
    out: &mut Vec<String>,
) {
    match schema {
        Value::Object(m) => {
            let typed_object = match m.get("type") {
                Some(Value::String(t)) => t == "object",
                Some(Value::Array(ts)) => ts.iter().any(|t| t == "object"),
                _ => false,
            };
            if (typed_object || m.contains_key("properties"))
                && m.get("additionalProperties") != Some(&json!(false))
            {
                out.push(at.to_string());
            }
            if let Some(name) = m
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|r| r.strip_prefix("#/$defs/"))
                && !seen.iter().any(|s| s == name)
            {
                seen.push(name.to_string());
                let def = defs
                    .get(name)
                    .unwrap_or_else(|| panic!("{at}: no $defs/{name}"));
                lax_objects(def, defs, &format!("$defs/{name}"), seen, out);
            }
            for (k, v) in m {
                lax_objects(v, defs, &format!("{at}/{k}"), seen, out);
            }
        }
        Value::Array(vs) => {
            for (i, v) in vs.iter().enumerate() {
                lax_objects(v, defs, &format!("{at}/{i}"), seen, out);
            }
        }
        _ => {}
    }
}

/// Each typed code of `doc` with the objects its details describe that take undeclared fields.
fn lax_rows(doc: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for row in doc["codes"].as_array().unwrap() {
        let mut lax = Vec::new();
        lax_objects(
            &row["details"],
            &doc["$defs"],
            "details",
            &mut Vec::new(),
            &mut lax,
        );
        if !lax.is_empty() {
            out.push(format!(
                "{}: {}",
                row["code"].as_str().unwrap(),
                lax.join(", ")
            ));
        }
    }
    out
}

/// A writer is strict (D51): every typed row's details schema sets `additionalProperties: false`
/// on every object it describes, its own and every type it reaches, so a reader sees only the
/// fields the type declares. `Open` rows (any object) are exempt until typed.
#[test]
fn typed_details_are_strict() {
    let typed: Vec<Entry> = entries().filter(|e| !e.open).copied().collect();
    let lax = lax_rows(&fin_errors::catalogue_of(&typed));
    assert!(
        lax.is_empty(),
        "typed details that take undeclared fields (declare them with `deny_unknown_fields`): {lax:#?}"
    );

    // It bites: the sample row is strict, the same type without `deny_unknown_fields` is not,
    // nor is a strict type with a lax one inside.
    assert_eq!(
        lax_rows(&fin_errors::catalogue_of(&[SAMPLE])),
        Vec::<String>::new()
    );
    assert_eq!(
        lax_rows(&fin_errors::catalogue_of(&[LAX, NESTED])),
        vec![
            "SAMPLE_LAX: $defs/LaxDetails".to_string(),
            "SAMPLE_NESTED: $defs/LaxInner".to_string(),
        ]
    );
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct LaxDetails {
    reason: String,
}

impl Details for LaxDetails {
    const CODE: &'static str = "SAMPLE_LAX";
}

const LAX: Entry = Entry::typed::<LaxDetails>("core", Class::Validation);

#[derive(Serialize, Deserialize, JsonSchema)]
struct LaxInner {
    at: u32,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NestedDetails {
    inner: LaxInner,
}

impl Details for NestedDetails {
    const CODE: &'static str = "SAMPLE_NESTED";
}

const NESTED: Entry = Entry::typed::<NestedDetails>("core", Class::Validation);

/// `COMMAND_RETIRED` (arch D54, #325) is typed from its first row: `{command, use}` on the
/// command line, with `line` in a `batch` line (in `apply` it sits inside `APPLY_INVALID`).
#[test]
fn command_retired_is_typed() {
    let e = fin_errors::find("COMMAND_RETIRED").expect("a row");
    assert!(!e.open);
    assert_eq!(e.class, Class::Usage);
    let notice = json!({ "command": "lane.add", "use": "track.add" });
    assert_eq!((e.check)(&notice), Ok(()));
    let at_line = json!({ "command": "lane.add", "use": "track.add", "line": 2 });
    assert_eq!((e.check)(&at_line), Ok(()));
    assert!((e.check)(&json!({ "command": "lane.add" })).is_err());
    assert!((e.check)(&json!({ "command": "a", "use": "b", "extra": 1 })).is_err());
}

/// `REV_GAP` (fin-wasm's session core): `{have, got}`, a conflict the client cures with a new
/// snapshot (`packages/preview`'s `RETRYABLE`).
#[test]
fn rev_gap_is_typed() {
    let e = fin_errors::find("REV_GAP").expect("a row");
    assert!(!e.open);
    assert_eq!(e.class, Class::Conflict);
    assert_eq!((e.check)(&json!({ "have": 4, "got": 6 })), Ok(()));
    assert!((e.check)(&json!({ "have": 4 })).is_err());
    assert!((e.check)(&json!({ "have": 4, "got": 6, "x": 1 })).is_err());
}

/// #100: the library's root suspects exit 5 as `ROOT_EMPTY_SUSPECT` does (wait, or the owner
/// confirms the root). `WATCH_LIMIT`, a `watchReason` and never an error sent (the library falls
/// back to polling until the watch limit is raised), is `unavailable` with the other `WATCH_*`
/// warnings (`WATCH_DEGRADED`, `WATCH_OVERFLOW`, `WATCH_ERROR`).
#[test]
fn root_suspects_and_the_watch_limit_are_unavailable() {
    for code in [
        "LIBRARY_ROOT_SUSPECT",
        "ROOT_DROP_SUSPECT",
        "WATCH_LIMIT",
        "ROOT_EMPTY_SUSPECT",
        "WATCH_DEGRADED",
    ] {
        let e = fin_errors::find(code).unwrap_or_else(|| panic!("{code} has no row"));
        assert_eq!((e.class, e.class.exit()), (Class::Unavailable, 5), "{code}");
    }
}

/// `MASK_CYCLE` and `MASK_SOURCE_IN_USE` (arch D47, #314) come from ops, so they carry the
/// `opIndex` that `fin_core::apply` adds to every op error (the payloads as raised).
#[test]
fn mask_codes_take_the_op_index() {
    let cycle = fin_errors::find("MASK_CYCLE").expect("a row");
    assert!(!cycle.open);
    assert_eq!(cycle.class, Class::Validation);
    let raised = json!({ "opIndex": 0, "timeline": "tl1", "tracks": ["t1", "t3", "t1"] });
    assert_eq!((cycle.check)(&raised), Ok(()));
    assert!((cycle.check)(&json!({ "timeline": "tl1", "tracks": [], "extra": 1 })).is_err());
    let in_use = fin_errors::find("MASK_SOURCE_IN_USE").expect("a row");
    let raised = json!({ "opIndex": 2, "item": "c1", "mask": "mk1", "track": "t3" });
    assert_eq!((in_use.check)(&raised), Ok(()));
    assert!((in_use.check)(&json!({ "item": "c1", "mask": "mk1" })).is_err());
}

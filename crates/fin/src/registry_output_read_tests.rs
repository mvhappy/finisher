//! `registry_output`'s unit tests of a read's declared output (`read_output_of`, #688).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::*;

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

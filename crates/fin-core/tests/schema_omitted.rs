//! The contract schema's rule for absent fields (`fin_core::json_schema_with`): a field the wire
//! omits when absent (`skip_serializing_if`) is optional and never `null`; an `Option` written
//! as `null` stays nullable; a serde default keeps a field optional (the input side).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize, JsonSchema)]
#[allow(dead_code)]
struct Inner {
    n: u32,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[allow(dead_code)]
enum Mode {
    A,
    B,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
struct Probe {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    omitted: Option<String>,
    /// A doc beside the type.
    #[serde(skip_serializing_if = "Option::is_none")]
    omitted_ref: Option<Inner>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    omitted_enum: Option<Mode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    omitted_list: Option<Vec<u32>>,
    #[serde(default)]
    written_null: Option<String>,
    written_null_ref: Option<Inner>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    list: Vec<u32>,
    /// Skipped when empty, but required on input (no serde default).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    skipped_no_default: Vec<u32>,
    #[serde(default)]
    defaulted: u32,
    plain: u32,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[allow(dead_code)]
enum Tagged {
    One {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        omitted: Option<u32>,
        written: Option<u32>,
    },
}

fn defs() -> Value {
    let schema = fin_core::json_schema_with(|g| {
        g.subschema_for::<Probe>();
        g.subschema_for::<Tagged>();
    });
    schema["$defs"].clone()
}

fn required(s: &Value) -> Vec<&str> {
    s["required"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

#[test]
fn omitted_fields_are_optional_and_not_null() {
    let defs = defs();
    let probe = &defs["Probe"];
    let props = &probe["properties"];
    assert_eq!(props["omitted"], json!({ "type": "string" }));
    assert_eq!(
        props["omittedRef"],
        json!({ "allOf": [{ "$ref": "#/$defs/Inner" }], "description": "A doc beside the type." })
    );
    assert_eq!(props["omittedEnum"], json!({ "$ref": "#/$defs/Mode" }));
    assert_eq!(props["omittedList"]["type"], "array");
    for name in [
        "omitted",
        "omittedRef",
        "omittedEnum",
        "omittedList",
        "list",
        "skippedNoDefault",
    ] {
        assert!(!required(probe).contains(&name), "{name} is optional");
    }
    assert!(required(probe).contains(&"plain"));
}

#[test]
fn options_written_as_null_stay_nullable() {
    let defs = defs();
    let probe = &defs["Probe"];
    let props = &probe["properties"];
    assert_eq!(props["writtenNull"]["type"], json!(["string", "null"]));
    assert_eq!(
        props["writtenNullRef"]["anyOf"],
        json!([{ "$ref": "#/$defs/Inner" }, { "type": "null" }])
    );
    // The deserialize contract decides `required`: an `Option` or a serde default may be left out.
    assert_eq!(required(probe), ["plain"]);
    assert_eq!(props["list"]["type"], "array");
    assert_eq!(props["defaulted"]["type"], "integer");
}

#[test]
fn tagged_variants_follow_the_same_rule() {
    let defs = defs();
    let one = &defs["Tagged"]["oneOf"][0];
    assert_eq!(one["properties"]["omitted"]["type"], "integer");
    assert_eq!(
        one["properties"]["written"]["type"],
        json!(["integer", "null"])
    );
    assert_eq!(required(one), ["kind"]);
}

/// Arch D47 (#314): a transition's `params` is omitted when empty and optional in the schema, so
/// every transition written before schema 9 keeps its bytes; its `kind` is a kind-name string.
#[test]
fn a_transition_without_params_keeps_its_bytes() {
    for wire in [
        r#"{"id":"tr1","between":["c1","c2"],"kind":"crossfade","duration":"1"}"#,
        r#"{"id":"tr1","between":["c1","c2"],"kind":"dissolve","duration":"1/2","curve":"equalPower"}"#,
    ] {
        let t: fin_core::Transition = serde_json::from_str(wire).unwrap();
        assert!(t.params.is_empty());
        assert_eq!(serde_json::to_string(&t).unwrap(), wire);
    }
    let schema = fin_core::json_schema_with(|g| {
        g.subschema_for::<fin_core::Transition>();
    });
    let t = &schema["$defs"]["Transition"];
    assert!(!required(t).contains(&"params"));
    assert_eq!(required(t), ["id", "between", "kind", "duration"]);
    let kind = &schema["$defs"]["TransitionKindName"];
    assert_eq!(kind["type"], "string");
    assert!(kind["pattern"].as_str().unwrap().starts_with('^'));
}

/// #316 (arch D48): a style without a copied area or origin keeps its bytes, and both are
/// optional in the schema (an older reader ignores them as unknown keys: the additive rule).
#[test]
fn a_style_without_area_or_origin_keeps_its_bytes() {
    let mut style = fin_core::captions::frozen_v1::preset("preset:bold")
        .unwrap()
        .clone();
    style.id = "st1".into();
    let wire = serde_json::to_string(&style).unwrap();
    assert!(!wire.contains("safeArea") && !wire.contains("origin"));
    let back: fin_core::CaptionStyle = serde_json::from_str(&wire).unwrap();
    assert_eq!((back.safe_area, back.origin), (None, None));
    assert_eq!(serde_json::to_string(&style).unwrap(), wire);
    let add = r#"{"op":"style.add","id":"$st","name":"N","from":"preset:bold"}"#;
    let op: fin_core::Op = serde_json::from_str(add).unwrap();
    assert_eq!(serde_json::to_string(&op).unwrap(), add);
    let schema = fin_core::json_schema_with(|g| {
        g.subschema_for::<fin_core::CaptionStyle>();
        g.subschema_for::<fin_core::StyleAdd>();
        g.subschema_for::<fin_core::StyleSetSafeArea>();
    });
    let defs = &schema["$defs"];
    for (ty, field) in [
        ("CaptionStyle", "safeArea"),
        ("CaptionStyle", "origin"),
        ("StyleAdd", "safeArea"),
        ("StyleAdd", "origin"),
        ("StyleSetSafeArea", "area"),
    ] {
        assert!(!required(&defs[ty]).contains(&field), "{ty}.{field}");
        assert!(defs[ty]["properties"][field].is_object(), "{ty}.{field}");
    }
    assert_eq!(
        required(&defs["SafeArea"]),
        ["width", "height", "top", "bottom", "left", "right"]
    );
}

/// #314 (arch D47): an item without a mask list keeps its bytes, and `masks` is optional in the
/// schema (an older reader ignores it as an unknown key: the additive rule); an entry needs
/// only its id and source, the rest at defaults is omitted.
#[test]
fn an_item_without_masks_keeps_its_bytes() {
    let wire = r#"{"id":"c1","start":"0","duration":"1","kind":"clip","asset":"a1","sourceIn":"0","mask":{"matte":"a2"}}"#;
    let item: fin_core::Item = serde_json::from_str(wire).unwrap();
    assert!(item.common.masks.is_empty());
    assert_eq!(serde_json::to_string(&item).unwrap(), wire);
    let schema = fin_core::json_schema_with(|g| {
        g.subschema_for::<fin_core::Item>();
        g.subschema_for::<fin_core::MaskAdd>();
    });
    let defs = &schema["$defs"];
    assert!(!required(&defs["Item"]).contains(&"masks"));
    assert!(
        defs["Item"]["properties"]["masks"].is_object(),
        "{}",
        defs["Item"]
    );
    assert_eq!(required(&defs["MaskEntry"]), ["id", "source"]);
    assert_eq!(required(&defs["MaskSpec"]), ["source"]);
    assert_eq!(required(&defs["MaskAdd"]), ["item", "id", "mask"]);
    let kinds: Vec<&str> = defs["MaskSource"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            let tagged = v.get("allOf").map_or(v, |all| &all[1]);
            tagged["properties"]["kind"]["const"].as_str().unwrap()
        })
        .collect();
    assert_eq!(kinds, fin_core::MASK_SOURCE_KINDS);
}

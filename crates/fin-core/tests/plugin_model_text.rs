//! #545 Q1 (owner decision 2026-11-24; design judge 2026-11-25): a plugin reads the model's text
//! positions (names, labels, caption words, text params) with the host paths inside them as
//! file names, and an op writing back exactly what it read at a position gets the real text.

use crate::common;

use std::collections::BTreeMap;

use common::gen4c::caption;
use common::{project, secs, tx};
use fin_core::captions::presets;
use fin_core::params::{DefaultValue, ParamType, specs};
use fin_core::plugin_paths::{
    FOLDER, Roots, check_plugin_ops, check_plugin_ops_seen, redact_for_plugin,
    redact_for_plugin_in, redact_text,
};
use fin_core::{
    Bin, CaptionSetStyle, CaptionSetText, CaptionSplit, Item, ItemBody, KeyframeSet, Marker,
    MarkerSet, MemIds, Op, ParamSet, ParamValue, Project, StyleSet, TimelineSet, Track, TrackKind,
    TrackSet, TransitionSet, apply_tx,
};
use schemars::SchemaGenerator;
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

const HOME: &str = "/Users/Jo Ann";

fn roots() -> Roots {
    Roots::with_case_folding([HOME], false)
}

fn text(s: &str) -> ParamValue {
    ParamValue::Text(s.into())
}

fn item(v: Value) -> Item {
    serde_json::from_value(v).unwrap()
}

/// A project with a host path in every text position, and a caption whose words split the
/// home's space.
fn with_text() -> Project {
    let mut p = project();
    p.name = "Cut of /Users/Jo Ann/Movies/raw.mov".into();
    p.bins.insert(
        "bn1".into(),
        Bin {
            id: "bn1".into(),
            name: "/Users/Jo Ann/Bins".into(),
            parent: None,
        },
    );
    let mut style = presets::presets()[0].clone();
    style.id = "st1".into();
    style.name = "Style of /Users/Jo Ann".into();
    style.text.family = "/Users/Jo Ann/fonts/Brand.ttf".into();
    p.styles.insert("st1".into(), style);
    let tl = &mut p.timelines[0];
    tl.name = "From /Users/Jo Ann/Desktop/plan.txt".into();
    tl.markers.push(Marker {
        id: "mk1".into(),
        at: secs(0),
        duration: None,
        label: "see /Users/Jo Ann/notes.md".into(),
        color: Some("#ff0000".into()),
    });
    tl.tracks[0].name = "V /Users/Jo Ann".into();
    tl.tracks[0].items = vec![
        item(json!({
            "id": "g1", "start": "0", "duration": "1", "kind": "graphic", "asset": "a1",
            "slots": { "title": "/Users/Jo Ann/logo.png", "size": 3.0 },
            "effects": [{ "id": "fx1", "kind": "blur", "params": { "note": "/opt/media/x.cube" } }],
            "keyframes": { "slots.title": [
                { "id": "kf1", "at": "0", "value": "/Users/Jo Ann/k.png", "interp": { "type": "hold" } }
            ] },
        })),
        item(json!({
            "id": "gn1", "start": "1", "duration": "1", "kind": "generator",
            "generator": "@acme/gen:noise", "params": { "file": "/Users/Jo Ann/n.raw" },
        })),
    ];
    tl.tracks[0].transitions.push(
        serde_json::from_value(json!({
            "id": "tr1", "between": ["g1", "gn1"], "kind": "crossfade", "duration": "1/2",
            "params": { "lut": "C:\\luts\\warm.cube", "mode": "linear" },
        }))
        .unwrap(),
    );
    let mut c = Track::new("t3", TrackKind::Caption, "C1");
    let mut cap = item(json!({
        "id": "c1", "start": "0", "duration": "4", "kind": "caption", "style": "st1",
        "words": [],
        "overrides": { "text.family": "/Users/Jo Ann/f.otf", "color": "#ffffff" },
    }));
    if let ItemBody::Caption { block } = &mut cap.body {
        block.words = common::gen4c::words(
            &[
                "see",
                "(/Users/Jo",
                "Ann/a.mov)",
                "and",
                "/Users/Jo",
                "Ann",
                "now",
            ],
            15,
        );
    }
    c.items.push(cap);
    tl.tracks.push(c);
    p
}

fn words_of(p: &Project, item: &str) -> Vec<String> {
    let it = p.timelines[0]
        .tracks
        .iter()
        .flat_map(|t| &t.items)
        .find(|i| i.id == item)
        .unwrap();
    match &it.body {
        ItemBody::Caption { block } => block.words.iter().map(|w| w.text.clone()).collect(),
        _ => unreachable!(),
    }
}

#[test]
fn every_text_position_reads_its_paths_as_file_names() {
    let p = with_text();
    let seen = redact_for_plugin_in(&p, &roots());
    let json = serde_json::to_string(&seen).unwrap();
    for leak in ["Jo", "Ann", "Users", "/opt", "luts", "Desktop"] {
        assert!(!json.contains(leak), "{leak} in {json}");
    }
    assert_eq!(seen.name, "Cut of raw.mov");
    assert_eq!(seen.bins["bn1"].name, "Bins");
    assert_eq!(seen.styles["st1"].name, format!("Style of {FOLDER}"));
    assert_eq!(seen.styles["st1"].text.family, "Brand.ttf");
    let tl = &seen.timelines[0];
    assert_eq!(tl.name, "From plan.txt");
    assert_eq!(tl.markers[0].label, "see notes.md");
    assert_eq!(tl.markers[0].color.as_deref(), Some("#ff0000"));
    assert_eq!(tl.tracks[0].name, format!("V {FOLDER}"));
    let g = &tl.tracks[0].items[0];
    match &g.body {
        ItemBody::Graphic { slots, .. } => {
            assert_eq!(slots["title"], text("logo.png"));
            assert_eq!(slots["size"], ParamValue::Number(3.0));
        }
        _ => unreachable!(),
    }
    assert_eq!(g.common.effects[0].params["note"], text("x.cube"));
    assert_eq!(g.common.keyframes["slots.title"][0].value, text("k.png"));
    match &tl.tracks[0].items[1].body {
        ItemBody::Generator { params, .. } => assert_eq!(params["file"], text("n.raw")),
        _ => unreachable!(),
    }
    let tr = &tl.tracks[0].transitions[0];
    assert_eq!(tr.params["lut"], text("warm.cube"));
    assert_eq!(tr.params["mode"], text("linear"));
    match &tl.tracks[2].items[0].body {
        ItemBody::Caption { block } => {
            assert_eq!(block.overrides["text.family"], text("f.otf"));
            assert_eq!(block.overrides["color"], text("#ffffff"));
            assert_eq!(block.style, "st1");
        }
        _ => unreachable!(),
    }
    // The word count is kept; a run over several words: the last gets its name, the earlier
    // ones `<folder>`; the text around a run stays in its words.
    assert_eq!(
        words_of(&seen, "c1"),
        ["see", "(<folder>", "a.mov)", "and", FOLDER, FOLDER, "now"]
    );
    // Only text positions change: ids, kinds and refs are as they were.
    assert_eq!(seen.entity_ids(), p.entity_ids());
    // Without the host's folders, only the shape scan runs: a space ends its run, so an unknown
    // root holding one keeps its tail (the documented residual the known roots close).
    let bare = redact_for_plugin(&p);
    assert_eq!(bare.styles["st1"].text.family, "Jo Ann/fonts/Brand.ttf");
    assert_eq!(bare.timelines[0].markers[0].label, "see Jo Ann/notes.md");
    assert_eq!(bare, redact_for_plugin_in(&p, &Roots::default()));
}

#[test]
fn several_runs_in_one_word_and_a_plain_caption() {
    let mut p = with_text();
    if let ItemBody::Caption { block } = &mut p.timelines[0].tracks[2].items[0].body {
        block.words = common::gen4c::words(
            &[
                "/Users/Jo",
                "Ann/a.mov,/Users/Jo",
                "Ann/b.mov",
                "/srv/x/c.wav",
                "plain",
            ],
            15,
        );
    }
    let seen = redact_for_plugin_in(&p, &roots());
    assert_eq!(
        words_of(&seen, "c1"),
        [FOLDER, "a.mov,<folder>", "b.mov", "c.wav", "plain"]
    );
    // Redacting what a plugin read again changes nothing.
    assert_eq!(redact_for_plugin_in(&seen, &roots()), seen);
}

/// The text values the registry and the model hold that are no path are fixed points of the
/// in-text rule: enum values, text defaults, colours, times and `<folder>` itself.
#[test]
fn registry_values_colours_and_times_are_fixed_points() {
    let roots = Roots::with_case_folding([HOME, "/home/al", "C:\\Users\\x"], true);
    let mut values: Vec<String> = Vec::new();
    for s in specs() {
        if let ParamType::Enum { values: v } = &s.ty {
            values.extend(v.iter().map(|v| v.to_string()));
        }
        if let DefaultValue::Text(t) = &s.default {
            values.push(t.to_string());
        }
    }
    assert!(values.len() > 20, "the registry is walked: {values:?}");
    values.extend(
        [
            "#ff0000",
            "#FFFFFF80",
            "#000",
            "1/30",
            "30000/1001",
            "0",
            "-1/2",
            "2.5",
            "0:01:02.5",
            "16:9",
            "and/or",
            "/cut",
            "https://example.com/a/b",
            FOLDER,
        ]
        .map(String::from),
    );
    for v in &values {
        assert_eq!(redact_text(v, &roots), v.as_str(), "{v:?}");
    }
}

/// `seen` read under the host's folders, the ops checked against it.
fn restored(p: &Project, ops: Vec<Op>) -> Vec<Op> {
    let seen = redact_for_plugin_in(p, &roots());
    let mut ops = ops;
    check_plugin_ops_seen(p, &seen, &mut ops).unwrap();
    ops
}

fn param(item: &str, path: &str, v: &str) -> Op {
    ParamSet {
        item: item.into(),
        path: path.into(),
        value: Some(text(v)),
    }
    .into()
}

fn value_of(op: &Op) -> Value {
    serde_json::to_value(op).unwrap()
}

#[test]
fn a_value_written_back_as_read_is_the_real_one() {
    let p = with_text();
    let ops = restored(
        &p,
        vec![
            param("g1", "slots.title", "logo.png"),
            param("gn1", "params.file", "n.raw"),
            param("g1", "effects.fx1.note", "x.cube"),
            TimelineSet {
                timeline: "tl1".into(),
                path: "name".into(),
                value: Some(text("From plan.txt")),
            }
            .into(),
            TrackSet {
                track: "t1".into(),
                path: "name".into(),
                value: Some(text(&format!("V {FOLDER}"))),
            }
            .into(),
            MarkerSet {
                marker: "mk1".into(),
                path: "label".into(),
                value: Some(text("see notes.md")),
            }
            .into(),
            StyleSet {
                style: "st1".into(),
                path: "name".into(),
                value: Some(text(&format!("Style of {FOLDER}"))),
            }
            .into(),
            StyleSet {
                style: "st1".into(),
                path: "text.family".into(),
                value: Some(text("Brand.ttf")),
            }
            .into(),
            KeyframeSet {
                item: "g1".into(),
                path: "slots.title".into(),
                key: Some("kf1".into()),
                at: None,
                value: text("k.png"),
                interp: fin_core::Interp::Hold,
            }
            .into(),
        ],
    );
    let want = [
        "/Users/Jo Ann/logo.png",
        "/Users/Jo Ann/n.raw",
        "/opt/media/x.cube",
        "From /Users/Jo Ann/Desktop/plan.txt",
        "V /Users/Jo Ann",
        "see /Users/Jo Ann/notes.md",
        "Style of /Users/Jo Ann",
        "/Users/Jo Ann/fonts/Brand.ttf",
        "/Users/Jo Ann/k.png",
    ];
    for (op, want) in ops.iter().zip(want) {
        assert_eq!(value_of(op)["value"], json!(want), "{op:?}");
    }
}

#[test]
fn only_the_value_read_at_that_position_is_restored() {
    let p = with_text();
    let ops = vec![
        // An edit, the read value at another position, and an id are kept as written.
        param("g1", "slots.title", "logo2.png"),
        param("gn1", "params.file", "logo.png"),
        MarkerSet {
            marker: "mk1".into(),
            path: "color".into(),
            value: Some(text("see notes.md")),
        }
        .into(),
        // The position was written by this transaction: what it reads now is that.
        param("g1", "slots.title", "logo.png"),
        // By time, a keyframe edit names no key: kept, and the key's later write too.
        KeyframeSet {
            item: "g1".into(),
            path: "slots.title".into(),
            key: None,
            at: Some(secs(0)),
            value: text("k.png"),
            interp: fin_core::Interp::Hold,
        }
        .into(),
        KeyframeSet {
            item: "g1".into(),
            path: "slots.title".into(),
            key: Some("kf1".into()),
            at: None,
            value: text("k.png"),
            interp: fin_core::Interp::Hold,
        }
        .into(),
    ];
    assert_eq!(restored(&p, ops.clone()), ops);
}

#[test]
fn maps_are_restored_whole_once() {
    let p = with_text();
    let overrides = |family: &str| -> Op {
        CaptionSetStyle {
            item: "c1".into(),
            style: "st1".into(),
            overrides: Some(BTreeMap::from([
                ("text.family".into(), text(family)),
                ("color".into(), text("#ffffff")),
            ])),
        }
        .into()
    };
    let transition = TransitionSet {
        id: "tr1".into(),
        track: "t1".into(),
        between: ["g1".into(), "gn1".into()],
        kind: serde_json::from_value(json!("crossfade")).unwrap(),
        duration: "1/2".parse().unwrap(),
        curve: fin_core::Curve::Linear,
        params: BTreeMap::from([("lut".into(), text("warm.cube"))]),
    };
    let ops = restored(
        &p,
        vec![
            overrides("f.otf"),
            overrides("f.otf"),
            transition.clone().into(),
        ],
    );
    assert_eq!(
        value_of(&ops[0])["overrides"]["text.family"],
        "/Users/Jo Ann/f.otf"
    );
    assert_eq!(value_of(&ops[1])["overrides"]["text.family"], "f.otf");
    assert_eq!(value_of(&ops[2])["params"]["lut"], "C:\\luts\\warm.cube");
}

fn set_text(item: &str, t: &str) -> Op {
    CaptionSetText {
        item: item.into(),
        text: t.into(),
    }
    .into()
}

#[test]
fn caption_text_restores_the_common_prefix_and_suffix() {
    let p = with_text();
    let text_of = |op: &Op| value_of(op)["text"].as_str().unwrap().to_owned();
    // Unchanged: the real words, all of them.
    let ops = restored(
        &p,
        vec![set_text(
            "c1",
            "see (<folder> a.mov) and <folder> <folder> now",
        )],
    );
    assert_eq!(
        text_of(&ops[0]),
        "see (/Users/Jo Ann/a.mov) and /Users/Jo Ann now"
    );
    // An edit in the middle: the words around it are real again, the typed ones kept.
    let ops = restored(&p, vec![set_text("c1", "see (<folder>   new <folder> now")]);
    assert_eq!(text_of(&ops[0]), "see (/Users/Jo new Ann now");
    // Nothing redacted in common: the text as typed.
    let ops = restored(&p, vec![set_text("c1", "all new")]);
    assert_eq!(text_of(&ops[0]), "all new");
    // After a split the words are no longer what the plugin read.
    let split: Op = CaptionSplit {
        item: "c1".into(),
        word: 3,
        id: "$r".into(),
    }
    .into();
    let ops = restored(&p, vec![split, set_text("c1", "see (<folder> a.mov)")]);
    assert_eq!(text_of(&ops[1]), "see (<folder> a.mov)");
}

/// The restore compares with what the plugin read (the pinned project), not with the project
/// redacted again at commit: the host's folders may have changed between the two.
#[test]
fn the_restore_reads_the_pinned_seen_project() {
    let p = with_text();
    let ops = vec![param("g1", "slots.title", "logo.png")];
    let mut checked = ops.clone();
    // Redacted again without the home: `Ann/logo.png`'s run reads `logo.png` by shape too, but a
    // bare root differs: the track's name read `V <folder>` under the home.
    let mut track: Vec<Op> = vec![
        TrackSet {
            track: "t1".into(),
            path: "name".into(),
            value: Some(text(&format!("V {FOLDER}"))),
        }
        .into(),
    ];
    check_plugin_ops(&p, &mut track).unwrap();
    assert_eq!(value_of(&track[0])["value"], format!("V {FOLDER}"));
    check_plugin_ops_seen(&p, &redact_for_plugin_in(&p, &roots()), &mut track).unwrap();
    assert_eq!(value_of(&track[0])["value"], "V /Users/Jo Ann");
    check_plugin_ops_seen(&p, &redact_for_plugin_in(&p, &roots()), &mut checked).unwrap();
    assert_eq!(value_of(&checked[0])["value"], "/Users/Jo Ann/logo.png");
}

/// Applied: the transaction, its diff and inverse hold the real words, and a caption written
/// back unchanged keeps its words' times.
#[test]
fn a_caption_written_back_unchanged_commits_nothing_new() {
    let mut p = project();
    p.timelines[0]
        .tracks
        .push(Track::new("t3", TrackKind::Caption, "C1"));
    let real = ["take", "/Users/Jo", "Ann/a.mov", "now"];
    let ins = tx(vec![caption("$c", "t3", secs(0), &real, "preset:bold")]);
    let p = apply_tx(&p, &ins, &mut MemIds::after(&p)).unwrap().project;
    let id = p.timelines[0].tracks[2].items[0].id.clone();
    let seen = redact_for_plugin_in(&p, &roots());
    assert_eq!(words_of(&seen, &id), ["take", FOLDER, "a.mov", "now"]);
    let mut ops = vec![set_text(&id, &words_of(&seen, &id).join(" "))];
    check_plugin_ops_seen(&p, &seen, &mut ops).unwrap();
    let applied = apply_tx(&p, &tx(ops), &mut MemIds::after(&p)).unwrap();
    assert_eq!(applied.project, p);
}

/// Text fields of the ops: a `ParamValue` (alone or in a map) or a property named `text`,
/// `name`, `label`, `words` or `family`, by `(definition, property)`.
fn text_props(defs: &Map<String, Value>) -> Vec<(String, String)> {
    fn holds_value(v: &Value) -> bool {
        match v {
            Value::Object(m) => {
                m.get("$ref")
                    .and_then(Value::as_str)
                    .is_some_and(|r| r.ends_with("/ParamValue"))
                    || m.iter()
                        .filter(|(k, _)| *k != "properties")
                        .any(|(_, c)| holds_value(c))
            }
            Value::Array(items) => items.iter().any(holds_value),
            _ => false,
        }
    }
    fn walk(def: &str, v: &Value, out: &mut Vec<(String, String)>) {
        match v {
            Value::Object(m) => {
                if let Some(Value::Object(props)) = m.get("properties") {
                    for (name, schema) in props {
                        let named =
                            ["text", "name", "label", "words", "family"].contains(&name.as_str());
                        if named || holds_value(schema) {
                            out.push((def.to_owned(), name.clone()));
                        }
                    }
                }
                m.values().for_each(|c| walk(def, c, out));
            }
            Value::Array(items) => items.iter().for_each(|i| walk(def, i, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for (name, def) in defs {
        walk(name, def, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

#[test]
fn every_op_text_field_is_restored_or_a_creation() {
    let mut g = SchemaGenerator::new(SchemaSettings::draft2020_12());
    g.subschema_for::<Op>();
    let defs: Map<String, Value> = g.take_definitions(true).into_iter().collect();
    // Restored by position (`plugin_paths::restore`): a new text field joins one of these lists
    // with its restore, or as a creation (what it is given is stored).
    let restored = [
        ("CaptionSetStyle", "overrides"),
        ("CaptionSetText", "text"),
        ("KeyframeSet", "value"),
        ("MarkerSet", "value"),
        ("ParamSet", "value"),
        ("StyleSet", "value"),
        ("TimelineSet", "value"),
        ("TrackSet", "value"),
        ("TransitionSet", "params"),
    ];
    // Creations store what they are given: a copy of a redacted text stays redacted.
    let creation = [
        ("BinAdd", "name"),
        ("EffectAdd", "params"),
        ("ItemInsert", "overrides"),
        ("ItemInsert", "params"),
        ("ItemInsert", "slots"),
        ("ItemInsert", "words"),
        ("MarkerAdd", "label"),
        ("StyleAdd", "name"),
        ("StyleAdd", "set"),
        ("TimelineAdd", "name"),
        ("TrackAdd", "name"),
    ];
    // Internal ops (inverses, which no plugin may send) and the model members they and the
    // creations carry (`item.insert`'s words, `item.restore`'s item, ...).
    let internal = [
        ("CaptionSetWords", "words"),
        ("Effect", "params"),
        ("Item", "overrides"),
        ("Item", "params"),
        ("Item", "slots"),
        ("Item", "words"),
        ("Keyframe", "value"),
        ("KeyframeRestore", "value"),
        ("Marker", "label"),
        ("Timeline", "name"),
        ("Track", "name"),
        ("Transition", "params"),
        ("Word", "text"),
    ];
    // A font pin's family is part of its face key (a ref, no free text), and a font asset's
    // faces are probe strings: neither is a text position.
    let refs = [("FontFace", "family"), ("FontPin", "family")];
    let mut want: Vec<(String, String)> = restored
        .iter()
        .chain(&creation)
        .chain(&internal)
        .chain(&refs)
        .map(|(d, p)| ((*d).to_owned(), (*p).to_owned()))
        .collect();
    want.sort();
    assert_eq!(text_props(&defs), want);
}

/// Every string property of the model (a definition's own, not one behind a `$ref`) is a text
/// position (`model_text`), an id or ref, an enum or grammar-checked value, or a path the asset
/// walk covers: a new one fails here until it is classified.
#[test]
fn every_model_string_is_classified() {
    fn stringy(v: &Value) -> bool {
        match v {
            Value::Object(m) => {
                let ty = |t: &Value| {
                    t == "string" || t.as_array().is_some_and(|a| a.contains(&json!("string")))
                };
                m.get("type").is_some_and(ty)
                    || m.iter()
                        .filter(|(k, _)| *k != "properties")
                        .any(|(_, c)| stringy(c))
            }
            Value::Array(items) => items.iter().any(stringy),
            _ => false,
        }
    }
    let mut g = SchemaGenerator::new(SchemaSettings::draft2020_12());
    g.subschema_for::<Project>();
    let defs: Map<String, Value> = g.take_definitions(true).into_iter().collect();
    // Every `properties` map of a definition, nested ones too (a flattened body's variants).
    fn walk(def: &str, v: &Value, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                if let Some(Value::Object(props)) = m.get("properties") {
                    for (name, p) in props {
                        if stringy(p) {
                            out.push(format!("{def}.{name}"));
                        }
                    }
                }
                m.values().for_each(|c| walk(def, c, out));
            }
            Value::Array(items) => items.iter().for_each(|i| walk(def, i, out)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for (def, schema) in &defs {
        walk(def, schema, &mut found);
    }
    found.sort();
    found.dedup();
    // Text positions (`model_text`; a `ParamValue::Text` is no property of its own).
    let text = [
        "Bin.name",
        "CaptionStyle.name",
        "CaptionStyle.origin",
        "Marker.label",
        "Project.name",
        "SafeArea.zone",
        "TextStyle.family",
        "Timeline.name",
        "Track.name",
        "Word.text",
    ];
    // Paths, redacted by `redact_for_plugin` and kept so by the asset-path walk
    // (`tests/plugin_paths.rs`).
    let paths = ["AssetLocation.path", "CaptionSource.artifact", "Mask.matte"];
    // Ids and refs: an entity's id, or an id it names (a font fallback names pin keys).
    let ids = [
        "Asset.bin",
        "Asset.id",
        "AssetRoot.id",
        "Bin.id",
        "Bin.parent",
        "CaptionStyle.id",
        "Effect.id",
        "FontSource.asset",
        "Fonts.fallback",
        "Item.asset",
        "Item.id",
        "Item.link",
        "Item.style",
        "Item.timeline",
        "Keyframe.id",
        "Marker.id",
        // A mask list entry's id, its matte asset and its matte track (arch D47).
        "MaskEntry.id",
        "MaskSource.matte",
        "MaskSource.track",
        "ParamValue.asset",
        "Project.id",
        "Timeline.id",
        "Track.id",
        "Transition.between",
        "Transition.id",
    ];
    // Kinds, enums, colours and hashes, by grammar or registry; font faces, catalogue entries
    // and probe strings (a template's slots and fonts), which name no host file.
    let typed = [
        "Asset.contentHash",
        "Asset.fingerprint",
        "AssetRoot.kind",
        "CaptionBox.color",
        "CaptionStyle.color",
        "CaptionStyle.highlight",
        "CaptionStyle.safeZone",
        "Effect.kind",
        "FontFace.family",
        "FontFace.scripts",
        "FontFile.sha256",
        "FontPin.family",
        "FontPin.scripts",
        "FontPin.sha256",
        "FontSource.catalog",
        "FontSource.entry",
        "FontSource.style",
        "FontSource.type",
        "Interp.type",
        "Item.kind",
        "LottieInfo.fonts",
        "Marker.color",
        "MaskSource.kind",
        // A BCP 47 tag the core validates (sub-project 9 O19), not free text.
        "Project.contentLanguage",
        "SlotSpec.id",
        "SlotSpec.kind",
        "Stroke.color",
    ];
    let mut want: Vec<String> = [&text[..], &paths, &ids, &typed]
        .concat()
        .into_iter()
        .map(String::from)
        .collect();
    want.sort();
    assert_eq!(found, want);
}

fn with_words(words: &[&str]) -> Project {
    let mut p = with_text();
    if let ItemBody::Caption { block } = &mut p.timelines[0].tracks[2].items[0].body {
        block.words = common::gen4c::words(words, 15);
    }
    p
}

#[test]
fn a_non_ascii_root_split_across_words() {
    let p = with_words(&["日本語", "(/Users/Jöns", "Åberg/a.mov)", "ü"]);
    for roots in [
        Roots::with_case_folding(["/Users/Jöns Åberg"], false),
        Roots::with_case_folding(["/users/jöns åberg"], true),
    ] {
        let seen = redact_for_plugin_in(&p, &roots);
        assert_eq!(
            words_of(&seen, "c1"),
            ["日本語", "(<folder>", "a.mov)", "ü"]
        );
    }
}

#[test]
fn an_empty_word_next_to_or_inside_a_run() {
    let p = with_words(&["", "/Users/Jo", "", "Ann/a.mov", "", "x"]);
    let seen = redact_for_plugin_in(&p, &roots());
    assert_eq!(words_of(&seen, "c1"), ["", FOLDER, "", "a.mov", "", "x"]);
}

/// The caption pass is linear: a caption of the most words a caption holds, each a run under a
/// known root, is redacted well under the bound (retried on a loaded host, as the text pass's).
#[test]
fn a_long_caption_redacts_in_linear_time() {
    const BOUND: std::time::Duration =
        std::time::Duration::from_millis(if cfg!(debug_assertions) { 3_000 } else { 500 });
    let words: Vec<String> = (0..fin_core::captions::MAX_CAPTION_WORDS)
        .map(|n| format!("/Users/x/a{n}.mov"))
        .collect();
    let p = with_words(&words.iter().map(String::as_str).collect::<Vec<_>>());
    let roots = Roots::with_case_folding(["/Users/x"], false);
    let mut took = std::time::Duration::MAX;
    for _ in 0..3 {
        if took < BOUND {
            break;
        }
        let start = std::time::Instant::now();
        let seen = redact_for_plugin_in(&p, &roots);
        took = took.min(start.elapsed());
        assert_eq!(words_of(&seen, "c1")[4_999], "a4999.mov");
    }
    assert!(took < BOUND, "{took:?}");
}

/// A literal id removed and added again in one transaction names a new entity: what the plugin
/// read under that id is not restored.
#[test]
fn a_created_entity_is_not_restored() {
    let p = with_text();
    let ops: Vec<Op> = vec![
        fin_core::MarkerRemove {
            marker: "mk1".into(),
        }
        .into(),
        fin_core::MarkerAdd {
            id: "mk1".into(),
            timeline: "tl1".into(),
            at: secs(0),
            duration: None,
            label: "x".into(),
            color: None,
        }
        .into(),
        MarkerSet {
            marker: "mk1".into(),
            path: "label".into(),
            value: Some(text("see notes.md")),
        }
        .into(),
        param("g1", "slots.title", "logo.png"),
    ];
    let out = restored(&p, ops);
    assert_eq!(value_of(&out[2])["value"], "see notes.md");
    // Another entity's position is still restored.
    assert_eq!(value_of(&out[3])["value"], "/Users/Jo Ann/logo.png");
}

#[test]
fn style_provenance_is_text() {
    let mut p = with_text();
    let st = p.styles.get_mut("st1").unwrap();
    st.origin = Some("@acme/pack:/Users/Jo Ann/s.json".into());
    st.safe_area = Some(
        serde_json::from_value(json!({
            "zone": "/Users/Jo Ann/z", "width": 1080, "height": 1920,
            "top": 0, "bottom": 0, "left": 0, "right": 0,
        }))
        .unwrap(),
    );
    let seen = redact_for_plugin_in(&p, &roots());
    let st = &seen.styles["st1"];
    assert_eq!(st.origin.as_deref(), Some("@acme/pack:s.json"));
    assert_eq!(st.safe_area.as_ref().unwrap().zone.as_deref(), Some("z"));
    // Built-in provenance is a fixed point.
    let mut p = with_text();
    p.styles.get_mut("st1").unwrap().origin = Some("@acme/pack:bold".into());
    let seen = redact_for_plugin_in(&p, &roots());
    assert_eq!(
        seen.styles["st1"].origin.as_deref(),
        Some("@acme/pack:bold")
    );
}

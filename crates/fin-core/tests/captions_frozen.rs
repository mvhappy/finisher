//! Names read frozen tables (arch D48, #316; plan `2026-11-23-arch-vocabularies.md` Task 1): a
//! stored `preset:<name>`, a style's `safeZone` name, a `style.add` without `from` and a reset
//! mean the frozen v1 values forever, whatever the catalogue (`captions::presets`) offers.
//! Animation kinds are code, pinned by a golden.

use crate::common;
use crate::eval_common;

use std::collections::BTreeMap;

use fin_core::captions::presets::{Catalogue, default_style, presets, safe_zones, with_catalogue};
use fin_core::captions::{frozen_v1, resolve_style};
use fin_core::compose::caption_import;
use fin_core::eval::{caption_origin, eval_frame, layout_width};
use fin_core::layout::testing::FakeMeasurer;
use fin_core::params::{self, DefaultValue, Scope};
use fin_core::{
    ApplyMode, CaptionAnimation, CaptionBlock, CaptionBox, CaptionStyle, ItemBody, MemIds, Op,
    ParamValue, Project, Resolution, Stroke, StyleAdd, StyleSet, TrackKind, Word, apply_tx_mode,
};

use serde_json::{Value, json};

/// BLAKE3 of the canonical JSON of the frozen v1 tables ([`frozen_json`]). **The gate:** a
/// change here means `captions/frozen_v1.rs` was edited, which D48 forbids; revert it. (Set
/// again on 2026-11-24, when the stroke and box reset defaults, the animation fallback and
/// the no-box padding joined the tables, #316 review; the earlier tables kept their values.)
const FROZEN_V1_HASH: &str = "67550000deaa91930a81179d08d5790d8d0dc0765eb88142d1ab4e783cefbb4a";

/// BLAKE3 of the animation golden ([`animation_golden`]). It moves only if an animation kind's
/// behaviour changed, which D5 forbids: a retune is a new kind or a new optional parameter.
const ANIMATION_HASH: &str = "7c8bb53799efd0a832ba06c08a86b0f90d06ebc6d658e8f237cfda413840cf9b";

const FULL_HD_PORTRAIT: Resolution = Resolution {
    width: 1080,
    height: 1920,
};

/// A catalogue a later release might ship: `preset:bold` and its `tiktok` zone retuned, and
/// another base style.
fn retuned() -> Catalogue {
    let mut presets = presets().to_vec();
    let bold = presets.iter_mut().find(|s| s.id == "preset:bold").unwrap();
    bold.text.size = 10.0;
    bold.text.family = "Roboto".into();
    bold.color = "#123456".into();
    bold.max_chars = 5;
    let mut zones = safe_zones().to_vec();
    let tiktok = zones.iter_mut().find(|z| z.name == "tiktok").unwrap();
    tiktok.top = 0;
    tiktok.bottom = 10;
    tiktok.left = 300;
    tiktok.right = 2;
    let generic = zones.iter_mut().find(|z| z.name == "generic-9x16").unwrap();
    generic.top = 500;
    let mut default = default_style();
    default.text.size = 11.0;
    default.text.family = "Roboto".into();
    default.color = "#000000".into();
    default.safe_zone = "reels".into();
    default.max_lines = 7;
    Catalogue {
        presets,
        zones,
        default,
    }
}

fn caption_project(style: &str, st1: Option<CaptionStyle>) -> Project {
    let mut cap = eval_common::caption("cap1", common::secs(0), common::secs(4), &WORDS);
    let ItemBody::Caption { block } = &mut cap.body else {
        unreachable!()
    };
    block.style = style.into();
    let mut p = eval_common::project_with(vec![eval_common::timeline(
        "tl1",
        vec![eval_common::track("t1", TrackKind::Caption, vec![cap])],
    )]);
    if let Some(s) = st1 {
        p.styles.insert(
            "st1".into(),
            CaptionStyle {
                id: "st1".into(),
                name: "S".into(),
                ..s
            },
        );
    }
    p
}

const WORDS: [(&str, &str, &str); 3] = [("one", "0", "1"), ("two", "1", "2"), ("three", "2", "4")];

fn block(p: &Project) -> CaptionBlock {
    match &p.timelines[0].tracks[0].items[0].body {
        ItemBody::Caption { block } => block.clone(),
        _ => unreachable!(),
    }
}

/// What a caption renders with: its resolved style, the origin of a 100 px layout and the wrap
/// width on a 1080×1920 frame.
fn rendered(p: &Project) -> (CaptionStyle, [f64; 2], Option<f64>) {
    let style = resolve_style(p, &block(p)).unwrap();
    let origin = caption_origin(&style, FULL_HD_PORTRAIT, 100.0);
    let width = layout_width(&style, FULL_HD_PORTRAIT);
    (style, origin, width)
}

#[test]
fn preset_reference_resolves_frozen() {
    let p = caption_project("preset:bold", None);
    let before = rendered(&p);
    let after = with_catalogue(retuned(), || rendered(&p));
    assert_eq!(after, before);
    assert_eq!(before.0.text.size, 72.0);
}

#[test]
fn zone_name_resolves_frozen() {
    let st1 = CaptionStyle {
        safe_zone: "tiktok".into(),
        ..CaptionStyle::default()
    };
    let p = caption_project("st1", Some(st1));
    let before = rendered(&p);
    let after = with_catalogue(retuned(), || rendered(&p));
    assert_eq!(after, before);
    // tiktok at 720×1280 is 80 px a side: 120 px on 1080 wide.
    assert_eq!(before.2, Some(1080.0 - 240.0));
}

fn replay(p: &Project, ops: Vec<Op>) -> Project {
    apply_tx_mode(
        p,
        &common::tx(ops),
        &mut MemIds::after(p),
        ApplyMode::Replay,
    )
    .unwrap()
    .project
}

fn add(from: Option<&str>, set: &[(&str, ParamValue)]) -> Op {
    StyleAdd {
        id: "$st".into(),
        name: "Mine".into(),
        from: from.map(str::to_string),
        set: set
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect::<BTreeMap<_, _>>(),
        safe_area: None,
        origin: None,
    }
    .into()
}

fn reset(path: &str) -> Op {
    StyleSet {
        style: "st1".into(),
        path: path.into(),
        value: None,
    }
    .into()
}

#[test]
fn style_add_from_preset_replays_frozen() {
    let p = common::project();
    let ops = || vec![add(Some("preset:bold"), &[])];
    let before = replay(&p, ops());
    let after = with_catalogue(retuned(), || replay(&p, ops()));
    assert_eq!(after.styles, before.styles);
    assert_eq!(before.styles["st1"].text.size, 72.0);
}

#[test]
fn default_add_and_reset_replay_frozen() {
    let p = common::project();
    let ops = || {
        vec![
            add(
                None,
                &[
                    ("text.size", ParamValue::Number(80.0)),
                    ("safeZone", ParamValue::Text("tiktok".into())),
                    ("maxLines", ParamValue::Number(3.0)),
                ],
            ),
            reset("text.size"),
            reset("safeZone"),
            reset("maxLines"),
        ]
    };
    let before = replay(&p, ops());
    let after = with_catalogue(retuned(), || replay(&p, ops()));
    assert_eq!(after.styles, before.styles);
    let st1 = &before.styles["st1"];
    assert_eq!(
        (st1.text.size, st1.safe_zone.as_str(), st1.max_lines),
        (64.0, "generic-9x16", 2)
    );
}

/// A reset of one subfield of a stroke or a box keeps the others and takes the frozen value
/// (`frozen_v1::stroke_default`, `box_default`), on replay.
#[test]
fn subfield_reset_replays_frozen() {
    let p = common::project();
    let text = |s: &str| ParamValue::Text(s.into());
    let ops = vec![
        add(
            None,
            &[
                ("stroke.color", text("#ff0000")),
                ("stroke.width", ParamValue::Number(4.0)),
                ("background.color", text("#00ff00")),
                ("background.padding", ParamValue::Number(16.0)),
            ],
        ),
        reset("stroke.color"),
        reset("background.color"),
    ];
    let st1 = replay(&p, ops).styles["st1"].clone();
    let (stroke, bg) = (st1.stroke.unwrap(), st1.background.unwrap());
    assert_eq!(
        (stroke.color, stroke.width),
        (frozen_v1::stroke_default().color, 4.0)
    );
    assert_eq!(
        (bg.color, bg.padding, bg.radius),
        (
            frozen_v1::box_default().color,
            16.0,
            frozen_v1::box_default().radius
        )
    );
    assert_eq!(frozen_v1::stroke_default().color, "#000000");
    assert_eq!(frozen_v1::box_default().color, "#00000000");
}

/// A `style.set animation` on a style with none records the frozen fallback (`none`) as its
/// inverse's value.
#[test]
fn animation_set_inverse_records_the_frozen_fallback() {
    let st1 = CaptionStyle {
        animation: None,
        ..CaptionStyle::default()
    };
    let p = caption_project("st1", Some(st1));
    let set: Op = StyleSet {
        style: "st1".into(),
        path: "animation".into(),
        value: Some(ParamValue::Text("pop".into())),
    }
    .into();
    let a = apply_tx_mode(
        &p,
        &common::tx(vec![set]),
        &mut MemIds::after(&p),
        ApplyMode::Client,
    )
    .unwrap();
    let undo: Op = StyleSet {
        style: "st1".into(),
        path: "animation".into(),
        value: Some(ParamValue::Text("none".into())),
    }
    .into();
    assert_eq!(a.inverse, [undo]);
    assert_eq!(frozen_v1::animation_default(), CaptionAnimation::None);
}

/// A style with no animation renders as one with the frozen fallback stored.
#[test]
fn absent_animation_renders_the_frozen_fallback() {
    let measurer = FakeMeasurer {
        missing: Vec::new(),
    };
    let words = |animation: Option<CaptionAnimation>| {
        let st1 = CaptionStyle {
            animation,
            highlight: Some("#ffd400".into()),
            ..CaptionStyle::default()
        };
        let p = caption_project("st1", Some(st1));
        ["0", "1/20", "21/20", "3"]
            .iter()
            .map(|t| {
                let plan = eval_frame(&p, "tl1", common::r(t), Some(&measurer)).unwrap();
                serde_json::to_value(&plan.layers[0].caption.as_ref().unwrap().words).unwrap()
            })
            .collect::<Vec<Value>>()
    };
    assert_eq!(words(None), words(Some(frozen_v1::animation_default())));
}

/// Every default the `style` registry advertises (`fin schema param --scope style`) is the
/// frozen default style's value at its path, in the registry's wire form.
#[test]
fn registry_defaults_are_the_frozen_values() {
    let base = frozen_v1::default_style();
    let mut n = 0;
    for spec in params::specs().iter().filter(|s| s.scope == Scope::Style) {
        if spec.path == "name" {
            continue;
        }
        let advertised = match &spec.default {
            DefaultValue::None => None,
            DefaultValue::Bool(b) => Some(ParamValue::Bool(*b)),
            DefaultValue::Number(x) => Some(ParamValue::Number(*x)),
            DefaultValue::Vec2(v) => Some(ParamValue::Vec2(*v)),
            DefaultValue::Text(s) => Some(ParamValue::Text(s.to_string())),
        };
        let frozen = params::get_style(&base, &spec.path).unwrap();
        assert_eq!(advertised, frozen, "{}", spec.path);
        n += 1;
    }
    assert!(n > 20, "{n}");
}

/// The `style` registry's advertised defaults as `fin schema param --scope style` shows them
/// (each `ParamSpec` serialised as that command does), written out: the wire form is pinned
/// apart from the helpers both the registry and `get_style` use.
#[test]
fn registry_defaults_wire_form() {
    let got: Vec<(String, Value)> = params::specs()
        .iter()
        .filter(|s| s.scope == Scope::Style)
        .map(|s| {
            let v = json!(s);
            let path = v["path"].as_str().unwrap().to_string();
            // The key is written even for no default (`null`): a client reads it as the reset.
            let default = v
                .get("default")
                .unwrap_or_else(|| panic!("{path}: the wire form names `default`"));
            (path, default.clone())
        })
        .collect();
    let want: Vec<(&str, Value)> = vec![
        ("name", Value::Null),
        ("text.family", json!("Inter")),
        ("text.weight", json!(700.0)),
        ("text.italic", json!(false)),
        ("text.size", json!(64.0)),
        ("text.lineHeight", json!(1.2)),
        ("text.letterSpacing", json!(0.0)),
        ("text.align", json!("center")),
        ("color", json!("#ffffff")),
        ("stroke.color", Value::Null),
        ("stroke.width", Value::Null),
        ("background.color", Value::Null),
        ("background.padding", Value::Null),
        ("background.radius", Value::Null),
        ("highlight", Value::Null),
        ("position.anchor", json!("bottom")),
        ("position.offset", json!(0.0)),
        ("safeZone", json!("generic-9x16")),
        ("maxChars", json!(32.0)),
        ("maxLines", json!(2.0)),
        ("gap", json!("1/2")),
        ("maxDuration", Value::Null),
        ("animation", json!("none")),
    ];
    let want: Vec<(String, Value)> = want.into_iter().map(|(p, v)| (p.into(), v)).collect();
    assert_eq!(got, want);
}

/// A style without a box lays out with the frozen no-box padding: the tiktok zone's width
/// (840 px on 1080) less twice it.
#[test]
fn no_box_padding_is_frozen() {
    let st1 = CaptionStyle {
        safe_zone: "tiktok".into(),
        background: None,
        ..CaptionStyle::default()
    };
    let p = caption_project("st1", Some(st1));
    assert_eq!(
        rendered(&p).2,
        Some(840.0 - 2.0 * frozen_v1::NO_BOX_PADDING)
    );
}

/// A reset of one numeric subfield of a box or stroke keeps the others, on replay; a reset of
/// the last field that differs from the frozen box or stroke removes it.
#[test]
fn numeric_subfield_reset_replays() {
    let p = common::project();
    let n = ParamValue::Number;
    let st1 = |ops: Vec<Op>| {
        let mut all = vec![add(
            None,
            &[
                ("background.padding", n(16.0)),
                ("background.radius", n(12.0)),
                ("stroke.width", n(4.0)),
            ],
        )];
        all.extend(ops);
        replay(&p, all).styles["st1"].clone()
    };
    let st = st1(vec![reset("background.radius")]);
    let bg = st.background.unwrap();
    assert_eq!(
        (bg.padding, bg.radius),
        (16.0, frozen_v1::box_default().radius)
    );
    let st = st1(vec![
        reset("background.padding"),
        reset("background.radius"),
    ]);
    assert_eq!(st.background, None);
    let st = st1(vec![reset("stroke.width")]);
    assert_eq!(st.stroke, None);
    let st = replay(
        &p,
        vec![
            add(
                None,
                &[
                    ("stroke.width", n(4.0)),
                    ("stroke.color", ParamValue::Text("#ff0000".into())),
                ],
            ),
            reset("stroke.width"),
        ],
    )
    .styles["st1"]
        .clone();
    let s = st.stroke.unwrap();
    assert_eq!(
        (s.color.as_str(), s.width),
        ("#ff0000", frozen_v1::stroke_default().width)
    );
}

/// The frozen tables as JSON: presets, the default style and the stroke and box a reset of one
/// of their subfields reads, by their serde form; zones field by field.
fn frozen_json() -> Value {
    let zones: Vec<Value> = frozen_v1::zones()
        .iter()
        .map(|z| {
            json!({
                "name": z.name, "width": z.width, "height": z.height, "top": z.top,
                "bottom": z.bottom, "left": z.left, "right": z.right, "source": z.source,
                "checked": z.checked,
            })
        })
        .collect();
    json!({
        "presets": frozen_v1::presets(),
        "zones": zones,
        "default": frozen_v1::default_style(),
        "stroke": frozen_v1::stroke_default(),
        "box": frozen_v1::box_default(),
        "animation": frozen_v1::animation_default(),
        "noBoxPadding": frozen_v1::NO_BOX_PADDING,
    })
}

fn blake3_hex(v: &Value) -> String {
    blake3::hash(&serde_json::to_vec(v).unwrap())
        .to_hex()
        .to_string()
}

#[test]
fn frozen_tables_hash() {
    let v = frozen_json();
    assert_eq!(blake3_hex(&v), FROZEN_V1_HASH, "{v:#}");
    // The model's default is the frozen one; the catalogue is free to differ (by hash alone).
    assert_eq!(frozen_v1::default_style(), CaptionStyle::default());
    assert_eq!(frozen_v1::stroke_default(), Stroke::default());
    assert_eq!(frozen_v1::box_default(), CaptionBox::default());
    assert_eq!(frozen_v1::animation_default(), CaptionAnimation::default());
    assert_eq!(frozen_v1::box_default().padding, frozen_v1::NO_BOX_PADDING);
}

/// A catalogue-only retune is what the frozen tables allow: it moves neither them nor what a
/// stored name renders or replays to (`preset_reference_resolves_frozen`,
/// `zone_name_resolves_frozen`, `style_add_from_preset_replays_frozen`,
/// `default_add_and_reset_replay_frozen`).
#[test]
fn catalogue_retune_leaves_the_frozen_tables() {
    with_catalogue(retuned(), || {
        assert_ne!(presets(), frozen_v1::presets());
        assert_ne!(safe_zones(), frozen_v1::zones());
        assert_ne!(default_style(), frozen_v1::default_style());
        assert_eq!(blake3_hex(&frozen_json()), FROZEN_V1_HASH);
        assert_eq!(CaptionStyle::default(), frozen_v1::default_style());
    });
}

/// The catalogue with `preset:bold`'s splitting rule changed by `f`.
fn bold_split(f: impl FnOnce(&mut CaptionStyle)) -> Catalogue {
    let mut presets = presets().to_vec();
    f(presets.iter_mut().find(|s| s.id == "preset:bold").unwrap());
    Catalogue {
        presets,
        zones: safe_zones().to_vec(),
        default: default_style(),
    }
}

/// Import is a builder (Task 4): it copies the catalogue's preset into a project style and
/// splits by that copy's `maxChars`, `maxLines` and `gap`, so what it splits by is what the
/// captions render with, under any catalogue.
#[test]
fn caption_import_splits_by_the_copy_it_makes() {
    // Bold (24 chars, 2 lines, gap 1/2 s): one block. A 1/5 s pause before `cc`.
    let words: Vec<Word> = [
        ("aa", "0", "1/2"),
        ("bb", "1/2", "1"),
        ("cc", "6/5", "3/2"),
        ("dd", "3/2", "2"),
    ]
    .iter()
    .map(|(t, s, e)| Word {
        text: (*t).into(),
        start: common::r(s),
        end: common::r(e),
    })
    .collect();
    let p = caption_project("preset:bold", None);
    let import = || caption_import(&p, "t1", common::secs(10), &words, "preset:bold").unwrap();
    // The copy, then one block.
    assert_eq!(import().ops.len(), 2);
    let cases: [(&str, Catalogue, usize); 4] = [
        ("gap", bold_split(|s| s.gap = common::r("1/5")), 2),
        ("maxChars", bold_split(|s| s.max_chars = 2), 2),
        (
            "maxLines",
            bold_split(|s| (s.max_chars, s.max_lines) = (5, 1)),
            2,
        ),
        (
            "fits",
            bold_split(|s| (s.max_chars, s.max_lines) = (5, 2)),
            1,
        ),
    ];
    for (what, catalogue, n) in cases {
        let (ops, after, want) = with_catalogue(catalogue, || {
            let ops = import().ops;
            let after = replay(&p, ops.clone());
            let want = fin_core::captions::presets::preset("preset:bold")
                .unwrap()
                .clone();
            (ops, after, want)
        });
        assert_eq!(ops.len(), n + 1, "{what}");
        // The imported captions render the copy: the catalogue's values at import time, also
        // after the catalogue is back to the built-in one.
        let items = &after.timelines[0].tracks[0].items;
        assert_eq!(items.len(), n + 1, "{what}");
        for it in &items[1..] {
            let ItemBody::Caption { block } = &it.body else {
                unreachable!()
            };
            let s = resolve_style(&after, block).unwrap();
            assert_eq!(
                (s.max_chars, s.max_lines, s.gap),
                (want.max_chars, want.max_lines, want.gap),
                "{what}"
            );
        }
    }
}

/// Task 4: a copy made by a builder holds every value it renders with, so replaying its
/// `style.add` and rendering the caption that names it are the same under a changed
/// catalogue (its preset and its zone retuned).
#[test]
fn pinned_copy_replays_under_a_changed_catalogue() {
    let p = caption_project("preset:bold", None);
    let add: Op = fin_core::compose::copy_of("preset:bold")
        .unwrap()
        .add("$st", "Bold", BTreeMap::new())
        .into();
    let restyle: Op = fin_core::CaptionSetStyle {
        item: "cap1".into(),
        style: "$st".into(),
        overrides: None,
    }
    .into();
    let ops = vec![add, restyle];
    let before = replay(&p, ops.clone());
    let after = with_catalogue(retuned(), || replay(&p, ops.clone()));
    assert_eq!(after, before);
    let drawn = rendered(&before);
    assert_eq!(with_catalogue(retuned(), || rendered(&after)), drawn);
    // It draws as the frozen preset did: the copy has the same values and the zone's area
    // gives the named zone's box.
    let frozen = rendered(&caption_project("preset:bold", None));
    assert_eq!((drawn.1, drawn.2), (frozen.1, frozen.2));
}

/// Every animation kind on `preset:bold` (its highlight colours karaoke) at five item-local
/// times: the words' plans.
fn animation_golden() -> Value {
    let measurer = FakeMeasurer {
        missing: Vec::new(),
    };
    let mut out = serde_json::Map::new();
    for kind in ["none", "pop", "karaoke", "fade", "slideUp"] {
        let mut p = caption_project("preset:bold", None);
        let ItemBody::Caption { block } = &mut p.timelines[0].tracks[0].items[0].body else {
            unreachable!()
        };
        block
            .overrides
            .insert("animation".into(), ParamValue::Text(kind.into()));
        let mut at = Vec::new();
        for t in ["0", "1/20", "3/40", "21/20", "3"] {
            let plan = eval_frame(&p, "tl1", common::r(t), Some(&measurer)).unwrap();
            let words = &plan.layers[0].caption.as_ref().unwrap().words;
            at.push(json!({ "t": t, "words": words }));
        }
        out.insert(kind.into(), Value::Array(at));
    }
    Value::Object(out)
}

#[test]
fn animation_kinds_golden() {
    let v = animation_golden();
    assert_eq!(blake3_hex(&v), ANIMATION_HASH, "{v:#}");
}

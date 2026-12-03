//! #316 (arch D48): builders copy a built-in preset or zone into the project
//! (`compose::style_apply`). `apply_preset` names a project style holding the catalogue's
//! values, reusing one whose `origin` is the preset and whose values still equal it;
//! `copy_of` is the copy half alone (`fin style add`); a pack style keeps its own area;
//! `apply_zone` sets the v1 name, then the area. No builder emits a `preset:` reference.

use crate::common;

use std::collections::BTreeMap;

use common::*;
use fin_core::captions::presets::{
    Catalogue, default_style, preset, presets, safe_zone, safe_zones, with_catalogue,
};
use fin_core::compose::{self, StyleCopy, apply_preset, apply_zone, copy_of, copy_of_style};
use fin_core::params::{Scope, specs};
use fin_core::{
    CaptionStyle, ItemBody, Op, ParamValue, Project, SafeArea, StyleSet, StyleSetSafeArea, Track,
    TrackKind, Word,
};
use serde_json::Value;

/// A project with caption track `t3`.
fn captioned() -> Project {
    let mut p = project();
    p.timelines[0]
        .tracks
        .push(Track::new("t3", TrackKind::Caption, "C1"));
    p
}

fn words() -> Vec<Word> {
    [("Hi", "0", "1/2"), ("there", "1/2", "1"), ("Bye", "3", "4")]
        .iter()
        .map(|(t, s, e)| Word {
            text: (*t).into(),
            start: r(s),
            end: r(e),
        })
        .collect()
}

fn tiktok() -> SafeArea {
    safe_zone("tiktok").unwrap().area()
}

/// The style `add` makes, applied to `p`, and the id it got.
fn added(p: &Project, op: Op) -> (Project, String) {
    let a = apply(p, vec![op]);
    let id = a.bindings.values().next().unwrap().clone();
    (a.project, id)
}

#[test]
fn apply_preset_adds_one_style_then_reuses_it() {
    let p = captioned();
    let first = apply_preset(&p, "preset:bold", "$style").unwrap();
    assert_eq!(first.style, "$style");
    let Some(Op::StyleAdd(add)) = first.op.clone() else {
        panic!("{first:?}");
    };
    assert_eq!(add.id, "$style");
    assert_eq!(add.name, "Bold");
    assert_eq!(add.from, None);
    assert_eq!(add.origin.as_deref(), Some("preset:bold"));
    assert_eq!(add.safe_area, Some(tiktok()));
    // Every style path but the name is in `set`.
    let paths: Vec<&str> = specs()
        .iter()
        .filter(|s| s.scope == Scope::Style && s.path != "name")
        .map(|s| s.path.as_ref())
        .collect();
    for path in &paths {
        let optional = matches!(
            *path,
            "background.color" | "background.padding" | "background.radius"
        );
        assert!(optional || add.set.contains_key(*path), "{path}");
    }
    let (q, id) = added(&p, first.op.unwrap());
    // The copy is the catalogue's preset, with its own id, the area and the origin.
    let s = &q.styles[&id];
    let want = CaptionStyle {
        id: id.clone(),
        safe_area: Some(tiktok()),
        origin: Some("preset:bold".into()),
        ..preset("preset:bold").unwrap().clone()
    };
    assert_eq!(*s, want);
    // Applied again: the same style, no op.
    let again = apply_preset(&q, "preset:bold", "$style").unwrap();
    assert_eq!((again.style.as_str(), again.op), (id.as_str(), None));
    // A project style is returned as it is; an unknown preset is NOT_FOUND.
    let own = apply_preset(&q, &id, "$style").unwrap();
    assert_eq!((own.style.as_str(), own.op), (id.as_str(), None));
    assert_eq!(
        apply_preset(&q, "preset:nope", "$style").unwrap_err().code,
        "NOT_FOUND"
    );
}

#[test]
fn apply_preset_after_an_edit_adds_a_second() {
    let p = captioned();
    let (q, id) = added(
        &p,
        apply_preset(&p, "preset:bold", "$s").unwrap().op.unwrap(),
    );
    let edits: [Op; 3] = [
        StyleSet {
            style: id.clone(),
            path: "text.size".into(),
            value: Some(ParamValue::Number(20.0)),
        }
        .into(),
        StyleSetSafeArea {
            style: id.clone(),
            area: None,
        }
        .into(),
        StyleSet {
            style: id.clone(),
            path: "name".into(),
            value: Some(ParamValue::Text("Renamed".into())),
        }
        .into(),
    ];
    for (n, edit) in edits.into_iter().enumerate() {
        let edited = apply(&q, vec![edit]).project;
        let again = apply_preset(&edited, "preset:bold", "$s").unwrap();
        // A rename keeps the values: the style is reused. Any value change adds a copy.
        if n == 2 {
            assert_eq!(again.style, id);
        } else {
            assert_eq!(again.style, "$s", "edit {n}");
            let (r, second) = added(&edited, again.op.unwrap());
            assert_eq!(r.styles.len(), 2);
            assert_eq!(apply_preset(&r, "preset:bold", "$s").unwrap().style, second);
        }
    }
    // After a catalogue retune the old copy no longer equals it: a second copy, retuned.
    let mut presets = presets().to_vec();
    presets
        .iter_mut()
        .find(|s| s.id == "preset:bold")
        .unwrap()
        .text
        .size = 10.0;
    let catalogue = Catalogue {
        presets,
        zones: safe_zones().to_vec(),
        default: default_style(),
    };
    let again = with_catalogue(catalogue, || apply_preset(&q, "preset:bold", "$s").unwrap());
    let (r, second) = added(&q, again.op.unwrap());
    assert_eq!(r.styles[&second].text.size, 10.0);
    assert_eq!(r.styles[&id].text.size, 72.0);
}

#[test]
fn style_add_from_a_preset_always_adds_with_the_given_name_and_sets() {
    let p = captioned();
    let copy = copy_of("preset:bold").unwrap();
    let mut set = BTreeMap::new();
    set.insert("text.size".to_string(), ParamValue::Number(30.0));
    let (q, a) = added(&p, copy.clone().add("$a", "Mine", set.clone()).into());
    // Again with the same name: another style, never a reuse.
    let (r, b) = added(&q, copy.add("$b", "Mine", set).into());
    assert_ne!(a, b);
    for id in [&a, &b] {
        let s = &r.styles[id];
        assert_eq!((s.name.as_str(), s.text.size), ("Mine", 30.0));
        assert_eq!(
            (s.origin.as_deref(), s.safe_area.as_ref()),
            (Some("preset:bold"), Some(&tiktok()))
        );
    }
    // `set` holding `safeZone` takes that zone's catalogue area in place of the preset's.
    let mut set = BTreeMap::new();
    set.insert("safeZone".to_string(), ParamValue::Text("reels".into()));
    let (s, c) = added(
        &p,
        copy_of("preset:bold").unwrap().add("$c", "R", set).into(),
    );
    let st = &s.styles[&c];
    assert_eq!(
        (st.safe_zone.as_str(), st.safe_area.as_ref()),
        ("reels", Some(&safe_zone("reels").unwrap().area()))
    );
    assert_eq!(copy_of("preset:nope").unwrap_err().code, "NOT_FOUND");
    assert_eq!(copy_of("st1").unwrap_err().code, "NOT_FOUND");
}

#[test]
fn pack_style_with_its_own_area_keeps_it() {
    let own = SafeArea {
        zone: None,
        width: 1000,
        height: 1000,
        top: 1,
        bottom: 2,
        left: 3,
        right: 4,
    };
    let pack = CaptionStyle {
        name: "Loud".into(),
        safe_area: Some(own.clone()),
        safe_zone: "reels".into(),
        ..default_style()
    };
    let copy: StyleCopy = copy_of_style(&pack, "@acme/pack:loud").unwrap();
    assert_eq!(copy.safe_area, Some(own));
    assert_eq!(copy.origin, "@acme/pack:loud");
    assert_eq!(copy.set["safeZone"], ParamValue::Text("reels".into()));
    // Without one, its zone name is looked up in the catalogue.
    let named = CaptionStyle {
        safe_area: None,
        ..pack.clone()
    };
    assert_eq!(
        copy_of_style(&named, "@acme/pack:loud").unwrap().safe_area,
        Some(safe_zone("reels").unwrap().area())
    );
    // A pack style's own origin is not carried: the copy's origin is the pack reference.
    let (q, id) = added(
        &captioned(),
        copy_of_style(&pack, "@acme/pack:loud")
            .unwrap()
            .add("$p", "P", BTreeMap::new())
            .into(),
    );
    assert_eq!(q.styles[&id].origin.as_deref(), Some("@acme/pack:loud"));
}

#[test]
fn caption_import_with_a_preset_names_a_project_style() {
    let p = captioned();
    let c = compose::caption_import(&p, "t3", secs(10), &words(), "preset:bold").unwrap();
    let names: Vec<&str> = c.ops.iter().map(Op::name).collect();
    assert_eq!(names, ["style.add", "item.insert", "item.insert"]);
    assert_eq!(c.echo["style"], "$copy");
    let a = apply(&p, c.ops);
    let id = &a.bindings["$copy"];
    let styles: Vec<&str> = a.project.timelines[0].tracks[2]
        .items
        .iter()
        .map(|i| match &i.body {
            ItemBody::Caption { block } => block.style.as_str(),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(styles, [id.as_str(), id.as_str()]);
    // A second import reuses the copy.
    let c = compose::caption_import(&a.project, "t3", secs(20), &words(), "preset:bold").unwrap();
    let names: Vec<&str> = c.ops.iter().map(Op::name).collect();
    assert_eq!(names, ["item.insert", "item.insert"]);
    assert_eq!(c.echo["style"], id.as_str());
    // No words: no ops at all, not even the copy.
    let c = compose::caption_import(&p, "t3", secs(0), &[], "preset:bold").unwrap();
    assert!(c.ops.is_empty());
}

/// Every string of `v` but an `origin`'s.
fn strings<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    match v {
        Value::String(s) => out.push(s),
        Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        Value::Object(m) => m
            .iter()
            .filter(|(k, _)| k.as_str() != "origin")
            .for_each(|(_, x)| strings(x, out)),
        _ => {}
    }
}

#[test]
fn no_builder_emits_a_preset_reference() {
    let p = captioned();
    let mut ops: Vec<Op> = Vec::new();
    for s in presets() {
        ops.extend(
            compose::caption_import(&p, "t3", secs(0), &words(), &s.id)
                .unwrap()
                .ops,
        );
        ops.extend(apply_preset(&p, &s.id, "$s").unwrap().op);
        ops.push(
            copy_of(&s.id)
                .unwrap()
                .add("$s", "N", BTreeMap::new())
                .into(),
        );
    }
    for z in safe_zones() {
        ops.extend(apply_zone("st1", z.name).unwrap());
    }
    for op in &ops {
        let v = serde_json::to_value(op).unwrap();
        let mut all = Vec::new();
        strings(&v, &mut all);
        assert!(!all.iter().any(|s| s.starts_with("preset:")), "{op:?}");
    }
}

#[test]
fn apply_zone_sets_the_name_then_the_area() {
    let ops = apply_zone("st1", "tiktok").unwrap();
    assert_eq!(
        ops,
        vec![
            StyleSet {
                style: "st1".into(),
                path: "safeZone".into(),
                value: Some(ParamValue::Text("tiktok".into())),
            }
            .into(),
            StyleSetSafeArea {
                style: "st1".into(),
                area: Some(tiktok()),
            }
            .into(),
        ]
    );
    // Applied to a style with another area: the zone's area, and both undo.
    let (q, id) = added(
        &captioned(),
        copy_of("preset:clean")
            .unwrap()
            .add("$s", "C", BTreeMap::new())
            .into(),
    );
    let a = golden_apply(&q, apply_zone(&id, "tiktok").unwrap());
    let s = &a.project.styles[&id];
    assert_eq!(
        (s.safe_zone.as_str(), s.safe_area.as_ref()),
        ("tiktok", Some(&tiktok()))
    );
    assert_eq!(apply_zone("st1", "myspace").unwrap_err().code, "NOT_FOUND");
    // A zone only a later catalogue has: the area alone, the v1 name left as it is.
    let mut zones = safe_zones().to_vec();
    let mut snap = *safe_zone("shorts").unwrap();
    snap.name = "snap";
    zones.push(snap);
    let catalogue = Catalogue {
        presets: presets().to_vec(),
        zones,
        default: default_style(),
    };
    let ops = with_catalogue(catalogue, || apply_zone("st1", "snap").unwrap());
    assert_eq!(ops.len(), 1);
    let Op::StyleSetSafeArea(set) = &ops[0] else {
        panic!("{ops:?}");
    };
    assert_eq!(set.area.as_ref().unwrap().zone.as_deref(), Some("snap"));
}

//! Caption styles (plan 4C Task 18, Decision 28): `style.add|set|remove`. Presets are read
//! only; a project style is `st<n>`; a style a caption uses cannot go (`STYLE_IN_USE`). A
//! style's copied safe area and origin (#316, arch D48): `style.add {safeArea, origin}` and
//! `style.setSafeArea`, and how they meet `safeZone`.

use crate::common;

use std::collections::BTreeMap;

use common::ids_json::ids_cover_every_id_in_json;
use common::stale::{conflict_reason, rebase_over};
use common::*;
use fin_core::captions::presets::preset;
use fin_core::rebase::{Touch, footprint, split_diff};
use fin_core::{
    Anchor, ApplyMode, CaptionBlock, CaptionStyle, ChangeKind, CoreError, EntityKind, InsertMode,
    ItemBody, ItemInsert, MemIds, Op, ParamValue, Project, Resolution, SafeArea, StyleAdd,
    StyleRemove, StyleSet, StyleSetSafeArea, Track, TrackKind, Word, apply_tx_mode,
};

fn num(x: f64) -> ParamValue {
    ParamValue::Number(x)
}

fn text(s: &str) -> ParamValue {
    ParamValue::Text(s.into())
}

fn add(id: &str, name: &str, from: Option<&str>, set: &[(&str, ParamValue)]) -> Op {
    StyleAdd {
        id: id.into(),
        name: name.into(),
        from: from.map(str::to_string),
        set: set
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect(),
        safe_area: None,
        origin: None,
    }
    .into()
}

fn set(style: &str, path: &str, value: Option<ParamValue>) -> Op {
    StyleSet {
        style: style.into(),
        path: path.into(),
        value,
    }
    .into()
}

fn remove(style: &str) -> Op {
    StyleRemove {
        style: style.into(),
    }
    .into()
}

fn code<T: std::fmt::Debug>(r: Result<T, CoreError>) -> String {
    r.unwrap_err().code
}

fn replay(p: &Project, ops: Vec<Op>) -> Result<fin_core::Applied, CoreError> {
    apply_tx_mode(p, &tx(ops), &mut MemIds::after(p), ApplyMode::Replay)
}

fn fp(op: &Op, a: &fin_core::Applied) -> fin_core::rebase::Footprint {
    footprint(
        op,
        &split_diff(std::slice::from_ref(op), &a.diff).unwrap()[0],
    )
}

/// A project with caption track `t3` and project style `st1` ("Big", 80 px).
fn styled() -> Project {
    let mut p = project();
    p.timelines[0]
        .tracks
        .push(Track::new("t3", TrackKind::Caption, "C1"));
    apply(
        &p,
        vec![add("$st", "Big", None, &[("text.size", num(80.0))])],
    )
    .project
}

fn caption_insert(style: &str) -> Op {
    ItemInsert {
        id: "$cap".into(),
        track: "t3".into(),
        at: secs(0),
        duration: secs(2),
        mode: InsertMode::Overwrite,
        body: ItemBody::Caption {
            block: CaptionBlock {
                words: vec![Word {
                    text: "hi".into(),
                    start: secs(0),
                    end: secs(1),
                }],
                style: style.into(),
                overrides: BTreeMap::new(),
                source: None,
            },
        },
    }
    .into()
}

#[test]
fn style_add_golden() {
    let p = project();
    let op = add(
        "$st",
        "Loud",
        None,
        &[
            ("text.size", num(80.0)),
            ("color", text("#ff0000")),
            ("stroke.width", num(4.0)),
        ],
    );
    let a = golden_apply(&p, vec![op.clone()]);
    assert_eq!(a.bindings["$st"], "st1");
    let s = &a.project.styles["st1"];
    assert_eq!((s.id.as_str(), s.name.as_str()), ("st1", "Loud"));
    assert_eq!((s.text.size, s.color.as_str()), (80.0, "#ff0000"));
    assert_eq!(s.stroke.as_ref().unwrap().width, 4.0);
    assert_eq!(s.text.family, CaptionStyle::default().text.family);
    let c = &a.diff.changes[0];
    assert_eq!(
        (c.kind, c.id.as_str(), c.change),
        (EntityKind::Style, "st1", ChangeKind::Added)
    );
    assert_eq!(a.inverse, vec![remove("st1")]);
    assert!(fp(&op, &a).creates.contains(&"$st".to_string()));
    ids_cover_every_id_in_json(&op);
    // From a preset: its every field, under the new id and name.
    let a = apply(&p, vec![add("$st", "Mine", Some("preset:bold"), &[])]);
    let want = CaptionStyle {
        id: "st1".into(),
        name: "Mine".into(),
        ..preset("preset:bold").unwrap().clone()
    };
    assert_eq!(a.project.styles["st1"], want);
    // From a project style (used, so a stale record removing it conflicts).
    let p = styled();
    let op = add(
        "$st",
        "Copy",
        Some("st1"),
        &[("position.anchor", text("top"))],
    );
    let a = apply(&p, vec![op.clone()]);
    let s = &a.project.styles["st2"];
    assert_eq!((s.text.size, s.position.anchor), (80.0, Anchor::Top));
    assert!(fp(&op, &a).uses.contains(&"st1".to_string()));
    ids_cover_every_id_in_json(&op);
    // `from` must exist; a literal id is internal; a set path must be a style path.
    assert_eq!(
        code(try_apply(&p, vec![add("$s", "X", Some("st9"), &[])])),
        "NOT_FOUND"
    );
    assert_eq!(
        code(try_apply(
            &p,
            vec![add("$s", "X", Some("preset:nope"), &[])]
        )),
        "NOT_FOUND"
    );
    assert_eq!(
        code(try_apply(&p, vec![add("st5", "X", None, &[])])),
        "INVALID_OP"
    );
    assert_eq!(
        code(try_apply(
            &p,
            vec![add("$s", "X", None, &[("opacity", num(1.0))])]
        )),
        "PARAM_UNKNOWN"
    );
    assert_eq!(
        code(try_apply(
            &p,
            vec![add("$s", "X", None, &[("text.size", text("big"))])]
        )),
        "PARAM_TYPE"
    );
    assert_eq!(
        code(try_apply(&p, vec![add("$s", "", None, &[])])),
        "INVALID_RANGE"
    );
}

#[test]
fn style_set_golden() {
    let p = styled();
    let op = set("st1", "text.family", Some(text("Noto Sans")));
    let a = golden_apply(&p, vec![op.clone()]);
    assert_eq!(a.project.styles["st1"].text.family, "Noto Sans");
    assert_eq!(
        a.inverse,
        vec![set("st1", "text.family", Some(text("Inter")))]
    );
    let c = &a.diff.changes[0];
    assert_eq!(
        (c.kind, c.id.as_str(), c.path.as_deref()),
        (EntityKind::Style, "st1", Some("text.family"))
    );
    assert_eq!(
        fp(&op, &a).touches,
        [("st1".to_string(), Touch::Param("text.family".into()))]
    );
    ids_cover_every_id_in_json(&op);
    // An optional part appears with its first field and goes when back at its default.
    let a = golden_apply(&p, vec![set("st1", "stroke.width", Some(num(4.0)))]);
    assert!(a.project.styles["st1"].stroke.is_some());
    assert_eq!(a.inverse, vec![set("st1", "stroke.width", None)]);
    let a = golden_apply(&p, vec![set("st1", "highlight", Some(text("#ffd400")))]);
    assert_eq!(
        a.project.styles["st1"].highlight.as_deref(),
        Some("#ffd400")
    );
    // A reset takes the default; its inverse sets the old value.
    let a = golden_apply(&p, vec![set("st1", "text.size", None)]);
    assert_eq!(a.project.styles["st1"].text.size, 64.0);
    assert_eq!(a.inverse, vec![set("st1", "text.size", Some(num(80.0)))]);
    // Weights are whole; times canonical; enums named.
    let a = golden_apply(&p, vec![set("st1", "gap", Some(text("3/4")))]);
    assert_eq!(a.project.styles["st1"].gap, r("3/4"));
    assert_eq!(
        code(try_apply(
            &p,
            vec![set("st1", "text.weight", Some(num(450.5)))]
        )),
        "PARAM_TYPE"
    );
    assert_eq!(
        code(try_apply(
            &p,
            vec![set("st1", "safeZone", Some(text("myspace")))]
        )),
        "PARAM_TYPE"
    );
    // Presets are read only; unknown styles NOT_FOUND; range is policy, shape structural.
    assert_eq!(
        code(try_apply(
            &p,
            vec![set("preset:bold", "color", Some(text("#000000")))]
        )),
        "INVALID_OP"
    );
    assert_eq!(
        code(try_apply(&p, vec![set("st9", "color", None)])),
        "NOT_FOUND"
    );
    assert_eq!(
        code(try_apply(&p, vec![set("st1", "text.size", Some(num(0.0)))])),
        "INVALID_RANGE"
    );
    assert!(replay(&p, vec![set("st1", "text.size", Some(num(0.0)))]).is_ok());
    assert_eq!(
        code(replay(&p, vec![set("st1", "text.size", Some(text("x")))])),
        "PARAM_TYPE"
    );
    // -0.0 is stored as 0.0.
    let a = apply(&p, vec![set("st1", "text.letterSpacing", Some(num(-0.0)))]);
    assert_eq!(a.project.styles["st1"].text.letter_spacing.to_bits(), 0);
}

#[test]
fn style_remove_golden() {
    // A style with every optional part set comes back exactly.
    let p = styled();
    let p = apply(
        &p,
        vec![
            set("st1", "stroke.color", Some(text("#ff0000"))),
            set("st1", "background.padding", Some(num(12.0))),
            set("st1", "highlight", Some(text("#00ff00"))),
            set("st1", "maxDuration", Some(text("3"))),
            set("st1", "text.italic", Some(ParamValue::Bool(true))),
        ],
    )
    .project;
    let op = remove("st1");
    let a = golden_apply(&p, vec![op.clone()]);
    assert!(a.project.styles.is_empty());
    let Op::StyleAdd(back) = &a.inverse[0] else {
        panic!("{:?}", a.inverse);
    };
    assert_eq!(
        (back.id.as_str(), back.name.as_str(), back.from.as_deref()),
        ("st1", "Big", None)
    );
    ids_cover_every_id_in_json(&a.inverse[0]);
    let f = fp(&op, &a);
    assert!(f.removes.contains(&"st1".to_string()));
    assert_eq!(code(try_apply(&p, vec![remove("st9")])), "NOT_FOUND");
    assert_eq!(
        code(try_apply(&p, vec![remove("preset:bold")])),
        "INVALID_OP"
    );
}

#[test]
fn style_remove_in_use_refused() {
    let p = styled();
    let p = apply(&p, vec![caption_insert("st1")]).project;
    let e = try_apply(&p, vec![remove("st1")]).unwrap_err();
    assert_eq!(e.code, "STYLE_IN_USE");
    assert_eq!(e.details["items"], serde_json::json!(["cap1"]));
    assert!(e.fix.is_some());
    // Structural: replay refuses it too (nothing may name a missing style).
    assert_eq!(code(replay(&p, vec![remove("st1")])), "STYLE_IN_USE");
    // A caption naming a missing style is NOT_FOUND, in every mode.
    let q = styled();
    assert_eq!(
        code(try_apply(&q, vec![caption_insert("st9")])),
        "NOT_FOUND"
    );
    assert_eq!(
        code(replay(&q, vec![caption_insert("preset:nope")])),
        "NOT_FOUND"
    );
    // A style made earlier in the transaction can be used by its placeholder.
    let a = apply(&q, vec![add("$s", "New", None, &[]), caption_insert("$s")]);
    let item = &a.project.timelines[0].tracks[2].items[0];
    let ItemBody::Caption { block } = &item.body else {
        panic!()
    };
    assert_eq!(block.style, "st2");
}

#[test]
fn style_edits_conflict_and_merge() {
    let p = styled();
    // Two sets of one path: SAME_PARAM.
    let e = rebase_over(
        &p,
        vec![set("st1", "color", Some(text("#ff0000")))],
        vec![set("st1", "color", Some(text("#00ff00")))],
    )
    .unwrap_err();
    assert_eq!(conflict_reason(&e), "SAME_PARAM");
    // Different paths merge.
    let ok = rebase_over(
        &p,
        vec![set("st1", "color", Some(text("#ff0000")))],
        vec![set("st1", "text.size", Some(num(90.0)))],
    );
    assert!(ok.is_ok(), "{ok:?}");
    // A set of a style removed meanwhile: REMOVED.
    let e = rebase_over(&p, vec![remove("st1")], vec![set("st1", "color", None)]).unwrap_err();
    assert_eq!(conflict_reason(&e), "REMOVED");
    // A caption inserted with a style removed meanwhile: REMOVED.
    let e = rebase_over(&p, vec![remove("st1")], vec![caption_insert("st1")]).unwrap_err();
    assert_eq!(conflict_reason(&e), "REMOVED");
}

/// An area at 1080×1920 with insets `top`, `right`, `bottom`, `left`.
fn area(top: u32, right: u32, bottom: u32, left: u32) -> SafeArea {
    SafeArea {
        zone: None,
        width: 1080,
        height: 1920,
        top,
        bottom,
        left,
        right,
    }
}

fn set_area(style: &str, area: Option<SafeArea>) -> Op {
    StyleSetSafeArea {
        style: style.into(),
        area,
    }
    .into()
}

fn add_pinned(name: &str, area: Option<SafeArea>, origin: Option<&str>) -> Op {
    StyleAdd {
        id: "$st".into(),
        name: name.into(),
        from: None,
        set: BTreeMap::new(),
        safe_area: area,
        origin: origin.map(str::to_string),
    }
    .into()
}

/// [`styled`] with `st1`'s area set to `area(10, 20, 30, 40)`.
fn with_area() -> Project {
    apply(&styled(), vec![set_area("st1", Some(area(10, 20, 30, 40)))]).project
}

/// Areas that break the structural bounds, each with the path the refusal names.
fn bad_areas() -> Vec<(SafeArea, &'static str)> {
    let a = area(0, 0, 0, 0);
    vec![
        (area(0, 540, 0, 540), "safeArea.left"),
        (area(960, 0, 960, 0), "safeArea.top"),
        (
            SafeArea {
                width: 0,
                ..a.clone()
            },
            "safeArea.width",
        ),
        (
            SafeArea {
                height: 0,
                ..a.clone()
            },
            "safeArea.height",
        ),
        (
            SafeArea {
                width: 16_385,
                ..a.clone()
            },
            "safeArea.width",
        ),
        (
            SafeArea {
                width: 20_000,
                left: 16_385,
                ..a.clone()
            },
            "safeArea.width",
        ),
        (
            SafeArea {
                zone: Some("z".repeat(65)),
                ..a
            },
            "safeArea.zone",
        ),
    ]
}

#[test]
fn style_add_with_area_and_origin() {
    let p = project();
    let op = add_pinned("Bold", Some(area(1, 2, 3, 4)), Some("preset:bold"));
    let a = golden_apply(&p, vec![op.clone()]);
    let s = &a.project.styles["st1"];
    assert_eq!(s.safe_area, Some(area(1, 2, 3, 4)));
    assert_eq!(s.origin.as_deref(), Some("preset:bold"));
    assert_eq!(s.safe_zone, CaptionStyle::default().safe_zone);
    assert_eq!(a.inverse, vec![remove("st1")]);
    ids_cover_every_id_in_json(&op);
    // Kept when the style is edited, and by a copy of it.
    let b = apply(
        &a.project,
        vec![
            set("st1", "text.size", Some(num(50.0))),
            add("$c", "Copy", Some("st1"), &[]),
        ],
    );
    for id in ["st1", "st2"] {
        let s = &b.project.styles[id];
        assert_eq!(
            (s.origin.as_deref(), s.safe_area.as_ref()),
            (Some("preset:bold"), Some(&area(1, 2, 3, 4)))
        );
    }
    // A removal's undo brings both back.
    let c = golden_apply(&a.project, vec![remove("st1")]);
    assert_eq!(undo(&c).styles["st1"], a.project.styles["st1"]);
    // The area lands after `set`: a `safeZone` in `set` does not clear it.
    let op: Op = StyleAdd {
        set: [("safeZone".to_string(), text("tiktok"))].into(),
        ..match add_pinned("Z", Some(area(1, 2, 3, 4)), None) {
            Op::StyleAdd(x) => x,
            _ => unreachable!(),
        }
    }
    .into();
    let s = &apply(&p, vec![op]).project.styles["st1"];
    assert_eq!(
        (s.safe_zone.as_str(), s.safe_area.as_ref()),
        ("tiktok", Some(&area(1, 2, 3, 4)))
    );
    // Bounds are structural: refused in replay too. The origin is 1 to 170 bytes, the longest
    // pack reference `@<publisher ≤ 39>/<pack ≤ 64>:<name ≤ 64>` (#316 review).
    for (bad, path) in bad_areas() {
        for r in [
            try_apply(&p, vec![add_pinned("X", Some(bad.clone()), None)]),
            replay(&p, vec![add_pinned("X", Some(bad.clone()), None)]),
        ] {
            let e = r.unwrap_err();
            assert_eq!(
                (e.code.as_str(), &e.details["path"]),
                ("INVALID_RANGE", &serde_json::json!(path))
            );
        }
    }
    assert_eq!(fin_core::MAX_STYLE_ORIGIN_BYTES, 170);
    for origin in ["", &"o".repeat(171)] {
        let e = replay(&p, vec![add_pinned("X", None, Some(origin))]).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["path"]),
            ("INVALID_RANGE", &serde_json::json!("origin"))
        );
    }
    let pack = format!("@a{}/{}:{}", "b".repeat(38), "c".repeat(64), "d".repeat(64));
    assert_eq!(pack.len(), 170);
    let a = apply(&p, vec![add_pinned("X", None, Some(&pack))]);
    assert_eq!(
        a.project.styles["st1"].origin.as_deref(),
        Some(pack.as_str())
    );
}

#[test]
fn set_safe_area_sets_clears_and_undoes() {
    let p = styled();
    let op = set_area("st1", Some(area(10, 20, 30, 40)));
    let a = golden_apply(&p, vec![op.clone()]);
    assert_eq!(
        a.project.styles["st1"].safe_area,
        Some(area(10, 20, 30, 40))
    );
    assert_eq!(a.inverse, vec![set_area("st1", None)]);
    let c = &a.diff.changes[0];
    assert_eq!(
        (c.kind, c.id.as_str(), c.change, c.path.as_deref()),
        (
            EntityKind::Style,
            "st1",
            ChangeKind::Updated,
            Some("safeArea")
        )
    );
    // It touches `safeZone` too, so it conflicts with a concurrent `style.set safeZone`.
    assert_eq!(
        fp(&op, &a).touches,
        [
            ("st1".to_string(), Touch::Param("safeZone".into())),
            ("st1".to_string(), Touch::Param("safeArea".into())),
        ]
    );
    ids_cover_every_id_in_json(&op);
    // Cleared, with an inverse that puts it back.
    let b = golden_apply(&a.project, vec![set_area("st1", None)]);
    assert_eq!(b.project.styles["st1"].safe_area, None);
    assert_eq!(b.inverse, vec![set_area("st1", Some(area(10, 20, 30, 40)))]);
    // Presets are read only; unknown styles NOT_FOUND; a placeholder of the tx resolves.
    assert_eq!(
        code(try_apply(&p, vec![set_area("preset:bold", None)])),
        "INVALID_OP"
    );
    assert_eq!(
        code(try_apply(&p, vec![set_area("st9", None)])),
        "NOT_FOUND"
    );
    let c = apply(
        &p,
        vec![
            add("$s", "New", None, &[]),
            set_area("$s", Some(area(1, 1, 1, 1))),
        ],
    );
    assert_eq!(c.project.styles["st2"].safe_area, Some(area(1, 1, 1, 1)));
    // Two concurrent area sets: SAME_PARAM; an area against a zone set: SAME_PARAM.
    for theirs in [
        set_area("st1", Some(area(1, 1, 1, 1))),
        set("st1", "safeZone", Some(text("tiktok"))),
    ] {
        let e = rebase_over(&p, vec![theirs], vec![op.clone()]).unwrap_err();
        assert_eq!(conflict_reason(&e), "SAME_PARAM");
    }
}

#[test]
fn set_safe_area_refuses_insets_wider_than_the_reference() {
    let p = styled();
    for (bad, path) in bad_areas() {
        for r in [
            try_apply(&p, vec![set_area("st1", Some(bad.clone()))]),
            replay(&p, vec![set_area("st1", Some(bad.clone()))]),
        ] {
            let e = r.unwrap_err();
            assert_eq!(e.code, "INVALID_RANGE", "{path}");
            assert_eq!(e.details["path"], path);
            assert!(e.fix.is_some());
        }
    }
    // The widest insets that leave one pixel, and the largest reference, are accepted.
    apply(&p, vec![set_area("st1", Some(area(959, 539, 960, 540)))]);
    let big = SafeArea {
        zone: Some("z".repeat(64)),
        width: 16_384,
        height: 16_384,
        top: 0,
        bottom: 16_383,
        left: 16_383,
        right: 0,
    };
    apply(&p, vec![set_area("st1", Some(big))]);
}

#[test]
fn style_set_safe_zone_clears_the_area_and_undo_restores_both() {
    let p = with_area();
    let op = set("st1", "safeZone", Some(text("tiktok")));
    let a = golden_apply(&p, vec![op.clone()]);
    let s = &a.project.styles["st1"];
    assert_eq!(
        (s.safe_zone.as_str(), s.safe_area.as_ref()),
        ("tiktok", None)
    );
    assert_eq!(
        a.inverse,
        vec![
            set("st1", "safeZone", Some(text("generic-9x16"))),
            set_area("st1", Some(area(10, 20, 30, 40))),
        ]
    );
    let paths: Vec<_> = a.diff.changes.iter().map(|c| c.path.as_deref()).collect();
    assert_eq!(paths, [Some("safeZone"), Some("safeArea")]);
    // Without an area the inverse is the one `style.set`.
    let b = golden_apply(&styled(), vec![op]);
    assert_eq!(
        b.inverse,
        vec![set("st1", "safeZone", Some(text("generic-9x16")))]
    );
    // Another path leaves the area.
    let c = golden_apply(&p, vec![set("st1", "maxLines", Some(num(3.0)))]);
    assert_eq!(
        c.project.styles["st1"].safe_area,
        Some(area(10, 20, 30, 40))
    );
}

#[test]
fn style_reset_safe_zone_clears_the_area() {
    let p = apply(
        &with_area(),
        vec![
            set("st1", "safeZone", Some(text("reels"))),
            set_area("st1", Some(area(1, 2, 3, 4))),
        ],
    )
    .project;
    let a = golden_apply(&p, vec![set("st1", "safeZone", None)]);
    let s = &a.project.styles["st1"];
    assert_eq!(
        (s.safe_zone.as_str(), s.safe_area.as_ref()),
        ("generic-9x16", None)
    );
    assert_eq!(
        a.inverse,
        vec![
            set("st1", "safeZone", Some(text("reels"))),
            set_area("st1", Some(area(1, 2, 3, 4))),
        ]
    );
}

#[test]
fn caption_override_of_safe_zone_wins_over_the_style_area() {
    use fin_core::captions::resolve_style;
    use fin_core::eval::layout_width;
    let res = Resolution {
        width: 1080,
        height: 1920,
    };
    let p = with_area();
    let block = |overrides: &[(&str, ParamValue)]| CaptionBlock {
        words: vec![Word {
            text: "hi".into(),
            start: secs(0),
            end: secs(1),
        }],
        style: "st1".into(),
        overrides: overrides
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect(),
        source: None,
    };
    // Without an override the area lays out: 1080 − 20 − 40.
    let own = resolve_style(&p, &block(&[])).unwrap();
    assert_eq!(layout_width(&own, res), Some(1020.0));
    // An override of `safeZone` drops the area in the resolved copy: the named zone renders.
    let over = resolve_style(&p, &block(&[("safeZone", text("tiktok"))])).unwrap();
    assert_eq!(
        (over.safe_zone.as_str(), over.safe_area.as_ref()),
        ("tiktok", None)
    );
    assert_eq!(layout_width(&over, res), Some(840.0));
    // The stored style keeps its area; an override is by v1 name only.
    assert!(p.styles["st1"].safe_area.is_some());
    let mut ins = caption_insert("st1");
    if let Op::ItemInsert(i) = &mut ins
        && let ItemBody::Caption { block } = &mut i.body
    {
        block
            .overrides
            .insert("safeArea".into(), text("1080x1920:0,0,0,0"));
    }
    assert_eq!(code(try_apply(&p, vec![ins])), "PARAM_UNKNOWN");
}

#[test]
fn set_safe_area_leaves_the_zone_name() {
    let p = apply(&styled(), vec![set("st1", "safeZone", Some(text("reels")))]).project;
    let a = golden_apply(&p, vec![set_area("st1", Some(area(1, 2, 3, 4)))]);
    assert_eq!(a.project.styles["st1"].safe_zone, "reels");
    let b = golden_apply(&a.project, vec![set_area("st1", None)]);
    assert_eq!(b.project.styles["st1"].safe_zone, "reels");
}

#[test]
fn pack_file_area_and_op_area_share_bounds() {
    use fin_core::captions::parse_style_file;
    let file = |area: &SafeArea| {
        let mut v = serde_json::to_value(CaptionStyle {
            name: "Pack".into(),
            ..CaptionStyle::default()
        })
        .unwrap();
        v.as_object_mut().unwrap().remove("id");
        v["safeArea"] = serde_json::to_value(area).unwrap();
        serde_json::to_vec(&v).unwrap()
    };
    let p = styled();
    for (bad, path) in bad_areas() {
        let op = try_apply(&p, vec![set_area("st1", Some(bad.clone()))]).unwrap_err();
        let parsed = parse_style_file(&file(&bad)).unwrap_err();
        assert_eq!(parsed, op.message, "{path}");
    }
    let ok = parse_style_file(&file(&area(1, 2, 3, 4))).unwrap();
    assert_eq!(ok.safe_area, Some(area(1, 2, 3, 4)));
}

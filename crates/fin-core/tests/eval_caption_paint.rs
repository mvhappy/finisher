//! Caption paint and animation in frame plans (plan 6D Task 7, Decision 19): colours resolved
//! from the style and the block's overrides, the origin the measurer's layout box gives, and
//! the five animation presets as `WordPlan` fields.
//!
//! Captions sit on a 1080×1920 timeline; the generic 9:16 zone is `[54, 96, 972, 1728]` there.

use crate::eval_common;

use std::sync::Mutex;

use eval_common::*;
use fin_core::eval::{CaptionPlan, PaintBox, PaintStroke, WordPlan, eval_frame};
use fin_core::layout::testing::FakeMeasurer;
use fin_core::{
    Anchor, CaptionBox, CaptionStyle, CoreError, FontFormat, FontPin, FontSource, ItemBody,
    Measured, ParamValue, Project, SafeArea, Stroke, TextMeasurer, TextRequest, TrackKind,
};

static FAKE: FakeMeasurer = FakeMeasurer {
    missing: Vec::new(),
};

const WORDS: &[(&str, &str, &str)] = &[("one", "0", "1"), ("two", "1", "2"), ("three", "2", "4")];

fn inter() -> FontPin {
    FontPin {
        family: "Inter".into(),
        weight: 700,
        italic: false,
        face: 0,
        sha256: "a".repeat(64),
        size: 1000,
        format: FontFormat::Ttf,
        scripts: vec!["Latn".into()],
        source: FontSource::Catalog {
            entry: "inter".into(),
            style: "bold".into(),
            catalog: "2026.11.1".into(),
        },
    }
}

/// One caption `cap1` (0…4 s, [`WORDS`]) of style `style` with `overrides`, Inter 700 pinned,
/// and the project style `st1` set to `st1`.
fn project(style: &str, overrides: &[(&str, ParamValue)], st1: CaptionStyle) -> Project {
    let mut cap = caption("cap1", secs(0), secs(4), WORDS);
    let ItemBody::Caption { block } = &mut cap.body else {
        unreachable!()
    };
    block.style = style.into();
    for (k, v) in overrides {
        block.overrides.insert((*k).into(), v.clone());
    }
    let mut p = project_with(vec![timeline(
        "tl1",
        vec![track("t1", TrackKind::Caption, vec![cap])],
    )]);
    p.fonts.pins.insert("Inter|700|normal".into(), inter());
    p.styles.insert(
        "st1".into(),
        CaptionStyle {
            id: "st1".into(),
            name: "S".into(),
            ..st1
        },
    );
    p
}

fn text(s: &str) -> ParamValue {
    ParamValue::Text(s.into())
}

fn plan_with(p: &Project, t: &str, m: &dyn TextMeasurer) -> CaptionPlan {
    let plan = eval_frame(p, "tl1", r(t), Some(m)).unwrap();
    plan.layers[0].caption.clone().unwrap()
}

fn plan_at(p: &Project, t: &str) -> CaptionPlan {
    plan_with(p, t, &FAKE)
}

/// A caption with `animation` (an override on `preset:bold`) at `t`.
fn animated(animation: &str, t: &str) -> Vec<WordPlan> {
    let p = project(
        "preset:bold",
        &[("animation", text(animation))],
        CaptionStyle::default(),
    );
    plan_at(&p, t).words
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-12
}

#[test]
fn paint_resolves_style_and_overrides() {
    let st1 = CaptionStyle {
        stroke: Some(Stroke {
            color: "#000000".into(),
            width: 4.0,
        }),
        background: Some(CaptionBox {
            color: "#00000080".into(),
            padding: 10.0,
            radius: 6.0,
        }),
        highlight: Some("#ffd400".into()),
        ..CaptionStyle::default()
    };
    let overrides = [
        ("color", text("#FF000080")),
        ("stroke.width", ParamValue::Number(2.0)),
    ];
    let paint = plan_at(&project("st1", &overrides, st1.clone()), "1").paint;
    assert_eq!(paint.color, [1.0, 0.0, 0.0, 128.0 / 255.0]);
    assert_eq!(
        paint.stroke,
        Some(PaintStroke {
            color: [0.0, 0.0, 0.0, 1.0],
            width: 2.0
        })
    );
    assert_eq!(
        paint.background,
        Some(PaintBox {
            color: [0.0, 0.0, 0.0, 128.0 / 255.0],
            padding: 10.0,
            radius: 6.0
        })
    );
    assert_eq!(paint.highlight, Some([1.0, 212.0 / 255.0, 0.0, 1.0]));

    // Without overrides the style's own values; a stroke of width 0 is no stroke.
    let overrides = [("stroke.width", ParamValue::Number(0.0))];
    let paint = plan_at(&project("st1", &overrides, st1), "1").paint;
    assert_eq!(paint.color, [1.0; 4]);
    assert_eq!(paint.stroke, None);

    // A preset: white, a 6 px black stroke, the yellow highlight, no box; unmeasured too.
    let p = project("preset:bold", &[], CaptionStyle::default());
    let c = eval_frame(&p, "tl1", r("1"), None).unwrap().layers[0]
        .caption
        .clone()
        .unwrap();
    assert!(c.layout.is_none());
    assert_eq!(c.paint.color, [1.0; 4]);
    assert_eq!(c.paint.stroke.map(|s| s.width), Some(6.0));
    assert_eq!(c.paint.highlight, Some([1.0, 212.0 / 255.0, 0.0, 1.0]));
    assert_eq!(c.paint.background, None);
}

#[test]
fn bad_stored_values_fall_back() {
    // A block whose style id resolves to no style paints with the default style.
    let p = project("missing-style", &[], CaptionStyle::default());
    let c = plan_at(&p, "1");
    assert_eq!(c.paint.color, [1.0; 4]);
    assert_eq!(c.paint.stroke, None);
    assert_eq!(c.paint.background, None);

    // A stored colour that does not parse (the style ops refuse it) paints nothing.
    let st1 = CaptionStyle {
        color: "nope".into(),
        ..CaptionStyle::default()
    };
    let c = plan_at(&project("st1", &[], st1), "1");
    assert_eq!(c.paint.color, [0.0; 4]);

    // An unknown safe zone places the block in the whole frame, wrapped on unbounded lines.
    let mut st1 = CaptionStyle {
        safe_zone: "no-such-zone".into(),
        ..CaptionStyle::default()
    };
    st1.position.anchor = Anchor::Top;
    st1.position.offset = 0.0;
    let m = Recording(Mutex::new(Vec::new()));
    let c = plan_with(&project("st1", &[], st1), "1", &m);
    assert_eq!(m.0.lock().unwrap().clone(), [None]);
    assert_eq!(c.paint.origin, [0.0, 0.0]);
}

/// [`FakeMeasurer`] that records each request's wrap width.
struct Recording(Mutex<Vec<Option<f64>>>);

impl TextMeasurer for Recording {
    fn measure(&self, req: &TextRequest) -> Result<Measured, CoreError> {
        self.0.lock().unwrap().push(req.max_width);
        FAKE.measure(req)
    }
    fn fingerprint(&self) -> String {
        FAKE.fingerprint()
    }
}

#[test]
fn origin_matches_measurer_rule() {
    // The zone [54, 96, 972, 1728] less a 10 px padding: the box [64, 106, 952, 1708].
    let (zx, zy, zw, zh, pad) = (54.0, 96.0, 972.0, 1728.0, 10.0);
    for anchor in [Anchor::Top, Anchor::Middle, Anchor::Bottom] {
        for offset in [0.0, 0.1] {
            let mut st1 = CaptionStyle {
                background: Some(CaptionBox {
                    color: "#000000ff".into(),
                    padding: pad,
                    radius: 0.0,
                }),
                ..CaptionStyle::default()
            };
            st1.position.anchor = anchor;
            st1.position.offset = offset;
            let p = project("st1", &[], st1);
            let m = Recording(Mutex::new(Vec::new()));
            let c = plan_with(&p, "1", &m);
            let wrap = m.0.lock().unwrap().clone();
            assert_eq!(wrap, [Some(zw - 2.0 * pad)], "the measurer's wrap width");
            let h = f64::from(c.layout.as_ref().unwrap().height) / 64.0;
            assert!(h > 0.0);
            // The layout's left edge is the box's: the wrap width is centred in the zone.
            let x = zx + (zw - wrap[0].unwrap()) / 2.0;
            let y = match anchor {
                Anchor::Top => zy + pad + offset * zh,
                Anchor::Middle => zy + pad + (zh - 2.0 * pad - h) / 2.0,
                Anchor::Bottom => zy + zh - pad - h - offset * zh,
            };
            let [ox, oy] = c.paint.origin;
            assert!(
                close(ox, x) && close(oy, y),
                "{anchor:?} {offset}: {:?} vs {:?}",
                [ox, oy],
                [x, y]
            );
        }
    }
}

#[test]
fn pop_scale_peaks_at_75ms() {
    let scales = |t: &str| -> Vec<f64> { animated("pop", t).iter().map(|w| w.scale).collect() };
    let s = scales("3/40");
    assert!(close(s[0], 1.15), "{s:?}");
    assert_eq!(&s[1..], [1.0, 1.0]);
    assert_eq!(scales("0"), [1.0; 3]);
    let before = scales("149/1000")[0];
    assert!(before > 1.0 && before < 1.01, "{before}");
    assert_eq!(scales("3/20"), [1.0; 3]);
    assert_eq!(scales("151/1000"), [1.0; 3]);
    let s = scales("43/40");
    assert!(close(s[1], 1.15) && s[0] == 1.0, "{s:?}");
}

#[test]
fn karaoke_highlight_spoken_words() {
    let hl = Some([1.0, 212.0 / 255.0, 0.0, 1.0]);
    let w = animated("karaoke", "3/2");
    let got: Vec<_> = w.iter().map(|w| (w.color, w.opacity)).collect();
    assert_eq!(got, [(hl, 1.0), (hl, 1.0), (None, 0.6)]);
    // At a word's start it is spoken.
    let w = animated("karaoke", "2");
    assert_eq!(w[2].color, hl);
    // No highlight: spoken words keep the text colour (absent), later ones are dimmed.
    let st1 = CaptionStyle::default();
    let p = project("st1", &[("animation", text("karaoke"))], st1);
    let w = plan_at(&p, "1/2").words;
    let got: Vec<_> = w.iter().map(|w| (w.color, w.opacity)).collect();
    assert_eq!(got, [(None, 1.0), (None, 0.6), (None, 0.6)]);
}

#[test]
fn fade_opacity_ramp() {
    let ops = |t: &str| -> Vec<f64> { animated("fade", t).iter().map(|w| w.opacity).collect() };
    assert_eq!(ops("0"), [0.0, 0.0, 0.0]);
    let o = ops("3/50");
    assert!(close(o[0], 0.5) && o[1] == 0.0, "{o:?}");
    assert!(ops("119/1000")[0] < 1.0);
    assert_eq!(ops("3/25")[0], 1.0);
    assert_eq!(ops("121/1000")[0], 1.0);
    let o = ops("21/20");
    assert!(
        o[0] == 1.0 && close(o[1], 5.0 / 12.0) && o[2] == 0.0,
        "{o:?}"
    );
}

#[test]
fn slide_up_first_200ms() {
    // preset:bold: 72 px at line height 1.2, so the block starts 43.2 px low.
    let rise = 0.5 * 1.2 * 72.0;
    let w = animated("slideUp", "0");
    assert!(
        w.iter()
            .all(|w| w.offset == [0.0, rise] && w.opacity == 0.0)
    );
    let w = animated("slideUp", "1/10");
    assert!(
        w.iter()
            .all(|w| close(w.offset[1], rise / 2.0) && close(w.opacity, 0.5))
    );
    let w = animated("slideUp", "199/1000");
    assert!(w[0].opacity < 1.0 && w[0].offset[1] > 0.0);
    for t in ["1/5", "201/1000", "3"] {
        let w = animated("slideUp", t);
        assert!(
            w.iter().all(|w| w.offset == [0.0; 2] && w.opacity == 1.0),
            "{t}"
        );
        let json = serde_json::to_value(&w).unwrap();
        assert!(
            json.as_array()
                .unwrap()
                .iter()
                .all(|w| w.get("offset").is_none())
        );
    }
}

#[test]
fn none_preset_word_fields_absent() {
    let keys = |w: &[WordPlan]| -> Vec<Vec<String>> {
        let json = serde_json::to_value(w).unwrap();
        json.as_array()
            .unwrap()
            .iter()
            .map(|w| w.as_object().unwrap().keys().cloned().collect())
            .collect()
    };
    let plain = ["active", "end", "start", "text"]
        .map(String::from)
        .to_vec();
    // No animation, and `none` as an override of a style that animates.
    let p = project("preset:bold", &[], CaptionStyle::default());
    let st1 = CaptionStyle {
        animation: Some(fin_core::CaptionAnimation::Pop),
        ..CaptionStyle::default()
    };
    let off = project("st1", &[("animation", text("none"))], st1.clone());
    for (p, t) in [(&p, "0"), (&p, "3/40"), (&off, "3/40")] {
        let w = plan_at(p, t).words;
        assert!(keys(&w).iter().all(|k| *k == plain), "{:?}", keys(&w));
    }
    // The style's own animation applies without an override.
    let on = project("st1", &[], st1);
    let w = plan_at(&on, "3/40").words;
    assert!(close(w[0].scale, 1.15));
    assert!(keys(&w)[0].contains(&"scale".to_string()));
}

/// [`FakeMeasurer`] that records each request whole.
struct Requests(Mutex<Vec<TextRequest>>);

impl TextMeasurer for Requests {
    fn measure(&self, req: &TextRequest) -> Result<Measured, CoreError> {
        self.0.lock().unwrap().push(req.clone());
        FAKE.measure(req)
    }
    fn fingerprint(&self) -> String {
        FAKE.fingerprint()
    }
}

#[test]
fn every_frame_of_a_caption_asks_the_same_request() {
    // The measurer's memo is keyed by request (audit RENDER-4): the frames of one caption,
    // animated or not, spoken word or not, must ask the same one to hit it.
    let st1 = CaptionStyle {
        animation: Some(fin_core::CaptionAnimation::Pop),
        ..CaptionStyle::default()
    };
    for p in [
        project("preset:bold", &[], CaptionStyle::default()),
        project("st1", &[], st1),
    ] {
        let m = Requests(Mutex::new(Vec::new()));
        for t in ["0", "3/40", "1", "5/2", "399/100"] {
            plan_with(&p, t, &m);
        }
        let asked = m.0.lock().unwrap().clone();
        assert_eq!(asked.len(), 5);
        assert!(asked.iter().all(|r| *r == asked[0]), "{asked:?}");
    }
}

/// The wrap width the measurer is asked for and the origin of `st1` (anchored top, offset 0,
/// no box) on the 1080×1920 timeline.
fn box_of(st1: CaptionStyle) -> (Option<f64>, [f64; 2]) {
    let mut st1 = st1;
    st1.position.anchor = Anchor::Top;
    st1.position.offset = 0.0;
    let m = Recording(Mutex::new(Vec::new()));
    let c = plan_with(&project("st1", &[], st1), "1", &m);
    let wrap = m.0.lock().unwrap()[0];
    (wrap, c.paint.origin)
}

/// #316 (arch D48): a style's copied area is what eval lays out with, whatever its name says.
#[test]
fn safe_area_wins_over_the_name() {
    // At 1080×1920, insets 100 top, 200 right, 300 bottom, 400 left: [400, 100, 480, 1520].
    let area = SafeArea {
        zone: Some("custom".into()),
        width: 1080,
        height: 1920,
        top: 100,
        bottom: 300,
        left: 400,
        right: 200,
    };
    for zone in ["generic-9x16", "tiktok"] {
        let st1 = CaptionStyle {
            safe_zone: zone.into(),
            safe_area: Some(area.clone()),
            ..CaptionStyle::default()
        };
        assert_eq!(box_of(st1), (Some(480.0), [400.0, 100.0]), "{zone}");
    }
    // At another reference size it scales by axis: 540×960 with the same insets is twice.
    let half = SafeArea {
        width: 540,
        height: 960,
        top: 50,
        bottom: 150,
        left: 200,
        right: 100,
        ..area
    };
    let st1 = CaptionStyle {
        safe_area: Some(half),
        ..CaptionStyle::default()
    };
    assert_eq!(box_of(st1), (Some(480.0), [400.0, 100.0]));
}

/// #316: without an area the style's `safeZone` name reads the frozen v1 table.
#[test]
fn absent_area_reads_the_frozen_zone() {
    // generic-9x16 at 1080×1920: [54, 96, 972, 1728]; tiktok (720×1280, 160/440/80/80):
    // [120, 240, 840, 1080].
    assert_eq!(box_of(CaptionStyle::default()), (Some(972.0), [54.0, 96.0]));
    let tiktok = CaptionStyle {
        safe_zone: "tiktok".into(),
        ..CaptionStyle::default()
    };
    assert_eq!(box_of(tiktok), (Some(840.0), [120.0, 240.0]));
}

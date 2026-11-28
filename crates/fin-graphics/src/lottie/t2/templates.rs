//! The 24 T2 templates, authored here as Lottie JSON (module docs of [`super`]). Every animated
//! property eases from frame [`EASE_FROM`] to [`EASE_TO`], so two of the six frames fall inside
//! eased keyframes; compositions are 30 fps, `0..OP`.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{Authored, EASE_FROM, EASE_TO, FR, Feature, OP, composites};

use Feature::*;

pub(super) fn st(v: Value) -> Value {
    json!({ "a": 0, "k": v })
}

/// `a` at frame 5 eased to `b` at frame 50 (an ease-in-out bezier).
pub(super) fn ease(a: Value, b: Value) -> Value {
    json!({ "a": 1, "k": [
        { "t": EASE_FROM, "s": a, "o": { "x": [0.6], "y": [0.0] }, "i": { "x": [0.2], "y": [1.0] } },
        { "t": EASE_TO, "s": b },
    ] })
}

pub(super) fn ks(p: Value, s: Value, r: Value, o: Value) -> Value {
    json!({ "o": o, "r": r, "p": p, "a": st(json!([0, 0, 0])), "s": s })
}

pub(super) fn at(x: f64, y: f64) -> Value {
    ks(
        st(json!([x, y, 0])),
        st(json!([100, 100, 100])),
        st(json!(0)),
        st(json!(100)),
    )
}

pub(super) fn layer(ind: u32, ks: Value, shapes: Vec<Value>) -> Value {
    json!({ "ty": 4, "ind": ind, "ip": 0, "op": OP, "st": 0, "sr": 1, "ks": ks, "shapes": shapes })
}

pub(super) fn tr(p: Value, s: Value, r: Value, o: Value) -> Value {
    json!({ "ty": "tr", "p": p, "a": st(json!([0, 0])), "s": s, "r": r, "o": o })
}

pub(super) fn tr0() -> Value {
    tr(
        st(json!([0, 0])),
        st(json!([100, 100])),
        st(json!(0)),
        st(json!(100)),
    )
}

pub(super) fn group(mut items: Vec<Value>, t: Value) -> Value {
    items.push(t);
    json!({ "ty": "gr", "it": items })
}

pub(super) fn rect(p: Value, s: Value, r: f64) -> Value {
    json!({ "ty": "rc", "p": p, "s": s, "r": st(json!(r)) })
}

pub(super) fn ellipse(p: Value, s: Value) -> Value {
    json!({ "ty": "el", "p": p, "s": s })
}

pub(super) fn fill(c: [f64; 3], o: f64) -> Value {
    json!({ "ty": "fl", "c": st(json!(c)), "o": st(json!(o)), "r": 1 })
}

pub(super) fn stroke(c: [f64; 3], w: Value, lc: u8, lj: u8) -> Value {
    json!({ "ty": "st", "c": st(json!(c)), "o": st(json!(100)), "w": w, "lc": lc, "lj": lj, "ml": 4 })
}

/// A gradient (`gf`, or `gs` with `stroke` width): type 1 linear, 2 radial; three colour stops
/// and two opacity stops.
pub(super) fn gradient(kind: u8, s: Value, e: Value, stroke: Option<f64>) -> Value {
    let g = json!({ "p": 3, "k": st(json!([0, 1, 0.2, 0.2, 0.5, 0.2, 0.8, 0.3, 1, 0.1, 0.2, 0.9, 0, 1, 1, 0.35])) });
    let mut v =
        json!({ "ty": "gf", "t": kind, "s": s, "e": e, "g": g, "o": st(json!(100)), "r": 1 });
    if kind == 2 {
        v["h"] = ease(json!([0]), json!([60]));
        v["a"] = st(json!(30));
    }
    if let Some(w) = stroke {
        v["ty"] = json!("gs");
        v["w"] = st(json!(w));
        v["lc"] = json!(2);
        v["lj"] = json!(2);
        v["ml"] = json!(4);
    }
    v
}

/// A closed or open bezier path (in/out tangents zero unless given).
pub(super) fn path(closed: bool, v: &[[f64; 2]], tangent: f64) -> Value {
    let n = v.len();
    let t: Vec<[f64; 2]> = (0..n)
        .map(|i| [tangent * if i % 2 == 0 { 1.0 } else { -1.0 }, tangent])
        .collect();
    let o: Vec<[f64; 2]> = t.iter().map(|[x, y]| [-x, -y]).collect();
    json!({ "c": closed, "v": v, "i": t, "o": o })
}

pub(super) fn shape(p: Value) -> Value {
    json!({ "ty": "sh", "ks": st(p) })
}

pub(super) fn comp(w: u32, h: u32, layers: Vec<Value>, assets: Vec<Value>, slots: Value) -> String {
    json!({ "v": "5.7.0", "fr": FR, "ip": 0, "op": OP, "w": w, "h": h, "assets": assets, "slots": slots, "layers": layers })
        .to_string()
}

pub(super) fn spinning(cx: f64, cy: f64) -> Value {
    ks(
        st(json!([cx, cy, 0])),
        ease(json!([60, 60, 100]), json!([120, 110, 100])),
        ease(json!([0]), json!([180])),
        st(json!(100)),
    )
}

/// Coloured stripes over `w × h` (a matte's or mask's target).
pub(super) fn stripes(ind: u32, w: f64, h: f64) -> Value {
    let colours = [
        [0.9, 0.2, 0.2],
        [0.95, 0.75, 0.1],
        [0.2, 0.7, 0.3],
        [0.15, 0.4, 0.9],
        [0.6, 0.2, 0.8],
    ];
    let band = w / colours.len() as f64;
    let items = colours
        .iter()
        .enumerate()
        .map(|(i, c)| {
            group(
                vec![
                    rect(
                        st(json!([band * (i as f64 + 0.5), h / 2.0])),
                        st(json!([band, h])),
                        0.0,
                    ),
                    fill(*c, 100.0),
                ],
                tr0(),
            )
        })
        .collect();
    layer(ind, at(0.0, 0.0), items)
}

pub(super) fn background(ind: u32, w: f64, h: f64) -> Value {
    layer(
        ind,
        at(w / 2.0, h / 2.0),
        vec![
            rect(st(json!([0, 0])), st(json!([w, h])), 0.0),
            fill([0.12, 0.12, 0.16], 100.0),
        ],
    )
}

pub(super) fn authored(name: &'static str, features: Vec<Feature>, json: String) -> Authored {
    Authored {
        name,
        features,
        json,
        values: BTreeMap::new(),
        text: None,
    }
}

pub(crate) fn all() -> Vec<Authored> {
    let star = |sy: u8, pt: f64, or: f64, ir: f64, p: Value| json!({ "ty": "sr", "sy": sy, "pt": st(json!(pt)), "p": p, "r": st(json!(0)), "or": st(json!(or)), "ir": st(json!(ir)), "os": st(json!(0)), "is": st(json!(0)) });
    let shapes = vec![
        group(
            vec![
                rect(st(json!([0, 0])), st(json!([200, 140])), 24.0),
                fill([0.95, 0.55, 0.1], 100.0),
            ],
            tr0(),
        ),
        group(
            vec![
                ellipse(st(json!([80, 60])), st(json!([150, 100]))),
                fill([0.15, 0.45, 0.95], 80.0),
            ],
            tr0(),
        ),
        group(
            vec![
                star(1, 5.0, 90.0, 40.0, st(json!([-90, -70]))),
                fill([0.2, 0.75, 0.3], 100.0),
            ],
            tr0(),
        ),
        group(
            vec![
                star(2, 6.0, 60.0, 0.0, st(json!([100, -100]))),
                fill([0.6, 0.25, 0.8], 70.0),
            ],
            tr0(),
        ),
    ];
    let a = path(
        true,
        &[
            [-150.0, -120.0],
            [160.0, -90.0],
            [-60.0, 150.0],
            [40.0, -160.0],
            [140.0, 130.0],
        ],
        0.0,
    );
    let b = path(
        true,
        &[
            [-120.0, -150.0],
            [130.0, -130.0],
            [-140.0, 110.0],
            [60.0, -110.0],
            [100.0, 160.0],
        ],
        40.0,
    );
    let morph = json!({ "ty": "sh", "ks": ease(json!([a]), json!([b])) });
    let curve = shape(path(
        true,
        &[[-200.0, 0.0], [0.0, -200.0], [200.0, 0.0], [0.0, 200.0]],
        110.0,
    ));
    let paths = vec![
        group(
            vec![
                morph,
                json!({ "ty": "fl", "c": st(json!([0.9, 0.3, 0.5])), "o": st(json!(100)), "r": 2 }),
            ],
            tr0(),
        ),
        group(vec![curve, fill([0.2, 0.6, 0.9], 60.0)], tr0()),
    ];
    let lin = vec![
        group(
            vec![
                rect(st(json!([0, 0])), st(json!([512, 384])), 0.0),
                gradient(
                    1,
                    st(json!([-200, 0])),
                    ease(json!([200, 0]), json!([0, 180])),
                    None,
                ),
            ],
            tr0(),
        ),
        group(
            vec![
                ellipse(st(json!([60, 40])), st(json!([220, 160]))),
                gradient(1, st(json!([0, -80])), st(json!([0, 80])), None),
            ],
            tr0(),
        ),
    ];
    let rad = vec![group(
        vec![
            ellipse(st(json!([0, 0])), st(json!([400, 400]))),
            gradient(2, st(json!([0, 0])), st(json!([180, 0])), None),
        ],
        tr0(),
    )];
    let dashed = |w: Value| {
        let mut s = stroke([0.95, 0.85, 0.2], w, 2, 2);
        s["d"] = json!([{ "n": "d", "nm": "dash", "v": st(json!(30)) }, { "n": "g", "nm": "gap", "v": st(json!(16)) }, { "n": "o", "nm": "offset", "v": ease(json!([0]), json!([120])) }]);
        s
    };
    let dashes = vec![
        group(
            vec![
                ellipse(st(json!([-60, 0])), st(json!([260, 200]))),
                dashed(st(json!(14))),
            ],
            tr0(),
        ),
        group(
            vec![
                rect(st(json!([90, 60])), st(json!([200, 160])), 0.0),
                dashed(st(json!(10))),
            ],
            tr0(),
        ),
    ];
    let zig = |y: f64| {
        path(
            false,
            &[
                [-200.0, y],
                [-100.0, y - 60.0],
                [0.0, y + 40.0],
                [100.0, y - 60.0],
                [200.0, y],
            ],
            0.0,
        )
    };
    let caps = (1..=3u8)
        .map(|k| {
            group(
                vec![
                    shape(zig(-150.0 + 150.0 * f64::from(k - 1))),
                    stroke(
                        [0.3 * f64::from(k), 0.8, 1.0 - 0.3 * f64::from(k)],
                        ease(json!([6]), json!([30])),
                        k,
                        k,
                    ),
                ],
                tr0(),
            )
        })
        .collect();
    let gstroke = vec![
        group(
            vec![
                star(1, 5.0, 170.0, 70.0, st(json!([0, 0]))),
                gradient(1, st(json!([-170, 0])), st(json!([170, 0])), Some(20.0)),
            ],
            tr0(),
        ),
        group(
            vec![
                ellipse(st(json!([0, 0])), st(json!([380, 380]))),
                gradient(2, st(json!([0, 0])), st(json!([200, 0])), Some(12.0)),
            ],
            tr0(),
        ),
    ];
    let trim = |m: u8| {
        let tm = json!({ "ty": "tm", "s": ease(json!([0]), json!([40])), "e": ease(json!([30]), json!([100])), "o": ease(json!([0]), json!([90])), "m": m });
        let s = stroke([0.3, 0.9, 0.9], st(json!(16)), 2, 2);
        vec![group(
            vec![
                ellipse(st(json!([-90, -60])), st(json!([200, 200]))),
                rect(st(json!([90, 80])), st(json!([180, 140])), 20.0),
                shape(zig(150.0)),
                tm,
                s,
            ],
            tr0(),
        )]
    };
    let rp = json!({ "ty": "rp", "c": ease(json!([3]), json!([10])), "o": st(json!(0)), "m": 1,
        "tr": { "ty": "tr", "p": st(json!([40, 0])), "a": st(json!([0, 0])), "s": st(json!([92, 92])), "r": st(json!(30)), "so": st(json!(100)), "eo": st(json!(30)) } });
    let repeater = vec![group(
        vec![
            ellipse(st(json!([90, 0])), st(json!([70, 40]))),
            fill([0.95, 0.4, 0.3], 100.0),
            rp,
        ],
        tr0(),
    )];
    let bg = |w, h| background(2, w, h);
    let mut out = vec![
        authored(
            "shapes",
            vec![Shapes, EasedKeyframes],
            comp(
                512,
                512,
                vec![layer(1, spinning(256.0, 256.0), shapes), bg(512.0, 512.0)],
                vec![],
                json!({}),
            ),
        ),
        authored(
            "paths",
            vec![Paths, EasedKeyframes],
            comp(
                512,
                512,
                vec![layer(1, at(256.0, 256.0), paths)],
                vec![],
                json!({}),
            ),
        ),
        authored(
            "linear_gradient",
            vec![LinearGradient, EasedKeyframes],
            comp(
                512,
                384,
                vec![layer(1, at(256.0, 192.0), lin)],
                vec![],
                json!({}),
            ),
        ),
        authored(
            "radial_gradient",
            vec![RadialGradient, EasedKeyframes],
            comp(
                300,
                533,
                vec![layer(1, at(150.0, 266.0), rad), bg(300.0, 533.0)],
                vec![],
                json!({}),
            ),
        ),
        authored(
            "stroke_dashes",
            vec![StrokeDashes, StrokeCaps, StrokeJoins, EasedKeyframes],
            comp(
                512,
                512,
                vec![layer(1, spinning(256.0, 256.0), dashes)],
                vec![],
                json!({}),
            ),
        ),
        authored(
            "stroke_caps_joins",
            vec![StrokeCaps, StrokeJoins, Paths, EasedKeyframes],
            comp(
                512,
                512,
                vec![layer(1, at(256.0, 256.0), caps), bg(512.0, 512.0)],
                vec![],
                json!({}),
            ),
        ),
        authored(
            "gradient_stroke",
            vec![GradientStroke, LinearGradient, RadialGradient],
            comp(
                400,
                400,
                vec![layer(1, spinning(200.0, 200.0), gstroke)],
                vec![],
                json!({}),
            ),
        ),
        authored(
            "trim_simultaneous",
            vec![TrimPath, EasedKeyframes],
            comp(
                512,
                512,
                vec![layer(1, at(256.0, 256.0), trim(1))],
                vec![],
                json!({}),
            ),
        ),
        authored(
            "trim_individual",
            vec![TrimPath, EasedKeyframes],
            comp(
                512,
                512,
                vec![layer(1, at(256.0, 256.0), trim(2)), bg(512.0, 512.0)],
                vec![],
                json!({}),
            ),
        ),
        authored(
            "repeater",
            vec![Repeater, EasedKeyframes],
            comp(
                512,
                512,
                vec![layer(1, spinning(256.0, 256.0), repeater)],
                vec![],
                json!({}),
            ),
        ),
    ];
    out.extend(composites::mattes());
    out.extend(composites::masks());
    out.extend(composites::precomps());
    out.extend(composites::images());
    out.extend(composites::slots());
    out.push(composites::text());
    out
}

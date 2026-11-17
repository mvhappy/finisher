//! Frame blending (6D Task 28, Decision 26): a clip with `frameBlend: blend` mixes the two
//! source frames around its source time (`fin_media::frame_pair_at`), `(1 − w)·A + w·B` on
//! display-encoded premultiplied values after ingest and before the stage chain, so its effects
//! and mask see one picture. At `w = 0` (a time on a frame's pts, before the first frame, at or
//! past the last) it is the frame without blending, bit for bit; while the source time is in
//! the clip's source range (`source.in`…`source.out`) the pair stays inside it, the frame
//! inside drawn alone at either end, and on a transition's handles it is unbounded. The second
//! frame's upload and the mix's targets are charged in the walk's memory bound
//! (`fin_compositor::memory`). The GPU is within T1 of the reference (`FIN_GPU`;
//! `FIN_REQUIRE_GPU=1` fails without an adapter).

mod common;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use common::chains::effect;
use common::corpus::Corpus;
use common::pictures::{image_layer, plan};
use common::transitions::transition;
use fin_compositor::{
    FramePair, LayerIssue, MattePicture, Picture, PictureProvider, RenderOutput, RgbaColour,
    RgbaPicture, SourceFrame, reference,
};
use fin_core::eval::{
    EffectPlan, FramePlan, ItemKind, Layer, MaskPlan, PlanValue, Role, eval_frame,
};
use fin_core::{BlendMode, FrameBlend, Rational, upcast_snapshot};
use fin_media::testing::{Yuv420, pattern};
use fin_media::{
    ColourTags, FrameEntry, PixelFormat, RENDER_VERSION, Range, Rotation, SampleTable, Size,
    frame_at, frame_pair_at,
};
use serde::Deserialize;
use serde_json::json;

const GOLDEN: &str = include_str!("golden/frame_blend.json");
const CORPUS_24: &str =
    include_str!("../../fin-core/tests/eval_corpus/projects/24-frame-blend.json");

/// The pattern clips' size (the frame-id code's room) and the output they render at.
const PAT: Size = Size {
    width: 160,
    height: 90,
};
/// The flat clips' size and output.
const FLAT: Size = Size {
    width: 16,
    height: 8,
};

fn r(n: i64, d: i64) -> Rational {
    Rational::new(n, d).unwrap()
}

/// What a clip's frame `i` looks like.
#[derive(Debug, Clone, Copy)]
enum Content {
    /// `fin-media::testing`'s frame-id pattern (I420, BT.709 limited range).
    Pattern(u64),
    /// Frame 0's pattern for every frame (a blend of two of them is the picture itself).
    Still(u64),
    /// An opaque flat grey RGBA raster of code `step × pts(i)` (ticks, clamped to 255): a
    /// blend's output is then linear in the source time.
    Grey(u32),
}

#[derive(Debug, Clone)]
struct Clip {
    table: SampleTable,
    size: Size,
    content: Content,
}

enum Frame {
    Yuv(Yuv420),
    Rgba(Vec<u8>),
}

/// Clips by asset (frames chosen on their own tables by `frame_at`, pairs by `frame_pair_at`),
/// mattes by asset; counts the pairs asked for.
#[derive(Default)]
struct Clips {
    clips: BTreeMap<String, Clip>,
    mattes: BTreeMap<String, Arc<MattePicture>>,
    frames: HashMap<(String, usize), Frame>,
    pairs: usize,
}

fn missing(asset: &str) -> LayerIssue {
    LayerIssue {
        code: "ORIGINALS_MISSING".into(),
        details: json!({ "asset": asset }),
    }
}

impl Clips {
    fn with(clips: Vec<(&str, Clip)>) -> Clips {
        Clips {
            clips: clips.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
            ..Clips::default()
        }
    }

    fn matte(mut self, name: &str, m: Arc<MattePicture>) -> Clips {
        self.mattes.insert(name.into(), m);
        self
    }

    /// The asset and source time of a clip layer, and its clip.
    fn source(&self, l: &Layer) -> Result<(String, Rational, Clip), LayerIssue> {
        let s = l.source.as_ref().ok_or_else(|| missing(&l.item))?;
        let c = self.clips.get(&s.asset).ok_or_else(|| missing(&s.asset))?;
        Ok((s.asset.clone(), s.time, c.clone()))
    }

    fn ensure(&mut self, asset: &str, c: &Clip, i: usize) {
        self.frames
            .entry((asset.to_string(), i))
            .or_insert_with(|| match c.content {
                Content::Pattern(seed) => {
                    Frame::Yuv(pattern(i as u32, c.size.width, c.size.height, seed))
                }
                Content::Still(seed) => Frame::Yuv(pattern(0, c.size.width, c.size.height, seed)),
                Content::Grey(step) => {
                    let pts = c.table.frames()[i].pts;
                    let v = (pts * i64::from(step)).clamp(0, 255) as u8;
                    Frame::Rgba([v, v, v, 255].repeat((c.size.width * c.size.height) as usize))
                }
            });
    }

    fn get(&self, asset: &str, c: &Clip, i: usize) -> Picture<'_> {
        let (w, h) = (c.size.width, c.size.height);
        match &self.frames[&(asset.to_string(), i)] {
            Frame::Yuv(p) => Picture::Yuv(SourceFrame {
                format: PixelFormat::I420,
                size: c.size,
                planes: [&p.y, &p.u, &p.v],
                strides: [w as usize, w.div_ceil(2) as usize, w.div_ceil(2) as usize],
                colour: ColourTags::BT709.resolve_defaults(h),
                hdr: None,
                rotation: Rotation::R0,
                pixel_aspect: Rational::from_int(1),
                display: None,
            }),
            Frame::Rgba(data) => Picture::Rgba(RgbaPicture {
                size: c.size,
                data,
                colour: RgbaColour::Rec709Encoded,
                display: c.size,
            }),
        }
    }
}

impl PictureProvider for Clips {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        let (asset, time, c) = self.source(l)?;
        let i = frame_at(&c.table, time).index;
        self.ensure(&asset, &c, i);
        Ok(self.get(&asset, &c, i))
    }

    fn frame_pair(&mut self, l: &Layer) -> Result<FramePair<'_>, LayerIssue> {
        self.pairs += 1;
        let (asset, time, c) = self.source(l)?;
        let range = l.source.as_ref().and_then(|s| s.range());
        let p = frame_pair_at(&c.table, time, range);
        self.ensure(&asset, &c, p.a);
        self.ensure(&asset, &c, p.b);
        Ok(FramePair {
            a: self.get(&asset, &c, p.a),
            b: self.get(&asset, &c, p.b),
            w: p.weight(),
        })
    }

    fn matte(&mut self, l: &Layer, m: &MaskPlan) -> Result<Arc<MattePicture>, LayerIssue> {
        self.mattes
            .get(&m.matte)
            .cloned()
            .ok_or_else(|| LayerIssue {
                code: "MATTE_MISSING".into(),
                details: json!({ "item": l.item, "matte": m.matte }),
            })
    }
}

/// A CFR table of `n` frames of `duration` ticks.
fn cfr(timescale: u32, duration: u32, n: u32) -> SampleTable {
    table(timescale, &vec![duration; n as usize])
}

/// A table of frames with these durations from pts 0.
fn table(timescale: u32, durations: &[u32]) -> SampleTable {
    let mut pts = 0i64;
    let frames = durations
        .iter()
        .enumerate()
        .map(|(i, &d)| {
            let e = FrameEntry {
                pts,
                ct: pts,
                duration: d,
                keyframe: true,
                decode_index: i as u32,
                offset: 0,
                size: 1,
            };
            pts += i64::from(d);
            e
        })
        .collect();
    SampleTable::new(timescale, frames).unwrap()
}

/// A 24 fps pattern clip of 100 frames.
fn pattern_clip(seed: u64) -> Clip {
    Clip {
        table: cfr(24, 1, 100),
        size: PAT,
        content: Content::Pattern(seed),
    }
}

/// A 24 fps flat grey clip of 26 frames, frame `i` at code `10·i`.
fn grey_clip() -> Clip {
    Clip {
        table: cfr(24, 1, 26),
        size: FLAT,
        content: Content::Grey(10),
    }
}

/// A full-frame clip layer of `asset` at source time `time`, blended or not.
fn clip(item: &str, asset: &str, time: Rational, blend: bool) -> Layer {
    let mut l = image_layer(item, asset, BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
    l.kind = ItemKind::Clip;
    l.source.as_mut().unwrap().time = time;
    l.frame_blend = if blend {
        FrameBlend::Blend
    } else {
        FrameBlend::None
    };
    l
}

fn unblended(p: &FramePlan) -> FramePlan {
    let mut p = p.clone();
    fn clear(ls: &mut [Layer]) {
        for l in ls {
            l.frame_blend = FrameBlend::None;
            if let Some(c) = &mut l.children {
                clear(c);
            }
        }
    }
    clear(&mut p.layers);
    p
}

fn render(p: &FramePlan, src: &mut Clips, out: Size) -> RenderOutput {
    let r = reference::render(p, src, out);
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    r
}

fn number(v: f64) -> PlanValue {
    serde_json::from_value(json!(v)).unwrap()
}

fn with_params(id: &str, kind: &str, params: &[(&str, f64)]) -> EffectPlan {
    EffectPlan {
        params: params
            .iter()
            .map(|(k, v)| (k.to_string(), number(*v)))
            .collect(),
        ..effect(id, kind)
    }
}

/// A matte of `w × h` (full range) whose left half is white.
fn left_half(w: u32, h: u32) -> Arc<MattePicture> {
    let luma = (0..h)
        .flat_map(|_| (0..w).map(move |x| if x < w / 2 { 255 } else { 0 }))
        .collect();
    Arc::new(MattePicture {
        size: Size::new(w, h),
        luma,
        range: Range::Full,
    })
}

fn mask(matte: &str) -> MaskPlan {
    MaskPlan {
        matte: matte.into(),
        feather: 0.0,
        choke: 0.0,
        invert: false,
        time: Rational::zero(),
    }
}

fn group(item: &str, size: Size, children: Vec<Layer>) -> Layer {
    let mut g: Layer = serde_json::from_value(json!({
        "item": item, "kind": "nested", "track": "V3", "local": "0",
        "transform": { "position": [0, 0], "scale": [0.5, 0.5], "rotation": 0, "anchor": [0.5, 0.5] },
        "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
        "opacity": 1, "blend": "normal",
        "nested": { "timeline": "tl2", "time": "0",
                    "resolution": { "width": size.width, "height": size.height } }
    }))
    .unwrap();
    g.children = Some(children);
    g
}

/// Every red code of `r` (the frame is flat grey: one value).
fn grey(r: &RenderOutput) -> u8 {
    let v = r.rgba8[0];
    assert!(
        r.rgba8.chunks(4).all(|p| p[..3] == [v, v, v]),
        "a flat grey frame"
    );
    v
}

/// Without `frameBlend`, a clip is its nearest frame and no pair is asked for; existing plans
/// (no `frameBlend` anywhere) render as before (the frozen-6A guard and every golden of the
/// other suites).
#[test]
fn none_unchanged() {
    let mut src = Clips::with(vec![("a", pattern_clip(7))]);
    let p = plan(160, 90, vec![clip("c1", "a", r(1, 48), false)]);
    let got = render(&p, &mut src, PAT);
    assert_eq!(src.pairs, 0, "no pair for an unblended clip");
    // The nearest frame (frame 0: 1/48 is a tie, the earlier wins) as an unblended frame-0 clip.
    let at0 = render(
        &plan(160, 90, vec![clip("c1", "a", r(0, 1), false)]),
        &mut src,
        PAT,
    );
    assert_eq!(got.rgba8, at0.rgba8);
    // An image layer never blends (`frameBlend` is a clip parameter; the walk ignores it).
    let mut img = clip("i1", "a", r(1, 48), true);
    img.kind = ItemKind::Image;
    let _ = render(&plan(160, 90, vec![img]), &mut src, PAT);
    assert_eq!(src.pairs, 0, "no pair for an image");
}

/// At `w = 0` a blended clip is its frame without blending, bit for bit, in both compositors: a
/// time on a frame's pts, before the first frame, in the last frame and past the end.
#[test]
fn w_zero_is_bit_exact() {
    let mut src = Clips::with(vec![("a", pattern_clip(7))]);
    for time in [
        r(0, 1),
        r(5, 24),
        r(-1, 24),
        r(99, 24),
        r(201, 48),
        r(10, 1),
    ] {
        let blended = plan(160, 90, vec![clip("c1", "a", time, true)]);
        let pairs = src.pairs;
        let a = reference::render(&blended, &mut src, PAT);
        assert_eq!(src.pairs, pairs + 1, "the pair is asked for");
        let b = reference::render(&unblended(&blended), &mut src, PAT);
        assert_eq!(a.rgba8, b.rgba8, "at {time}");
        assert_eq!(a.skipped, b.skipped, "at {time}");
    }
}

/// The mix is `(1 − w)·A + w·B` on premultiplied display-encoded values: black and white at
/// `w = 1/4` give code 64; a transparent frame and a half-transparent red one at `w = 1/2` give
/// premultiplied red 64 over black (a straight-colour mix would give 32).
#[test]
fn mix_is_premultiplied_encoded() {
    struct Fixed {
        a: Vec<u8>,
        b: Vec<u8>,
        w: f32,
    }
    impl PictureProvider for Fixed {
        fn picture(&mut self, _: &Layer) -> Result<Picture<'_>, LayerIssue> {
            unreachable!("blended clips ask for their pair")
        }
        fn frame_pair(&mut self, _: &Layer) -> Result<FramePair<'_>, LayerIssue> {
            let pic = |data| {
                Picture::Rgba(RgbaPicture {
                    size: FLAT,
                    data,
                    colour: RgbaColour::Rec709Encoded,
                    display: FLAT,
                })
            };
            Ok(FramePair {
                a: pic(&self.a),
                b: pic(&self.b),
                w: self.w,
            })
        }
    }
    let n = (FLAT.width * FLAT.height) as usize;
    let p = plan(16, 8, vec![clip("c1", "a", r(0, 1), true)]);
    for (a, b, w, want) in [
        (
            [0, 0, 0, 255],
            [255, 255, 255, 255],
            0.25,
            [64, 64, 64, 255],
        ),
        ([0, 0, 0, 0], [128, 0, 0, 128], 0.5, [64, 0, 0, 255]),
    ] {
        let mut src = Fixed {
            a: a.repeat(n),
            b: b.repeat(n),
            w,
        };
        let got = reference::render(&p, &mut src, FLAT);
        assert!(got.skipped.is_empty(), "{:?}", got.skipped);
        assert!(
            got.rgba8.chunks(4).all(|px| px == want),
            "{:?}",
            &got.rgba8[..4]
        );
    }
}

/// Slow motion, where blending matters: a 24 fps clip at speed 1/4 on a 30 fps timeline (source
/// time `k/120`) steps smoothly through its frames instead of holding each for five frames: a
/// flat grey clip whose frame `i` is `10·i` renders `10·24·s` at every timeline frame (within
/// one code); without blending it holds. Source times walked backwards (the model has no
/// reversed clips; a plan may ask times in any order) bring the same frames back in reverse.
#[test]
fn slow_motion_and_backwards_source_times() {
    let mut src = Clips::with(vec![("g", grey_clip())]);
    let at = |src: &mut Clips, k: i64, blend: bool| {
        grey(&render(
            &plan(16, 8, vec![clip("c1", "g", r(k, 120), blend)]),
            src,
            FLAT,
        ))
    };
    let mut forward = Vec::new();
    for k in 0..=40 {
        let got = at(&mut src, k, true);
        let want = 240.0 * k as f64 / 120.0;
        assert!(
            (f64::from(got) - want).abs() <= 1.0,
            "k {k}: {got} vs {want}"
        );
        forward.push(got);
        // Unblended: the nearest frame's code.
        let held = at(&mut src, k, false);
        assert_eq!(
            held,
            10 * frame_at(&grey_clip().table, r(k, 120)).index as u8
        );
    }
    assert!(forward.windows(2).all(|w| w[0] < w[1]), "{forward:?}");
    let backwards: Vec<u8> = (0..=40).map(|k| at(&mut src, 40 - k, true)).collect();
    forward.reverse();
    assert_eq!(backwards, forward);
}

/// A VFR source blends by each pair's own spacing: frames at 0, 10, 40 and 41 ticks (of
/// 1/100 s) coded `5·pts` render `5·100·s` between them, and the last frame alone after its
/// pts; the first and last frames are exact.
#[test]
fn vfr_first_and_last_frames() {
    let vfr = Clip {
        table: table(100, &[10, 30, 1, 9]),
        size: FLAT,
        content: Content::Grey(5),
    };
    let mut src = Clips::with(vec![("v", vfr)]);
    for ticks in [0, 3, 5, 10, 13, 25, 39, 40, 41, 45, 49, 60] {
        let p = plan(16, 8, vec![clip("c1", "v", r(ticks, 100), true)]);
        let got = grey(&render(&p, &mut src, FLAT));
        let want = 5.0 * f64::from(ticks.min(41) as u32);
        assert!(
            (f64::from(got) - want).abs() <= 1.0,
            "tick {ticks}: {got} vs {want}"
        );
        if [0, 10, 40, 41, 45, 60].contains(&ticks) {
            let none = grey(&render(&unblended(&p), &mut src, FLAT));
            assert_eq!(got, none, "tick {ticks}: one frame");
        }
    }
}

/// The stage chain sees one picture: black and white frames at `w = 1/2` under a contrast of
/// 1 give the contrast of mid-grey (about 128), not the mix of the two contrasts (black 0 and
/// white 1.5 mixed: 191); the mask applies once, to the mix (its right half transparent). Two
/// identical frames blended are the frame itself under effects and a mask, bit for bit.
#[test]
fn blend_then_effects_and_mask() {
    let two = Clip {
        table: cfr(2, 1, 2),
        size: FLAT,
        content: Content::Grey(255),
    };
    let mut src = Clips::with(vec![("bw", two)]).matte("m", left_half(16, 8));
    let mut l = clip("c1", "bw", r(1, 4), true);
    l.effects = vec![with_params("fx1", "colorAdjust", &[("contrast", 1.0)])];
    let got = render(&plan(16, 8, vec![l.clone()]), &mut src, FLAT);
    let px = |r: &RenderOutput, x: u32| r.rgba8[(4 * x) as usize];
    assert!(
        (126..=130).contains(&px(&got, 0)),
        "contrast of the mix: {}",
        px(&got, 0)
    );
    l.mask = Some(mask("m"));
    let masked = render(&plan(16, 8, vec![l.clone()]), &mut src, FLAT);
    assert_eq!(px(&masked, 0), px(&got, 0), "inside the matte");
    assert_eq!(
        px(&masked, 15),
        0,
        "outside the matte: the black frame below"
    );
    // Two different frames with the same picture, at `w = 1/2`.
    let still = Clip {
        content: Content::Still(3),
        ..pattern_clip(3)
    };
    let mut src = Clips::with(vec![("a", still)]).matte("m", left_half(160, 90));
    let mut l = clip("c1", "a", r(11, 48), true);
    l.effects = vec![
        with_params(
            "fx1",
            "colorAdjust",
            &[("exposure", 0.5), ("saturation", 1.4)],
        ),
        with_params("fx2", "blur", &[("radius", 3.0)]),
    ];
    l.mask = Some(mask("m"));
    let p = plan(160, 90, vec![l]);
    let pairs = src.pairs;
    assert_eq!(
        render(&p, &mut src, PAT).rgba8,
        render(&unblended(&p), &mut src, PAT).rgba8
    );
    assert_eq!(src.pairs, pairs + 1);
}

/// Blending inside a nested group and on both sides of a crossfade: the clips mix their frames
/// there as at the top (a flat grey clip at `w = 1/2` is code 5 above its frame's), and the
/// group and the transition draw as they do with single frames.
#[test]
fn blend_in_groups_and_transitions() {
    let mut src = Clips::with(vec![("g", grey_clip())]);
    // Source time 41/48: between frames 20 (200) and 21 (210).
    let t = r(41, 48);
    let inner = clip("c1", "g", t, true);
    let in_group = plan(16, 8, vec![group("n1", FLAT, vec![inner.clone()])]);
    let got = render(&in_group, &mut src, FLAT);
    let flat = render(&plan(16, 8, vec![inner]), &mut src, FLAT);
    assert_eq!(flat.rgba8[0], 205);
    // The group is drawn at half scale in the middle: its centre texel is the clip's mix.
    let centre = (4 * (4 * 16 + 8)) as usize;
    assert_eq!(got.rgba8[centre], 205);
    // Crossfade at 1/2 between the blended clip (205) and the same clip at frame 10 (100).
    let mut out = clip("c1", "g", t, true);
    out.transition = Some(transition("crossfade", "linear", 0.5, "out"));
    let mut inc = clip("c2", "g", r(10, 24), true);
    inc.transition = Some(transition("crossfade", "linear", 0.5, "in"));
    let x = render(&plan(16, 8, vec![out, inc]), &mut src, FLAT);
    let v = grey(&x);
    assert!(
        (152..=153).contains(&v),
        "the crossfade of 205 and 100: {v}"
    );
}

/// A pair whose frames differ in size (a stream that changed resolution) draws its nearer
/// frame alone (`b` past `w = 1/2`, else `a`, as `frame_at` breaks ties); a pair with `w = 0`
/// draws `a` whatever `b` is.
#[test]
fn mismatched_pair_draws_the_nearer_frame() {
    struct Odd {
        a: Vec<u8>,
        b: Vec<u8>,
        w: f32,
    }
    impl PictureProvider for Odd {
        fn picture(&mut self, _: &Layer) -> Result<Picture<'_>, LayerIssue> {
            unreachable!()
        }
        fn frame_pair(&mut self, _: &Layer) -> Result<FramePair<'_>, LayerIssue> {
            let pic = |data, size| {
                Picture::Rgba(RgbaPicture {
                    size,
                    data,
                    colour: RgbaColour::Rec709Encoded,
                    display: size,
                })
            };
            Ok(FramePair {
                a: pic(&self.a, FLAT),
                b: pic(&self.b, Size::new(8, 4)),
                w: self.w,
            })
        }
    }
    let p = plan(16, 8, vec![clip("c1", "a", r(0, 1), true)]);
    for (w, want) in [(0.0, 40), (0.25, 40), (0.5, 40), (0.75, 200)] {
        let mut src = Odd {
            a: [40, 40, 40, 255].repeat(128),
            b: [200, 200, 200, 255].repeat(32),
            w,
        };
        let got = reference::render(&p, &mut src, FLAT);
        assert!(got.skipped.is_empty(), "{:?}", got.skipped);
        assert_eq!(grey(&got), want, "w {w}");
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Golden {
    render_version: u32,
    hashes: BTreeMap<String, String>,
}

/// The pattern cases the T0 hashes and the T1 comparison cover: two frame-id patterns at
/// `w = 1/2`; speed 1/4 at four timeline frames; a VFR pair; with effects and a mask; inside a
/// group; on both sides of a crossfade.
fn pattern_cases() -> Vec<(String, FramePlan)> {
    let mut out = Vec::new();
    let one = |l: Layer| plan(160, 90, vec![l]);
    out.push((
        "pattern-half".to_string(),
        one(clip("c1", "a", r(1, 48), true)),
    ));
    for k in 1..=4 {
        out.push((
            format!("slow-quarter@{k}/120"),
            one(clip("c1", "a", r(k, 120), true)),
        ));
    }
    out.push(("vfr".into(), one(clip("c1", "v", r(60, 1000), true))));
    let mut fx = clip("c1", "a", r(7, 60), true);
    fx.effects = vec![
        with_params(
            "fx1",
            "colorAdjust",
            &[("exposure", 0.5), ("contrast", 0.3)],
        ),
        with_params("fx2", "blur", &[("radius", 4.0)]),
    ];
    fx.mask = Some(MaskPlan {
        feather: 3.0,
        choke: 1.0,
        ..mask("m")
    });
    out.push(("effects-mask".into(), one(fx)));
    out.push((
        "group".into(),
        plan(
            160,
            90,
            vec![
                clip("c0", "b", r(0, 1), false),
                group("n1", PAT, vec![clip("c1", "a", r(3, 40), true)]),
            ],
        ),
    ));
    let mut a = clip("c1", "a", r(3, 40), true);
    a.transition = Some(transition("dissolve", "linear", 0.4, "out"));
    let mut b = clip("c2", "b", r(1, 30), true);
    b.transition = Some(transition("dissolve", "linear", 0.4, "in"));
    out.push(("dissolve".into(), plan(160, 90, vec![a, b])));
    out
}

/// The pattern cases' clips (`a`, `b`: 24 fps; `v`: VFR) and matte (`m`: its left half).
fn pattern_clips() -> Clips {
    let vfr = Clip {
        table: table(1000, &[40, 7, 90, 33, 41]),
        size: PAT,
        content: Content::Pattern(11),
    };
    Clips::with(vec![
        ("a", pattern_clip(7)),
        ("b", pattern_clip(9)),
        ("v", vfr),
    ])
    .matte("m", left_half(160, 90))
}

/// Corpus project 24 (a blended 24 fps clip on a 30 fps timeline beside an unblended one, a
/// blended clip at speed 1/2, an image, a blended clip in a nested item) through the corpus
/// provider, whose pairs come from `frame_pair_at` on its CFR tables.
fn corpus_plans() -> Vec<(String, FramePlan, fin_core::Project)> {
    let doc: serde_json::Value = serde_json::from_str(CORPUS_24).unwrap();
    let project = upcast_snapshot(doc["project"].clone()).unwrap();
    let timeline = doc["timeline"].as_str().unwrap().to_string();
    doc["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            let t: Rational = t.as_str().unwrap().parse().unwrap();
            let plan = eval_frame(&project, &timeline, t, None).unwrap();
            (format!("24-frame-blend@{t}"), plan, project.clone())
        })
        .collect()
}

/// The corpus output (a 1920 × 1080 timeline).
const CORPUS_OUT: Size = Size {
    width: 192,
    height: 108,
};

/// Two frame-id patterns at `w = 1/2` and the other pattern cases, and corpus project 24's
/// frames: T0 hashes in `golden/frame_blend.json` (`FIN_BLESS_T0` re-blesses it). Each blended
/// case differs from its unblended render (the blend shows).
#[test]
fn blend_reference_t0() {
    let mut got = BTreeMap::new();
    for (name, p) in pattern_cases() {
        let mut src = pattern_clips();
        let r = render(&p, &mut src, PAT);
        assert!(src.pairs > 0, "{name}: blended");
        let none = render(&unblended(&p), &mut src, PAT);
        assert_ne!(r.rgba8, none.rgba8, "{name}: the blend shows");
        if let Ok(dir) = std::env::var("FIN_REFERENCE_PNG") {
            common::write_png(&dir, &name, PAT, &r.rgba8);
        }
        got.insert(name, blake3::hash(&r.rgba8).to_hex().to_string());
    }
    let mut blended = 0;
    for (name, p, project) in corpus_plans() {
        let r = reference::render(&p, &mut Corpus::new(&project), CORPUS_OUT);
        assert!(r.skipped.is_empty(), "{name}: {:?}", r.skipped);
        let none = reference::render(&unblended(&p), &mut Corpus::new(&project), CORPUS_OUT);
        blended += usize::from(none.rgba8 != r.rgba8);
        got.insert(name, blake3::hash(&r.rgba8).to_hex().to_string());
    }
    assert!(blended >= 1, "the corpus blends ({blended} frames)");
    if matches!(
        std::env::var("FIN_BLESS_T0").as_deref(),
        Ok("1" | "same-version")
    ) {
        let doc = json!({ "renderVersion": RENDER_VERSION, "hashes": got });
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/frame_blend.json");
        std::fs::write(path, serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
        return;
    }
    let golden: Golden = serde_json::from_str(GOLDEN).unwrap();
    assert_eq!(
        golden.hashes, got,
        "T0 hashes moved: bump RENDER_VERSION and re-bless with FIN_BLESS_T0=1"
    );
    assert_eq!(
        golden.render_version, RENDER_VERSION,
        "re-bless after a bump"
    );
}

/// The bound the walk charges for one blended flat clip in a 16 × 8 frame: the frame's pair
/// and output, both frames' uploads, the draw's intermediates and the mix's two ingested
/// frames.
fn blend_bound() -> u64 {
    use fin_compositor::memory::{
        OUT_TEXEL, blend_bytes, chain_bytes, pair_bytes, px, upload_bytes,
    };
    let frame = pair_bytes(FLAT) + px(FLAT) * OUT_TEXEL;
    let draw = chain_bytes(FLAT) + px(FLAT) * fin_compositor::memory::ACC_TEXEL;
    frame + 2 * upload_bytes(FLAT) + draw + blend_bytes(FLAT)
}

/// The second frame's upload and the mix's targets are charged in the walk's bound: at exactly
/// the bound the blended clip draws, a byte under it is refused `MEDIA_LIMIT {limit:
/// gpuMemory}` (not drawn) before anything is allocated, in the reference as on the GPU (whose
/// pool hands out at most the cap); the same clip unblended fits a byte under it.
#[test]
fn blend_memory_is_charged() {
    use fin_compositor::memory::testing::with_caps;
    let bound = blend_bound();
    let p = plan(16, 8, vec![clip("c1", "g", r(41, 48), true)]);
    #[cfg(not(target_os = "wasi"))]
    let gpu = fin_compositor::AdapterChoice::from_env()
        .ok()
        .and_then(|c| fin_compositor::Gpu::new(c).ok());
    for (plan, cap, refused) in [
        (&p, bound, false),
        (&p, bound - 1, true),
        (&unblended(&p), bound - 1, false),
    ] {
        let src = || Clips::with(vec![("g", grey_clip())]);
        let r = with_caps(cap, cap, || reference::render(plan, &mut src(), FLAT));
        let over: Vec<_> = r
            .skipped
            .iter()
            .map(|k| {
                (
                    k.item.as_str(),
                    k.code.as_str(),
                    k.details["limit"].clone(),
                    k.drawn,
                )
            })
            .collect();
        let want = if refused {
            vec![("c1", "MEDIA_LIMIT", json!("gpuMemory"), false)]
        } else {
            vec![]
        };
        assert_eq!(over, want, "cap {cap}");
        #[cfg(not(target_os = "wasi"))]
        if let Some(gpu) = &gpu {
            let (got, peak) = with_caps(cap, cap, || {
                let mut c = fin_compositor::Compositor::new(gpu);
                let got = c.render(gpu, plan, &mut src(), FLAT).unwrap();
                (got, c.pool_stats().peak)
            });
            assert_eq!(got.skipped, r.skipped, "cap {cap}: the GPU");
            assert!(peak <= cap, "{peak} > {cap}");
            let m = fin_compositor::compare::t1(&r.rgba8, &got.rgba8);
            assert!(fin_compositor::compare::passes(&m), "cap {cap}: {m:?}");
        }
    }
    #[cfg(not(target_os = "wasi"))]
    assert!(
        gpu.is_some() || std::env::var("FIN_REQUIRE_GPU").as_deref() != Ok("1"),
        "FIN_REQUIRE_GPU=1 but there is no adapter"
    );
}

/// A fresh provider for each render.
#[cfg(not(target_os = "wasi"))]
type Provider = Box<dyn Fn() -> Box<dyn PictureProvider>>;

/// The GPU within T1 of the reference on every blend case, and at `w = 0` bit-exact to its own
/// unblended render.
#[cfg(not(target_os = "wasi"))]
#[test]
fn blend_within_t1() {
    use fin_compositor::compare::{passes, t1};
    use fin_compositor::{AdapterChoice, Compositor, Gpu};

    let choice = AdapterChoice::from_env().expect("FIN_GPU");
    let gpu = match Gpu::new(choice) {
        Ok(g) => g,
        Err(e) => {
            assert!(
                std::env::var("FIN_REQUIRE_GPU").as_deref() != Ok("1"),
                "FIN_REQUIRE_GPU=1 but there is no adapter for {choice:?}: {e}"
            );
            eprintln!("notice: no GPU adapter for {choice:?}, skipping ({e})");
            return;
        }
    };
    let mut c = Compositor::new(&gpu);
    let mut failed = Vec::new();
    let mut cases: Vec<(String, FramePlan, Provider, Size)> = Vec::new();
    for (name, p) in pattern_cases() {
        let make = || Box::new(pattern_clips()) as Box<dyn PictureProvider>;
        cases.push((name, p, Box::new(make), PAT));
    }
    for k in [0, 1, 2, 7, 13] {
        let p = plan(16, 8, vec![clip("c1", "g", r(k, 120), true)]);
        let make = || Box::new(Clips::with(vec![("g", grey_clip())])) as Box<dyn PictureProvider>;
        cases.push((format!("grey@{k}/120"), p, Box::new(make), FLAT));
    }
    for (name, p, project) in corpus_plans() {
        let make = move || Box::new(Corpus::new(&project)) as Box<dyn PictureProvider>;
        cases.push((name, p, Box::new(make), CORPUS_OUT));
    }
    for (name, p, provider, out) in cases {
        let want = reference::render(&p, &mut *provider(), out);
        let got = c.render(&gpu, &p, &mut *provider(), out).unwrap();
        assert_eq!(got.skipped, want.skipped, "{name}");
        let m = t1(&want.rgba8, &got.rgba8);
        eprintln!(
            "{name:<32} psnr {:>7.2} dB  max {:>2}  over2 {:.5}",
            m.psnr, m.max_abs, m.over_2
        );
        if !passes(&m) {
            failed.push((name, m));
        }
    }
    // `w = 0` on the GPU: the frame without blending.
    for time in [r(0, 1), r(5, 24), r(-1, 24), r(10, 1)] {
        let p = plan(160, 90, vec![clip("c1", "a", time, true)]);
        let mut src = Clips::with(vec![("a", pattern_clip(7))]);
        let a = c.render(&gpu, &p, &mut src, PAT).unwrap();
        let b = c.render(&gpu, &unblended(&p), &mut src, PAT).unwrap();
        assert_eq!(a.rgba8, b.rgba8, "GPU at {time}");
    }
    assert!(
        failed.is_empty(),
        "outside T1 on {:?}: {failed:?}",
        gpu.info()
    );
}

/// `l` with the source range `in..out` (`source.in` and `source.out`, which eval writes for a
/// blended clip).
fn bounded(mut l: Layer, i: Rational, out: Rational) -> Layer {
    let s = l.source.as_mut().unwrap();
    (s.r#in, s.out) = (Some(i), Some(out));
    l
}

/// The out-point cases: a 24 fps pattern clip (every frame its own picture, so the frame after
/// the out-point is "the next shot") ending at 2 s, where frame 48 starts. Each source time
/// with the frame it must show alone, or `None` where the pair is inside the clip and blends.
fn out_point_cases() -> Vec<(Rational, Option<Rational>)> {
    vec![
        (r(95, 48), Some(r(47, 24))),
        (r(239, 120), Some(r(47, 24))),
        (r(191, 96), Some(r(47, 24))),
        (r(93, 48), None),
    ]
}

/// A blended clip never shows the source past its out-point (6D Decision 26, owner amendment
/// 2026-11-15): in its last frame interval, where `b` would be the first frame at the
/// out-point, the reference draws the last frame inside alone, bit for bit the unblended
/// frame; without the bound the same times ghost the next frame in. Two frames before the
/// out-point it still blends.
#[test]
fn blend_never_past_the_out_point() {
    let mut src = Clips::with(vec![("a", pattern_clip(7))]);
    let at = |src: &mut Clips, l: Layer| render(&plan(160, 90, vec![l]), src, PAT).rgba8;
    for (s, alone) in out_point_cases() {
        let got = at(
            &mut src,
            bounded(clip("c1", "a", s, true), r(0, 1), r(2, 1)),
        );
        let unbounded = at(&mut src, clip("c1", "a", s, true));
        match alone {
            Some(f) => {
                let want = at(&mut src, clip("c1", "a", f, false));
                assert!(got == want, "at {s}: the last frame inside, alone");
                assert!(
                    unbounded != want,
                    "at {s}: unbounded, the next frame ghosts in"
                );
            }
            None => {
                assert!(got == unbounded, "at {s}: the pair is inside");
                for f in [r(46, 24), r(47, 24)] {
                    assert!(got != at(&mut src, clip("c1", "a", f, false)), "at {s}");
                }
            }
        }
    }
}

/// The in-point cases: the same clip starting at `in` (the frame before it is "the previous
/// shot"), each as `(in, s, alone)`. `sourceIn = 61/30`, a 24 fps source on a 30 fps timeline:
/// at `s = 61/30` the unbounded pair is frames 48 (pts 2, before the in-point) and 49 at
/// `w = 4/5`, so 49 alone; an in-point before the midpoint of 48 and 49, where nearest-frame
/// sampling shows 48, still starts on 49; one timeline frame in, 49 and 50 blend.
fn in_point_cases() -> Vec<(Rational, Rational, Option<Rational>)> {
    vec![
        (r(61, 30), r(61, 30), Some(r(49, 24))),
        (r(193, 96), r(193, 96), Some(r(49, 24))),
        (r(61, 30), r(31, 15), None),
    ]
}

/// A blended clip never shows the source before its in-point (6D Decision 26, Owner question
/// 14): at its first source time, where `a` would be the frame before the in-point, the
/// reference draws the first frame inside alone, bit for bit the unblended frame, never frame
/// 48; without the bound the frame before ghosts in. Once both frames are inside it blends.
#[test]
fn blend_never_before_the_in_point() {
    let mut src = Clips::with(vec![("a", pattern_clip(7))]);
    let at = |src: &mut Clips, l: Layer| render(&plan(160, 90, vec![l]), src, PAT).rgba8;
    let before = at(&mut src, clip("c1", "a", r(2, 1), false));
    for (i, s, alone) in in_point_cases() {
        let got = at(&mut src, bounded(clip("c1", "a", s, true), i, r(4, 1)));
        let unbounded = at(&mut src, clip("c1", "a", s, true));
        assert!(got != before, "in {i} at {s}: frame 48 never shows");
        match alone {
            Some(f) => {
                let want = at(&mut src, clip("c1", "a", f, false));
                assert!(got == want, "in {i} at {s}: the first frame inside, alone");
                assert!(unbounded != want, "in {i} at {s}: unbounded, 48 ghosts in");
            }
            None => assert!(got == unbounded, "in {i} at {s}: the pair is inside"),
        }
    }
    // Nearest-frame sampling would show frame 48 at the second in-point.
    assert!(at(&mut src, clip("c1", "a", r(193, 96), false)) == before);
}

/// [`blend_never_past_the_out_point`] and [`blend_never_before_the_in_point`] on the GPU: the
/// frame alone, bit for bit the GPU's unblended frame, and every case within T1 of the
/// reference.
#[cfg(not(target_os = "wasi"))]
#[test]
fn blend_stays_in_the_source_range_gpu() {
    use fin_compositor::compare::{passes, t1};
    use fin_compositor::{AdapterChoice, Compositor, Gpu};

    let choice = AdapterChoice::from_env().expect("FIN_GPU");
    let gpu = match Gpu::new(choice) {
        Ok(g) => g,
        Err(e) => {
            assert!(
                std::env::var("FIN_REQUIRE_GPU").as_deref() != Ok("1"),
                "FIN_REQUIRE_GPU=1 but there is no adapter for {choice:?}: {e}"
            );
            eprintln!("notice: no GPU adapter for {choice:?}, skipping ({e})");
            return;
        }
    };
    let mut c = Compositor::new(&gpu);
    let mut src = Clips::with(vec![("a", pattern_clip(7))]);
    let ends = out_point_cases()
        .into_iter()
        .map(|(s, alone)| (r(0, 1), r(2, 1), s, alone));
    let starts = in_point_cases()
        .into_iter()
        .map(|(i, s, alone)| (i, r(4, 1), s, alone));
    for (i, o, s, alone) in ends.chain(starts) {
        let p = plan(160, 90, vec![bounded(clip("c1", "a", s, true), i, o)]);
        let got = c.render(&gpu, &p, &mut src, PAT).unwrap();
        let want = reference::render(&p, &mut src, PAT);
        assert_eq!(got.skipped, want.skipped, "{i}..{o} at {s}");
        let m = t1(&want.rgba8, &got.rgba8);
        assert!(passes(&m), "{i}..{o} at {s}: {m:?}");
        if let Some(f) = alone {
            let single = plan(160, 90, vec![clip("c1", "a", f, false)]);
            let single = c.render(&gpu, &single, &mut src, PAT).unwrap();
            assert!(
                got.rgba8 == single.rgba8,
                "GPU {i}..{o} at {s}: the frame inside, alone"
            );
        }
    }
}

/// A cut with a one-second crossfade between two blended clips of one 24 fps pattern source
/// on a 30 fps timeline: `c1` in slow motion (speed 1/2, source `0..1`) and `c2` (source
/// `3..5`), the window `3/2..5/2`.
fn handles_project() -> fin_core::Project {
    let clip = |id: &str, start: &str, source_in: &str, speed: &str| {
        json!({
            "id": id, "start": start, "duration": "2", "kind": "clip", "asset": "a1",
            "sourceIn": source_in, "speed": speed, "frameBlend": "blend"
        })
    };
    upcast_snapshot(json!({
        "id": "p1", "name": "Handles", "schemaVersion": 7, "rate": "30",
        "timelines": [{
            "id": "tl1", "name": "tl1", "rate": "30",
            "resolution": { "width": 160, "height": 90 },
            "tracks": [{
                "id": "t1", "kind": "video", "name": "T1",
                "items": [clip("c1", "0", "0", "1/2"), clip("c2", "2", "3", "1")],
                "transitions": [{
                    "id": "tr1", "between": ["c1", "c2"], "kind": "crossfade", "duration": "1"
                }]
            }]
        }],
        "assets": { "a1": {
            "id": "a1", "kind": "media", "path": "a1.bin", "fingerprint": "fp-a1",
            "duration": "10", "video": { "width": 160, "height": 90, "rate": "24" }
        } }
    }))
    .unwrap()
}

/// `p` with `f` applied to item `item`'s layer.
fn edited(p: &FramePlan, item: &str, f: impl Fn(&mut Layer)) -> FramePlan {
    let mut p = p.clone();
    p.layers.iter_mut().filter(|l| l.item == item).for_each(f);
    p
}

/// On a transition's handles the source range does not bound the pair (6D Decision 26, Owner
/// question 14): handle footage is shown deliberately. At 61/30 the outgoing slow-motion `c1`
/// is past its out-point (source 61/60, frames 24 and 25 at `w = 2/5`) and at 59/30 the
/// incoming `c2` is before its in-point (source 89/30, frames 71 and 72 at `w = 1/5`): each
/// blends its unbounded pair (the render equals the one with that side's range dropped, and
/// differs from the one with that side unblended), in the reference and on the GPU.
#[test]
fn blend_on_transition_handles() {
    #[cfg(not(target_os = "wasi"))]
    let gpu = fin_compositor::AdapterChoice::from_env()
        .ok()
        .and_then(|c| fin_compositor::Gpu::new(c).ok());
    let project = handles_project();
    let src = || Clips::with(vec![("a1", pattern_clip(7))]);
    for (t, handle, role, s) in [
        (r(61, 30), "c1", Role::Out, r(61, 60)),
        (r(59, 30), "c2", Role::In, r(89, 30)),
    ] {
        let p = eval_frame(&project, "tl1", t, None).unwrap();
        let l = p.layers.iter().find(|l| l.item == handle).unwrap();
        assert_eq!(l.transition.as_ref().map(|x| x.role), Some(role), "at {t}");
        let source = l.source.as_ref().unwrap();
        assert_eq!(source.time, s, "at {t}");
        let range = source.range().expect("a blended clip's range");
        assert!(!range.contains(&s), "at {t}: {handle} on its handle");
        let got = render(&p, &mut src(), PAT).rgba8;
        let unbounded = edited(&p, handle, |l| {
            let s = l.source.as_mut().unwrap();
            (s.r#in, s.out) = (None, None);
        });
        let single = edited(&p, handle, |l| l.frame_blend = FrameBlend::None);
        assert!(
            got == render(&unbounded, &mut src(), PAT).rgba8,
            "at {t}: the unbounded pair"
        );
        assert!(
            got != render(&single, &mut src(), PAT).rgba8,
            "at {t}: {handle} blends"
        );
        #[cfg(not(target_os = "wasi"))]
        if let Some(gpu) = &gpu {
            let mut c = fin_compositor::Compositor::new(gpu);
            let on_gpu = c.render(gpu, &p, &mut src(), PAT).unwrap();
            assert!(on_gpu.skipped.is_empty(), "{:?}", on_gpu.skipped);
            let want = reference::render(&p, &mut src(), PAT);
            let m = fin_compositor::compare::t1(&want.rgba8, &on_gpu.rgba8);
            assert!(fin_compositor::compare::passes(&m), "GPU at {t}: {m:?}");
        }
    }
    #[cfg(not(target_os = "wasi"))]
    assert!(
        gpu.is_some() || std::env::var("FIN_REQUIRE_GPU").as_deref() != Ok("1"),
        "FIN_REQUIRE_GPU=1 but there is no adapter"
    );
}

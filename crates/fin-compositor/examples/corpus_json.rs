//! The compositor corpus as JSON, for the browser parity suites (6F Task 21,
//! `packages/preview/harness/corpus.ts`): `cargo run --release -p fin-compositor --example
//! corpus_json -- <out dir>` writes `corpus.json` and `corpus.bin` there.
//!
//! Every case is a frame plan, its output size and start, and **the pictures its provider
//! answered**, recorded while the native CPU reference rendered it: each answer under the key the
//! in-page provider looks it up by (`fin-wasm`'s `core::parity`, which reads this format), so the
//! browser's GPU and its wasm reference draw exactly the pictures the native reference drew. The
//! groups:
//! - `6a`: the 6A corpus (`tests/corpus/*.json`, the frame-id patterns): T0 `golden/t0.json`;
//! - `pictures`: the picture cases (`common::pictures`, RGBA rasters, both starts): T0
//!   `golden/pictures.json`;
//! - `layers`: every eval corpus project (`fin-core/tests/eval_corpus/projects`) at each of its
//!   frames through the 6D corpus provider (`common::corpus`: patterns, rasters, mattes, LUTs,
//!   frame pairs), as `tests/corpus_layers.rs` renders them; masks, mask lists, groups,
//!   adjustment layers and frame blending included;
//! - `ends`: the transition stacks at progress 0 and 1 (`common::transitions::pro_cases`) with
//!   the side each must equal bit for bit (`A′` at 0, `B′` at 1).
//!
//! Each case carries the native reference's BLAKE3 (`native`) and skips. Picture bytes live in
//! `corpus.bin` (deduplicated); JSON entries name them as `[offset, length]`. Test tooling only.

#[path = "../tests/common/mod.rs"]
mod common;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use common::corpus::Corpus;
use common::pictures::{Rasters, picture_cases};
use common::transitions::{SIZE, gradient_rasters, pro_cases};
use fin_compositor::{
    FramePair, LayerIssue, Lut3d, MattePicture, Picture, PictureProvider, RgbaColour, Start,
    reference,
};
use fin_core::eval::{FramePlan, Layer, MaskPlan, eval_frame};
use fin_core::layout::TextMeasurer;
use fin_core::layout::testing::FakeMeasurer;
use fin_core::{Rational, Resolution, upcast_snapshot};
use fin_media::{RENDER_VERSION, Size};
use serde_json::{Value, json};

/// Fixed advances, as the eval corpus measures its caption cases.
static FAKE: FakeMeasurer = FakeMeasurer {
    missing: Vec::new(),
};

/// The picture bytes, deduplicated by BLAKE3.
#[derive(Default)]
struct Blob {
    bytes: Vec<u8>,
    seen: HashMap<[u8; 32], (usize, usize)>,
}

impl Blob {
    fn put(&mut self, data: &[u8]) -> Value {
        let h = *blake3::hash(data).as_bytes();
        let (off, len) = *self.seen.entry(h).or_insert_with(|| {
            let off = self.bytes.len();
            self.bytes.extend_from_slice(data);
            (off, data.len())
        });
        json!([off, len])
    }
}

/// The key of a layer's picture, as `fin-wasm`'s `core::parity::key` makes it.
fn key(kind: &str, l: &Layer) -> String {
    format!("{kind} {}@{}", l.item, l.local)
}

fn colour(c: RgbaColour) -> &'static str {
    match c {
        RgbaColour::Rec709Encoded => "rec709",
        RgbaColour::DisplayP3Encoded => "displayP3",
    }
}

fn picture(blob: &mut Blob, p: &Picture) -> Value {
    match p {
        Picture::Yuv(f) => {
            let planes: Vec<Value> = f.planes.iter().map(|d| blob.put(d)).collect();
            json!({ "yuv": {
                "format": f.format, "size": f.size, "strides": f.strides, "colour": f.colour,
                "hdr": f.hdr, "rotation": f.rotation, "pixelAspect": f.pixel_aspect,
                "display": f.display, "planes": planes,
            } })
        }
        Picture::Rgba(r) => json!({ "rgba": {
            "size": r.size, "colour": colour(r.colour), "display": r.display, "data": blob.put(r.data),
        } }),
        other => panic!("the corpus gives no {other:?} picture (not recordable)"),
    }
}

fn issue(e: &LayerIssue) -> Value {
    json!({ "issue": { "code": e.code, "details": e.details } })
}

/// A provider that answers as `inner` does and records every answer by key.
struct Recorder<'a> {
    inner: &'a mut dyn PictureProvider,
    blob: &'a mut Blob,
    got: BTreeMap<String, Value>,
}

impl PictureProvider for Recorder<'_> {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        let r = self.inner.picture(l);
        let v = match &r {
            Ok(p) => picture(self.blob, p),
            Err(e) => issue(e),
        };
        self.got.insert(key("picture", l), v);
        r
    }

    fn frame_pair(&mut self, l: &Layer) -> Result<FramePair<'_>, LayerIssue> {
        let r = self.inner.frame_pair(l);
        let v = match &r {
            Ok(p) => json!({ "pair": {
                "a": picture(self.blob, &p.a), "b": picture(self.blob, &p.b), "w": p.w,
            } }),
            Err(e) => issue(e),
        };
        self.got.insert(key("pair", l), v);
        r
    }

    fn matte(&mut self, l: &Layer, mask: &MaskPlan) -> Result<Arc<MattePicture>, LayerIssue> {
        let r = self.inner.matte(l, mask);
        let v = match &r {
            Ok(m) => {
                json!({ "matte": { "size": m.size, "range": m.range, "luma": self.blob.put(&m.luma) } })
            }
            Err(e) => issue(e),
        };
        let k = format!("{} {}@{}", key("matte", l), mask.matte, mask.time);
        self.got.insert(k, v);
        r
    }

    fn lut(&mut self, asset: &str) -> Result<Arc<Lut3d>, LayerIssue> {
        let r = self.inner.lut(asset);
        let v = match &r {
            Ok(t) => json!({ "lut": { "size": t.size, "domain": t.domain, "table": t.table } }),
            Err(e) => issue(e),
        };
        self.got.insert(format!("lut {asset}"), v);
        r
    }

    fn nest(&mut self, frame: Resolution, out: Size) {
        self.inner.nest(frame, out);
    }
}

fn start_name(s: Start) -> &'static str {
    match s {
        Start::OpaqueBlack => "opaqueBlack",
        Start::Transparent => "transparent",
    }
}

struct Out {
    blob: Blob,
    cases: Vec<Value>,
}

impl Out {
    /// Renders `plans` (the first is the case's own; `side`, when given, the one it must equal)
    /// through one recorder over `src`, and adds the case.
    #[allow(clippy::too_many_arguments)]
    fn case(
        &mut self,
        group: &str,
        name: String,
        plan: &FramePlan,
        side: Option<&FramePlan>,
        src: &mut dyn PictureProvider,
        out: Size,
        start: Start,
    ) {
        let mut rec = Recorder {
            inner: src,
            blob: &mut self.blob,
            got: BTreeMap::new(),
        };
        let r = reference::render_with(plan, &mut rec, out, start);
        let s = side.map(|p| reference::render_with(p, &mut rec, out, start));
        if let Some(s) = &s {
            assert_eq!(
                r.rgba8, s.rgba8,
                "{name}: the end is not its side, natively"
            );
        }
        let skipped: Vec<Value> = r
            .skipped
            .iter()
            .map(|k| {
                json!([
                    k.item,
                    k.code,
                    k.details["reason"].as_str().unwrap_or_default()
                ])
            })
            .collect();
        self.cases.push(json!({
            "group": group,
            "name": name,
            "out": [out.width, out.height],
            "start": start_name(start),
            "plan": plan,
            "side": side,
            "pictures": rec.got,
            "native": blake3::hash(&r.rgba8).to_hex().to_string(),
            "skipped": skipped,
        }));
    }
}

macro_rules! projects {
    ($($name:literal),* $(,)?) => {
        [$(($name, include_str!(concat!("../../fin-core/tests/eval_corpus/projects/", $name)))),*]
    };
}

/// The eval corpus, as `tests/corpus_layers.rs` lists it (that test checks the list is the
/// directory).
const PROJECTS: [(&str, &str); 25] = projects![
    "01-bezier-transform.json",
    "02-bezier-crop-opacity.json",
    "03-bezier-mask.json",
    "04-bezier-color-adjust.json",
    "05-bezier-lut-blur.json",
    "06-graphic-slots.json",
    "07-colour-keyframes.json",
    "08-audio-params-keyed.json",
    "09-transition-linear.json",
    "10-transition-equal-power.json",
    "11-speed-half.json",
    "12-speed-three-halves.json",
    "13-speed-ntsc.json",
    "14-nested-two-deep.json",
    "15-adjustment-layer.json",
    "16-blend-stack.json",
    "17-captions.json",
    "18-audio-fades-crossfades.json",
    "19-audio-mute-solo-nested.json",
    "20-mixed-reel.json",
    "21-audio-effects.json",
    "22-caption-animation.json",
    "23-fit.json",
    "24-frame-blend.json",
    "25-mask-list.json",
];

fn main() {
    let dir = std::env::args()
        .nth(1)
        .expect("usage: corpus_json <out dir>");
    std::fs::create_dir_all(&dir).unwrap();
    let mut o = Out {
        blob: Blob::default(),
        cases: Vec::new(),
    };
    for c in common::cases() {
        let (size, mut src) = (c.size(), c.patterns());
        o.case(
            "6a",
            c.name.clone(),
            &c.plan,
            None,
            &mut src,
            size,
            Start::OpaqueBlack,
        );
    }
    for mut c in picture_cases() {
        let src: &mut Rasters = &mut c.rasters;
        o.case(
            "pictures",
            c.name.clone(),
            &c.plan,
            None,
            src,
            c.out,
            c.start,
        );
    }
    for (name, text) in PROJECTS {
        let case: Value = serde_json::from_str(text).unwrap();
        let project = upcast_snapshot(case["project"].clone()).unwrap();
        let timeline = case["timeline"].as_str().unwrap();
        let measurer: Option<&dyn TextMeasurer> =
            case["measurer"].as_bool().unwrap_or(false).then_some(&FAKE);
        let times: Vec<Rational> = serde_json::from_value(case["frames"].clone()).unwrap();
        for t in times {
            let plan = eval_frame(&project, timeline, t, measurer).unwrap();
            let r = plan.resolution;
            let out = Size::new(r.width.div_ceil(10).max(1), r.height.div_ceil(10).max(1));
            let mut src = Corpus::new(&project);
            let label = format!("{}@{t}", name.trim_end_matches(".json"));
            o.case(
                "layers",
                label,
                &plan,
                None,
                &mut src,
                out,
                Start::OpaqueBlack,
            );
        }
    }
    for p in pro_cases(&[0.0, 1.0]) {
        let side = if p.p == 0.0 { &p.a } else { &p.b };
        let mut src = gradient_rasters();
        o.case(
            "ends",
            p.name.clone(),
            &p.plan,
            Some(side),
            &mut src,
            SIZE,
            Start::OpaqueBlack,
        );
    }
    let doc = json!({ "renderVersion": RENDER_VERSION, "cases": o.cases });
    std::fs::write(format!("{dir}/corpus.bin"), &o.blob.bytes).unwrap();
    std::fs::write(
        format!("{dir}/corpus.json"),
        serde_json::to_string(&doc).unwrap(),
    )
    .unwrap();
    eprintln!(
        "corpus_json: {} cases, {} picture bytes",
        o.cases.len(),
        o.blob.bytes.len()
    );
}

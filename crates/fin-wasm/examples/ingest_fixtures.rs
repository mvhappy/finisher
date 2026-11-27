//! The ingest harness's fixtures (6F Task 9, `packages/preview/harness/specs/ingest.spec.ts`),
//! generated in code: `cargo run --release -p fin-wasm --features parity --example
//! ingest_fixtures -- <out dir>`.
//!
//! Writes into `<out dir>`:
//! - `ingest.mp4`: an SVT-AV1 frame-id pattern clip (BT.709, limited range), one GOP;
//! - `ingest.json`: the clip's size and colour tags, every frame's I420 planes as dav1d decodes
//!   them (SHA-256 of Y, U and V packed without padding, the browser's must equal them: T3), and
//!   the plans the harness draws each frame with (a clip layer filling the frame; the same clip
//!   scaled, turned and faded, drawn smaller), with their output sizes;
//! - `ref-<frame>-<plan>.rgba`: the CPU reference (`fin_compositor::reference`) of each plan
//!   over each frame's dav1d planes, 8-bit RGBA: the oracle of the planes ingest (T1).

#[cfg(not(target_arch = "wasm32"))]
mod generate {
    use std::io::Cursor;
    use std::path::Path;

    use fin_codecs::fixture::{ClipSpec, pattern_clip};
    use fin_codecs::{DecoderConfig, ProbeResult, open_decoder};
    use fin_compositor::{LayerIssue, SourceFrame, SourceProvider, reference};
    use fin_container::{Demuxer, Limits};
    use fin_core::Rational;
    use fin_core::eval::{FramePlan, Layer};
    use fin_media::{ColourTags, PixelFormat, Rotation, Size};
    use fin_wasm::core::fonts::sha256_hex;
    use serde_json::{Value, json};

    const SIZE: Size = Size::new(320, 180);
    const FRAMES: u32 = 4;

    /// One decoded frame: tight I420 planes.
    struct Planes {
        data: Vec<u8>,
    }

    impl SourceProvider for Planes {
        fn frame(&mut self, _: &Layer) -> Result<SourceFrame<'_>, LayerIssue> {
            let (w, h) = (SIZE.width as usize, SIZE.height as usize);
            let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
            let (y, uv) = self.data.split_at(w * h);
            let (u, v) = uv.split_at(cw * ch);
            Ok(SourceFrame {
                format: PixelFormat::I420,
                size: SIZE,
                planes: [y, u, v],
                strides: [w, cw, cw],
                colour: ColourTags::BT709,
                hdr: None,
                rotation: Rotation::R0,
                pixel_aspect: Rational::from_int(1),
                display: None,
            })
        }
    }

    fn decoded(bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut demux =
            Demuxer::open(Cursor::new(bytes.to_vec()), &Limits::default()).expect("demux");
        let video = demux.video().cloned().expect("a video track");
        let mut dec = open_decoder(&DecoderConfig::new(&video), &ProbeResult::software_only())
            .expect("dav1d");
        let mut out = Vec::new();
        let take = |dec: &mut dyn fin_codecs::VideoDecoder, out: &mut Vec<Vec<u8>>| {
            while let Some(f) = dec.receive().expect("decode") {
                let mut packed = Vec::new();
                for p in &f.planes {
                    for r in 0..p.height {
                        packed.extend_from_slice(p.row(r, 1));
                    }
                }
                out.push(packed);
            }
        };
        let mut buf = Vec::new();
        for n in 0..video.sample_count() {
            demux
                .read_sample(video.track, n as u32, &mut buf)
                .expect("a sample");
            dec.send(&buf, n as i64).expect("send");
            take(dec.as_mut(), &mut out);
        }
        dec.finish().expect("finish");
        take(dec.as_mut(), &mut out);
        out
    }

    /// A clip layer of the fixture.
    fn clip(scale: f64, rotation: f64, opacity: f64, position: [f64; 2]) -> Value {
        json!({
            "item": "c1",
            "kind": "clip",
            "track": "V1",
            "local": "0",
            "source": { "asset": "clip", "time": "0" },
            "transform": { "position": position, "scale": [scale, scale], "rotation": rotation, "anchor": [0.5, 0.5] },
            "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
            "opacity": opacity,
            "blend": "normal",
        })
    }

    pub fn run(out: &Path) {
        std::fs::create_dir_all(out).expect("the output folder");
        let bytes = pattern_clip(&ClipSpec {
            frames: FRAMES,
            keyint: FRAMES,
            size: SIZE,
            rate: Rational::new(30, 1).expect("a rate"),
            colour: ColourTags::BT709,
            ..ClipSpec::default()
        })
        .expect("SVT-AV1 encodes the pattern");
        let frames = decoded(&bytes);
        assert_eq!(frames.len(), FRAMES as usize, "every frame decodes");
        std::fs::write(out.join("ingest.mp4"), &bytes).expect("write");
        let plans = [
            ("full", clip(1.0, 0.0, 1.0, [0.0, 0.0]), SIZE),
            (
                "placed",
                clip(0.62, 7.0, 0.85, [11.5, -6.25]),
                Size::new(256, 144),
            ),
        ];
        let mut listed = Vec::new();
        for (name, layer, size) in &plans {
            let plan = json!({
                "timeline": "ingest",
                "t": "0",
                "resolution": { "width": SIZE.width, "height": SIZE.height },
                "layers": [layer],
            });
            let parsed: FramePlan = serde_json::from_value(plan.clone()).expect("a plan");
            for (i, data) in frames.iter().enumerate() {
                let r = reference::render(&parsed, &mut Planes { data: data.clone() }, *size);
                assert!(r.skipped.is_empty(), "{name}: drawn");
                std::fs::write(out.join(format!("ref-{i}-{name}.rgba")), &r.rgba8).expect("write");
            }
            listed.push(
                json!({ "name": name, "width": size.width, "height": size.height, "plan": plan }),
            );
        }
        let doc = json!({
            "file": "ingest.mp4",
            "width": SIZE.width,
            "height": SIZE.height,
            "colour": ColourTags::BT709,
            "frames": frames.iter().map(|f| sha256_hex(f)).collect::<Vec<_>>(),
            "plans": listed,
        });
        std::fs::write(
            out.join("ingest.json"),
            serde_json::to_vec_pretty(&doc).expect("json"),
        )
        .expect("write");
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let out = std::env::args()
        .nth(1)
        .expect("usage: ingest_fixtures <out dir>");
    generate::run(std::path::Path::new(&out));
}

#[cfg(target_arch = "wasm32")]
fn main() {}

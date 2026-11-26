//! The decode harness's fixtures (6F Task 13, `packages/preview/harness/specs/decode.spec.ts`),
//! generated in code: `cargo run --release -p fin-wasm --example decode_fixtures -- <out dir>`.
//!
//! Writes into `<out dir>`:
//! - `a.mp4`, `b.mp4`: SVT-AV1 frame-id pattern clips (`moov` first, as proxies are), CFR, one
//!   frame per original frame; `a.mp4` is also the proxy of the frame-id row;
//! - `table.bin`: the sample table of a VFR original of as many frames as `a.mp4` (durations of
//!   1, 1, 2, 1, 3 frame lengths), what that proxy's cache entry stores;
//! - `decode.json`: for each clip, every frame's I420 planes as dav1d decodes them (SHA-256 of
//!   Y, U and V packed without padding) and the frame id read from them; and the frame-id row's
//!   probe times (each midpoint between two of the original's frames, a millionth of a tick before and
//!   after it, and the first frame's time) with the frame `fin_media::frame_at` gives for each.
//!
//! T3 holds the browser's AV1 decode to these planes byte for byte (AV1 decoding is normative).

#[cfg(not(target_arch = "wasm32"))]
mod generate {
    use std::io::Cursor;
    use std::path::Path;

    use fin_codecs::fixture::{ClipSpec, pattern_clip};
    use fin_codecs::{DecoderConfig, ProbeResult, open_decoder};
    use fin_container::{Demuxer, Limits};
    use fin_core::Rational;
    use fin_media::testing::read_id_y;
    use fin_media::{Size, frame_at, table_bin};
    use fin_wasm::core::fonts::sha256_hex;
    use serde_json::{Value, json};

    struct Clip {
        name: &'static str,
        frames: u32,
        keyint: u32,
        size: Size,
        rate: i64,
    }

    const CLIPS: [Clip; 2] = [
        Clip {
            name: "a",
            frames: 24,
            keyint: 8,
            size: Size::new(192, 108),
            rate: 30,
        },
        Clip {
            name: "b",
            frames: 12,
            keyint: 12,
            size: Size::new(160, 90),
            rate: 25,
        },
    ];

    fn clip(c: &Clip, vfr: bool) -> Vec<u8> {
        pattern_clip(&ClipSpec {
            frames: c.frames,
            keyint: c.keyint,
            size: c.size,
            rate: Rational::new(c.rate, 1).expect("a rate"),
            vfr,
            ..ClipSpec::default()
        })
        .expect("SVT-AV1 encodes the pattern")
    }

    /// Every frame as dav1d gives it: `{sha256, id}` of its packed I420 planes.
    fn decoded(bytes: &[u8]) -> Vec<Value> {
        let mut demux =
            Demuxer::open(Cursor::new(bytes.to_vec()), &Limits::default()).expect("demux");
        let video = demux.video().cloned().expect("a video track");
        let mut dec = open_decoder(&DecoderConfig::new(&video), &ProbeResult::software_only())
            .expect("dav1d");
        let mut out = Vec::new();
        let take = |dec: &mut dyn fin_codecs::VideoDecoder, out: &mut Vec<Value>| {
            while let Some(f) = dec.receive().expect("decode") {
                let mut packed = Vec::new();
                for p in &f.planes {
                    for r in 0..p.height {
                        packed.extend_from_slice(p.row(r, 1));
                    }
                }
                let p0 = &f.planes[0];
                let y = &packed[..(p0.width * p0.height) as usize];
                let id = read_id_y(y, p0.width, p0.height);
                out.push(json!({ "sha256": sha256_hex(&packed), "id": id, "width": p0.width, "height": p0.height }));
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

    pub fn run(out: &Path) {
        std::fs::create_dir_all(out).expect("the output folder");
        let mut fixtures = Vec::new();
        for c in &CLIPS {
            let bytes = clip(c, false);
            let frames = decoded(&bytes);
            assert_eq!(
                frames.len(),
                c.frames as usize,
                "{}: every frame decodes",
                c.name
            );
            std::fs::write(out.join(format!("{}.mp4", c.name)), &bytes).expect("write");
            fixtures.push(json!({ "file": format!("{}.mp4", c.name), "width": c.size.width, "height": c.size.height, "frames": frames }));
        }
        // The original the proxy `a.mp4` stands for: VFR, so the midpoints are uneven.
        let original = clip(&CLIPS[0], true);
        let d = Demuxer::open(Cursor::new(original), &Limits::default()).expect("demux");
        let table = d.video().expect("a video track").table.clone();
        assert_eq!(table.len(), CLIPS[0].frames as usize);
        std::fs::write(out.join("table.bin"), table_bin::encode(&table)).expect("write");
        let ts = table.timescale() as i64;
        let f = table.frames();
        let mut probes = Vec::new();
        let mut probe = |label: String, num: i64, den: i64| {
            let at = frame_at(&table, Rational::new(num, den).expect("a time"));
            probes.push(json!({ "label": label, "num": num, "den": den, "index": at.index, "outOfRange": at.out_of_range }));
        };
        probe("first".into(), f[0].pts, ts);
        for i in 0..f.len() - 1 {
            let twice = f[i].pts + f[i + 1].pts;
            probe(format!("mid {i}"), twice, 2 * ts);
            probe(
                format!("before mid {i}"),
                twice * 500_000 - 1,
                1_000_000 * ts,
            );
            probe(
                format!("after mid {i}"),
                twice * 500_000 + 1,
                1_000_000 * ts,
            );
        }
        let doc = json!({ "fixtures": fixtures, "frameIds": { "proxy": "a.mp4", "table": "table.bin", "probes": probes } });
        std::fs::write(
            out.join("decode.json"),
            serde_json::to_vec_pretty(&doc).expect("json"),
        )
        .expect("write");
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let out = std::env::args()
        .nth(1)
        .expect("usage: decode_fixtures <out dir>");
    generate::run(std::path::Path::new(&out));
}

#[cfg(target_arch = "wasm32")]
fn main() {}

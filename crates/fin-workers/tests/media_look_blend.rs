//! Frame blending in `media.look` (6D Task 28, Decision 26): a clip with `frameBlend: blend`
//! is drawn from the two frames around its source time, both decoded through the warm
//! worker's open reader (or its `1080` proxy, which blends the same pair). GPU tests pick the
//! adapter with `FIN_GPU` and skip without one unless `FIN_REQUIRE_GPU=1`.
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::support;

use std::fs::File;

use fin_codecs::{DecodedFrame, FrameReader};
use fin_compositor::{FramePair, LayerIssue, Picture, PictureProvider, SourceFrame, compare};
use fin_container::Limits;
use fin_core::eval::Layer;
use fin_core::{FrameBlend, ItemBody, Rational};
use fin_jobs::HostMsg;
use fin_media::frame_pair_at;
use fin_media::jobs::{LookResult, LookSource, RenderManifest};
use fin_media::testing::{Rect, read_id_rgba};
use media_support::{
    Fixture, OUT, gpu_or_skip, make_proxy, psnr_rgb, r, read_png, ssim_luma, worker_env,
};
use support::{Proc, no_calls, spawn_with};

/// `fx` with its AV1 clip blended.
fn blended(mut fx: Fixture) -> Fixture {
    for t in &mut fx.project.timelines {
        for track in &mut t.tracks {
            for item in &mut track.items {
                if matches!(&item.body, ItemBody::Clip { asset, .. } if *asset == fx.av1_id) {
                    item.common.frame_blend = FrameBlend::Blend;
                }
            }
        }
    }
    assert!(
        fx.plan(r("1/60")).layers[0].frame_blend == FrameBlend::Blend,
        "the clip is blended"
    );
    fx
}

/// A look of `fx` at `at` with `manifest` through a fresh warm worker: the result and each
/// frame's pixels.
fn look_at(fx: &Fixture, manifest: &RenderManifest, at: &[Rational]) -> (LookResult, Vec<Vec<u8>>) {
    let job = fx.job(Some(manifest));
    let params = fx.params(at);
    let mut p: Proc = spawn_with(&["media", "--warm"], &worker_env());
    assert!(p.hello().warm);
    let start = job.start(
        "media.look",
        serde_json::to_value(&params).unwrap(),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    );
    p.send(&HostMsg::Start(start));
    let run = p.drive(no_calls);
    let res: LookResult = serde_json::from_value(run.result().clone()).unwrap();
    let pixels = res
        .frames
        .iter()
        .map(|f| read_png(&job.out().join(&f.file)).1)
        .collect();
    (res, pixels)
}

/// The CPU reference's blended frames: the AV1 clip's pair (`frame_pair_at` on its own table),
/// decoded by a `FrameReader` of its own.
struct Pairs {
    reader: FrameReader<File>,
    held: Option<DecodedFrame>,
}

impl Pairs {
    fn new(fx: &Fixture) -> Pairs {
        let reader = FrameReader::open(
            File::open(&fx.av1).unwrap(),
            &Limits::default(),
            &fin_codecs::ProbeResult::software_only(),
        )
        .unwrap();
        Pairs { reader, held: None }
    }
}

impl PictureProvider for Pairs {
    fn picture(&mut self, _: &Layer) -> Result<Picture<'_>, LayerIssue> {
        unreachable!("the clip is blended")
    }

    fn frame_pair(&mut self, l: &Layer) -> Result<FramePair<'_>, LayerIssue> {
        let s = l.source.as_ref().unwrap();
        let p = frame_pair_at(self.reader.table(), s.time, s.range());
        let video = self.reader.info().video.clone().unwrap();
        let a = self.held.insert(self.reader.frame(p.a).unwrap().clone());
        let b = self.reader.frame(p.b).unwrap();
        let [a, b] = [&*a, b].map(|f| {
            Picture::Yuv(SourceFrame {
                format: f.format,
                size: f.size,
                planes: [&f.planes[0].data, &f.planes[1].data, &f.planes[2].data],
                strides: [f.planes[0].stride, f.planes[1].stride, f.planes[2].stride],
                colour: video.colour.resolve_defaults(f.size.height),
                hdr: video.hdr,
                rotation: video.rotation,
                pixel_aspect: video.pixel_aspect,
                display: None,
            })
        });
        Ok(FramePair {
            a,
            b,
            w: p.weight(),
        })
    }
}

fn frame_id(rgba: &[u8]) -> Option<u32> {
    let whole = Rect {
        x: 0.0,
        y: 0.0,
        width: OUT.width as f64,
        height: OUT.height as f64,
    };
    read_id_rgba(rgba, OUT.width, OUT.height, whole)
}

/// Times on the 30 fps clip: halfway between frames 0 and 1, a third of the way from 3 to 4,
/// and exactly on frame 1 and frame 30 (`w = 0`).
fn times() -> Vec<Rational> {
    vec![r("1/60"), r("1/9"), r("1/30"), r("1")]
}

/// A blended look mixes the two decoded frames (within T1 of the CPU reference over the same
/// pair) and differs from the unblended look between frames; on a frame's pts it is the
/// unblended look, byte for byte, with the frame's own id.
#[test]
fn look_blends_both_frames_through_the_open_reader() {
    if !gpu_or_skip("look_blends_both_frames_through_the_open_reader") {
        return;
    }
    let plain = Fixture::new();
    let fx = blended(Fixture::new());
    let (res, pixels) = look_at(&fx, &fx.manifest(), &times());
    let (_, unblended) = look_at(&plain, &plain.manifest(), &times());
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    for (i, &t) in times().iter().enumerate() {
        let plan = fx.plan(t);
        let want = fin_compositor::reference::render(&plan, &mut Pairs::new(&fx), OUT);
        assert!(want.skipped.is_empty(), "{:?}", want.skipped);
        let m = compare::t1(&pixels[i], &want.rgba8);
        assert!(compare::passes(&m), "T1 at {t}: {m:?}");
        if i < 2 {
            assert_ne!(pixels[i], unblended[i], "at {t}: the blend shows");
        } else {
            assert_eq!(pixels[i], unblended[i], "at {t}: one frame");
            assert_eq!(frame_id(&pixels[i]), Some([1, 30][i - 2]), "at {t}");
        }
    }
}

/// The proxy keeps one frame per original frame, so a blended look from it blends the same
/// pair with the same weight: it agrees with the blended look from the original within the
/// proxy floors (as unblended looks do, `media_look.rs`), and is a blend there too.
#[test]
fn proxy_blends_same_pair() {
    if !gpu_or_skip("proxy_blends_same_pair") {
        return;
    }
    let fx = blended(Fixture::new());
    let proxy = make_proxy(&fx);
    let (from_proxy, a) = look_at(&fx, &fx.manifest_with(&proxy), &times());
    let (from_original, b) = look_at(&fx, &fx.manifest(), &times());
    let plain_fx = Fixture::new();
    let (name, bound) = proxy.bound();
    plain_fx.bind(name, bound);
    let (_, plain) = look_at(&plain_fx, &fx.manifest_with(&proxy), &times());
    for (i, (pf, of)) in from_proxy
        .frames
        .iter()
        .zip(&from_original.frames)
        .enumerate()
    {
        assert_eq!(
            (pf.source, of.source),
            (LookSource::Proxy, LookSource::Original),
            "frame {i}"
        );
        assert!(pf.proxy_fallbacks.is_empty(), "{:?}", pf.proxy_fallbacks);
        let db = psnr_rgb(&a[i], &b[i]);
        assert!(db >= 32.0, "frame {i}: {db:.2} dB");
        let ssim = ssim_luma(&a[i], &b[i], OUT.width);
        assert!(ssim >= 0.90, "frame {i}: SSIM {ssim:.4}");
        if i < 2 {
            assert_ne!(a[i], plain[i], "frame {i}: the proxy blends");
        } else {
            assert_eq!(a[i], plain[i], "frame {i}: one proxy frame");
        }
    }
}

/// The blended clip ends at 2 s (`sourceOut`), where the 64-frame source goes on with frame 60
/// (a different picture: the next shot). In its last frame interval the look shows frame 59
/// alone, byte for byte the unblended look of frame 59, even where nearest-frame sampling
/// would cross to frame 60 (6D Decision 26, owner amendment 2026-11-15); two frames before
/// the end it still blends. From the original and from the proxy alike.
#[test]
fn look_never_shows_past_the_out_point() {
    if !gpu_or_skip("look_never_shows_past_the_out_point") {
        return;
    }
    let plain = Fixture::new();
    let fx = blended(Fixture::new());
    assert_eq!(
        fx.plan(r("119/60")).layers[0].source.as_ref().unwrap().out,
        Some(r("2"))
    );
    // 179/90 is two thirds of the way to frame 60 (nearest-frame shows 60); 119/60 halfway;
    // 117/60 between frames 58 and 59, inside the clip.
    let at = [r("179/90"), r("119/60"), r("117/60"), r("59/30")];
    let proxy = make_proxy(&fx);
    let (name, bound) = proxy.bound();
    plain.bind(name, bound);
    for manifest in [fx.manifest(), fx.manifest_with(&proxy)] {
        let (res, pixels) = look_at(&fx, &manifest, &at);
        let (_, unblended) = look_at(&plain, &manifest, &at);
        assert!(res.skipped.is_empty(), "{:?}", res.skipped);
        let source = res.frames[0].source;
        for (i, &t) in at[..2].iter().enumerate() {
            assert!(
                pixels[i] == unblended[3],
                "{source:?} at {t}: frame 59 alone"
            );
        }
        assert!(
            pixels[2] != unblended[2],
            "{source:?}: the pair inside blends"
        );
        if source == LookSource::Original {
            assert_eq!(frame_id(&unblended[0]), Some(60), "nearest-frame crosses");
            assert_eq!(frame_id(&pixels[0]), Some(59));
            for (i, &t) in at.iter().enumerate() {
                let want =
                    fin_compositor::reference::render(&fx.plan(t), &mut Pairs::new(&fx), OUT);
                let m = compare::t1(&pixels[i], &want.rgba8);
                assert!(compare::passes(&m), "T1 at {t}: {m:?}");
            }
        }
    }
}

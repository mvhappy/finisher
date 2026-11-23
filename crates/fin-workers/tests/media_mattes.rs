//! Masks in `media.look` (6D Task 16): a clip masked by a `matte` asset (an AV1 pattern clip
//! of another size, decoded through the manifest's original and the open cache at the plan's
//! matte time) is drawn by the GPU compositor within T1 of the CPU reference over the same
//! pictures and matte; the matte's file gone draws the clip unmasked with a drawn
//! `MATTE_MISSING` skip.
// Tests build fixtures and read outputs by path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod media_support;
mod support;

use std::collections::HashMap;
use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;

use fin_codecs::FrameReader;
use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_compositor::{LayerIssue, MattePicture, Picture, PictureProvider, SourceFrame, compare};
use fin_container::Limits;
use fin_core::eval::{Layer, MaskPlan};
use fin_core::{
    AssetAdd, AssetKind, Mask, MaskSet, MemIds, Rational, SCHEMA_VERSION, Tx, VideoInfo,
    apply_internal,
};
use fin_jobs::HostMsg;
use fin_media::jobs::{LookResult, ManifestAsset, OriginalFile, RenderManifest};
use fin_media::{Size, frame_at};
use media_support::{Fixture, OUT, gpu_or_skip, r, read_png, worker_env};
use serde_json::Value;
use support::{Job, Proc, expect_of, no_calls, spawn_with};

const MATTE: Size = Size::new(160, 96);

/// The pattern fixture with its clip `c1` masked (choke 2, feather 6) by a matte asset.
struct MatteFixture {
    fx: Fixture,
    matte: PathBuf,
    matte_id: String,
}

impl MatteFixture {
    fn new() -> MatteFixture {
        let mut fx = Fixture::new();
        let matte = fx.dir.path().join("matte.mp4");
        let spec = ClipSpec {
            frames: 64,
            size: MATTE,
            keyint: 16,
            seed: 7,
            ..ClipSpec::default()
        };
        std::fs::write(&matte, pattern_clip(&spec).unwrap()).unwrap();
        let clip = fx.av1_id.clone();
        let item = fx.project.timelines[0].tracks[0]
            .items
            .iter()
            .find(|i| matches!(&i.body, fin_core::ItemBody::Clip { asset, .. } if *asset == clip))
            .unwrap()
            .id
            .clone();
        let ops = vec![
            AssetAdd {
                kind: AssetKind::Matte,
                ..AssetAdd::media(
                    "$m",
                    fin_core::AssetLocation::legacy(matte.to_str().unwrap()),
                    r("64/30"),
                    Some(VideoInfo {
                        width: MATTE.width,
                        height: MATTE.height,
                        rate: Rational::from_int(30),
                        display: None,
                        rotation: None,
                        pixel_aspect: None,
                    }),
                    None,
                    "fp-matte",
                )
            }
            .into(),
            MaskSet {
                item,
                mask: Mask {
                    matte: "$m".into(),
                    feather: 6.0,
                    choke: 2.0,
                    invert: false,
                },
                keyframes: Default::default(),
            }
            .into(),
        ];
        let tx = Tx {
            tx_id: "tx-matte".into(),
            author: "test".into(),
            branch: "main".into(),
            base_rev: 0,
            schema_version: SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops,
        };
        fx.project = apply_internal(&fx.project, &tx, &mut MemIds::after(&fx.project))
            .unwrap()
            .project;
        let matte_id = fx
            .project
            .assets
            .values()
            .find(|a| a.kind == AssetKind::Matte)
            .unwrap()
            .id
            .clone();
        MatteFixture {
            fx,
            matte,
            matte_id,
        }
    }

    fn manifest(&self) -> RenderManifest {
        let mut m = self.fx.manifest();
        let e = serde_json::to_value(expect_of(&self.matte)).unwrap();
        m.assets.push(ManifestAsset {
            asset: self.matte_id.clone(),
            kind: AssetKind::Matte,
            fingerprint: "fp-matte".into(),
            original: Some(OriginalFile {
                path: self.matte.to_str().unwrap().into(),
                size: e["size"].as_u64().unwrap(),
                mtime_ns: e["mtimeNs"].as_str().unwrap().into(),
                file_id: e.get("fileId").and_then(Value::as_str).map(str::to_owned),
            }),
            proxies: Vec::new(),
            refused: None,
        });
        m
    }

    /// The CPU reference at `t` over the same decoded clip frames and matte frames (`masked`:
    /// with the mask; else the plan's mask dropped).
    fn reference(&self, t: Rational, masked: bool) -> Vec<u8> {
        let mut src = Reference {
            paths: HashMap::from([
                (self.fx.av1_id.clone(), self.fx.av1.clone()),
                (self.matte_id.clone(), self.matte.clone()),
            ]),
            readers: HashMap::new(),
        };
        let mut plan = self.fx.plan(t);
        if !masked {
            plan.layers.iter_mut().for_each(|l| l.mask = None);
        }
        fin_compositor::reference::render(&plan, &mut src, OUT).rgba8
    }
}

struct Reference {
    paths: HashMap<String, PathBuf>,
    readers: HashMap<String, FrameReader<File>>,
}

impl Reference {
    fn reader(&mut self, asset: &str) -> &mut FrameReader<File> {
        if !self.readers.contains_key(asset) {
            let reader = FrameReader::open(
                File::open(&self.paths[asset]).unwrap(),
                &Limits::default(),
                &fin_codecs::ProbeResult::software_only(),
            )
            .unwrap();
            self.readers.insert(asset.to_string(), reader);
        }
        self.readers.get_mut(asset).unwrap()
    }
}

impl PictureProvider for Reference {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        let s = l.source.as_ref().unwrap();
        let reader = self.reader(&s.asset);
        let video = reader.info().video.clone().unwrap();
        let index = frame_at(reader.table(), s.time).index;
        let f = reader.frame(index).unwrap();
        Ok(Picture::Yuv(SourceFrame {
            format: f.format,
            size: f.size,
            planes: [&f.planes[0].data, &f.planes[1].data, &f.planes[2].data],
            strides: [f.planes[0].stride, f.planes[1].stride, f.planes[2].stride],
            colour: video.colour.resolve_defaults(f.size.height),
            hdr: video.hdr,
            rotation: video.rotation,
            pixel_aspect: video.pixel_aspect,
            display: None,
        }))
    }

    fn matte(&mut self, _: &Layer, m: &MaskPlan) -> Result<Arc<MattePicture>, LayerIssue> {
        let reader = self.reader(&m.matte);
        let video = reader.info().video.clone().unwrap();
        let index = frame_at(reader.table(), m.time).index;
        let f = reader.frame(index).unwrap();
        let (w, h) = (f.size.width as usize, f.size.height as usize);
        let p = &f.planes[0];
        let luma = (0..h)
            .flat_map(|y| p.data[y * p.stride..y * p.stride + w].iter().copied())
            .collect();
        Ok(Arc::new(MattePicture {
            size: f.size,
            luma,
            range: video.colour.resolve_defaults(f.size.height).range,
        }))
    }
}

fn look(fx: &MatteFixture, job: &Job, at: &[Rational]) -> LookResult {
    let mut p: Proc = spawn_with(&["media", "--warm"], &worker_env());
    assert!(p.hello().warm);
    let start = job.start(
        "media.look",
        serde_json::to_value(fx.fx.params(at)).unwrap(),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    );
    p.send(&HostMsg::Start(start));
    let run = p.drive(no_calls);
    serde_json::from_value(run.result().clone()).unwrap()
}

/// No skip; the masked clip is within T1 of the reference at two times, and the mask changes
/// the frame.
#[test]
fn look_draws_masked_clip() {
    if !gpu_or_skip("look_draws_masked_clip") {
        return;
    }
    let fx = MatteFixture::new();
    let times = [r("0"), r("1")];
    let plan = fx.fx.plan(r("1"));
    let mask = plan.layers[0].mask.as_ref().expect("c1 is masked");
    assert_eq!(
        (mask.matte.as_str(), mask.time),
        (fx.matte_id.as_str(), r("1"))
    );
    let job = fx.fx.job(Some(&fx.manifest()));
    let res = look(&fx, &job, &times);
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    for (frame, &t) in res.frames.iter().zip(&times) {
        let (size, rgba) = read_png(&job.out().join(&frame.file));
        assert_eq!(size, OUT);
        let t1 = compare::t1(&rgba, &fx.reference(t, true));
        assert!(compare::passes(&t1), "T1 at {t}: {t1:?}");
        assert_ne!(rgba, fx.reference(t, false), "the mask shows at {t}");
    }
}

/// The matte's file gone: the clip is drawn unmasked (within T1 of the unmasked reference) and
/// its one skip is the drawn part skip `MATTE_MISSING {item, matte, reason: open}`.
#[test]
fn matte_file_missing_draws_unmasked() {
    if !gpu_or_skip("matte_file_missing_draws_unmasked") {
        return;
    }
    let fx = MatteFixture::new();
    let times = [r("0")];
    let job = fx.fx.job(Some(&fx.manifest()));
    std::fs::remove_file(&fx.matte).unwrap();
    let res = look(&fx, &job, &times);
    assert_eq!(res.skipped.len(), 1, "{:?}", res.skipped);
    let s = &res.skipped[0];
    assert_eq!((s.code.as_str(), s.drawn), ("MATTE_MISSING", true));
    assert_eq!(s.details["matte"], fx.matte_id.as_str());
    assert_eq!(s.details["reason"], "open");
    let (_, rgba) = read_png(&job.out().join(&res.frames[0].file));
    let t1 = compare::t1(&rgba, &fx.reference(r("0"), false));
    assert!(compare::passes(&t1), "unmasked: {t1:?}");
}

//! Image layers in `media.look` (6D Task 13): a PNG with alpha over the pattern clip, decoded by
//! `fin-graphics::image` through the manifest's original and the no-follow opener, drawn by the
//! GPU compositor within T1 of the CPU reference over the same pictures; a missing file is the
//! layer's `ORIGINALS_MISSING` skip; under Linux Landlock the image file alone is granted.
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::support;

use std::collections::HashMap;
use std::fs::File;
use std::path::PathBuf;

use fin_codecs::FrameReader;
use fin_compositor::{
    LayerIssue, Picture, PictureProvider, RgbaColour, RgbaPicture, SourceFrame, compare,
};
use fin_container::Limits;
use fin_core::eval::{ItemKind, Layer};
use fin_core::{
    AssetAdd, AssetKind, ImageInfo, InsertMode, ItemBody, ItemInsert, MemIds, Op, Rational,
    Resolution, SCHEMA_VERSION, TimelineAdd, TrackAdd, TrackKind, Tx, apply_internal,
};
use fin_graphics::image::testing::{self, Meta};
use fin_graphics::image::{DecodedImage, ImageLimits, decode};
use fin_jobs::HostMsg;
use fin_media::jobs::{InputName, LookResult, ManifestAsset, RenderManifest};
use fin_media::{Size, frame_at};
use media_support::{Fixture, OUT, gpu_or_skip, r, read_png, worker_env};
use support::{Job, Proc, bound_file, no_calls, spawn_with};

const IMG: (u32, u32) = (96, 54);

/// A PNG with straight alpha: a colour ramp, transparent on the left, half on the right.
fn picture_png() -> Vec<u8> {
    picture_png_with(&Meta::default())
}

/// [`picture_png`] carrying `meta`'s colour chunks.
fn picture_png_with(meta: &Meta) -> Vec<u8> {
    let (w, h) = IMG;
    let mut rgba = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let a = if x < w / 4 {
                0
            } else if x < w / 2 {
                128
            } else {
                255
            };
            rgba.extend([(x * 2 + 40) as u8, (y * 4) as u8, 200, a]);
        }
    }
    testing::png(w, h, &rgba, meta)
}

/// The pattern fixture with an image layer over the clip on a second video track (0–2 s), its
/// PNG written to `dir/picture.png` (a directory of its own, with a sibling file).
struct ImageFixture {
    fx: Fixture,
    png: PathBuf,
    image_id: String,
}

impl ImageFixture {
    fn new() -> ImageFixture {
        ImageFixture::with(false)
    }

    /// With `nested`, the image is on a track of a square 720 × 720 timeline `tl2`, which a
    /// nested item on `tl1`'s second track shows (6D Task 15): a group contained in the frame.
    fn with(nested: bool) -> ImageFixture {
        let mut fx = Fixture::new();
        let dir = fx.dir.path().join("images");
        std::fs::create_dir_all(&dir).unwrap();
        let png = std::fs::canonicalize(&dir).unwrap().join("picture.png");
        std::fs::write(&png, picture_png()).unwrap();
        std::fs::write(dir.join("sibling.png"), picture_png()).unwrap();
        let mut ops: Vec<Op> = vec![
            AssetAdd {
                kind: AssetKind::Image,
                image: Some(ImageInfo {
                    width: IMG.0,
                    height: IMG.1,
                }),
                duration: None,
                ..AssetAdd::media(
                    "$img",
                    fin_core::AssetLocation::legacy(png.to_str().unwrap()),
                    r("1"),
                    None,
                    None,
                    "fp-png",
                )
            }
            .into(),
            TrackAdd {
                id: "$t2".into(),
                timeline: "tl1".into(),
                kind: TrackKind::Video,
                index: None,
                name: None,
            }
            .into(),
            ItemInsert {
                id: "$i1".into(),
                track: "$t2".into(),
                at: Rational::zero(),
                duration: Rational::from_int(2),
                mode: InsertMode::Ripple,
                body: ItemBody::Image {
                    asset: "$img".into(),
                },
            }
            .into(),
        ];
        if nested {
            let Op::ItemInsert(image) = ops.pop().unwrap() else {
                unreachable!()
            };
            let Op::TrackAdd(track) = ops.pop().unwrap() else {
                unreachable!()
            };
            ops.extend([
                TimelineAdd {
                    id: "$tl2".into(),
                    name: "inner".into(),
                    rate: r("30"),
                    resolution: Resolution {
                        width: 720,
                        height: 720,
                    },
                }
                .into(),
                TrackAdd {
                    id: "$t3".into(),
                    timeline: "$tl2".into(),
                    ..track.clone()
                }
                .into(),
                ItemInsert {
                    track: "$t3".into(),
                    ..*image
                }
                .into(),
                track.into(),
                ItemInsert {
                    id: "$n1".into(),
                    track: "$t2".into(),
                    at: Rational::zero(),
                    duration: Rational::from_int(2),
                    mode: InsertMode::Ripple,
                    body: ItemBody::Nested {
                        timeline: "$tl2".into(),
                        source_in: Rational::zero(),
                    },
                }
                .into(),
            ]);
        }
        let tx = Tx {
            tx_id: "tx-image".into(),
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
        let image_id = fx
            .project
            .assets
            .values()
            .find(|a| a.kind == AssetKind::Image)
            .unwrap()
            .id
            .clone();
        ImageFixture { fx, png, image_id }
    }

    fn manifest(&self) -> RenderManifest {
        let mut m = self.fx.manifest();
        self.fx.bind(
            InputName::asset(&self.image_id).unwrap(),
            bound_file(&self.png),
        );
        m.assets.push(ManifestAsset {
            asset: self.image_id.clone(),
            kind: AssetKind::Image,
            fingerprint: "fp-png".into(),
            input: InputName::asset(&self.image_id).unwrap(),
            proxies: Vec::new(),
        });
        m
    }

    /// The CPU reference at `t` over the same clip frames and the same decoded image.
    fn reference(&self, t: Rational) -> Vec<u8> {
        let mut src = Reference {
            clips: HashMap::from([(self.fx.av1_id.clone(), self.fx.av1.clone())]),
            readers: HashMap::new(),
            image: decode(&picture_png(), &ImageLimits::default()).unwrap(),
        };
        fin_compositor::reference::render(&self.fx.plan(t), &mut src, OUT).rgba8
    }
}

struct Reference {
    clips: HashMap<String, PathBuf>,
    readers: HashMap<String, FrameReader<File>>,
    image: DecodedImage,
}

impl PictureProvider for Reference {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        let s = l.source.as_ref().unwrap();
        if l.kind == ItemKind::Image {
            let size = Size::new(self.image.width, self.image.height);
            return Ok(Picture::Rgba(RgbaPicture {
                size,
                data: &self.image.rgba8_premultiplied,
                colour: RgbaColour::Rec709Encoded,
                display: size,
            }));
        }
        if !self.readers.contains_key(&s.asset) {
            let reader = FrameReader::open(
                File::open(&self.clips[&s.asset]).unwrap(),
                &Limits::default(),
                &fin_codecs::ProbeResult::software_only(),
            )
            .unwrap();
            self.readers.insert(s.asset.clone(), reader);
        }
        let reader = self.readers.get_mut(&s.asset).unwrap();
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
}

fn warm_worker() -> Proc {
    let mut p = spawn_with(&["media", "--warm"], &worker_env());
    assert!(p.hello().warm);
    p
}

fn look(p: &mut Proc, job: &Job, fx: &ImageFixture, at: &[Rational]) -> LookResult {
    let start = job.start(
        "media.look",
        serde_json::to_value(fx.fx.params(at)).unwrap(),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    );
    p.send(&HostMsg::Start(start));
    let run = p.drive(no_calls);
    serde_json::from_value(run.result().clone()).unwrap()
}

/// No skip; the image (decoded once, cached by fingerprint) over the clip is within T1 of the
/// reference at two times, and the image changes the frame (its opaque part is not the clip).
#[test]
fn look_draws_image_layer() {
    if !gpu_or_skip("look_draws_image_layer") {
        return;
    }
    let fx = ImageFixture::new();
    let times = [r("0"), r("1")];
    let plan = fx.fx.plan(r("0"));
    assert_eq!(plan.layers.len(), 2, "{:?}", plan.layers);
    let job = fx.fx.job(Some(&fx.manifest()));
    let mut p = warm_worker();
    let res = look(&mut p, &job, &fx, &times);
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    for (frame, &t) in res.frames.iter().zip(&times) {
        let (size, rgba) = read_png(&job.out().join(&frame.file));
        assert_eq!(size, OUT);
        let reference = fx.reference(t);
        let t1 = compare::t1(&rgba, &reference);
        assert!(compare::passes(&t1), "T1 at {t}: {t1:?}");
        assert_ne!(rgba, fx.fx.reference(t), "the image is drawn at {t}");
    }
}

/// The image inside a nested group (6D Task 15): the look draws the group with no skip, within
/// T1 of the reference over the same pictures, and the group changes the frame.
#[test]
fn look_draws_image_inside_a_nested_group() {
    if !gpu_or_skip("look_draws_image_inside_a_nested_group") {
        return;
    }
    let fx = ImageFixture::with(true);
    let times = [r("0"), r("1")];
    let plan = fx.fx.plan(r("0"));
    assert_eq!(plan.layers.len(), 2, "{:?}", plan.layers);
    assert_eq!(plan.layers[1].kind, ItemKind::Nested);
    assert_eq!(plan.layers[1].children.as_ref().map(Vec::len), Some(1));
    let job = fx.fx.job(Some(&fx.manifest()));
    let mut p = warm_worker();
    let res = look(&mut p, &job, &fx, &times);
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    for (frame, &t) in res.frames.iter().zip(&times) {
        let (_, rgba) = read_png(&job.out().join(&frame.file));
        let t1 = compare::t1(&rgba, &fx.reference(t));
        assert!(compare::passes(&t1), "T1 at {t}: {t1:?}");
        assert_ne!(rgba, fx.fx.reference(t), "the group is drawn at {t}");
    }
}

/// A PNG's `cICP` is honoured (#128): tagged Display P3 the same pixels draw another frame than
/// untagged (converted at ingest), with no skip; tagged BT.2020 they are drawn as sRGB, the same
/// frame as untagged, and the layer reports `COLOUR_PROFILE_UNSUPPORTED {chunk: cICP}` as a part
/// skip of the drawn layer (`drawn: true`).
#[test]
fn a_pngs_cicp_colour_is_honoured_or_reported() {
    if !gpu_or_skip("a_pngs_cicp_colour_is_honoured_or_reported") {
        return;
    }
    let fx = ImageFixture::new();
    let frame = |cicp: Option<[u8; 4]>| {
        let meta = Meta {
            cicp,
            ..Meta::default()
        };
        std::fs::write(&fx.png, picture_png_with(&meta)).unwrap();
        let job = fx.fx.job(Some(&fx.manifest()));
        // A worker of its own: a warm one keeps the decoded picture by fingerprint.
        let res = look(&mut warm_worker(), &job, &fx, &[r("0")]);
        let (_, rgba) = read_png(&job.out().join(&res.frames[0].file));
        (rgba, res.skipped)
    };
    let (plain, none) = frame(None);
    assert!(none.is_empty(), "{none:?}");
    let (p3, none) = frame(Some([12, 13, 0, 1]));
    assert!(none.is_empty(), "{none:?}");
    assert_ne!(p3, plain, "Display P3 is converted, not drawn as sRGB");
    let (bt2020, skipped) = frame(Some([9, 13, 0, 1]));
    assert_eq!(bt2020, plain, "drawn as sRGB");
    assert_eq!(skipped.len(), 1, "{skipped:?}");
    let s = &skipped[0];
    assert_eq!(
        (s.code.as_str(), s.drawn),
        ("COLOUR_PROFILE_UNSUPPORTED", true)
    );
    assert_eq!(
        (s.item.as_str(), s.kind),
        (fx.fx.plan(r("0")).layers[1].item.as_str(), ItemKind::Image)
    );
    assert_eq!(
        (&s.details["reason"], &s.details["chunk"]),
        (&serde_json::json!("primaries"), &serde_json::json!("cICP"))
    );
}

/// The image's original gone: the layer's one skip is `ORIGINALS_MISSING {asset, reason}`
/// (not drawn), and the clip below is still drawn.
#[test]
fn image_file_missing_skip() {
    if !gpu_or_skip("image_file_missing_skip") {
        return;
    }
    let fx = ImageFixture::new();
    let times = [r("0")];
    let job = fx.fx.job(Some(&fx.manifest()));
    std::fs::remove_file(&fx.png).unwrap();
    let mut p = warm_worker();
    let res = look(&mut p, &job, &fx, &times);
    assert_eq!(res.skipped.len(), 1, "{:?}", res.skipped);
    let s = &res.skipped[0];
    assert_eq!((s.code.as_str(), s.drawn), ("ORIGINALS_MISSING", false));
    assert_eq!(s.details["asset"], fx.image_id.as_str());
    assert_eq!(s.details["reason"], "notFound");
    let (_, rgba) = read_png(&job.out().join(&res.frames[0].file));
    let t1 = compare::t1(&rgba, &fx.fx.reference(r("0")));
    assert!(compare::passes(&t1), "the clip alone: {t1:?}");
}

#[cfg(target_os = "linux")]
mod landlock {
    use std::ffi::OsString;
    use std::path::Path;

    use fin_jobhost::spawner::{PathGrant, Profile, Program, Qos, Role, SpawnRequest};
    use fin_jobs::FileMode;
    use fin_jobs::sandbox::{ENV, SelfSandbox};
    use fin_sandbox::WorkerInput;
    use fin_sandbox::linux::landlock::{Support, query};
    use fin_sandbox::spawner::grants::worker_input;
    use serde_json::{Value, json};
    use support::{End, Run};

    use super::*;

    const EACCES: i32 = 13;

    fn available(test: &str) -> bool {
        match query() {
            Support::Abi(_) => true,
            other => {
                assert_ne!(
                    std::env::var("FIN_REQUIRE_LANDLOCK").as_deref(),
                    Ok("1"),
                    "{test}: FIN_REQUIRE_LANDLOCK=1 but Landlock answers {other:?}"
                );
                eprintln!("{test}: skipped, Landlock is not available ({other:?})");
                false
            }
        }
    }

    /// A job directory `<srv>/jobs/<random>/` with `in/`, `out/` and `tmp/`.
    fn server_job(srv: &Path) -> Job {
        std::fs::create_dir_all(srv.join("jobs")).unwrap();
        let dir = tempfile::Builder::new()
            .prefix("job-")
            .tempdir_in(srv.join("jobs"))
            .unwrap();
        for d in ["in", "out", "tmp"] {
            std::fs::create_dir_all(dir.path().join(d)).unwrap();
        }
        Job { dir }
    }

    /// The `worker` input the job host's spawner maps a cold media job reading `reads` to.
    fn media_input(srv: &Path, job: &Job, reads: &[PathBuf]) -> WorkerInput {
        let g = |path: PathBuf, mode| PathGrant { path, mode };
        let mut grants = vec![
            g(job.path("in/manifest.json"), FileMode::Read),
            g(job.path("in/snapshot.json"), FileMode::Read),
            // The job's inputs (#327).
            g(job.path(fin_media::jobs::INPUTS_FILE), FileMode::Read),
            g(job.path(fin_media::jobs::BINDING_FILE), FileMode::Read),
            g(job.out(), FileMode::ReadWrite),
            g(job.path("tmp"), FileMode::ReadWrite),
        ];
        grants.extend(reads.iter().map(|p| g(p.clone(), FileMode::Read)));
        let req = SpawnRequest {
            role: Role::Worker,
            profile: Profile::Worker,
            family: "media".into(),
            program: Program::Bundled("fin-workers".into()),
            args: vec![],
            env: vec![(OsString::from("TMPDIR"), job.path("tmp").into())],
            cwd: job.dir.path().to_path_buf(),
            grants,
            qos: Qos::Normal,
            label: "media".into(),
            limits: Default::default(),
        };
        worker_input(&req, srv).expect("the spawner maps a media job")
    }

    fn confined(input: &WorkerInput, job: &Job, kind: &str, params: Value, files: &[&str]) -> Run {
        let req = SelfSandbox {
            profile: "worker".into(),
            args: serde_json::to_value(input).unwrap(),
        };
        let mut env = worker_env();
        env.push((ENV, serde_json::to_string(&req).unwrap()));
        let mut p = spawn_with(&["media"], &env);
        assert_eq!(p.hello().self_sandbox.as_deref(), Some("worker"));
        p.send(&HostMsg::Start(job.start(kind, params, files)));
        p.drive(no_calls)
    }

    /// Under the `worker` profile with the manifest's files granted (the clip and the image
    /// file, never its directory): the image is drawn (no skip, the same bytes as an unconfined
    /// worker), and a sibling of the image in its directory cannot be read.
    #[test]
    fn image_under_landlock_granted() {
        let test = "image_under_landlock_granted";
        if !available(test) || !gpu_or_skip(test) {
            return;
        }
        let fx = ImageFixture::new();
        let times = [r("0")];
        let params = serde_json::to_value(fx.fx.params(&times)).unwrap();
        let d = tempfile::tempdir().unwrap();
        let srv = std::fs::canonicalize(d.path()).unwrap();
        let job = server_job(&srv);
        let plain = fx.fx.job(Some(&fx.manifest()));
        for f in [
            "in/snapshot.json",
            "in/manifest.json",
            fin_media::jobs::INPUTS_FILE,
            fin_media::jobs::BINDING_FILE,
        ] {
            std::fs::copy(plain.path(f), job.path(f)).unwrap();
        }
        let reads = vec![std::fs::canonicalize(&fx.fx.av1).unwrap(), fx.png.clone()];
        let input = media_input(&srv, &job, &reads);
        let files = ["in/snapshot.json", "in/manifest.json", "out/"];
        let run = confined(&input, &job, "media.look", params, &files);
        assert!(matches!(run.end, End::Result(_)), "{:?}", run.end);
        let res: LookResult = serde_json::from_value(run.result().clone()).unwrap();
        assert!(res.skipped.is_empty(), "{:?}", res.skipped);
        let (_, a) = read_png(&job.out().join(&res.frames[0].file));
        let open = fx.fx.job(Some(&fx.manifest()));
        let mut p = warm_worker();
        let res_open = look(&mut p, &open, &fx, &times);
        let (_, b) = read_png(&open.out().join(&res_open.frames[0].file));
        assert!(a == b, "confined and unconfined frames differ");

        // The directory is not granted: its other file is denied (and readable unconfined).
        let sibling = fx.png.with_file_name("sibling.png");
        let escape = server_job(&srv);
        let attempt = json!({ "attempts": [{ "op": "read", "path": sibling.to_str().unwrap() }] });
        let run = confined(&input, &escape, "media.testEscape", attempt, &[]);
        let errnos: Vec<Option<i32>> =
            serde_json::from_value(run.result()["errnos"].clone()).unwrap();
        assert_eq!(errnos, [Some(EACCES)], "{sibling:?}");
        assert!(std::fs::read(&sibling).is_ok());
    }
}

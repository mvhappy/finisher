//! SVG image layers in `media.look` (6D Task 14): an SVG is drawn only with a passing
//! `media.svgCheck` of its bytes in `in/svg-checks.json`; the worker sanitises the file again,
//! rasterises it at the ladder size of its effective scale, and hands the raster to the
//! compositor; the frame is within T1 of the CPU reference over the same raster. A file the
//! sanitiser refuses is the layer's skip, never drawn, and so is one with no passing check
//! (`LAYER_UNAVAILABLE {reason: svgUnchecked}`). `--replay --reference` draws the same job
//! directory with the CPU reference (6D Task 25).
// Tests build fixtures and read outputs by path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod media_support;
mod support;

use fin_compositor::{LayerIssue, Picture, PictureProvider, RgbaColour, RgbaPicture, compare};
use fin_core::eval::{FramePlan, Layer, eval_frame};
use fin_core::{
    AssetAdd, AssetKind, ImageInfo, InsertMode, ItemBody, ItemInsert, MemIds, Op, Project,
    Rational, Resolution, SCHEMA_VERSION, Tx, apply_internal, new_project,
};
use fin_jobs::HostMsg;
use fin_media::Size;
use fin_media::jobs::{
    JobSnapshot, LookParams, LookResult, MANIFEST_VERSION, ManifestAsset, ManifestFonts,
    OriginalFile, PlanSample, RenderManifest, SVG_CHECKS_VERSION, SvgChecked, SvgChecks,
};
use media_support::{OUT, gpu_or_skip, plan_hash, read_png, worker_env};
use serde_json::Value;
use support::{Job, expect_of, no_calls, spawn_with};

const LOGO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32" viewBox="0 0 64 32">
  <defs><linearGradient id="g"><stop offset="0" stop-color="#ff8000"/><stop offset="1" stop-color="#0040ff"/></linearGradient></defs>
  <rect x="2" y="2" width="60" height="28" rx="6" fill="url(#g)"/>
  <circle cx="32" cy="16" r="9" fill="none" stroke="#ffffff" stroke-width="3"/>
</svg>"##;

struct Svg {
    dir: tempfile::TempDir,
    project: Project,
    asset: String,
}

impl Svg {
    fn new(text: &str) -> Svg {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("logo.svg");
        std::fs::write(&path, text).unwrap();
        let ops: Vec<Op> = vec![
            AssetAdd {
                id: "$s".into(),
                kind: AssetKind::Svg,
                location: fin_core::AssetLocation::legacy(path.to_str().unwrap()),
                fingerprint: "fp-svg".into(),
                content_hash: None,
                duration: None,
                video: None,
                audio: None,
                image: Some(ImageInfo {
                    width: 64,
                    height: 32,
                }),
                lottie: None,
                font: None,
                lut: None,
                bin: None,
            }
            .into(),
            ItemInsert {
                id: "$i".into(),
                track: "t1".into(),
                at: Rational::zero(),
                duration: Rational::from_int(1),
                mode: InsertMode::Ripple,
                body: ItemBody::Image { asset: "$s".into() },
            }
            .into(),
        ];
        let mut p = new_project("p1".into(), "Svg".into(), Rational::from_int(30)).unwrap();
        p.timelines[0].resolution = Resolution {
            width: 1920,
            height: 1080,
        };
        let tx = Tx {
            tx_id: "tx-svg".into(),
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
        let project = apply_internal(&p, &tx, &mut MemIds::after(&p))
            .unwrap()
            .project;
        let asset = project.assets.values().next().unwrap().id.clone();
        Svg {
            dir,
            project,
            asset,
        }
    }

    fn path(&self) -> std::path::PathBuf {
        self.dir.path().join("logo.svg")
    }

    fn plan(&self) -> FramePlan {
        eval_frame(&self.project, "tl1", Rational::zero(), None).unwrap()
    }

    fn job(&self) -> Job {
        let job = Job::new();
        let snapshot = JobSnapshot {
            branch: "main".into(),
            rev: 1,
            project: self.project.clone(),
        };
        std::fs::write(
            job.path("in/snapshot.json"),
            serde_json::to_vec(&snapshot).unwrap(),
        )
        .unwrap();
        let e = serde_json::to_value(expect_of(&self.path())).unwrap();
        let manifest = RenderManifest {
            version: MANIFEST_VERSION,
            assets: vec![ManifestAsset {
                asset: self.asset.clone(),
                kind: AssetKind::Svg,
                fingerprint: "fp-svg".into(),
                original: Some(OriginalFile {
                    path: self.path().to_str().unwrap().into(),
                    size: e["size"].as_u64().unwrap(),
                    mtime_ns: e["mtimeNs"].as_str().unwrap().into(),
                    file_id: e.get("fileId").and_then(Value::as_str).map(str::to_owned),
                }),
                refused: None,
                proxies: Vec::new(),
            }],
            fonts: ManifestFonts::default(),
            pcm: Default::default(),
        };
        std::fs::write(
            job.path("in/manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        self.checked(&job, Some(&std::fs::read(self.path()).unwrap()));
        job
    }

    /// Writes the job's `in/svg-checks.json`: a passing check of `bytes` (the file's, unless a
    /// test names others), or none.
    fn checked(&self, job: &Job, bytes: Option<&[u8]>) {
        let checks = SvgChecks {
            version: SVG_CHECKS_VERSION,
            checks: bytes
                .map(|b| SvgChecked {
                    fingerprint: "fp-svg".into(),
                    blake3: blake3::hash(b).to_hex().to_string(),
                    raster: fin_graphics::svg::largest_raster(Size::new(64, 32)),
                })
                .into_iter()
                .collect(),
        };
        std::fs::write(
            job.path("in/svg-checks.json"),
            serde_json::to_vec(&checks).unwrap(),
        )
        .unwrap();
    }

    fn params(&self) -> LookParams {
        LookParams {
            timeline: "tl1".into(),
            at: vec![Rational::zero()],
            size: Some(OUT),
            plan_samples: vec![PlanSample {
                at: Rational::zero(),
                blake3: plan_hash(&self.plan()),
            }],
            out_name: "look".into(),
            project_id: None,
            branch: None,
            rev: None,
            out_dir: None,
            originals: false,
        }
    }
}

fn look(job: &Job, params: &LookParams) -> (LookResult, Vec<u8>) {
    let mut p = spawn_with(&["media", "--warm"], &worker_env());
    p.hello();
    let start = job.start(
        "media.look",
        serde_json::to_value(params).unwrap(),
        &[
            "in/snapshot.json",
            "in/manifest.json",
            "in/svg-checks.json",
            "out/",
        ],
    );
    p.send(&HostMsg::Start(start));
    let run = p.drive(no_calls);
    let res: LookResult = serde_json::from_value(run.result().clone()).unwrap();
    let (size, rgba) = read_png(&job.out().join(&res.frames[0].file));
    assert_eq!(size, OUT);
    (res, rgba)
}

/// The reference's provider: the SVG rastered as the worker must (contain-fitted 64×32 in a
/// 1920×1080 frame is 30×; a 640×360 output is a third of that, 10×: the ladder's step at or
/// above it is 1.1²⁵ ≈ 10.83, so 694×347).
struct Raster(Vec<u8>, Size);

impl PictureProvider for Raster {
    fn picture(&mut self, _: &Layer) -> Result<Picture<'_>, LayerIssue> {
        Ok(Picture::Rgba(RgbaPicture {
            size: self.1,
            data: &self.0,
            colour: RgbaColour::Rec709Encoded,
            display: Size::new(64, 32),
        }))
    }
}

#[test]
fn look_draws_svg_layer() {
    if !gpu_or_skip("look_draws_svg_layer") {
        return;
    }
    let fx = Svg::new(LOGO);
    let job = fx.job();
    let (res, rgba) = look(&job, &fx.params());
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    let size = fin_graphics::svg::raster_size(Size::new(64, 32), 10.0);
    assert_eq!(size, Size::new(694, 347));
    let tree = fin_graphics::svg::load(LOGO.as_bytes(), &NoFonts, &[]).unwrap();
    let mut src = Raster(fin_graphics::svg::raster(&tree, size).unwrap(), size);
    let reference = fin_compositor::reference::render(&fx.plan(), &mut src, OUT).rgba8;
    let t1 = compare::t1(&rgba, &reference);
    assert!(compare::passes(&t1), "T1: {t1:?}");
    // The logo is drawn: its centre column is not the black background.
    let mid = ((OUT.height / 2 * OUT.width + OUT.width / 2 - 100) * 4) as usize;
    assert!(
        rgba[mid] > 100 || rgba[mid + 2] > 100,
        "{:?}",
        &rgba[mid..mid + 4]
    );
}

#[test]
fn unsafe_svg_is_the_layers_skip() {
    if !gpu_or_skip("unsafe_svg_is_the_layers_skip") {
        return;
    }
    // The file changed after add into one the sanitiser refuses: the manifest's facts are the
    // new file's (a re-add), but the worker sanitises again and refuses.
    let fx = Svg::new(&LOGO.replace("<defs>", "<script>alert(1)</script><defs>"));
    let job = fx.job();
    let (res, rgba) = look(&job, &fx.params());
    let skip = serde_json::to_value(&res.skipped).unwrap();
    assert_eq!(skip[0]["code"], "SVG_UNSAFE", "{skip}");
    assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[..3] == [0, 0, 0]));
}

/// An SVG with no passing check is never converted at look: skipped `svgUnchecked`, whether the
/// list does not name it (retryable: the host starts a check) or names other bytes (not: the
/// host keeps listing that pass until the fingerprint changes, #282).
#[test]
fn unchecked_svg_is_skipped_at_look() {
    if !gpu_or_skip("unchecked_svg_is_skipped_at_look") {
        return;
    }
    let fx = Svg::new(LOGO);
    for (bytes, why, retryable) in [
        (None, "noVerdict", true),
        (Some(&b"other bytes"[..]), "otherBytes", false),
    ] {
        let job = fx.job();
        fx.checked(&job, bytes);
        let (res, rgba) = look(&job, &fx.params());
        let skip = serde_json::to_value(&res.skipped).unwrap();
        assert_eq!(skip[0]["code"], "LAYER_UNAVAILABLE", "{skip}");
        assert_eq!(skip[0]["details"]["reason"], "svgUnchecked", "{skip}");
        assert_eq!(skip[0]["details"]["why"], why, "{skip}");
        assert_eq!(skip[0]["details"]["retryable"], retryable, "{skip}");
        assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[..3] == [0, 0, 0]));
    }
}

/// `--replay --reference` (6D Task 25, the e2e `layers` scenario's oracle): the job
/// directory's look drawn by the CPU reference over the worker's own pictures. No GPU is opened
/// (`FIN_GPU` names none), the SVG is drawn (`in/svg-checks.json` is granted as a host grants
/// it), and the PNG is the reference's frame over the same raster, bit for bit.
#[test]
fn replay_reference_is_the_cpu_reference() {
    let fx = Svg::new(LOGO);
    let job = fx.job();
    std::fs::write(
        job.path("in/params.json"),
        serde_json::to_vec(&fx.params()).unwrap(),
    )
    .unwrap();
    let out = std::process::Command::new(support::BIN)
        .args(["media", "--replay", job.dir.path().to_str().unwrap()])
        .args(["--originals-anywhere", "--reference"])
        .env_clear()
        .env("FIN_GPU", "none")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    let res: LookResult = serde_json::from_value(answer["result"].clone()).unwrap();
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    assert_eq!(
        [
            res.adapter.backend.as_str(),
            res.adapter.device_type.as_str()
        ],
        ["reference", "cpu"]
    );
    let (size, rgba) = read_png(&job.out().join(&res.frames[0].file));
    assert_eq!(size, OUT);
    let raster = fin_graphics::svg::raster_size(Size::new(64, 32), 10.0);
    let tree = fin_graphics::svg::load(LOGO.as_bytes(), &NoFonts, &[]).unwrap();
    let mut src = Raster(fin_graphics::svg::raster(&tree, raster).unwrap(), raster);
    let reference = fin_compositor::reference::render(&fx.plan(), &mut src, OUT).rgba8;
    assert!(
        rgba == reference,
        "the replayed frame is not the reference's"
    );
}

/// A replay trusts nothing in its directory (review of 6D Task 25, S1): without `--reference`
/// or `--trust-checks` the directory's `in/svg-checks.json` is not granted, so its SVG is never
/// converted (`LAYER_UNAVAILABLE {reason: svgUnchecked}`), however the file vouches for it; with
/// `--trust-checks` it is drawn.
#[test]
fn replay_grants_checks_only_when_trusted() {
    if !gpu_or_skip("replay_grants_checks_only_when_trusted") {
        return;
    }
    let fx = Svg::new(LOGO);
    for (flags, drawn) in [(&[][..], false), (&["--trust-checks"][..], true)] {
        let job = fx.job();
        std::fs::write(
            job.path("in/params.json"),
            serde_json::to_vec(&fx.params()).unwrap(),
        )
        .unwrap();
        let out = std::process::Command::new(support::BIN)
            .args(["media", "--replay", job.dir.path().to_str().unwrap()])
            .arg("--originals-anywhere")
            .args(flags)
            .env_clear()
            .envs(worker_env())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{flags:?}: {} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
        let res: LookResult = serde_json::from_value(answer["result"].clone()).unwrap();
        if drawn {
            assert!(res.skipped.is_empty(), "{flags:?}: {:?}", res.skipped);
        } else {
            let skip = serde_json::to_value(&res.skipped).unwrap();
            assert_eq!(skip[0]["code"], "LAYER_UNAVAILABLE", "{skip}");
            assert_eq!(skip[0]["details"]["reason"], "svgUnchecked", "{skip}");
        }
    }
}

/// A replay of the job directory `job` with `flags`, `FIN_GPU` naming no GPU: its answer.
fn replay_without_gpu(fx: &Svg, job: &Job, flags: &[&str]) -> Value {
    std::fs::write(
        job.path("in/params.json"),
        serde_json::to_vec(&fx.params()).unwrap(),
    )
    .unwrap();
    let out = std::process::Command::new(support::BIN)
        .args(["media", "--replay", job.dir.path().to_str().unwrap()])
        .arg("--originals-anywhere")
        .args(flags)
        .env_clear()
        .env("FIN_GPU", "none")
        .output()
        .unwrap();
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "{flags:?}: {e}: {} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let code = if answer.get("result").is_some() { 0 } else { 1 };
    assert_eq!(out.status.code(), Some(code), "{flags:?}: {answer}");
    answer
}

/// [`replay_grants_checks_only_when_trusted`] without a GPU (#282), for both check files: a
/// truncated `in/svg-checks.json` or `in/template-checks.json` is never read by default (the
/// look goes on to open the GPU, which `FIN_GPU=none` refuses), and is the look's
/// `JOB_INPUT_INVALID` naming that file with `--trust-checks`, before any GPU is opened.
#[test]
fn replay_reads_check_files_only_when_trusted_without_gpu() {
    let fx = Svg::new(LOGO);
    for file in ["in/svg-checks.json", "in/template-checks.json"] {
        for (flags, read) in [(&[][..], false), (&["--trust-checks"][..], true)] {
            let job = fx.job();
            std::fs::write(job.path(file), br#"{"version": 1, "che"#).unwrap();
            let answer = replay_without_gpu(&fx, &job, flags);
            let error = &answer["error"];
            let names_it = error["code"] == "JOB_INPUT_INVALID" && error["details"]["file"] == file;
            assert_eq!(names_it, read, "{file} {flags:?}: {answer}");
            assert!(error.is_object(), "{file} {flags:?}: {answer}");
            if !read {
                // Past the check files: the GPU refusal, not an earlier input error.
                assert_eq!(error["code"], "GPU_UNAVAILABLE", "{file}: {answer}");
            }
        }
    }
}

/// `--replay --reference` (no GPU) skips an SVG with no passing check of its bytes as a look
/// does (`unchecked_svg_is_skipped_at_look`): `noVerdict` retryable, `otherBytes` not (#282).
#[test]
fn replay_reference_skips_unchecked_svg() {
    let fx = Svg::new(LOGO);
    for (bytes, why, retryable) in [
        (None, "noVerdict", true),
        (Some(&b"other bytes"[..]), "otherBytes", false),
    ] {
        let job = fx.job();
        fx.checked(&job, bytes);
        let answer = replay_without_gpu(&fx, &job, &["--reference"]);
        let res: LookResult = serde_json::from_value(answer["result"].clone()).unwrap();
        let skip = serde_json::to_value(&res.skipped).unwrap();
        assert_eq!(skip[0]["code"], "LAYER_UNAVAILABLE", "{skip}");
        assert_eq!(skip[0]["details"]["reason"], "svgUnchecked", "{skip}");
        assert_eq!(skip[0]["details"]["why"], why, "{skip}");
        assert_eq!(skip[0]["details"]["retryable"], retryable, "{skip}");
    }
}

struct NoFonts;

impl fin_text::FontBytes for NoFonts {
    fn get(&self, _: &str) -> Option<std::sync::Arc<[u8]>> {
        None
    }
}

//! The gate for #327 (arch D38, plan `2026-11-23-arch-job-inputs.md` Task 6): a media job runs
//! where it was not written. Each case prepares a job under a first root (generated originals, a
//! project font file, a proxy or `pcm48` cache entry), runs it there, then moves its `in/` and
//! its inputs to a second root laid out as `--replay` binds them (`<jobdir>/inputs/<scheme>/
//! <hex(id)>`, design point 9), deletes the first root and runs the copy.
//!
//! Written in Task 1 (ignored until batch B landed). The `in/` writers below use batch B's types:
//! the manifest names inputs, `in/inputs.json` lists them and the first root's
//! `in/inputs.local.json` binds them (and is left, stale, in the moved `in/`).
//!
//! What the kinds cannot show yet: a render reads no proxy and no `pcm48` entry (an export reads
//! originals only: `LayerReads::Originals`, `mix_sources::Mode::Render`), and `--replay` runs only
//! looks and renders; and an export draws no caption yet (`LAYER_UNAVAILABLE {reason: notYet}`),
//! so no render measures a font. So the relocated look carries the font file and the proxy hit,
//! the relocated render (no caption) the original and a listed font file it does not need, and the
//! `pcm48` hit is a relocated `media.listen` run over the envelope with the binding the second
//! root's materialiser would write. The render case gains a font and cache hits when exports
//! draw captions and read caches.
//!
//! The look and render cases skip without a GPU adapter (`gpu_or_skip`; `FIN_REQUIRE_GPU=1`
//! fails instead): CI's Ubuntu (lavapipe) and Windows (WARP) rows set it, so they run there in
//! `cargo test --release`; macOS runners without Metal skip them.
//!
//! An export's bytes are not compared: SVT-AV1 encodes with one thread per logical processor
//! (`render_encode::export_config`), and its one-pass VBR output then differs run to run on one
//! machine (media spec §13.2: byte-identical with one thread only; with the encoder held to one
//! thread this case's bytes matched). The render case compares what
//! is deterministic (the plan, render and mix digests, the frame and sample counts) and holds the
//! moved export to T5 through the worker's own decode check.
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::render_support;
use crate::support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fin_codecs::audio::testing::wav::{WavFormat, wav};
use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_core::eval::eval_frame;
use fin_core::{
    CaptionBlock, FontPin, InsertMode, ItemBody, ItemInsert, Op, Project, Rational, TrackAdd,
    TrackKind, Word,
};
use fin_jobs::HostMsg;
use fin_media::Size;
use fin_media::backend::VendorClass;
use fin_media::jobs::{
    FontFileRef, InputBinding, InputName, JobInputs, JobSnapshot, ListenParams, ListenResult,
    LookParams, LookResult, LookSource, MANIFEST_VERSION, ManifestAsset, ManifestFonts,
    ManifestPcm, PcmLayout, PcmParams, PcmRecipe, PlanSample, RenderManifest, RenderParams,
    RenderResult, listen_plan_samples, pcm_key,
};
use fin_text::{FontBytes, Measurer};
use media_support::worker_env;
use media_support::{CLIP_FRAMES, CLIP_SIZE, ProxyEntry, gpu_or_skip, make_proxy_of, plan_hash};
use render_support::{Media, clip};
use serde_json::{Value, json};
use support::{
    End, Job, Run, binding, bound_dir, bound_file, expect_of, job_input, no_calls, spawn_with,
};

/// The timeline's size, which looks and the export render at.
const SIZE: Size = Size::new(640, 360);
/// The project font file's asset id (its input is `font:<id>`, design point 1 and finding 5).
const FONT_ASSET: &str = "font1";
/// T5's floors (media spec §13.2), as `fin-workers`' private `render_verify::T5_PSNR` and
/// `T5_SSIM`: the worker only warns below them (`EXPORT_QUALITY_LOW`), so this test enforces them.
const T5_PSNR: f64 = 38.0;
const T5_SSIM: f64 = 0.97;

fn s(n: i64) -> Rational {
    Rational::from_int(n)
}

/// The lowercase hex of `id`'s UTF-8 bytes: an input's directory name (finding 4).
fn hex(id: &str) -> String {
    id.bytes().map(|b| format!("{b:02x}")).collect()
}

/// `<jobdir>/inputs/<scheme>/<hex(id)>`.
fn input_path(jobdir: &Path, scheme: &str, id: &str) -> PathBuf {
    jobdir.join("inputs").join(scheme).join(hex(id))
}

/// The project font's bytes (generated: no font file is committed) and their SHA-256.
fn font() -> (Vec<u8>, String) {
    let bytes = fin_testfonts::test_sans();
    let sha = fin_fonts::sha256_hex(&bytes);
    (bytes, sha)
}

/// The host's measurer: the project font only.
struct ProjectFont(Vec<u8>, String);

impl FontBytes for ProjectFont {
    fn get(&self, sha256: &str) -> Option<Arc<[u8]>> {
        (sha256 == self.1).then(|| self.0.clone().into())
    }
}

/// The first root: the AV1 pattern clip on `t1` over `[0, 2)` with a caption block over it
/// whose face is the project font file, pinned as an asset's (no caption for a render: an export
/// draws none yet).
struct Root {
    dir: tempfile::TempDir,
    av1: PathBuf,
    font: PathBuf,
    project: Project,
    av1_id: String,
    /// The proxy entries filed for it, by key.
    proxies: std::cell::RefCell<Vec<(String, PathBuf)>>,
}

impl Root {
    fn new(caption: bool) -> Root {
        let dir = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(dir.path()).unwrap();
        let av1 = base.join("pattern.mp4");
        let spec = ClipSpec {
            frames: CLIP_FRAMES,
            size: CLIP_SIZE,
            keyint: 16,
            ..ClipSpec::default()
        };
        std::fs::write(&av1, pattern_clip(&spec).unwrap()).unwrap();
        let (bytes, sha) = font();
        let font_path = base.join("face.ttf");
        std::fs::write(&font_path, &bytes).unwrap();
        let word = |text: &str, at: i64| Word {
            text: text.into(),
            start: s(at),
            end: s(at + 1),
        };
        let media = Media {
            handle: "$av1",
            path: &av1,
            duration: Rational::new(CLIP_FRAMES as i64, 30).unwrap(),
            video: Some((CLIP_SIZE, s(30), None)),
            audio: false,
        };
        let mut ops: Vec<Op> = vec![media.op(), clip("$c1", "t1", s(0), s(2), "$av1", s(0))];
        let captions: Vec<Op> = vec![
            TrackAdd {
                id: "$tc".into(),
                timeline: "tl1".into(),
                kind: TrackKind::Caption,
                index: None,
                name: None,
            }
            .into(),
            ItemInsert {
                id: "$cap".into(),
                track: "$tc".into(),
                at: s(0),
                duration: s(2),
                mode: InsertMode::Ripple,
                body: ItemBody::Caption {
                    block: CaptionBlock {
                        words: vec![word("one", 0), word("two", 1)],
                        style: "preset:bold".into(),
                        overrides: Default::default(),
                        source: None,
                    },
                },
            }
            .into(),
        ];
        if caption {
            ops.extend(captions);
        }
        let mut project = render_support::project(s(30), SIZE, ops);
        let pin: FontPin = serde_json::from_value(json!({
            "family": "Inter", "weight": 700, "italic": false, "face": 0,
            "sha256": sha, "size": bytes.len(), "format": "ttf", "scripts": ["Latn"],
            "source": { "type": "asset", "asset": FONT_ASSET }
        }))
        .unwrap();
        project.fonts.pins.insert("Inter|700|normal".into(), pin);
        let av1_id = render_support::asset_id(&project, &av1);
        Root {
            dir,
            av1,
            font: font_path,
            project,
            av1_id,
            proxies: Default::default(),
        }
    }

    /// Where [`make_proxy_of`] filed the entry `p` lists (registered by [`Root::file_proxy`]).
    fn proxy_dir(&self, p: &fin_media::jobs::ManifestProxy) -> PathBuf {
        let d = self.proxies.borrow();
        d.iter().find(|(k, _)| *k == p.key).unwrap().1.clone()
    }

    /// The entry of the clip's proxy, made and registered.
    fn file_proxy(&self) -> ProxyEntry {
        let proxy = make_proxy_of(&self.manifest(None).assets[0], &self.av1);
        self.proxies
            .borrow_mut()
            .push((proxy.key.clone(), proxy.dir.clone()));
        proxy
    }

    fn base(&self) -> PathBuf {
        std::fs::canonicalize(self.dir.path()).unwrap()
    }

    fn measurer(&self) -> Measurer {
        let (bytes, sha) = font();
        Measurer::new(Arc::new(ProjectFont(bytes, sha)))
    }

    /// The plan samples at `at`, measured with the project font.
    fn samples(&self, at: &[Rational]) -> Vec<PlanSample> {
        let m = self.measurer();
        at.iter()
            .map(|&t| PlanSample {
                at: t,
                blake3: plan_hash(&eval_frame(&self.project, "tl1", t, Some(&m)).unwrap()),
            })
            .collect()
    }

    /// The manifest: the clip's original, `proxy` when given, the font file.
    fn manifest(&self, proxy: Option<&ProxyEntry>) -> RenderManifest {
        RenderManifest {
            version: MANIFEST_VERSION,
            assets: vec![ManifestAsset {
                asset: self.av1_id.clone(),
                kind: fin_core::AssetKind::Media,
                fingerprint: "fp-av1".into(),
                input: InputName::asset(&self.av1_id).unwrap(),
                proxies: proxy.map(ProxyEntry::listed).into_iter().collect(),
            }],
            fonts: ManifestFonts {
                cache_input: None,
                files: vec![FontFileRef {
                    sha256: font().1,
                    input: InputName::font(FONT_ASSET).unwrap(),
                }],
            },
            pcm: Default::default(),
        }
    }

    /// The first root's binding: the original, the font file and `proxy` when given.
    fn binding(&self, proxy: Option<&ProxyEntry>) -> InputBinding {
        let mut b = binding([
            (
                InputName::asset(&self.av1_id).unwrap(),
                bound_file(&self.av1),
            ),
            (InputName::font(FONT_ASSET).unwrap(), bound_file(&self.font)),
        ]);
        b.inputs.extend(proxy.map(ProxyEntry::bound));
        b
    }

    fn look_params(&self, originals: bool) -> LookParams {
        let at = [Rational::new(7, 60).unwrap(), s(1)];
        LookParams {
            timeline: "tl1".into(),
            at: at.to_vec(),
            size: None,
            plan_samples: self.samples(&at),
            out_name: "look".into(),
            project_id: None,
            branch: None,
            rev: None,
            out_dir: None,
            originals,
        }
    }

    fn render_params(&self) -> RenderParams {
        let mut p = render_support::params(&self.project, "av1-web", s(0), s(1));
        let at: Vec<Rational> = p.plan_samples.iter().map(|x| x.at).collect();
        p.plan_samples = self.samples(&at);
        p
    }

    /// Writes `in/` as the first root's `prepare` does, its binding `b`.
    fn write_in(&self, jobdir: &Path, manifest: &RenderManifest, b: &InputBinding, params: &Value) {
        write_in(jobdir, &self.project, manifest, b, params);
    }

    /// The moved job directory: `in/` as written here, `out/`, and the inputs laid out under
    /// `inputs/` (the original, the font file and, when given, the proxy entry).
    fn relocate(
        &self,
        manifest: &RenderManifest,
        params: &Value,
        proxy: Option<&ProxyEntry>,
    ) -> Moved {
        let moved = Moved::new();
        self.write_in(&moved.job, manifest, &self.binding(proxy), params);
        let asset = input_path(&moved.job, "asset", &self.av1_id);
        let font = input_path(&moved.job, "font", FONT_ASSET);
        for (from, to) in [(&self.av1, &asset), (&self.font, &font)] {
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::copy(from, to).unwrap();
        }
        if let Some(p) = proxy {
            copy_dir(&p.dir, &input_path(&moved.job, "cache", &p.key));
        }
        moved
    }
}

/// The second root and the moved job directory in it.
struct Moved {
    _root: tempfile::TempDir,
    job: PathBuf,
}

impl Moved {
    fn new() -> Moved {
        let root = tempfile::tempdir().unwrap();
        let job = std::fs::canonicalize(root.path()).unwrap().join("job");
        for d in ["in", "out", "inputs"] {
            std::fs::create_dir_all(job.join(d)).unwrap();
        }
        Moved { _root: root, job }
    }
}

/// `in/` as a host's `prepare` writes it: the worker's snapshot (`legacy` paths blanked), the
/// manifest, the inputs it names with the binding `b` (this root's), and the params.
fn write_in(
    jobdir: &Path,
    project: &Project,
    manifest: &RenderManifest,
    b: &InputBinding,
    params: &Value,
) {
    let snapshot = JobSnapshot::for_worker("main".into(), 1, project.clone());
    let list = JobInputs::new(manifest.names().into_iter().map(job_input).collect());
    let write = |name: &str, v: Vec<u8>| std::fs::write(jobdir.join(name), v).unwrap();
    write("in/snapshot.json", serde_json::to_vec(&snapshot).unwrap());
    write("in/manifest.json", serde_json::to_vec(manifest).unwrap());
    write("in/inputs.json", serde_json::to_vec(&list).unwrap());
    write("in/inputs.local.json", serde_json::to_vec(b).unwrap());
    write("in/params.json", serde_json::to_vec(params).unwrap());
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
    }
}

/// Every file under `dir`, recursively.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(files_under(&p));
        } else {
            out.push(p);
        }
    }
    out
}

/// Runs `kind` once on a fresh cold worker over the job directory `job`.
fn run(job: &Job, kind: &str, params: &Value, grants: &[&str]) -> Run {
    let mut w = spawn_with(&["media"], &worker_env());
    w.hello();
    w.send(&HostMsg::Start(job.start(kind, params.clone(), grants)));
    w.drive(no_calls)
}

const LOOK_FILES: [&str; 3] = ["in/snapshot.json", "in/manifest.json", "out/"];

/// `fin-workers media --replay <jobdir>` and its answer.
fn replay(jobdir: &Path, extra: &[&str]) -> (Option<i32>, Value) {
    let out = std::process::Command::new(support::BIN)
        .args(["media", "--replay", jobdir.to_str().unwrap()])
        .args(extra)
        .env_clear()
        .envs(worker_env())
        .output()
        .unwrap();
    let answer = serde_json::from_slice(&out.stdout).unwrap_or_else(|_| {
        panic!(
            "replay answered no JSON: {}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (out.status.code(), answer)
}

/// A first look over `manifest`: its result and each frame's bytes.
fn first_look(
    root: &Root,
    manifest: &RenderManifest,
    params: &LookParams,
) -> (LookResult, Vec<Vec<u8>>) {
    let job = Job::new();
    let params = serde_json::to_value(params).unwrap();
    let proxy = manifest.assets[0].proxies.first();
    let mut b = root.binding(None);
    if let Some(p) = proxy {
        b.inputs
            .insert(p.input.clone(), bound_dir(&root.proxy_dir(p)));
    }
    root.write_in(job.dir.path(), manifest, &b, &params);
    let run = run(&job, "media.look", &params, &LOOK_FILES);
    assert!(
        matches!(run.end, End::Result(_)),
        "the first look: {:?}",
        run.end
    );
    let r: LookResult = serde_json::from_value(run.result().clone()).unwrap();
    // The plan samples were measured with the project font: a worker that did not read it
    // fails `PLAN_MISMATCH`, so a first look that succeeds used it.
    assert!(
        r.skipped.is_empty(),
        "the first look skipped: {:?}",
        r.skipped
    );
    let bytes = r
        .frames
        .iter()
        .map(|f| std::fs::read(job.out().join(&f.file)).unwrap())
        .collect();
    (r, bytes)
}

/// Asserts a replayed look's answer has `want`'s frames with the same bytes.
fn assert_same_look(jobdir: &Path, answer: &Value, want: &LookResult, bytes: &[Vec<u8>]) {
    let skipped = &answer["result"]["skipped"];
    assert_eq!(
        skipped,
        &json!([]),
        "the moved look skipped layers (an input not read from the moved directory): {answer}"
    );
    let got: LookResult = serde_json::from_value(answer["result"].clone()).unwrap();
    assert_eq!(got.frames, want.frames);
    for (f, b) in got.frames.iter().zip(bytes) {
        assert_eq!(
            &std::fs::read(jobdir.join("out").join(&f.file)).unwrap(),
            b,
            "{}",
            f.file
        );
    }
}

#[test]
fn a_relocated_look_reads_its_font_and_proxy_from_the_moved_inputs() {
    if !gpu_or_skip("a_relocated_look_reads_its_font_and_proxy_from_the_moved_inputs") {
        return;
    }
    let root = Root::new(true);
    let proxy = root.file_proxy();
    let manifest = root.manifest(Some(&proxy));
    let params = root.look_params(false);
    let (want, bytes) = first_look(&root, &manifest, &params);
    // The first run drew every frame from the proxy (the clip is under every sampled time).
    assert!(
        want.frames.iter().all(|f| f.source == LookSource::Proxy),
        "{:?}",
        want.frames
    );
    let moved = root.relocate(
        &manifest,
        &serde_json::to_value(&params).unwrap(),
        Some(&proxy),
    );
    drop(proxy);
    drop(root);
    let (code, answer) = replay(&moved.job, &[]);
    assert_eq!(code, Some(0), "{answer}");
    assert_same_look(&moved.job, &answer, &want, &bytes);
}

#[test]
fn a_relocated_render_reads_its_original_from_the_moved_inputs() {
    if !gpu_or_skip("a_relocated_render_reads_its_original_from_the_moved_inputs") {
        return;
    }
    let root = Root::new(false);
    let manifest = root.manifest(None);
    let params = serde_json::to_value(root.render_params()).unwrap();
    let job = Job::new();
    root.write_in(job.dir.path(), &manifest, &root.binding(None), &params);
    let first = run(&job, render_support::KIND, &params, &LOOK_FILES);
    assert!(
        matches!(first.end, End::Result(_)),
        "the first render: {:?}",
        first.end
    );
    let want: RenderResult = serde_json::from_value(first.result().clone()).unwrap();
    let moved = root.relocate(&manifest, &params, None);
    drop(root);
    let (code, answer) = replay(&moved.job, &[]);
    assert_eq!(
        code,
        Some(0),
        "the moved render failed (an input not read from the moved directory): {answer}"
    );
    let got: RenderResult = serde_json::from_value(answer["result"].clone()).unwrap();
    // The same plan, the same NV12 planes into the encoder and the same mixed samples: the moved
    // run read the same original and drew the same export (module docs: not the same bytes).
    assert_eq!(got.report.digests, want.report.digests);
    assert_eq!(got.report.frames, want.report.frames);
    // The same encoder both times, with no hang fallback: the bytes differ by threading alone.
    assert_eq!(got.report.video.encoder, want.report.video.encoder);
    assert!(
        got.report.fell_back.is_empty() && want.report.fell_back.is_empty(),
        "{:?} {:?}",
        got.report.fell_back,
        want.report.fell_back
    );
    assert_eq!(
        (got.report.verify.frames, got.report.verify.samples),
        (want.report.verify.frames, want.report.verify.samples)
    );
    // T5 (media spec §13.2): the moved export, decoded, against the frames it was sent.
    for q in [got.report.verify.first, got.report.verify.last] {
        assert!(q.psnr.is_none_or(|p| p >= T5_PSNR), "{q:?}");
        assert!(q.ssim >= T5_SSIM, "{q:?}");
    }
    let file = std::fs::read(moved.job.join("out/export.mp4")).unwrap();
    assert_eq!(blake3::hash(&file).to_hex().as_str(), got.report.blake3);
}

#[test]
fn a_relocated_listen_reads_its_pcm48_entry_from_the_moved_inputs() {
    // A stereo 1 kHz tone on `t2` over `[0, 3)`, its `pcm48` entry made by `media.pcm`.
    let first_root = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(first_root.path()).unwrap();
    let wav_path = base.join("one.wav");
    let pcm: Vec<f32> = (0..6 * 48_000)
        .flat_map(|i| {
            let v =
                (0.1414 * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 48_000.0).sin()) as f32;
            [v, v]
        })
        .collect();
    std::fs::write(&wav_path, wav(&pcm, 2, 48_000, WavFormat::F32, None)).unwrap();
    let media = Media {
        handle: "$a1",
        path: &wav_path,
        duration: s(6),
        video: None,
        audio: true,
    };
    let project = render_support::project(
        s(30),
        SIZE,
        vec![media.op(), clip("$c1", "t2", s(0), s(3), "$a1", s(0))],
    );
    let id = render_support::asset_id(&project, &wav_path);
    let mut manifest = RenderManifest {
        version: MANIFEST_VERSION,
        assets: vec![ManifestAsset {
            asset: id.clone(),
            kind: fin_core::AssetKind::Media,
            fingerprint: "fp-a1".into(),
            input: InputName::asset(&id).unwrap(),
            proxies: vec![],
        }],
        fonts: ManifestFonts::default(),
        pcm: Default::default(),
    };
    let key = pcm_key(
        "fp-a1",
        PcmRecipe::Pcm48,
        PcmLayout::Stereo,
        VendorClass::Software,
    )
    .to_string();
    let pcm_params = PcmParams {
        fingerprint: "fp-a1".into(),
        recipe: PcmRecipe::Pcm48,
        layout: PcmLayout::Stereo,
        decoder_class: VendorClass::Software,
        key: key.clone(),
        asset: Some(id.clone()),
        file: None,
        project_id: None,
        branch: None,
    };
    let made = Job::new();
    let mut first_binding = binding([(InputName::asset(&id).unwrap(), bound_file(&wav_path))]);
    write_in(
        made.dir.path(),
        &project,
        &manifest,
        &first_binding,
        &Value::Null,
    );
    let r = run(
        &made,
        "media.pcm",
        &serde_json::to_value(&pcm_params).unwrap(),
        &["in/manifest.json", "out/"],
    );
    assert!(matches!(r.end, End::Result(_)), "media.pcm: {:?}", r.end);
    let entry = base.join("cache").join(&key);
    std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
    std::fs::rename(made.out().join(&key), &entry).unwrap();
    let cache_input = InputName::cache(&key).unwrap();
    manifest.pcm.insert(
        id.clone(),
        ManifestPcm {
            key: key.clone(),
            input: cache_input.clone(),
        },
    );
    first_binding.inputs.insert(cache_input, bound_dir(&entry));
    let params = ListenParams {
        timeline: "tl1".into(),
        from: s(0),
        to: s(6),
        plan_samples: listen_plan_samples(&project, "tl1", s(0), s(6)).unwrap(),
        project_id: None,
        branch: None,
        rev: None,
    };
    let params = serde_json::to_value(&params).unwrap();
    let listen = |job: &Job, grants: &[&str]| -> ListenResult {
        let r = run(job, "media.listen", &params, grants);
        assert!(matches!(r.end, End::Result(_)), "media.listen: {:?}", r.end);
        serde_json::from_value(r.result().clone()).unwrap()
    };
    let first_job = Job::new();
    write_in(
        first_job.dir.path(),
        &project,
        &manifest,
        &first_binding,
        &params,
    );
    let want = listen(&first_job, &LOOK_FILES);
    assert_eq!(
        (want.stats.sources_from_cache, want.stats.sources_decoded),
        (1, 0),
        "the first listen used the entry"
    );

    // The moved job, and the binding the second root's materialiser writes (design point 3).
    let job = Job::new();
    write_in(job.dir.path(), &project, &manifest, &first_binding, &params);
    // Canonical: the worker's checked opens refuse a link at any segment (macOS `/var`).
    let jobdir = std::fs::canonicalize(job.dir.path()).unwrap();
    let asset = input_path(&jobdir, "asset", &id);
    std::fs::create_dir_all(asset.parent().unwrap()).unwrap();
    std::fs::copy(&wav_path, &asset).unwrap();
    let cached = input_path(&jobdir, "cache", &key);
    copy_dir(&entry, &cached);
    let e = serde_json::to_value(expect_of(&asset)).unwrap();
    let binding = json!({
        "version": 1,
        "inputs": {
            format!("asset:{id}"): {
                "type": "present", "path": asset, "size": e["size"], "mtimeNs": e["mtimeNs"],
                "fileId": e.get("fileId"),
            },
            format!("cache:{key}"): { "type": "presentDir", "dir": cached },
        }
    });
    std::fs::write(
        job.path("in/inputs.local.json"),
        serde_json::to_vec(&binding).unwrap(),
    )
    .unwrap();
    drop(first_root);
    let got = listen(
        &job,
        &[
            "in/snapshot.json",
            "in/manifest.json",
            "in/inputs.local.json",
            "out/",
        ],
    );
    assert_eq!(
        (got.stats.sources_from_cache, got.stats.sources_decoded),
        (1, 0),
        "the moved listen did not read the moved entry: {:?}",
        got.notes
    );
    assert_eq!(got.mix, want.mix);
    assert_eq!(got.tracks, want.tracks);
}

#[cfg(unix)]
#[test]
fn a_link_planted_in_the_moved_inputs_is_refused() {
    if !gpu_or_skip("a_link_planted_in_the_moved_inputs_is_refused") {
        return;
    }
    let root = Root::new(true);
    let manifest = root.manifest(None);
    let params = serde_json::to_value(root.look_params(true)).unwrap();
    let moved = root.relocate(&manifest, &params, None);
    // The moved original is replaced by a link to the first root's file, which still exists.
    let asset = input_path(&moved.job, "asset", &root.av1_id);
    std::fs::remove_file(&asset).unwrap();
    std::os::unix::fs::symlink(&root.av1, &asset).unwrap();
    let (code, answer) = replay(&moved.job, &[]);
    assert_eq!(code, Some(0), "{answer}");
    let reasons: Vec<_> = (answer["result"]["skipped"].as_array().unwrap().iter())
        .map(|s| s["details"]["reason"].clone())
        .collect();
    assert!(
        !reasons.is_empty() && reasons.iter().all(|r| r == "link"),
        "the planted link is refused as a link: {answer}"
    );
}

#[test]
fn a_missing_moved_input_is_originals_missing() {
    if !gpu_or_skip("a_missing_moved_input_is_originals_missing") {
        return;
    }
    let root = Root::new(false);
    let manifest = root.manifest(None);
    let params = serde_json::to_value(root.render_params()).unwrap();
    let moved = root.relocate(&manifest, &params, None);
    std::fs::remove_file(input_path(&moved.job, "asset", &root.av1_id)).unwrap();
    let id = root.av1_id.clone();
    drop(root);
    let (code, answer) = replay(&moved.job, &[]);
    assert_eq!(code, Some(1), "{answer}");
    let e = &answer["error"];
    assert_eq!(e["code"], "ORIGINALS_MISSING", "{answer}");
    // The one input not moved, found missing where the moved directory binds it, never refused
    // for where it was: an absent input with no reason is `missing`, as an original the host
    // found nothing at always was (Task 3).
    assert_eq!(
        e["details"]["assets"],
        json!([{ "asset": id, "reason": "missing" }]),
        "the missing input is reported missing where the moved directory binds it: {answer}"
    );
}

#[test]
fn a_stale_local_binding_of_the_first_root_is_not_read() {
    if !gpu_or_skip("a_stale_local_binding_of_the_first_root_is_not_read") {
        return;
    }
    let root = Root::new(true);
    let manifest = root.manifest(None);
    let look = root.look_params(true);
    let (want, bytes) = first_look(&root, &manifest, &look);
    let params = serde_json::to_value(&look).unwrap();
    let moved = root.relocate(&manifest, &params, None);
    // The first root's binding, left in the moved `in/` (design point 3's shape, as literal
    // JSON), naming files that are no longer there.
    let present = |p: &Path| {
        let e = serde_json::to_value(expect_of(p)).unwrap();
        json!({ "type": "present", "path": p, "size": e["size"], "mtimeNs": e["mtimeNs"] })
    };
    let stale = json!({
        "version": 1,
        "inputs": {
            format!("asset:{}", root.av1_id): present(&root.av1),
            format!("font:{FONT_ASSET}"): present(&root.font),
        }
    });
    std::fs::write(
        moved.job.join("in/inputs.local.json"),
        serde_json::to_vec(&stale).unwrap(),
    )
    .unwrap();
    std::fs::remove_file(&root.av1).unwrap();
    std::fs::remove_file(&root.font).unwrap();
    let (code, answer) = replay(&moved.job, &[]);
    assert_eq!(code, Some(0), "{answer}");
    assert_same_look(&moved.job, &answer, &want, &bytes);
}

#[test]
fn the_moved_directory_names_no_path_of_the_first_root() {
    let root = Root::new(true);
    let proxy_root = tempfile::tempdir().unwrap();
    let base = root.base();
    let mut manifest = root.manifest(None);
    // A proxy listed in a cache of the first root (no worker runs: the documents alone).
    let key = "0".repeat(64);
    manifest.assets[0].proxies = vec![fin_media::jobs::ManifestProxy {
        tier: fin_media::jobs::ProxyTier::Preview,
        input: InputName::cache(&key).unwrap(),
        key,
        codec: fin_media::jobs::ProxyCodec::Av1,
    }];
    let params = serde_json::to_value(root.look_params(false)).unwrap();
    let moved = root.relocate(&manifest, &params, None);
    let roots = [base, proxy_root.path().to_path_buf()];
    // Each document's string values, parsed (an escaped Windows path never matches the raw
    // text). This proves only what this file writes: the proof for `fin-node`'s documents is
    // Task 4's value test, `no_worker_document_holds_a_host_path`.
    let named: Vec<String> = files_under(&moved.job.join("in"))
        .into_iter()
        .filter(|p| p.file_name().is_some_and(|n| n != "inputs.local.json"))
        .filter(|p| {
            let doc: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
            let mut strings = Vec::new();
            strings_of(&doc, &mut strings);
            strings
                .iter()
                .any(|v| roots.iter().any(|r| Path::new(v).starts_with(r)))
        })
        .map(|p| p.strip_prefix(&moved.job).unwrap().display().to_string())
        .collect();
    assert!(
        named.is_empty(),
        "these moved files name a path of the first root: {named:?}"
    );
}

/// Every string value in `v`.
fn strings_of(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(xs) => xs.iter().for_each(|x| strings_of(x, out)),
        Value::Object(m) => m.values().for_each(|x| strings_of(x, out)),
        _ => {}
    }
}

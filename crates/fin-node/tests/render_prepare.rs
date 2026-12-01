//! The inputs of a `media.render` job (plan 6E Task 7b, Decisions 8, 9, 10; review focus 1):
//! the snapshot at the rev preflight checked, the facts read again there and compared, a
//! whole-range manifest with no proxies, the plan samples on the frame grid and the audio plan's
//! hash. The crate is a napi `cdylib`, so this includes the napi-free modules
//! (`src/media/render_inputs.rs` over `facts.rs` and `inputs.rs`).

#![allow(dead_code)]
// Tests build and inspect temporary trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]

#[path = "../src/media/facts.rs"]
mod facts;
#[path = "../src/media/inputs.rs"]
mod inputs;
mod inputs_view;
#[path = "../src/media/locate.rs"]
mod locate;
#[allow(dead_code)]
#[path = "../src/media/materialise.rs"]
mod materialise;
#[path = "../src/media/render_inputs.rs"]
mod render_inputs;
#[path = "../src/media/roots.rs"]
mod roots;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use facts::Read;
use fin_core::eval::{eval_audio, eval_frame};
use fin_core::layout::testing::FakeMeasurer;
use fin_core::{
    Asset, AssetKind, AssetLocation, Item, ItemBody, Op, Project, Rational, SCHEMA_VERSION,
    Timeline, Track, TrackKind, Tx, VideoInfo,
};
use fin_media::export::template;
use fin_media::jobs::{
    JobSnapshot, PlanSample, RenderManifest, RenderParams, RenderPurpose, RenderRange,
    audio_plan_hash,
};
use fin_store::{MAIN, Store};
use render_inputs::{Prepared, agrees, plan_of, prepare};
use roots::Roots;
use serde_json::{Value, json};
use tempfile::TempDir;

/// [`facts::read`] with the store's project folder alone mapped.
fn read(s: &Store, branch: &str, rev: Option<u64>) -> Result<Read, fin_core::CoreError> {
    facts::read(s, branch, rev, Roots::project_only(s.project_dir()))
}

fn secs(n: i64) -> Rational {
    Rational::from_int(n)
}

fn r(s: &str) -> Rational {
    s.parse().unwrap()
}

/// `n` bytes of a pattern seeded by `seed` (over 192 KiB: head, middle and tail are sampled).
fn bytes(seed: u8, n: usize) -> Vec<u8> {
    (0..n).map(|i| (i as u8).wrapping_mul(31) ^ seed).collect()
}

/// A 16-bit stereo 48 kHz WAV of 300 KiB (its samples `bytes(seed)`): a source the shallow
/// probe reads and this build decodes.
fn wav(seed: u8) -> Vec<u8> {
    let data = bytes(seed, (300 << 10) - 44);
    let mut w = Vec::with_capacity(300 << 10);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    for v in [1u16, 2] {
        w.extend_from_slice(&v.to_le_bytes());
    }
    w.extend_from_slice(&48_000u32.to_le_bytes());
    w.extend_from_slice(&192_000u32.to_le_bytes());
    for v in [4u16, 16] {
        w.extend_from_slice(&v.to_le_bytes());
    }
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(data.len() as u32).to_le_bytes());
    w.extend_from_slice(&data);
    w
}

/// Writes `rel` below `dir` (a 300 KiB WAV) and answers its fast fingerprint.
fn write(dir: &Path, rel: &str, seed: u8) -> String {
    write_bytes(dir, rel, &wav(seed))
}

fn write_bytes(dir: &Path, rel: &str, b: &[u8]) -> String {
    let p = dir.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, b).unwrap();
    fin_probe::fingerprint(&p).unwrap()
}

fn media(id: &str, path: &str, fp: &str) -> Asset {
    Asset {
        id: id.into(),
        kind: AssetKind::Media,
        // Schema 8's stored path: a `legacy` location, resolved as schema 8 resolved it.
        location: AssetLocation::legacy(path),
        fingerprint: fp.into(),
        content_hash: None,
        bin: None,
        duration: Some(secs(7200)),
        video: Some(VideoInfo::coded(1920, 1080, secs(30))),
        audio: None,
        image: None,
        lottie: None,
        font: None,
        lut: None,
    }
}

fn track(id: &str, kind: TrackKind, items: Vec<Item>) -> Track {
    let mut t = Track::new(id, kind, id.to_uppercase());
    t.items = items;
    t
}

/// A project of one timeline `tl1` at `rate` holding `tracks`.
fn project(rate: Rational, assets: Vec<Asset>, tracks: Vec<Track>) -> Project {
    let mut p = fin_core::new_project("p1".into(), "Render".into(), rate).unwrap();
    p.timelines = vec![Timeline {
        id: "tl1".into(),
        name: "tl1".into(),
        rate,
        resolution: fin_core::Resolution {
            width: 1920,
            height: 1080,
        },
        markers: Vec::new(),
        tracks,
    }];
    p.assets = assets.into_iter().map(|a| (a.id.clone(), a)).collect();
    p
}

/// `a1` (`media/a1.mov`) as one clip of `len` seconds at `rate`, in `dir`.
fn one_clip(dir: &Path, rate: Rational, len: Rational) -> Read {
    let fp = write(dir, "media/a1.mov", 1);
    let p = project(
        rate,
        vec![media("a1", "media/a1.mov", &fp)],
        vec![track(
            "v1",
            TrackKind::Video,
            vec![Item::clip("c1", "a1", secs(0), secs(0), len)],
        )],
    );
    Read {
        branch: MAIN.into(),
        rev: 7,
        tx_hash: None,
        project: p,
        roots: Roots::project_only(dir),
    }
}

/// The params a submitter sends after a preflight of `r` over `[from, to)` passed: the facts'
/// digest, no plan samples.
fn params(r: &Read, from: Rational, to: Rational) -> RenderParams {
    let f = facts::facts(
        r,
        "tl1",
        Some(from),
        Some(to),
        Some(&FakeMeasurer::default()),
    )
    .unwrap();
    RenderParams {
        project_id: "p1".into(),
        branch: r.branch.clone(),
        rev: r.rev,
        facts_digest: f.digest(),
        timeline: "tl1".into(),
        from,
        to,
        template: template::fixture("av1-web").unwrap().clone(),
        pack: None,
        purpose: RenderPurpose::Export,
        out_name: "export.mp4".into(),
        out: None,
        overwrite: false,
        resolution: None,
        // The timeline's rate, as the RPC sends it (the commit hook's bound counts frames at it).
        rate: Some(f.range.rate),
        confine: None,
        plan_samples: Vec::new(),
        qualified: vec![],
        software: None,
        audio_plan: None,
    }
}

/// A job's `in/` directory (inside its job directory, as `write_json` expects).
fn job_in(tmp: &TempDir) -> PathBuf {
    let base = fs::canonicalize(tmp.path()).unwrap();
    let dir = base.join("jobs").join("j1").join("in");
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(r: &Read, p: &RenderParams, dir: &Path) -> Result<Prepared, fin_core::CoreError> {
    prepare(r, p, dir, false, None, Some(&FakeMeasurer::default()), true)
}

fn json_of(dir: &Path, name: &str) -> Value {
    serde_json::from_slice(&fs::read(dir.join(name)).unwrap()).unwrap()
}

fn manifest(dir: &Path) -> RenderManifest {
    serde_json::from_value(json_of(dir, "manifest.json")).unwrap()
}

// ---- plan samples ---------------------------------------------------------------------------

/// Task 10's rule: the first and last frame are sampled, and every sample's `at` is exactly
/// `from + n / rate` for a frame `0 <= n < N` (otherwise `PLAN_MISMATCH {reason: noSample}`).
fn satisfies_worker_rule(range: &RenderRange, samples: &[PlanSample]) {
    let frames: Vec<u64> = samples
        .iter()
        .map(|s| {
            let n =
                s.at.checked_sub(range.from)
                    .unwrap()
                    .checked_mul(range.rate)
                    .unwrap();
            assert_eq!(n.den(), 1, "sample at {} is off the frame grid", s.at);
            let n = u64::try_from(n.num()).expect("a sample before the range");
            assert!(
                n < range.frames,
                "sample at {} is past the last frame",
                s.at
            );
            assert_eq!(range.frame_time(n).unwrap(), s.at);
            n
        })
        .collect();
    assert_eq!(frames.first(), Some(&0), "the first frame is not sampled");
    assert_eq!(
        frames.last(),
        Some(&(range.frames - 1)),
        "the last frame is not sampled"
    );
    assert!(
        frames.windows(2).all(|w| w[0] < w[1]),
        "{frames:?} not increasing"
    );
}

#[test]
fn plan_samples_first_last_every_10s() {
    let tmp = TempDir::new().unwrap();
    let rd = one_clip(tmp.path(), secs(30), secs(25));
    let p = params(&rd, secs(0), secs(25));
    let dir = job_in(&tmp);
    let got = run(&rd, &p, &dir).unwrap();
    let at: Vec<Rational> = got.plan_samples.iter().map(|s| s.at).collect();
    assert_eq!(at, [secs(0), secs(10), secs(20), r("749/30")]);
    // Each hash is the plan the worker evaluates at that frame.
    let m = FakeMeasurer::default();
    for s in &got.plan_samples {
        let plan = eval_frame(&rd.project, "tl1", s.at, Some(&m)).unwrap();
        assert_eq!(s.blake3, inputs::plan_hash(&plan), "at {}", s.at);
    }
    let range = RenderRange::of(secs(0), secs(25), secs(30), secs(25)).unwrap();
    assert_eq!(range.sample_frames(), [0, 300, 600, 749]);
}

#[test]
fn prepare_answers_the_commit_size_cap() {
    // Task 13: the commit's cap is Decision 16's, at the output size, the range's frames and rate.
    use fin_media::Size;
    use fin_media::export::{fit, preflight};
    let tmp = TempDir::new().unwrap();
    let rd = one_clip(tmp.path(), secs(30), secs(25));
    let p = params(&rd, secs(0), secs(25));
    let got = run(&rd, &p, &job_in(&tmp)).unwrap();
    let res = rd.project.timelines[0].resolution;
    let out = fit::output_size(&p.template, Size::new(res.width, res.height)).unwrap();
    let bps =
        u64::from(fit::bitrate(&p.template, out, secs(30))) + u64::from(p.template.audio.bitrate);
    assert_eq!(got.size_cap, preflight::size_cap(bps, 750, secs(30)));
    assert!(got.size_cap > 64 << 20);
}

#[test]
fn commit_bound_holds_at_every_rate() {
    // Task 13 delayed review: the commit hook's bound (from the params alone) is an upper bound
    // of prepare's cap at every accepted rate, below 1 fps too, once the params carry the rate.
    use fin_media::export::preflight;
    let r = |s: &str| s.parse::<Rational>().unwrap();
    for (rate, len) in [
        ("1/2", "5"),
        ("1/10", "25"),
        ("1/100", "1"),
        ("1/7", "3"),
        ("1001/30000", "7"),
        ("30000/1001", "7"),
        ("30", "25"),
    ] {
        let (rate, len) = (r(rate), r(len));
        let tmp = TempDir::new().unwrap();
        let rd = one_clip(tmp.path(), rate, len);
        let mut p = params(&rd, secs(0), len);
        p.rate = Some(rate);
        let got = run(&rd, &p, &job_in(&tmp)).unwrap();
        let bound = preflight::commit_bound(&p.template, p.from, p.to, p.rate);
        assert!(
            bound >= got.size_cap,
            "{rate} fps: bound {bound} < cap {}",
            got.size_cap
        );
    }
    // Without a rate the bound counts whole seconds at 1 fps, which misses well below 1 fps (one
    // frame of 100 s for [0, 1)): prepare refuses such params there, and a rate that is not the
    // timeline's anywhere.
    let rate = r("1/100");
    let tmp = TempDir::new().unwrap();
    let rd = one_clip(tmp.path(), rate, secs(25));
    let mut p = params(&rd, secs(0), secs(1));
    let cap = run(&rd, &p, &job_in(&tmp)).unwrap().size_cap;
    assert!(preflight::commit_bound(&p.template, p.from, p.to, None) < cap);
    assert!(preflight::commit_bound(&p.template, p.from, p.to, p.rate) >= cap);
    for bad in [None, Some(r("1/5"))] {
        p.rate = bad;
        let tmp = TempDir::new().unwrap();
        let e = run(&rd, &p, &job_in(&tmp)).unwrap_err();
        assert_eq!(
            (e.code.as_str(), e.details["field"].as_str()),
            ("JOB_PARAMS_INVALID", Some("rate")),
            "{bad:?}"
        );
    }
    let rd30 = one_clip(tmp.path(), secs(30), secs(5));
    let mut p30 = params(&rd30, secs(0), secs(5));
    // At 1 fps or more, older params without a rate still prepare: the 1 fps bound holds there.
    p30.rate = None;
    let tmp30 = TempDir::new().unwrap();
    run(&rd30, &p30, &job_in(&tmp30)).unwrap();
}

#[test]
fn prepare_checks_the_named_resolution() {
    // Review 1: the params may carry the timeline's resolution (the kind's memory rule); it must
    // be the one at the checked rev.
    let tmp = TempDir::new().unwrap();
    let rd = one_clip(tmp.path(), secs(30), secs(5));
    let res = rd.project.timelines[0].resolution;
    let mut p = params(&rd, secs(0), secs(5));
    p.resolution = Some(fin_media::Size::new(res.width, res.height));
    run(&rd, &p, &job_in(&tmp)).unwrap();
    p.resolution = Some(fin_media::Size::new(res.width + 2, res.height));
    let tmp2 = TempDir::new().unwrap();
    let e = run(&rd, &p, &job_in(&tmp2)).unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.details["field"].as_str()),
        ("JOB_PARAMS_INVALID", Some("resolution"))
    );
    assert!(
        fs::read_dir(job_in(&tmp2)).unwrap().next().is_none(),
        "a refused prepare writes nothing"
    );
}

#[test]
fn plan_samples_on_the_frame_grid() {
    // What prepare writes satisfies the worker's rule at awkward rates and starts.
    let cases = [
        (secs(30), secs(0), secs(25)),
        (r("30000/1001"), r("1/3"), secs(31)),
        (secs(24), r("1/3"), secs(2)),
        (r("24000/1001"), secs(5), r("5001/1000")),
        (secs(25), secs(0), r("1/50")),
        // Below 0.1 fps: a frame every 20 s.
        (r("1/20"), secs(0), secs(40)),
    ];
    for (rate, from, to) in cases {
        let tmp = TempDir::new().unwrap();
        let rd = one_clip(tmp.path(), rate, secs(40));
        let p = params(&rd, from, to);
        let dir = job_in(&tmp);
        let got = run(&rd, &p, &dir).unwrap();
        let range = RenderRange::of(from, to, rate, secs(40)).unwrap();
        satisfies_worker_rule(&range, &got.plan_samples);
        // Exactly the frames the worker requires, no more.
        let frames: Vec<u64> = got
            .plan_samples
            .iter()
            .map(|s| {
                let n = s.at.checked_sub(from).unwrap().checked_mul(rate).unwrap();
                n.num() as u64
            })
            .collect();
        assert_eq!(frames, range.sample_frames());
        let written: RenderParams = serde_json::from_value(json_of(&dir, "params.json")).unwrap();
        satisfies_worker_rule(&range, &written.plan_samples);
        assert_eq!(written.plan_samples, got.plan_samples);
    }
}

#[test]
fn audio_plan_hash_written() {
    let tmp = TempDir::new().unwrap();
    let rd = one_clip(tmp.path(), secs(30), secs(25));
    let p = params(&rd, r("1/3"), secs(12));
    let dir = job_in(&tmp);
    let got = run(&rd, &p, &dir).unwrap();
    let want = audio_plan_hash(&eval_audio(&rd.project, "tl1", r("1/3"), secs(12)).unwrap());
    assert_eq!(got.audio_plan, want);
    let written: RenderParams = serde_json::from_value(json_of(&dir, "params.json")).unwrap();
    assert_eq!(written.audio_plan.as_deref(), Some(want.as_str()));
    assert_eq!(written.plan_samples, got.plan_samples);
    // Everything else in params.json is what the submitter sent.
    let mut again = written.clone();
    again.plan_samples = Vec::new();
    again.audio_plan = None;
    again.qualified = Vec::new();
    again.software = None;
    assert_eq!(again, p);
}

// ---- the manifest ---------------------------------------------------------------------------

#[test]
fn render_manifest_has_no_proxies() {
    let tmp = TempDir::new().unwrap();
    let rd = one_clip(tmp.path(), secs(30), secs(25));
    let p = params(&rd, secs(0), secs(25));
    let dir = job_in(&tmp);
    let got = run(&rd, &p, &dir).unwrap();
    let m = manifest(&dir);
    assert_eq!(m.assets.len(), 1);
    assert!(m.assets.iter().all(|a| a.proxies.is_empty()));
    assert!(m.pcm.is_empty(), "export reads no cache entry");
    // Nor does its input list name a cache entry (#327).
    let listed: fin_media::jobs::JobInputs =
        serde_json::from_value(json_of(&dir, "inputs.json")).unwrap();
    assert!(
        listed
            .inputs
            .iter()
            .all(|i| i.name.scheme() != fin_media::jobs::Scheme::Cache)
    );
    let _ = got;
    // The render path never asks the cache for a proxy (owner answer 4; A4's opt-in is a look's).
    for file in ["render.rs", "render_inputs.rs"] {
        let src = fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src/media")
                .join(file),
        )
        .unwrap();
        for word in [
            "with_proxies",
            "proxies_for",
            "attachProxies",
            "proxy_files",
        ] {
            assert!(!src.contains(word), "{file} names {word}");
        }
    }
}

#[test]
fn manifest_covers_the_whole_range() {
    // Samples at 0, 10, 20 and 24 29/30 s see only `a1`; `a2` lies wholly between two.
    let tmp = TempDir::new().unwrap();
    let fp1 = write(tmp.path(), "media/a1.mov", 1);
    let fp2 = write(tmp.path(), "media/a2.mov", 2);
    let p = project(
        secs(30),
        vec![
            media("a1", "media/a1.mov", &fp1),
            media("a2", "media/a2.mov", &fp2),
        ],
        vec![
            track(
                "v1",
                TrackKind::Video,
                vec![Item::clip("c1", "a1", secs(0), secs(0), secs(25))],
            ),
            track(
                "v2",
                TrackKind::Video,
                vec![Item::clip("c2", "a2", secs(12), secs(0), r("1/2"))],
            ),
        ],
    );
    let rd = Read {
        branch: MAIN.into(),
        rev: 3,
        tx_hash: None,
        project: p,
        roots: Roots::project_only(tmp.path()),
    };
    let dir = job_in(&tmp);
    run(&rd, &params(&rd, secs(0), secs(25)), &dir).unwrap();
    let ids: Vec<String> = manifest(&dir).assets.into_iter().map(|a| a.asset).collect();
    assert_eq!(ids, ["a1", "a2"]);
}

#[test]
fn missing_original_in_manifest_as_null() {
    let tmp = TempDir::new().unwrap();
    let fp = write(tmp.path(), "media/a1.mov", 1);
    let p = project(
        secs(30),
        vec![
            media("a1", "media/a1.mov", &fp),
            media("a2", "media/gone.mov", "fp1:x"),
            media("a3", "media/unused.mov", "fp1:y"),
        ],
        Vec::new(),
    );
    let ids = BTreeSet::from(["a1".to_string(), "a2".to_string(), "nope".to_string()]);
    let built = inputs::build_manifest_for(&p, &ids, &BTreeSet::new(), false).unwrap();
    let m = inputs_view::view(&built, &Roots::project_only(tmp.path()), None);
    let got: Vec<(&str, bool)> = m
        .assets
        .iter()
        .map(|a| (a.asset.as_str(), a.original.is_some()))
        .collect();
    // Listed (and bound absent) with no original, never dropped; an id the project lacks has
    // nothing to list; an asset outside the set is not listed.
    assert_eq!(got, [("a1", true), ("a2", false)]);
    assert!(m.assets.iter().all(|a| a.proxies.is_empty()));
    let wire = serde_json::to_value(&built.manifest).unwrap();
    assert_eq!(wire["assets"][1]["input"], "asset:a2");
}

#[test]
fn sources_are_originals_and_fonts_only() {
    let tmp = TempDir::new().unwrap();
    let rd = one_clip(tmp.path(), secs(30), secs(25));
    let p = params(&rd, secs(0), secs(25));
    let dir = job_in(&tmp);
    let got = prepare(
        &rd,
        &p,
        &dir,
        true,
        None,
        Some(&FakeMeasurer::default()),
        true,
    )
    .unwrap();
    let original = tmp.path().join("media").join("a1.mov");
    // The manifest names the font cache and the original; neither document places them.
    let m = manifest(&dir);
    assert_eq!(
        m.fonts.cache_input,
        Some(fin_media::jobs::InputName::fonts())
    );
    assert_eq!(m.assets[0].input.as_str(), "asset:a1");
    // Bound by the materialiser without a font cache: the grants are the original alone, never a
    // cache entry (the kind binds the font cache too since 6E Task 19: `matte_original_granted`).
    let req = materialise::LocalRequest {
        roots: Some(Roots::project_only(tmp.path())),
        legacy: got.legacy.clone(),
        ..Default::default()
    };
    let answer: Value =
        serde_json::from_str(&materialise::materialise_dir(&dir, req).unwrap()).unwrap();
    assert_eq!(answer["reads"], json!([original.to_str().unwrap()]));
    assert_eq!(
        answer["absent"],
        json!([{ "input": "fonts", "reason": null }])
    );
    let binding: fin_media::jobs::InputBinding =
        serde_json::from_value(json_of(&dir, "inputs.local.json")).unwrap();
    let Some(fin_media::jobs::Bound::Present(f)) = binding.inputs.get(&m.assets[0].input) else {
        panic!("{binding:?}")
    };
    assert_eq!(f.path, original.to_str().unwrap());
}

/// 6E Task 19: a clip's legacy mask names a `matte` asset; the render's manifest lists the matte
/// and the materialiser grants its original (the font cache bound too, as the kind binds it now
/// that an export draws captions), so the worker can read it.
#[test]
fn matte_original_granted() {
    let tmp = TempDir::new().unwrap();
    let mut rd = one_clip(tmp.path(), secs(30), secs(25));
    let fp = write(tmp.path(), "media/m1.mkv", 2);
    let mut matte = media("m1", "media/m1.mkv", &fp);
    matte.kind = AssetKind::Matte;
    rd.project.assets.insert("m1".into(), matte);
    rd.project.timelines[0].tracks[0].items[0].common.mask = Some(fin_core::Mask {
        matte: "m1".into(),
        feather: 0.0,
        choke: 0.0,
        invert: false,
    });
    let p = params(&rd, secs(0), secs(25));
    let dir = job_in(&tmp);
    let got = prepare(
        &rd,
        &p,
        &dir,
        true,
        None,
        Some(&FakeMeasurer::default()),
        true,
    )
    .unwrap();
    let m = manifest(&dir);
    let listed: Vec<(&str, AssetKind)> = m
        .assets
        .iter()
        .map(|a| (a.asset.as_str(), a.kind))
        .collect();
    assert_eq!(listed, [("a1", AssetKind::Media), ("m1", AssetKind::Matte)]);
    let fonts = tmp.path().join("fonts");
    fs::create_dir_all(&fonts).unwrap();
    let req = materialise::LocalRequest {
        roots: Some(Roots::project_only(tmp.path())),
        legacy: got.legacy.clone(),
        font_cache: Some(fonts.clone()),
        ..Default::default()
    };
    let answer: Value =
        serde_json::from_str(&materialise::materialise_dir(&dir, req).unwrap()).unwrap();
    let matte_file = tmp.path().join("media").join("m1.mkv");
    let reads: Vec<&str> = answer["reads"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(reads.contains(&matte_file.to_str().unwrap()), "{answer}");
    assert_eq!(answer["absent"], json!([]), "{answer}");
}

// ---- the facts at the checked rev -----------------------------------------------------------

struct Env {
    _tmp: TempDir,
    data: PathBuf,
    dir: PathBuf,
    jobs: TempDir,
}

fn env() -> Env {
    let tmp = TempDir::new().unwrap();
    Env {
        data: tmp.path().join("server-data"),
        dir: tmp.path().join("p"),
        _tmp: tmp,
        jobs: TempDir::new().unwrap(),
    }
}

fn tx(id: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: MAIN.into(),
        base_rev,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    }
}

/// An `asset.add` of the project folder's file `rel` (a client's: a `project` location).
fn add(id: &str, rel: &str, fp: &str) -> Op {
    fin_core::AssetAdd::media(
        id,
        AssetLocation::project(rel),
        secs(60),
        Some(VideoInfo::coded(1920, 1080, secs(30))),
        None,
        fp,
    )
    .into()
}

fn insert(id: &str, asset: &str, at: i64) -> Op {
    fin_core::ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(2),
        mode: fin_core::InsertMode::Overwrite,
        body: ItemBody::Clip {
            asset: asset.into(),
            source_in: secs(0),
            speed: secs(1),
        },
    }
    .into()
}

/// `a1` and a clip of it (rev 2), an original that exists, in a store, and the asset's id (it
/// carries the device tag, spec 4 §4.9.1).
fn stored(e: &Env) -> (Store, String) {
    let mut s = Store::create(&e.data, &e.dir, "Render", secs(30), None).unwrap();
    let fp = write(&e.dir, "media/a.mov", 1);
    let added = s
        .commit(tx("m1", 0, vec![add("$a", "media/a.mov", &fp)]))
        .unwrap();
    let a1 = added.bindings["$a"].clone();
    s.commit(tx("m2", 1, vec![insert("$c", &a1, 0)])).unwrap();
    (s, a1)
}

/// The params of a preflight that passed at the head of `s` over `[0, 2)`.
fn checked(s: &Store) -> RenderParams {
    params(&read(s, MAIN, None).unwrap(), secs(0), secs(2))
}

fn is_empty(dir: &Path) -> bool {
    fs::read_dir(dir).unwrap().next().is_none()
}

#[test]
fn prepare_snapshots_at_checked_rev() {
    let e = env();
    let (mut s, a1) = stored(&e);
    let p = checked(&s);
    assert_eq!(p.rev, 2);
    let at_r = read(&s, MAIN, Some(2)).unwrap();
    // A commit lands between the preflight at 2 and prepare: a second original under the clip.
    let fp = write(&e.dir, "media/b.mov", 2);
    let added = s
        .commit(tx("m3", 2, vec![add("$b", "media/b.mov", &fp)]))
        .unwrap();
    let a2 = &added.bindings["$b"];
    s.commit(tx("m4", 3, vec![insert("$d", a2, 0)])).unwrap();
    let dir = job_in(&e.jobs);
    let got = run(&read(&s, MAIN, Some(p.rev)).unwrap(), &p, &dir).unwrap();
    assert_eq!(got.rev, 2);
    let snap: JobSnapshot = serde_json::from_value(json_of(&dir, "snapshot.json")).unwrap();
    assert_eq!((snap.rev, &snap.project), (2, &at_r.project));
    let ids: Vec<String> = manifest(&dir).assets.into_iter().map(|a| a.asset).collect();
    assert_eq!(ids, [a1]);
    let m = FakeMeasurer::default();
    for sample in &got.plan_samples {
        let plan = eval_frame(&at_r.project, "tl1", sample.at, Some(&m)).unwrap();
        assert_eq!(sample.blake3, inputs::plan_hash(&plan));
    }
    // At the head the same samples differ: the clip on top is another asset.
    let head = read(&s, MAIN, None).unwrap();
    let plan = eval_frame(&head.project, "tl1", secs(0), Some(&m)).unwrap();
    assert_ne!(got.plan_samples[0].blake3, inputs::plan_hash(&plan));
}

#[test]
fn prepare_refuses_changed_fact() {
    let e = env();
    let (s, a1) = stored(&e);
    let p = checked(&s);
    fs::remove_file(e.dir.join("media").join("a.mov")).unwrap();
    let dir = job_in(&e.jobs);
    let err = run(&read(&s, MAIN, Some(p.rev)).unwrap(), &p, &dir).unwrap_err();
    assert_eq!(err.code, "ORIGINALS_MISSING");
    assert_eq!(
        err.details,
        json!({ "assets": [{ "asset": a1, "reason": "missing" }] })
    );
    assert!(is_empty(&dir), "a refused prepare wrote job inputs");
}

#[test]
fn prepare_refuses_digest_mismatch() {
    use std::io::{Seek, SeekFrom, Write};
    let e = env();
    let (s, a1) = stored(&e);
    let p = checked(&s);
    let file = e.dir.join("media").join("a.mov");
    // Bytes the fast fingerprint does not sample change, size and mtime kept: nothing moved.
    let mtime = fs::metadata(&file).unwrap().modified().unwrap();
    let mut f = fs::OpenOptions::new().write(true).open(&file).unwrap();
    f.seek(SeekFrom::Start(100 << 10)).unwrap();
    f.write_all(b"unsampled").unwrap();
    f.set_modified(mtime).unwrap();
    drop(f);
    let dir = job_in(&e.jobs);
    run(&read(&s, MAIN, Some(p.rev)).unwrap(), &p, &dir).unwrap();
    // Facts that differ from the checked ones without a refusal of their own.
    let mut q = p.clone();
    q.facts_digest = "0".repeat(64);
    let tmp = TempDir::new().unwrap();
    let dir = job_in(&tmp);
    let err = run(&read(&s, MAIN, Some(q.rev)).unwrap(), &q, &dir).unwrap_err();
    assert_eq!(err.code, "PLAN_MISMATCH");
    assert_eq!(err.details["reason"], json!("hash"));
    assert!(is_empty(&dir));
    // The file is rewritten: its fingerprint moved.
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&file, bytes(9, 300 << 10)).unwrap();
    let tmp = TempDir::new().unwrap();
    let dir = job_in(&tmp);
    let err = run(&read(&s, MAIN, Some(p.rev)).unwrap(), &p, &dir).unwrap_err();
    assert_eq!(err.code, "ASSET_CHANGED");
    assert_eq!(err.details["asset"], json!(a1));
    assert!(is_empty(&dir));
}

#[test]
fn prepare_rev_unavailable_typed() {
    let e = env();
    let (s, _) = stored(&e);
    let err = read(&s, MAIN, Some(9)).err().unwrap();
    assert_eq!(err.code, "REV_UNAVAILABLE");
    assert_eq!(err.details["rev"], json!(9));
}

#[test]
fn prepare_refuses_params_that_do_not_agree() {
    let tmp = TempDir::new().unwrap();
    let rd = one_clip(tmp.path(), secs(30), secs(25));
    let dir = job_in(&tmp);
    // The snapshot is of another rev, or another branch, than the params name.
    let field = |e: fin_core::CoreError| (e.code, e.details["field"].as_str().unwrap().to_owned());
    let mut p = params(&rd, secs(0), secs(25));
    p.rev = 6;
    assert_eq!(
        field(run(&rd, &p, &dir).unwrap_err()),
        ("JOB_PARAMS_INVALID".into(), "rev".into())
    );
    let mut p = params(&rd, secs(0), secs(25));
    p.branch = "other".into();
    assert_eq!(
        field(run(&rd, &p, &dir).unwrap_err()),
        ("JOB_PARAMS_INVALID".into(), "branch".into())
    );
    // The arguments are checked against the params before the store is read.
    let p = params(&rd, secs(0), secs(25));
    let ok = |b: &str, rev: u64, tl: &str, from: Rational, to: Rational| {
        agrees(&p, b, rev, tl, from, to)
    };
    assert!(ok(MAIN, 7, "tl1", secs(0), secs(25)).is_ok());
    for (e, want) in [
        (ok("other", 7, "tl1", secs(0), secs(25)), "branch"),
        (ok(MAIN, 8, "tl1", secs(0), secs(25)), "rev"),
        (ok(MAIN, 7, "tl2", secs(0), secs(25)), "timeline"),
        (ok(MAIN, 7, "tl1", secs(1), secs(25)), "from"),
        (ok(MAIN, 7, "tl1", secs(0), secs(24)), "to"),
    ] {
        assert_eq!(field(e.unwrap_err()).1, want);
    }
    // Params serde cannot refuse: a digest that is not one.
    let mut p = params(&rd, secs(0), secs(25));
    p.facts_digest = "x".into();
    assert_eq!(run(&rd, &p, &dir).unwrap_err().code, "JOB_PARAMS_INVALID");
    assert!(is_empty(&dir));
}

// ---- the preflight at R ---------------------------------------------------------------------

#[test]
fn prepare_refuses_an_undecodable_source() {
    // The original is there and is the model's file, but nothing here decodes it.
    let tmp = TempDir::new().unwrap();
    let mut rd = one_clip(tmp.path(), secs(30), secs(25));
    let fp = write_bytes(tmp.path(), "media/a1.mov", &bytes(3, 300 << 10));
    rd.project.assets.get_mut("a1").unwrap().fingerprint = fp;
    let p = params(&rd, secs(0), secs(25));
    let dir = job_in(&tmp);
    let err = run(&rd, &p, &dir).unwrap_err();
    assert_eq!(err.code, "CODEC_UNAVAILABLE");
    assert_eq!(err.details["asset"], json!("a1"));
    assert!(is_empty(&dir));
}

#[test]
fn prepare_refuses_a_template_this_build_cannot_produce() {
    // H.264 has no encoder on this build (Linux: the codec plugin, or av1-web).
    let tmp = TempDir::new().unwrap();
    let rd = one_clip(tmp.path(), secs(30), secs(25));
    let mut p = params(&rd, secs(0), secs(25));
    if !cfg!(target_os = "linux") {
        return;
    }
    p.template = template::fixture("master-16x9-1080p").unwrap().clone();
    let dir = job_in(&tmp);
    assert_eq!(
        run(&rd, &p, &dir).unwrap_err().code,
        "EXPORT_TEMPLATE_UNSUPPORTED"
    );
    assert!(is_empty(&dir));
}

// ---- font files in the render manifest ------------------------------------------------------

fn font_asset(id: &str, path: &str, sha256: &str) -> Asset {
    Asset {
        id: id.into(),
        kind: AssetKind::Font,
        location: AssetLocation::legacy(path),
        fingerprint: format!("fp1:{id}"),
        content_hash: None,
        bin: None,
        duration: None,
        video: None,
        audio: None,
        image: None,
        lottie: None,
        font: Some(fin_core::FontFile {
            sha256: sha256.into(),
            size: 4,
            format: fin_core::FontFormat::Ttf,
            faces: Vec::new(),
        }),
        lut: None,
    }
}

#[test]
fn render_fonts_are_the_ranges_inside_and_hash_to_their_pin() {
    // The range's captions use `good`, `x` (stored as `../x.ttf`, out of the project) and a
    // face whose asset names a cached face's sha256 over a file that is not it; `other` is a
    // valid font the range does not use. Only `good` is listed, and only it is a source.
    let tmp = TempDir::new().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let dir = base.join("p");
    fs::create_dir_all(dir.join("fonts")).unwrap();
    let sha = |b: &[u8]| fin_fonts::sha256_hex(b);
    fs::write(dir.join("fonts/good.ttf"), b"good").unwrap();
    fs::write(dir.join("fonts/other.ttf"), b"othr").unwrap();
    fs::write(base.join("x.ttf"), b"outs").unwrap();
    let secret = base.join("id_rsa");
    fs::write(&secret, b"PRIVATE KEY").unwrap();
    let mut p = project(secs(30), Vec::new(), Vec::new());
    for a in [
        font_asset("f1", "fonts/good.ttf", &sha(b"good")),
        font_asset("f2", "fonts/other.ttf", &sha(b"othr")),
        font_asset("f3", "../x.ttf", &sha(b"outs")),
        font_asset("f4", secret.to_str().unwrap(), &sha(b"cached face")),
    ] {
        p.assets.insert(a.id.clone(), a);
    }
    let used = BTreeSet::from([sha(b"good"), sha(b"outs"), sha(b"cached face")]);
    let built = inputs::build_manifest_for(&p, &BTreeSet::new(), &used, false).unwrap();
    let m = inputs_view::view(&built, &Roots::project_only(&dir), None);
    let good = dir.join("fonts").join("good.ttf");
    let files: Vec<(&str, &str)> = m
        .fonts
        .files
        .iter()
        .map(|f| (f.sha256.as_str(), f.original.path.as_str()))
        .collect();
    assert_eq!(files, [(sha(b"good").as_str(), good.to_str().unwrap())]);
    assert_eq!(inputs_view::source_files(&m), [good.to_str().unwrap()]);
}

/// An answer where AV1 is encoded by SVT-AV1 and by a GPU encoder whose export check `pass`ed
/// (or not) on this machine, and Opus by libopus.
fn av1_caps_with_gpu(pass: bool) -> fin_media::jobs::MediaCapabilities {
    use fin_media::backend::VendorClass;
    use fin_media::jobs::{
        AdapterId, AudioCodecCaps, CapBackend, CapLevel, CodecCaps, Direction, EncoderCaps,
        ExportQuality, MediaCapabilities, Profile, WorkerInfo, WorkerSandbox,
    };
    use fin_media::{AudioCodec, VideoCodec};
    let be = |name: &str, class, direction, hw| CapBackend {
        name: name.into(),
        class,
        direction,
        hw,
    };
    let enc = |backend: &str, class, hw, quality: Option<ExportQuality>| EncoderCaps {
        backend: backend.into(),
        class,
        codec: VideoCodec::Av1,
        hw,
        intra_only: false,
        intra_fps: None,
        session_limit: None,
        adapter: hw.then_some(AdapterId {
            vendor_id: 0x1002,
            device_id: 0x7550,
            driver_major: None,
        }),
        env_id: hw.then(|| "0123456789abcdef".to_string()),
        export_quality: quality,
    };
    MediaCapabilities {
        codecs: vec![CodecCaps {
            codec: VideoCodec::Av1,
            profile: Some(Profile::Main),
            bit_depth: Some(8),
            decode: CapLevel::Sw,
            encode: CapLevel::Hw,
            backends: vec![
                be("dav1d", VendorClass::Software, Direction::Decode, false),
                be("svt-av1", VendorClass::Software, Direction::Encode, false),
                be("mf-hw", VendorClass::Gpu, Direction::Encode, true),
            ],
            guidance: vec![],
        }],
        audio: vec![AudioCodecCaps {
            codec: AudioCodec::Opus,
            profile: None,
            decode: CapLevel::Sw,
            encode: CapLevel::Sw,
            backends: vec![be(
                "libopus",
                VendorClass::Software,
                Direction::Encode,
                false,
            )],
            guidance: vec![],
        }],
        encoders: vec![
            enc("svt-av1", VendorClass::Software, false, None),
            enc(
                "mf-hw",
                VendorClass::Gpu,
                true,
                Some(ExportQuality {
                    pass,
                    psnr: if pass { 50.4 } else { 31.0 },
                    ssim: if pass { 0.997 } else { 0.9 },
                    at: "2026-11-18T16:00:00Z".into(),
                    guidance: None,
                }),
            ),
        ],
        excluded: vec![],
        dropped: vec![],
        provisional: false,
        gpu: None,
        worker: WorkerInfo {
            version: "0.0.0".into(),
            render_version: 2,
            sandbox: WorkerSandbox::None,
            shader_digest: None,
            quality_check: Some(fin_media::jobs::QUALITY_CHECK_VERSION),
        },
    }
}

/// 6E Task 31 (OD4): prepare lists the hardware encoders the chooser took as qualified, which
/// the kind hands the worker (`extra.qualified`) and `params.json` records; none without an
/// answer or when the check failed.
#[test]
fn prepare_lists_the_qualified_encoders() {
    let tmp = TempDir::new().unwrap();
    let rd = one_clip(tmp.path(), secs(30), secs(2));
    let p = params(&rd, secs(0), secs(2));
    let m = FakeMeasurer::default();
    let got = run(&rd, &p, &job_in(&tmp)).unwrap();
    assert!(got.qualified.is_empty(), "no answer, no hardware");
    assert_eq!(got.software.as_deref(), Some(&["svt-av1".to_string()][..]));
    let caps = av1_caps_with_gpu(true);
    let tmp2 = TempDir::new().unwrap();
    let dir = job_in(&tmp2);
    let got = prepare(&rd, &p, &dir, false, Some(&caps), Some(&m), true).unwrap();
    let names: Vec<_> = got.qualified.iter().map(|q| q.backend.as_str()).collect();
    assert_eq!(names, ["mf-hw"]);
    let q = &got.qualified[0];
    assert_eq!((q.psnr, q.ssim), (50.4, 0.997));
    assert_eq!(
        q.adapter.map(|a| (a.vendor_id, a.device_id)),
        Some((0x1002, 0x7550))
    );
    assert_eq!(got.software.as_deref(), Some(&["svt-av1".to_string()][..]));
    let written = json_of(&dir, "params.json");
    assert_eq!(written["qualified"][0]["backend"], "mf-hw");
    // The row's environment, which the worker recomputes before it opens the encoder (#285).
    assert_eq!(written["qualified"][0]["envId"], "0123456789abcdef");
    assert_eq!(written["software"], json!(["svt-av1"]));
    assert_eq!(
        serde_json::to_value(&got).unwrap()["qualified"][0]["checkVersion"],
        fin_media::jobs::QUALITY_CHECK_VERSION
    );
    // A failed check: nothing qualified, software only.
    let caps = av1_caps_with_gpu(false);
    let tmp3 = TempDir::new().unwrap();
    let got = prepare(&rd, &p, &job_in(&tmp3), false, Some(&caps), Some(&m), true).unwrap();
    assert!(got.qualified.is_empty());
    assert_eq!(got.software.as_deref(), Some(&["svt-av1".to_string()][..]));
}

/// 6E Task 31 review: the job's pools came from an earlier answer. Without an `hwenc` slot the
/// plan keeps no hardware encoder that passed its check since: software takes it, or, with no
/// software encoder, `PLAN_MISMATCH {reason: encoderQuality, pool: hwenc}`.
#[test]
fn prepare_without_an_hwenc_slot_plans_no_hardware() {
    let tmp = TempDir::new().unwrap();
    let rd = one_clip(tmp.path(), secs(30), secs(2));
    let p = params(&rd, secs(0), secs(2));
    let m = FakeMeasurer::default();
    let caps = av1_caps_with_gpu(true);
    let tmp2 = TempDir::new().unwrap();
    let dir = job_in(&tmp2);
    let got = prepare(&rd, &p, &dir, false, Some(&caps), Some(&m), false).unwrap();
    assert!(got.qualified.is_empty(), "no hwenc slot, no hardware");
    assert_eq!(got.software.as_deref(), Some(&["svt-av1".to_string()][..]));
    assert!(json_of(&dir, "params.json").get("qualified").is_none());
    // The GPU encoder alone: nothing serves the plan without the slot.
    let mut gpu_only = av1_caps_with_gpu(true);
    gpu_only.codecs[0].backends.retain(|b| b.name != "svt-av1");
    gpu_only.encoders.retain(|e| e.backend != "svt-av1");
    let tmp3 = TempDir::new().unwrap();
    let e = prepare(
        &rd,
        &p,
        &job_in(&tmp3),
        false,
        Some(&gpu_only),
        Some(&m),
        false,
    )
    .unwrap_err();
    assert_eq!(e.code, "PLAN_MISMATCH", "{e:?}");
    assert_eq!(e.details["reason"], "encoderQuality");
    assert_eq!(e.details["pool"], "hwenc");
    // With the slot, the qualified GPU encoder is planned.
    let tmp4 = TempDir::new().unwrap();
    let got = prepare(
        &rd,
        &p,
        &job_in(&tmp4),
        false,
        Some(&gpu_only),
        Some(&m),
        true,
    )
    .unwrap();
    assert_eq!(got.qualified.len(), 1);
    assert_eq!(got.software.as_deref(), Some(&[][..]));
}

/// A template the chooser refuses gives no software list (`None`, not an empty one, which
/// would forbid every software encoder): the worker goes by its own rule.
#[test]
fn plan_of_a_refused_template_has_no_software_list() {
    let tmp = TempDir::new().unwrap();
    let rd = one_clip(tmp.path(), secs(30), secs(2));
    let mut p = params(&rd, secs(0), secs(2));
    let mut caps = av1_caps_with_gpu(false);
    caps.codecs[0].backends.retain(|b| b.name != "svt-av1");
    caps.encoders.retain(|e| e.backend != "svt-av1");
    assert_eq!(plan_of(&p, Some(&caps)), (vec![], None));
    p.template = template::fixture("av1-web").unwrap().clone();
    let (q, software) = plan_of(&p, None);
    assert!(q.is_empty());
    assert_eq!(software, Some(vec!["svt-av1".to_string()]));
}

//! Fixtures for the `media` family tests: a project built with `fin-core` ops over an AV1
//! pattern clip (`fin-codecs`' `pattern_clip`) and an H.264 file no decoder reads, its job
//! directory (`in/snapshot.json`, `in/manifest.json`, `out/`), plan samples, and the CPU
//! reference over the same decoded frames.
// Tests write fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]
#![allow(dead_code)]

use std::collections::HashMap;
use std::fs::File;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use fin_codecs::FrameReader;
use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_compositor::{Gpu, LayerIssue, SourceFrame, SourceProvider};
use fin_container::{CodecConfig, Limits, Mp4Options, Mp4Writer, VideoTrackConfig};
use fin_core::eval::{FramePlan, Layer, eval_frame};
use fin_core::{
    AssetAdd, InsertMode, ItemBody, ItemInsert, MemIds, Op, Project, Rational, Resolution,
    SCHEMA_VERSION, Tx, VideoInfo, apply_internal, new_project,
};
use fin_media::jobs::{
    Bound, InputBinding, InputName, JobSnapshot, LookParams, MANIFEST_VERSION, ManifestAsset,
    ManifestFonts, PlanSample, RenderManifest,
};
use fin_media::{ColourTags, Rotation, Size, frame_at};

use crate::support::{Job, bound_dir, bound_file, write_manifest};

/// `p` as the disk spells it: on Windows its canonical path in Windows' own form (each 8.3
/// short name, such as a CI runner's `C:\Users\RUNNER~1` temp folder, expanded and each
/// component in its on-disk case; never `canonicalize`'s `\\?\` form), as `finisherd` hands
/// out every worker path (#870): a contained worker's opens need the exact on-disk spelling.
/// Elsewhere `p` itself.
pub fn on_disk(p: &Path) -> PathBuf {
    if cfg!(windows) {
        let full = std::fs::canonicalize(p).unwrap();
        PathBuf::from(without_verbatim(&full.to_string_lossy()))
    } else {
        p.to_path_buf()
    }
}

/// A verbatim drive or share path (`\\?\C:\…`, `\\?\UNC\server\share\…`) in Windows'
/// own form; any other path (a volume GUID path has no plain form) as it is.
pub fn without_verbatim(s: &str) -> String {
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    match s.strip_prefix(r"\\?\") {
        Some(rest)
            if rest.as_bytes().get(1) == Some(&b':')
                && rest.as_bytes()[0].is_ascii_alphabetic() =>
        {
            rest.to_owned()
        }
        _ => s.to_owned(),
    }
}

#[test]
fn a_verbatim_path_is_given_in_windows_own_form() {
    assert_eq!(
        without_verbatim(r"\\?\C:\Users\runneradmin\AppData\Local\Temp\.tmp1"),
        r"C:\Users\runneradmin\AppData\Local\Temp\.tmp1"
    );
    assert_eq!(without_verbatim(r"\\?\UNC\nas\share\sd"), r"\\nas\share\sd");
    for kept in [
        r"\\?\Volume{0b1c2d3e-0000-0000-0000-100000000000}\sd",
        r"C:\Users\RUNNER~1\x",
        "/tmp/x",
    ] {
        assert_eq!(without_verbatim(kept), kept);
    }
}

pub const CLIP_FRAMES: u32 = 64;
pub const CLIP_SIZE: Size = Size::new(320, 180);
/// Every look renders at this size (the 1920×1080 timeline at a third).
pub const OUT: Size = Size::new(640, 360);

/// Asks for `media.capabilities` at most this many times for an answer that is not
/// provisional ([`final_caps`]).
pub const CAPS_ASKS: u32 = 5;

/// How long [`final_caps`] waits before each ask after a provisional answer (#1018): growing,
/// as `finisherd`'s re-probe waits (`REPROBE_AFTER_MS`, minutes there), so ten copies of a test
/// probing at once beside busy loops do not all meet the same contention again. 15 s at most.
pub const CAPS_WAITS: [std::time::Duration; 4] = [
    std::time::Duration::from_secs(1),
    std::time::Duration::from_secs(2),
    std::time::Duration::from_secs(4),
    std::time::Duration::from_secs(8),
];

/// The first of up to [`CAPS_ASKS`] `media.capabilities` answers (`ask`'s) that is final; `answer`
/// is an ask's JSON answer. Under load the probe can run out of time (#1018): its answer is then
/// `provisional`, a codec row whose encoder or decoder timed out says `unknown`, never `none`,
/// and the next ask probes again, as the server's re-probe does. A provisional answer is checked
/// for that and asked again after a growing wait ([`CAPS_WAITS`]). Every answer is checked for [`known_encoders_opened`].
pub fn final_caps<T>(ask: impl FnMut() -> T, answer: impl Fn(&T) -> serde_json::Value) -> T {
    final_caps_waiting(ask, answer, std::thread::sleep)
}

/// [`final_caps`] with its wait between asks ([`CAPS_WAITS`]) given.
pub fn final_caps_waiting<T>(
    mut ask: impl FnMut() -> T,
    answer: impl Fn(&T) -> serde_json::Value,
    mut wait: impl FnMut(std::time::Duration),
) -> T {
    for n in 0..CAPS_ASKS {
        if n > 0 {
            wait(CAPS_WAITS[n as usize - 1]);
        }
        let got = ask();
        let a = answer(&got);
        known_encoders_opened(&a);
        if a["provisional"] != serde_json::json!(true) {
            return got;
        }
        let hung = (a["excluded"].as_array().into_iter().flatten())
            .filter(|x| x["reason"] == "hung")
            .map(|x| x["codec"].clone());
        for codec in hung {
            for row in
                (a["codecs"].as_array().into_iter().flatten()).filter(|r| r["codec"] == codec)
            {
                assert_ne!(row["encode"], "none", "a timeout said `none`: {row}");
            }
        }
        // A decoder dropped as hung timed out on its codec's fixture row (8-bit), which it
        // serves: that row is not `none` either.
        let dropped = (a["dropped"].as_array().into_iter().flatten())
            .filter(|x| x["reason"] == "hung")
            .map(|x| x["codec"].clone());
        for codec in dropped {
            for row in (a["codecs"].as_array().into_iter().flatten())
                .filter(|r| r["codec"] == codec && r["bitDepth"] == 8)
            {
                assert_ne!(row["decode"], "none", "a timeout said `none`: {row}");
            }
        }
        let limits: Vec<_> = (a["encoders"].as_array().into_iter().flatten())
            .map(|e| {
                (
                    e["backend"].clone(),
                    e["codec"].clone(),
                    e["sessionLimit"].clone(),
                )
            })
            .collect();
        eprintln!(
            "notice: a provisional capabilities answer (a timeout or an open failure under load); asking again: excluded {}, dropped {}, encoders {limits:?}",
            a["excluded"], a["dropped"]
        );
    }
    panic!("no final capabilities answer in {CAPS_ASKS} asks");
}

/// The hardware encoders every machine of this OS the tests run on has: VideoToolbox's on macOS
/// (on Windows a listed vendor MFT may not open at all, #493).
const KNOWN_HW_ENCODERS: &[&str] = if cfg!(target_os = "macos") {
    &["videotoolbox"]
} else {
    &[]
};

#[test]
fn a_provisional_answer_is_asked_again_after_a_growing_wait() {
    // #1018: under contention the probe can stay provisional for a moment (an open failure
    // retried, a session count that opened nothing); asking again at once meets the same load,
    // so each ask after a provisional answer waits longer, as `finisherd`'s re-probe does.
    let answers = [true, true, true, true, false];
    // Asks and waits in the order they happen: the first ask at once, each later one after its
    // wait.
    #[derive(Debug, PartialEq)]
    enum Step {
        Ask(usize),
        Wait(std::time::Duration),
    }
    let log = std::cell::RefCell::new(Vec::new());
    let got = final_caps_waiting(
        || {
            let n = (log.borrow().iter())
                .filter(|s| matches!(s, Step::Ask(_)))
                .count();
            log.borrow_mut().push(Step::Ask(n + 1));
            serde_json::json!({ "provisional": answers[n], "n": n + 1 })
        },
        Clone::clone,
        |d| log.borrow_mut().push(Step::Wait(d)),
    );
    assert_eq!(got["n"], 5);
    let mut want = vec![Step::Ask(1)];
    for (n, &d) in CAPS_WAITS.iter().enumerate() {
        want.extend([Step::Wait(d), Step::Ask(n + 2)]);
    }
    assert_eq!(log.into_inner(), want);
    assert!(CAPS_WAITS.windows(2).all(|w| w[0] < w[1]));
}

/// A known hardware encoder ([`KNOWN_HW_ENCODERS`]) left out because its test clip's session
/// did not open may be the machine's load, whatever its code (#1018, orch decision 2026-12-01,
/// c16833): the exclusion only lists the code, not the status, and VideoToolbox's -12915 ("not
/// available now") reads `CODEC_UNAVAILABLE` too, while a machine that has the encoder never
/// has a definite open failure. The answer is provisional and the codec's rows say `unknown`,
/// never a final `none`.
pub fn known_encoders_opened(a: &serde_json::Value) {
    let opened = (a["excluded"].as_array().into_iter().flatten()).filter(|x| {
        x["reason"] == "openFailed"
            && KNOWN_HW_ENCODERS.contains(&x["backend"].as_str().unwrap_or_default())
    });
    for x in opened {
        assert_eq!(
            a["provisional"],
            serde_json::json!(true),
            "an open failure under load gave a final answer: {x}"
        );
        for row in
            (a["codecs"].as_array().into_iter().flatten()).filter(|r| r["codec"] == x["codec"])
        {
            assert_ne!(
                row["encode"], "none",
                "an open failure said `none`: {x} {row}"
            );
        }
    }
}

/// `"n"` or `"n/d"`, reduced.
pub fn r(s: &str) -> Rational {
    let (n, d) = s.split_once('/').unwrap_or((s, "1"));
    Rational::new(n.parse().unwrap(), d.parse().unwrap()).unwrap()
}

/// Whether the GPU tests run: an adapter `FIN_GPU` names exists, else a notice and `false`
/// (`FIN_REQUIRE_GPU=1` fails instead).
pub fn gpu_or_skip(test: &str) -> bool {
    match Gpu::from_env(false) {
        Ok(_) => true,
        Err(e) if std::env::var("FIN_REQUIRE_GPU").as_deref() == Ok("1") => {
            panic!("{test}: FIN_REQUIRE_GPU=1 but {e}")
        }
        Err(e) => {
            eprintln!("{test}: skipped, no GPU adapter ({e})");
            false
        }
    }
}

/// [`gpu_or_skip`] for a platform-codec row: `FIN_REQUIRE_PLATFORM_CODECS=1` requires the GPU
/// too, so a required row cannot pass untested on a machine whose GPU did not open.
pub fn platform_gpu_or_skip(test: &str) -> bool {
    if std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() == Ok("1") {
        if let Err(e) = Gpu::from_env(false) {
            panic!("{test}: FIN_REQUIRE_PLATFORM_CODECS=1 but no GPU adapter ({e})")
        }
        return true;
    }
    gpu_or_skip(test)
}

/// A hardware AV1 decoder whose `open` fails, first in line (#133): the worker's
/// `FIN_TEST_FAKE_DECODER` (test-hooks), under a name this platform has no real decoder of, and
/// the job's `extra` that avoids the OS's own AV1 decoders (VideoToolbox on Apple M3 and later,
/// Media Foundation's and D3D11VA on Windows). dav1d opens next: a job reports its backend, `hw: false`.
pub fn av1_hw_that_fails_to_open() -> ((&'static str, String), serde_json::Value) {
    let fake = if cfg!(target_os = "macos") {
        "mf-ms"
    } else {
        "videotoolbox"
    };
    let avoid: Vec<_> = ["videotoolbox", "mf-ms", "d3d11va"]
        .into_iter()
        .filter(|b| *b != fake)
        .map(|b| serde_json::json!({ "backend": b, "codec": "av1" }))
        .collect();
    (
        ("FIN_TEST_FAKE_DECODER", format!("{fake}:av1:failOpen")),
        serde_json::json!({ "avoid": { "decoders": avoid } }),
    )
}

/// The decoder the worker opens for the fixtures' 8-bit 4:2:0 AV1 clips (the first of
/// `fin_codecs::probe::backends()`: VideoToolbox on an Apple M3 or later, Microsoft's Media
/// Foundation decoder on Windows with the AV1 Video Extension, else dav1d): its
/// name, vendor class (part of every cache key) and whether it decodes in hardware.
pub fn av1_decoder() -> (&'static str, fin_media::backend::VendorClass, bool) {
    av1_decoder_avoiding(None)
}

/// [`av1_decoder`] of a job told to avoid the backend `avoid` (the first other candidate).
pub fn av1_decoder_avoiding(
    avoid: Option<&str>,
) -> (&'static str, fin_media::backend::VendorClass, bool) {
    let s = fin_codecs::StreamDesc {
        codec: fin_media::VideoCodec::Av1,
        profile: Some(fin_media::jobs::Profile::Main),
        bit_depth: 8,
        chroma: fin_media::Chroma::Yuv420,
    };
    let backends = fin_codecs::probe::backends();
    let d = (backends.decoder_candidates(&s, None).into_iter())
        .find(|d| Some(d.entry().name) != avoid)
        .expect("an AV1 decoder");
    (d.entry().name, d.entry().class, d.hw())
}

/// Who tone-maps an HDR AV1 fixture: the OS when VideoToolbox decodes it (6B-1 Task 4), else
/// the shader (Task 10; Media Foundation, class `os` too, gives HDR as decoded: Task 6).
pub fn hdr_mapping() -> fin_media::jobs::ToneMapped {
    if av1_decoder().0 == "videotoolbox" {
        fin_media::jobs::ToneMapped::Os
    } else {
        fin_media::jobs::ToneMapped::Shader
    }
}

/// The environment a host would give the worker: [`host_env`], and without a `FIN_GPU_ADAPTER`
/// of the run's own the pin `finisherd` would set from its capability probe ([`probe_pin`]), so
/// every worker of a test draws on one GPU.
pub fn worker_env() -> Vec<(&'static str, String)> {
    let mut env = host_env();
    if std::env::var_os("FIN_GPU_ADAPTER").is_none()
        && let Some(pin) = probe_pin()
    {
        env.push(("FIN_GPU_ADAPTER", pin.clone()));
    }
    env
}

/// `FIN_TEST_HANG_SCALE` (#982, test-hooks builds only): every media test's worker multiplies its
/// encoder and decoder sessions' hang deadlines (`ENCODER_HUNG`, `DECODER_HUNG`: both read
/// `fin_codecs::scaled_hang_deadline`) by it, so a test beside every other test binary on a loaded
/// host is not cut by the product's wall-clock watchdog (Decision 20). 150 makes a proxy's 4 s
/// deadline the fixtures' 600 s (`fin_codecs::FIXTURE_HANG_DEADLINE`), and an export's 30 s floor
/// 75 min: an encoder really stuck in a render test still fails it, late. The product limits are
/// unchanged. A test whose hang is the point takes [`unscaled_worker_env`].
pub const TEST_HANG_SCALE: u32 = 150;

/// [`worker_env`] without [`TEST_HANG_SCALE`]: for a test that waits out a session's hang
/// deadline (a fake decoder that hangs, `FIN_TEST_FAKE_DECODER=…:hang`, until it falls back),
/// which runs at the product's own deadline. A test that only cancels a hanging session keeps
/// the scale, so the deadline never fires before its cancel on a loaded host.
pub fn unscaled_worker_env() -> Vec<(&'static str, String)> {
    let env: Vec<_> = (worker_env().into_iter())
        .filter(|(k, _)| *k != "FIN_TEST_HANG_SCALE")
        .collect();
    assert!(env.iter().all(|(k, _)| *k != "FIN_TEST_HANG_SCALE"));
    env
}

/// The variables `finisherd` passes every child on Windows: `ALLOWED_WINDOWS` of
/// `apps/finisherd/src/env.ts`, which `windows_child_env_is_finisherds` holds this copy to.
pub const WINDOWS_CHILD_ENV: [&str; 7] = [
    "Path",
    "USERPROFILE",
    "SYSTEMROOT",
    "SystemRoot",
    "TEMP",
    "TMP",
    "LOCALAPPDATA",
];

/// `FIN_GPU` and `FIN_GPU_ADAPTER` when set, and the Vulkan loader's ICD variables when the test
/// run names a driver (a software one on a host without a GPU): what a worker has before
/// `finisherd`'s first capability answer pins it (the probe's own job runs so); and
/// [`TEST_HANG_SCALE`].
pub fn host_env() -> Vec<(&'static str, String)> {
    // On Windows also what `finisherd` gives every child (`apps/finisherd/src/env.ts`
    // `ALLOWED_WINDOWS`): without `SystemRoot` and the rest, Microsoft's AVC DX12 encoder MFT is
    // not found in the worker (6E Task 33, measured), though a worker `finisherd` starts has it.
    let windows: &[&'static str] = if cfg!(windows) {
        &WINDOWS_CHILD_ENV
    } else {
        &[]
    };
    [
        "FIN_GPU",
        "FIN_GPU_ADAPTER",
        "VK_ICD_FILENAMES",
        "VK_DRIVER_FILES",
        "VK_ADD_DRIVER_FILES",
    ]
    .into_iter()
    .chain(windows.iter().copied())
    .filter_map(|k| std::env::var(k).ok().map(|v| (k, v)))
    .chain([("FIN_TEST_HANG_SCALE", TEST_HANG_SCALE.to_string())])
    .collect()
}

/// The adapter the capability probe would pin (spec 6D, "the host pins the probe's choice"), once
/// per test process: the best of up to three enumerations, as `<backend>:<vendor>:<device>`.
/// Without it, workers each enumerate, and on a hybrid-GPU host under load one may lose the
/// discrete GPU and draw on the integrated one, with different pixels (#494). None for
/// `FIN_GPU=software` (pins are ignored there), a CPU adapter (never pinned) or no GPU.
pub fn probe_pin() -> Option<&'static String> {
    static PIN: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    PIN.get_or_init(|| {
        if std::env::var("FIN_GPU").as_deref() == Ok("software") {
            return None;
        }
        let a = Gpu::from_env(true).ok()?.info();
        (!a.software).then(|| format!("{}:{:x}:{:x}", a.backend, a.vendor, a.device))
    })
    .as_ref()
}

/// An MP4 with one H.264 sample entry and one sample (no decoder in 6A reads it).
fn h264_file() -> Vec<u8> {
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Mp4Options::default()).unwrap();
    let track = w
        .add_video(VideoTrackConfig {
            // avcC: version 1, High profile, level 4.0, 4-byte lengths, no parameter sets.
            config: CodecConfig::Avc {
                avcc: vec![1, 100, 0, 40, 0xff, 0xe0, 0],
            },
            coded: Size::new(320, 180),
            timescale: 30_000,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            colour: ColourTags::BT709,
            hdr: None,
        })
        .unwrap();
    w.write(track, &[0, 0, 0, 1, 0x65], 0, 0, 30_000, true)
        .unwrap();
    w.finish().unwrap().into_inner()
}

/// The media files and the project over them.
pub struct Fixture {
    pub dir: tempfile::TempDir,
    pub av1: PathBuf,
    pub h264: PathBuf,
    pub project: Project,
    /// Asset ids as the ops allocated them.
    pub av1_id: String,
    pub h264_id: String,
    /// Where the job's inputs are (#327): both originals present until a test binds otherwise;
    /// [`Fixture::manifest_with`] adds the proxy entry it lists.
    pub bound: std::cell::RefCell<InputBinding>,
}

fn tx(ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: "tx-fixture".into(),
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
    }
}

impl Fixture {
    /// `t1`: the AV1 clip (64 frames at 30 fps, 320×180) for 0–2 s from its start, then the
    /// H.264 file for 2–3 s.
    pub fn new() -> Fixture {
        Fixture::with_clip(ClipSpec::default())
    }

    /// The fixture with the AV1 clip `spec` makes (`frames`, `size` and `keyint` are the
    /// fixture's): a VFR or edit-listed clip, say.
    pub fn with_clip(spec: ClipSpec) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let base = on_disk(dir.path());
        let av1 = base.join("pattern.mp4");
        let spec = ClipSpec {
            frames: CLIP_FRAMES,
            size: CLIP_SIZE,
            keyint: 16,
            ..spec
        };
        std::fs::write(&av1, pattern_clip(&spec).unwrap()).unwrap();
        let h264 = base.join("other.mp4");
        std::fs::write(&h264, h264_file()).unwrap();
        let video = |w, h| VideoInfo {
            width: w,
            height: h,
            rate: Rational::from_int(30),
            display: None,
            rotation: None,
            pixel_aspect: None,
        };
        let clip = |id: &str, at: i64, asset: &str, secs: i64| -> Op {
            ItemInsert {
                id: id.into(),
                track: "t1".into(),
                at: Rational::from_int(at),
                duration: Rational::from_int(secs),
                mode: InsertMode::Ripple,
                body: ItemBody::Clip {
                    asset: asset.into(),
                    source_in: Rational::zero(),
                    speed: Rational::from_int(1),
                },
            }
            .into()
        };
        let ops = vec![
            AssetAdd::media(
                "$v",
                fin_core::AssetLocation::legacy(av1.to_str().unwrap()),
                Rational::new(CLIP_FRAMES as i64, 30).unwrap(),
                Some(video(320, 180)),
                None,
                "fp-av1",
            )
            .into(),
            AssetAdd::media(
                "$h",
                fin_core::AssetLocation::legacy(h264.to_str().unwrap()),
                Rational::from_int(1),
                Some(video(320, 180)),
                None,
                "fp-h264",
            )
            .into(),
            clip("$c1", 0, "$v", 2),
            clip("$c2", 2, "$h", 1),
        ];
        let mut p = new_project("p1".into(), "Look".into(), Rational::from_int(30)).unwrap();
        // Landscape, as the clips (a new project's timeline is portrait).
        p.timelines[0].resolution = Resolution {
            width: 1920,
            height: 1080,
        };
        let project = apply_internal(&p, &tx(ops), &mut MemIds::after(&p))
            .unwrap()
            .project;
        let id_of = |path: &Path| {
            project
                .assets
                .values()
                .find(|a| a.location.path == path.to_str().unwrap())
                .unwrap()
                .id
                .clone()
        };
        let (av1_id, h264_id) = (id_of(&av1), id_of(&h264));
        let mut bound = InputBinding::new();
        bound
            .inputs
            .insert(InputName::asset(&av1_id).unwrap(), bound_file(&av1));
        bound
            .inputs
            .insert(InputName::asset(&h264_id).unwrap(), bound_file(&h264));
        Fixture {
            av1_id,
            h264_id,
            av1,
            h264,
            project,
            dir,
            bound: std::cell::RefCell::new(bound),
        }
    }

    /// Binds `name` as `b` in the jobs [`Fixture::job`] writes from now on.
    pub fn bind(&self, name: InputName, b: Bound) {
        self.bound.borrow_mut().inputs.insert(name, b);
    }

    /// The plan the host would sample at `t`.
    pub fn plan(&self, t: Rational) -> FramePlan {
        eval_frame(&self.project, "tl1", t, None).unwrap()
    }

    pub fn manifest(&self) -> RenderManifest {
        let asset = |id: &str, fp: &str| ManifestAsset {
            asset: id.into(),
            kind: fin_core::AssetKind::Media,
            fingerprint: fp.into(),
            input: InputName::asset(id).unwrap(),
            proxies: Vec::new(),
        };
        RenderManifest {
            version: MANIFEST_VERSION,
            assets: vec![
                asset(&self.av1_id, "fp-av1"),
                asset(&self.h264_id, "fp-h264"),
            ],
            fonts: ManifestFonts::default(),
            pcm: Default::default(),
        }
    }

    /// `media.look` params for `at` with correct samples.
    pub fn params(&self, at: &[Rational]) -> LookParams {
        LookParams {
            timeline: "tl1".into(),
            at: at.to_vec(),
            size: Some(OUT),
            plan_samples: at
                .iter()
                .map(|&t| PlanSample {
                    at: t,
                    blake3: plan_hash(&self.plan(t)),
                })
                .collect(),
            out_name: "look".into(),
            project_id: None,
            branch: None,
            rev: None,
            out_dir: None,
            originals: false,
        }
    }

    /// A job directory with this fixture's inputs (and `manifest` when given), bound as
    /// [`Fixture::bound`] says (an input it does not bind is bound absent).
    pub fn job(&self, manifest: Option<&RenderManifest>) -> Job {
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
        let m = manifest.cloned().unwrap_or_else(|| self.manifest());
        let mut b = self.bound.borrow().clone();
        for n in m.names() {
            b.inputs.entry(n.clone()).or_insert(Bound::absent(None));
        }
        write_manifest(&job, &m, &b);
        job
    }

    /// The presented frame index of the AV1 clip `frame_at` picks at timeline time `t`.
    pub fn expected_frame(&self, t: Rational) -> u32 {
        let plan = self.plan(t);
        let s = plan.layers[0].source.as_ref().unwrap();
        let reader = FrameReader::open(
            File::open(&self.av1).unwrap(),
            &Limits::default(),
            &fin_codecs::ProbeResult::software_only(),
        )
        .unwrap();
        frame_at(reader.table(), s.time).index as u32
    }

    /// The CPU reference's frame at `t` over the same decoded pictures.
    pub fn reference(&self, t: Rational) -> Vec<u8> {
        let mut src = Decoded {
            paths: HashMap::from([
                (self.av1_id.clone(), self.av1.clone()),
                (self.h264_id.clone(), self.h264.clone()),
            ]),
            readers: HashMap::new(),
        };
        fin_compositor::reference::render(&self.plan(t), &mut src, OUT).rgba8
    }
}

pub fn plan_hash(plan: &FramePlan) -> String {
    blake3::hash(serde_json::to_string(plan).unwrap().as_bytes())
        .to_hex()
        .to_string()
}

/// Decoded pictures for the reference, read with the same `FrameReader` and `frame_at`.
struct Decoded {
    paths: HashMap<String, PathBuf>,
    readers: HashMap<String, FrameReader<File>>,
}

impl SourceProvider for Decoded {
    fn frame(&mut self, l: &Layer) -> Result<SourceFrame<'_>, LayerIssue> {
        let s = l.source.as_ref().unwrap();
        let issue = |code: &str| LayerIssue {
            code: code.into(),
            details: serde_json::json!({}),
        };
        if !self.readers.contains_key(&s.asset) {
            let path = self
                .paths
                .get(&s.asset)
                .ok_or_else(|| issue("ORIGINALS_MISSING"))?;
            let reader = FrameReader::open(
                File::open(path).unwrap(),
                &Limits::default(),
                &fin_codecs::ProbeResult::software_only(),
            )
            .map_err(|e| issue(&e.code))?;
            self.readers.insert(s.asset.clone(), reader);
        }
        let reader = self.readers.get_mut(&s.asset).unwrap();
        let video = reader.info().video.clone().unwrap();
        let index = frame_at(reader.table(), s.time).index;
        let f = reader.frame(index).unwrap();
        Ok(SourceFrame {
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
    }
}

/// The colour type and the pixels of an 8-bit PNG, RGB expanded to RGBA (alpha 255).
pub fn read_png_typed(path: &Path) -> (png::ColorType, Size, Vec<u8>) {
    let d = png::Decoder::new(std::io::BufReader::new(File::open(path).unwrap()));
    let mut r = d.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut buf).unwrap();
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        // The worker writes a fully opaque frame as RGB (#362).
        png::ColorType::Rgb => buf
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::Rgba => buf,
        other => panic!("{}: colour type {other:?}", path.display()),
    };
    (info.color_type, Size::new(info.width, info.height), rgba)
}

/// The RGBA pixels of a PNG (an RGB one expanded, alpha 255).
pub fn read_png(path: &Path) -> (Size, Vec<u8>) {
    let (_, size, rgba) = read_png_typed(path);
    (size, rgba)
}

/// Writes `params` as `in/params.json` (what `--replay` reads by default).
pub fn write_params(job: &Job, params: &LookParams) {
    std::fs::write(
        job.path("in/params.json"),
        serde_json::to_vec(params).unwrap(),
    )
    .unwrap();
}

/// A proxy cache entry of the fixture's AV1 clip, in a cache directory of its own
/// (`<root>/<key[0..2]>/<key>/{proxy.mp4,table.bin,meta.json}`).
pub struct ProxyEntry {
    pub _root: tempfile::TempDir,
    pub dir: PathBuf,
    pub key: String,
}

impl ProxyEntry {
    /// The manifest's view of the entry.
    pub fn listed(&self) -> fin_media::jobs::ManifestProxy {
        fin_media::jobs::ManifestProxy {
            tier: fin_media::jobs::ProxyTier::Preview,
            key: self.key.clone(),
            input: self.input(),
            codec: fin_media::jobs::ProxyCodec::Av1,
        }
    }

    /// The entry's input name (`cache:<key>`).
    pub fn input(&self) -> InputName {
        InputName::cache(&self.key).unwrap()
    }

    /// The entry, bound present.
    pub fn bound(&self) -> (InputName, Bound) {
        (self.input(), bound_dir(&self.dir))
    }
}

/// Runs `media.proxy` (tier `1080`, AV1) on the fixture's AV1 clip and files its output the way
/// the cache does.
pub fn make_proxy(fx: &Fixture) -> ProxyEntry {
    make_proxy_of(fx.manifest().asset(&fx.av1_id).unwrap(), &fx.av1)
}

/// [`make_proxy`] of any AV1 manifest asset of fingerprint `fp-av1`, its original at `original`.
pub fn make_proxy_of(asset: &fin_media::jobs::ManifestAsset, original: &Path) -> ProxyEntry {
    use fin_media::jobs::{ProxyCodec, ProxyParams, ProxyTier, proxy_key};
    let tier = ProxyTier::Preview;
    let key = proxy_key(
        "fp-av1",
        tier,
        ProxyCodec::Av1,
        av1_decoder().1,
        fin_media::jobs::ProxySourceAudio::None,
    )
    .to_string();
    let params = ProxyParams {
        fingerprint: "fp-av1".into(),
        tier,
        codec: ProxyCodec::Av1,
        decoder_class: av1_decoder().1,
        audio: fin_media::jobs::ProxySourceAudio::None,
        key: key.clone(),
        asset: Some(asset.asset.clone()),
        file: None,
        project_id: None,
        branch: None,
        display: None,
        intra_ok: false,
    };
    let job = Job::new();
    let manifest = RenderManifest {
        version: fin_media::jobs::MANIFEST_VERSION,
        assets: vec![asset.clone()],
        fonts: Default::default(),
        pcm: Default::default(),
    };
    let b = crate::support::binding([(asset.input.clone(), bound_file(original))]);
    write_manifest(&job, &manifest, &b);
    let mut w = crate::support::spawn_with(&["media"], &worker_env());
    w.hello();
    let start = job.start(
        "media.proxy",
        serde_json::to_value(&params).unwrap(),
        &["in/manifest.json", "out/"],
    );
    w.send(&fin_jobs::HostMsg::Start(start));
    let run = w.drive(crate::support::no_calls);
    assert!(
        matches!(run.end, crate::support::End::Result(_)),
        "{:?}",
        run.end
    );
    assert!(
        run.events
            .iter()
            .any(|e| matches!(e, crate::support::Ev::Item(_, Some(_)))),
        "a proxy: {:?}",
        run.events
    );
    let root = tempfile::tempdir().unwrap();
    let dir = std::fs::canonicalize(root.path())
        .unwrap()
        .join(&key[..2])
        .join(&key);
    std::fs::create_dir_all(&dir).unwrap();
    for f in ["proxy.mp4", "table.bin", "meta.json"] {
        std::fs::copy(job.out().join(&key).join(f), dir.join(f)).unwrap();
    }
    ProxyEntry {
        _root: root,
        dir,
        key,
    }
}

impl Fixture {
    /// The manifest with `proxy` listed for the AV1 asset (and bound).
    pub fn manifest_with(&self, proxy: &ProxyEntry) -> RenderManifest {
        let (name, b) = proxy.bound();
        self.bind(name, b);
        let mut m = self.manifest();
        for a in &mut m.assets {
            if a.asset == self.av1_id {
                a.proxies = vec![proxy.listed()];
            }
        }
        m
    }
}

// The PSNR and SSIM moved to `fin_media::quality` (6E plan Task 1), so the export's own
// verification and these tests share one definition.
// Not every test binary that loads this module uses them.
#[allow(unused_imports)]
pub use fin_media::quality::{psnr_rgb, ssim_luma};

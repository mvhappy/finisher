//! The `worker` profile applied by `fin-workers` itself on macOS (plan 7C Task 8): a
//! `FIN_SELF_SANDBOX` request is applied through `fin_sandbox::self_apply` (Seatbelt,
//! `sandbox_init`) before `hello`, and the real families run under it. Each denial is an
//! observed `EPERM` (a job error quoting the OS's "Operation not permitted"), never an absence
//! of output, and each has an unsandboxed control.
#![cfg(target_os = "macos")]
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::support;

use std::path::{Path, PathBuf};

use fin_jobs::sandbox::{ENV, SelfSandbox};
use fin_jobs::{EXIT_SELF_SANDBOX, FileGrant, FileMode, HostMsg, Start};
use fin_media::backend::VendorClass;
use fin_media::jobs::LookResult;
use fin_media::testing::{Rect, read_id_rgba};
use fin_sandbox::{WorkerInput, WorkerScope};
use media_support::{Fixture, gpu_or_skip, read_png, worker_env};
use serde_json::json;
use support::{Job, Proc, Run, no_calls, spawn_with};

/// Seatbelt is present on every supported Mac; the suite never skips.
fn seatbelt(_test: &str) -> bool {
    assert!(
        std::path::Path::new("/usr/bin/sandbox-exec").is_file(),
        "Seatbelt is missing"
    );
    true
}

/// Whether the media workers run as in a macOS VM (#228, judge decision 2026-12-02): there the
/// `worker` profile grants none of the VM's paravirtual GPU and VideoToolbox clients
/// (`WORKER_IOKIT` is the Apple GPU's), so a confined media worker has no Metal adapter
/// (`GPU_UNAVAILABLE`) and no VideoToolbox, and the tests assert exactly that. `kern.hv_vmm_present`
/// says (`fin_codecs::apple::testing::in_vm`); an unreadable sysctl counts as a real Mac, so its
/// assertions fail loudly. `FIN_TEST_MAC_VM=1` runs the VM path on a Mac ([`vm_env`]).
fn on_a_vm() -> bool {
    match fin_codecs::apple::testing::in_vm() {
        Some(true) => true,
        Some(false) | None => false,
    }
}

/// A confined worker's extra environment on the VM path: on a Mac under `FIN_TEST_MAC_VM=1`,
/// the worker counts as in a VM and is granted no IOKit client, as a VM's worker is; nothing on
/// a real VM.
fn vm_env() -> Vec<(&'static str, String)> {
    use fin_codecs::apple::testing::VM_ENV;
    if std::env::var(VM_ENV).as_deref() != Ok("1") {
        return vec![];
    }
    vec![
        (VM_ENV, "1".into()),
        (fin_sandbox::macos::sbpl::TEST_NO_IOKIT_ENV, "1".into()),
    ]
}

/// Server data with a jobs root, canonical (the policy refuses anything else).
struct Server {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Server {
    fn new() -> Server {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        std::fs::create_dir_all(root.join("jobs")).unwrap();
        std::fs::create_dir_all(root.join("auth")).unwrap();
        std::fs::write(root.join("auth/local.key"), b"key").unwrap();
        Server { _dir: dir, root }
    }

    /// A job directory `<root>/jobs/<random>/` with `in/`, `out/` and `tmp/`.
    fn job(&self) -> Job {
        let dir = tempfile::Builder::new()
            .prefix("job-")
            .tempdir_in(self.root.join("jobs"))
            .unwrap();
        for d in ["in", "out", "tmp"] {
            std::fs::create_dir_all(dir.path().join(d)).unwrap();
        }
        Job { dir }
    }

    /// The worker profile's input for one cold job reading `sources`.
    fn input(&self, job: &Job, sources: Vec<PathBuf>) -> WorkerInput {
        WorkerInput {
            tmp: job.path("tmp"),
            caches: vec![],
            devices: vec![],
            server_data: self.root.clone(),
            scope: WorkerScope::Cold {
                job_dir: job.dir.path().to_path_buf(),
                sources,
            },
        }
    }
}

fn request(input: &WorkerInput) -> (&'static str, String) {
    let req = SelfSandbox {
        profile: "worker".into(),
        args: serde_json::to_value(input).unwrap(),
    };
    (ENV, serde_json::to_string(&req).unwrap())
}

/// `fin-workers <family>` under `input`, past its `hello` (which must name the profile).
fn sandboxed(family: &str, input: &WorkerInput, extra: &[(&'static str, String)]) -> Proc {
    let mut env = vec![request(input)];
    env.extend_from_slice(extra);
    let mut p = spawn_with(&[family], &env);
    let h = p.hello();
    assert_eq!(h.self_sandbox.as_deref(), Some("worker"));
    p
}

fn grant(name: &str, path: &Path, mode: FileMode) -> FileGrant {
    FileGrant {
        name: name.into(),
        path: path.to_path_buf(),
        mode,
        bytes: None,
    }
}

fn run_files(server: &Server, job: &Job, files: Vec<FileGrant>) -> Run {
    let mut p = sandboxed("test", &server.input(job, vec![]), &[]);
    let mut start: Start = job.start("test.files", json!({}), &[]);
    start.files = files;
    p.send(&HostMsg::Start(start));
    p.drive(no_calls)
}

fn assert_denied(run: &Run, what: &str) {
    let e = run.error();
    assert_eq!(e.code, "IO_ERROR", "{what}: {e:?}");
    assert!(
        e.message.contains("Operation not permitted"),
        "{what}: {e:?}"
    );
}

/// The same job without the sandbox (the control: the denial is the sandbox's).
fn run_files_unsandboxed(job: &Job, files: Vec<FileGrant>) -> Run {
    let mut p = support::spawn_with(&["test"], &[]);
    p.hello();
    let mut start: Start = job.start("test.files", json!({}), &[]);
    start.files = files;
    p.send(&HostMsg::Start(start));
    p.drive(no_calls)
}

#[test]
fn self_apply_fails_closed() {
    let server = Server::new();
    let job = server.job();
    let mut relative = server.input(&job, vec![]);
    relative.tmp = PathBuf::from("tmp");
    // A root that is a link cannot be applied (Seatbelt would grant its target).
    let link = job.path("tmp-link");
    std::os::unix::fs::symlink(job.path("tmp"), &link).unwrap();
    let mut linked = server.input(&job, vec![]);
    linked.tmp = link;
    let cases: Vec<(String, &str)> = vec![
        ("{not json".into(), "unreadable FIN_SELF_SANDBOX"),
        (
            json!({ "profile": "worker", "args": null }).to_string(),
            "unreadable worker input",
        ),
        (request(&relative).1, "not absolute"),
        (
            json!({ "profile": "plugin", "args": {} }).to_string(),
            "not applied by the process itself",
        ),
    ];
    // A link is refused, not followed to its target (Seatbelt matches resolved paths).
    let link_reason = "symbolic link";
    let cases = cases
        .into_iter()
        .chain([(request(&linked).1, link_reason)])
        .collect::<Vec<_>>();
    for (raw, want) in cases {
        let mut cmd = std::process::Command::new(support::BIN);
        let out = cmd
            .arg("test")
            .env_clear()
            .env("FIN_TEST_MARKER", "1")
            .env(ENV, &raw)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(EXIT_SELF_SANDBOX), "{raw}");
        assert!(
            out.stdout.is_empty(),
            "nothing is sent before the sandbox: {raw}"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(want), "{raw}: {stderr}");
    }
}

#[test]
fn a_sandboxed_worker_reads_only_its_grants() {
    if !seatbelt("a_sandboxed_worker_reads_only_its_grants") {
        return;
    }
    let server = Server::new();
    let job = server.job();
    std::fs::write(job.path("in/a.bin"), b"hello").unwrap();
    let ok = run_files(
        &server,
        &job,
        vec![
            grant("in/a.bin", &job.path("in/a.bin"), FileMode::Read),
            grant("out/", &job.path("out"), FileMode::Write),
        ],
    );
    assert_eq!(ok.result()["files"][0]["bytes"], 5);
    assert!(job.path("out/attempt.txt").is_file());
    // The host grants a path the worker profile does not: the kernel refuses it.
    let key = server.root.join("auth/local.key");
    let other = server.job();
    std::fs::write(other.path("in/b.bin"), b"other").unwrap();
    for (what, path) in [
        ("auth/local.key", key),
        ("another job", other.path("in/b.bin")),
    ] {
        let run = run_files(&server, &job, vec![grant("x", &path, FileMode::Read)]);
        assert_denied(&run, what);
        let control = run_files_unsandboxed(&job, vec![grant("x", &path, FileMode::Read)]);
        assert!(
            control.result()["files"][0]["bytes"].as_u64() > Some(0),
            "{what}"
        );
    }
}

#[test]
fn a_sandboxed_worker_writes_only_out_and_tmp() {
    if !seatbelt("a_sandboxed_worker_writes_only_out_and_tmp") {
        return;
    }
    let server = Server::new();
    let job = server.job();
    std::fs::write(job.path("in/a.bin"), b"hello").unwrap();
    std::fs::write(job.path("tmp/t.bin"), vec![0; 8]).unwrap();
    std::fs::write(job.path("j.bin"), vec![0; 8]).unwrap();
    let ok = run_files(
        &server,
        &job,
        vec![grant("tmp/t.bin", &job.path("tmp/t.bin"), FileMode::Write)],
    );
    assert_eq!(ok.result()["files"][0]["bytes"], 8);
    let other = server.job();
    for (what, g) in [
        (
            "in/ is read-only",
            grant("in/a.bin", &job.path("in/a.bin"), FileMode::Write),
        ),
        (
            "the job directory",
            grant("j.bin", &job.path("j.bin"), FileMode::Write),
        ),
        (
            "another job's out/",
            grant("out/", &other.path("out"), FileMode::Write),
        ),
    ] {
        assert_denied(&run_files(&server, &job, vec![g.clone()]), what);
        assert!(!other.path("out/attempt.txt").exists());
        // The control: unsandboxed, the same write works.
        run_files_unsandboxed(&job, vec![g]).result();
    }
}

#[test]
fn a_sandboxed_worker_cannot_exec() {
    if !seatbelt("a_sandboxed_worker_cannot_exec") {
        return;
    }
    let server = Server::new();
    let job = server.job();
    std::fs::write(job.path("out/pids.json"), vec![0; 64]).unwrap();
    let mut p = sandboxed("test", &server.input(&job, vec![]), &[]);
    let start = job.start(
        "test.spawn",
        json!({ "detach": "setsid", "out": "out/pids.json", "grandchildMs": 5000 }),
        &["out/pids.json"],
    );
    p.send(&HostMsg::Start(start));
    let run = p.drive(no_calls);
    // `fin-workers --test-spawn-mid` is its own binary: still not executable.
    assert_denied(&run, "exec of fin-workers");
}

/// On a Mac the look renders under the profile; on a VM (#228) the confined worker finds no GPU
/// (`GPU_UNAVAILABLE`, not a file denial) and writes nothing.
#[test]
fn media_look_renders_under_the_worker_profile_and_finds_no_gpu_on_a_vm() {
    let test = "media_look_renders_under_the_worker_profile_and_finds_no_gpu_on_a_vm";
    // On a VM the confined result is asserted whether or not the unconfined control has an
    // adapter (#228: the degraded result is required there).
    let vm = on_a_vm();
    if !seatbelt(test) || (!vm && !gpu_or_skip(test)) {
        return;
    }
    let fx = Fixture::new();
    let plain = fx.job(None);
    let server = Server::new();
    let job = server.job();
    // The job's inputs too (#327): `start` grants them when they are on disk.
    for f in [
        "in/snapshot.json",
        "in/manifest.json",
        fin_media::jobs::INPUTS_FILE,
        fin_media::jobs::BINDING_FILE,
    ] {
        std::fs::copy(plain.path(f), job.path(f)).unwrap();
    }
    let sources = vec![
        std::fs::canonicalize(&fx.av1).unwrap(),
        std::fs::canonicalize(&fx.h264).unwrap(),
    ];
    let input = server.input(&job, sources);
    let mut env = worker_env();
    env.extend(vm_env());
    let mut p = sandboxed("media", &input, &env);
    let times = [media_support::r("0"), media_support::r("1")];
    let start = job.start(
        "media.look",
        serde_json::to_value(fx.params(&times)).unwrap(),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    );
    p.send(&HostMsg::Start(start));
    let run = p.drive(no_calls);
    if vm {
        let e = run.error();
        assert_eq!(e.code, "GPU_UNAVAILABLE", "{e:?}");
        assert!(!e.message.contains("Operation not permitted"), "{e:?}");
        let out: Vec<_> = std::fs::read_dir(job.path("out")).unwrap().collect();
        assert!(out.is_empty(), "{out:?}");
        return;
    }
    let res: LookResult = serde_json::from_value(run.result().clone()).unwrap();
    // The sources were opened (granted per file) and decoded: each frame is the right one.
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    assert_eq!(res.frames.len(), 2);
    for (frame, t) in res.frames.iter().zip(times) {
        let (size, rgba) = read_png(&job.path(&format!("out/{}", frame.file)));
        let whole = Rect {
            x: 0.0,
            y: 0.0,
            width: size.width as f64,
            height: size.height as f64,
        };
        assert_eq!(
            read_id_rgba(&rgba, size.width, size.height, whole),
            Some(fx.expected_frame(t)),
            "frame at {t}"
        );
    }
    // sp6 §15: the capabilities event names the sandbox in force.
    let mut p = sandboxed("media", &input, &worker_env());
    let mut start = job.start("media.capabilities", json!({}), &[]);
    start.diagnostics = true;
    p.send(&HostMsg::Start(start));
    let run = p.drive(no_calls);
    let caps = run.diags("media.capabilities");
    assert_eq!(caps.len(), 1, "one capabilities event");
    assert_eq!(caps[0]["sandbox"], "worker", "{}", caps[0]);
}

#[test]
fn library_probe_runs_under_the_worker_profile() {
    use fin_library::params::{FileLine, LibraryProbeParams};
    if !seatbelt("library_probe_runs_under_the_worker_profile") {
        return;
    }
    let lib = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(lib.path()).unwrap();
    let lines: Vec<FileLine> = (0..2)
        .map(|i| {
            let p = root.join(format!("p{i}.png"));
            fin_probe::fixtures::write_png(&p, 8, 4);
            FileLine {
                id: i + 1,
                rel: support::rel(&[&format!("p{i}.png")]),
                expect: support::expect_of(&p),
            }
        })
        .collect();
    let server = Server::new();
    let probe = |granted: Vec<PathBuf>| {
        let job = server.job();
        let text: Vec<serde_json::Value> = lines
            .iter()
            .map(|l| serde_json::to_value(l).unwrap())
            .collect();
        job.write_in("in/files.ndjson", &text);
        let params = LibraryProbeParams {
            library: "lib1".into(),
            root: root.to_str().unwrap().into(),
            hydrate: false,
            read_bps: None,
            volume: support::identity_of(&root),
            extensions: None,
            files: "in/files.ndjson".into(),
            items: vec!["1".into(), "2".into()],
        };
        let mut p = sandboxed("library", &server.input(&job, granted), &[]);
        p.send(&HostMsg::Start(job.start(
            "library.probe",
            serde_json::to_value(&params).unwrap(),
            &["in/files.ndjson"],
        )));
        p.drive(|_, _| Ok(json!({})))
    };
    // The library root granted: both files probe as present.
    assert_eq!(
        probe(vec![root.clone()]).result()["states"],
        json!({ "present": 2 })
    );
    // Not granted: opening the root is refused by the kernel, and the job says so.
    let run = probe(vec![]);
    let e = run.error();
    assert_eq!(e.code, "LIBRARY_OFFLINE", "{e:?}");
    assert_eq!(e.details["state"]["code"], "PERMISSION_DENIED", "{e:?}");
}

/// #104: a confined scan measures the library's volume key finisherd measures unconfined (the
/// volume UUID, read through the mount point's metadata, which the `worker` profile grants), so
/// its pools never move when the first scan lands. Without that grant the worker took the
/// `f_fsid` key; now a refused UUID read is an error, never another key.
#[test]
fn a_confined_scan_measures_the_unconfined_volume_key() {
    use fin_library::ExcludeSpec;
    use fin_library::params::{LibraryScanParams, ScanMode};
    if !seatbelt("a_confined_scan_measures_the_unconfined_volume_key") {
        return;
    }
    let lib = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(lib.path()).unwrap();
    support::write_file(&root, "a/f.mov", b"x");
    let unconfined = support::identity_of(&root);
    let server = Server::new();
    let job = server.job();
    let params = LibraryScanParams {
        library: "lib1".into(),
        root: root.to_str().unwrap().into(),
        mode: ScanMode::Full,
        generation: 1,
        dirs: None,
        excludes: ExcludeSpec {
            exclude: vec![],
            include: None,
            case_sensitive: true,
        },
        threads: Some(2),
        volume: Some(unconfined.clone()),
        timing: None,
    };
    let mut p = sandboxed("library", &server.input(&job, vec![root.clone()]), &[]);
    p.send(&HostMsg::Start(job.start(
        "library.scan",
        serde_json::to_value(&params).unwrap(),
        &["out/"],
    )));
    let run = p.drive(|_, _| Ok(json!({})));
    assert_eq!(run.result()["identity"]["key"], json!(unconfined.key));
}

/// The stubbed statuses (plan 7C Task 3) on macOS: a disabled mechanism applies nothing and
/// says so in `hello` (`selfSandbox: "none"`); where the host lacks Seatbelt the worker exits
/// 78 before `hello`, naming the need.
#[test]
fn landlock_disabled_runs_unconfined_and_unavailable_refuses() {
    use fin_sandbox::status::TEST_ENV;
    let server = Server::new();
    let job = server.job();
    let key = server.root.join("auth/local.key");
    let env = [
        request(&server.input(&job, vec![])),
        (TEST_ENV, "disabled".into()),
    ];
    let mut p = spawn_with(&["test"], &env);
    assert_eq!(
        p.hello().self_sandbox.as_deref(),
        Some(fin_jobs::sandbox::NONE)
    );
    // Unconfined indeed: a path outside the profile opens.
    let mut start: Start = job.start("test.files", json!({}), &[]);
    start.files = vec![grant("x", &key, FileMode::Read)];
    p.send(&HostMsg::Start(start));
    assert_eq!(p.drive(no_calls).result()["files"][0]["bytes"], 3);

    let out = std::process::Command::new(support::BIN)
        .arg("test")
        .env_clear()
        .env("FIN_TEST_MARKER", "1")
        .env(ENV, request(&server.input(&job, vec![])).1)
        .env(TEST_ENV, "unavailable")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(EXIT_SELF_SANDBOX));
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("Seatbelt"), "{stderr}");
}

/// `media.capabilities`' report from a media worker, confined (the macOS `worker` profile) or
/// not: the backends a job would choose from.
fn capabilities(
    server: &Server,
    job: &Job,
    confined: bool,
    env: &[(&'static str, String)],
) -> serde_json::Value {
    // #1018: a final answer (a provisional one, under load, is asked for again), each ask from
    // a worker of its own: a confined worker runs the one job its sandbox request names.
    let ask = || {
        let mut p = if confined {
            sandboxed("media", &server.input(job, vec![]), env)
        } else {
            let mut p = spawn_with(&["media"], env);
            p.hello();
            p
        };
        let mut start = job.start("media.capabilities", json!({}), &[]);
        start.diagnostics = true;
        p.send(&HostMsg::Start(start));
        p.drive(no_calls)
    };
    let run = media_support::final_caps(ask, |r| r.result().clone());
    let mut caps = run.diags("media.capabilities")[0].clone();
    // The fields that name the run, not the machine.
    if let Some(o) = caps.as_object_mut() {
        o.remove("sandbox");
    }
    caps
}

/// Each codec row's identity and its backends but VideoToolbox's: what a worker without
/// VideoToolbox lists of `codecs`.
fn without_videotoolbox(codecs: &serde_json::Value) -> Vec<serde_json::Value> {
    let rows = codecs.as_array().expect("codecs");
    rows.iter()
        .map(|r| {
            let backends: Vec<_> = (r["backends"].as_array().into_iter().flatten())
                .filter(|b| b["name"] != "videotoolbox")
                .cloned()
                .collect();
            json!([r["codec"], r["profile"], r["bitDepth"], backends])
        })
        .collect()
}

/// The `worker` row on macOS (#189): a confined media worker has every backend an unconfined
/// one has, VideoToolbox's hardware decoders and encoders among them (its `mach-lookup`
/// services, `data/macos/mach-worker.txt`), so a job never drops to software for the profile.
/// On a VM (#228) it has no VideoToolbox at all, and every other backend.
#[test]
fn a_confined_media_worker_keeps_videotoolbox_on_hardware_and_loses_it_on_a_vm() {
    let test = "a_confined_media_worker_keeps_videotoolbox_on_hardware_and_loses_it_on_a_vm";
    if !seatbelt(test) {
        return;
    }
    let server = Server::new();
    let job = server.job();
    let open = capabilities(&server, &job, false, &worker_env());
    let vt = |c: &serde_json::Value| c["codecs"].to_string().contains("\"videotoolbox\"");
    // On a VM the confined report is asserted whatever the unconfined one lists (#228: the
    // degraded result is required there).
    if !on_a_vm() {
        if !vt(&open) {
            eprintln!("{test}: skipped, no VideoToolbox here");
            return;
        }
        let confined = capabilities(&server, &job, true, &worker_env());
        assert!(
            vt(&confined),
            "VideoToolbox lost under the profile: {confined}"
        );
        assert_eq!(confined["codecs"], open["codecs"]);
        assert_eq!(confined["audio"], open["audio"]);
        return;
    }
    // No GPU to pin there: the answer's `gpu` is null.
    let mut env: Vec<_> = (worker_env().into_iter())
        .filter(|(k, _)| *k != "FIN_GPU_ADAPTER")
        .collect();
    env.push(("FIN_GPU_ADAPTER", "none".into()));
    env.extend(vm_env());
    let confined = capabilities(&server, &job, true, &env);
    assert!(
        !confined.to_string().contains("\"videotoolbox\""),
        "VideoToolbox under the profile on a VM: {confined}"
    );
    assert_eq!(confined["gpu"], serde_json::Value::Null, "{confined}");
    assert_eq!(confined["audio"], open["audio"]);
    assert_eq!(
        without_videotoolbox(&confined["codecs"]),
        without_videotoolbox(&open["codecs"])
    );
}

/// One `media.proxy` of `clip` to an H.264 proxy, its decoder planned as `class`, confined or
/// not (with `extra` in a confined worker's environment): its result, or the code the item
/// failed with.
fn h264_proxy(
    clip: &Path,
    class: fin_media::backend::VendorClass,
    server: &Server,
    confined: bool,
    extra: &[(&'static str, String)],
) -> Result<fin_media::jobs::ProxyResult, String> {
    use fin_media::jobs::{ProxyCodec, ProxyParams, ProxySourceAudio, ProxyTier, proxy_key};
    let job = server.job();
    let asset = fin_media::jobs::ManifestAsset {
        asset: "a1".into(),
        kind: fin_core::AssetKind::Media,
        fingerprint: "fp-h264".into(),
        input: fin_media::jobs::InputName::asset("a1").unwrap(),
        proxies: Vec::new(),
    };
    let manifest = fin_media::jobs::RenderManifest {
        version: fin_media::jobs::MANIFEST_VERSION,
        assets: vec![asset.clone()],
        fonts: Default::default(),
        pcm: Default::default(),
    };
    let b = support::binding([(asset.input.clone(), support::bound_file(clip))]);
    support::write_manifest(&job, &manifest, &b);
    let tier = ProxyTier::Scrub;
    let audio = ProxySourceAudio::None;
    let params = ProxyParams {
        fingerprint: "fp-h264".into(),
        tier,
        codec: ProxyCodec::H264,
        decoder_class: class,
        audio,
        key: proxy_key("fp-h264", tier, ProxyCodec::H264, class, audio).to_string(),
        asset: Some(asset.asset.clone()),
        file: None,
        project_id: None,
        branch: None,
        display: None,
        intra_ok: false,
    };
    let sources = vec![clip.to_path_buf()];
    let mut p = if confined {
        let mut env = worker_env();
        env.extend_from_slice(extra);
        sandboxed("media", &server.input(&job, sources), &env)
    } else {
        let mut p = spawn_with(&["media"], &worker_env());
        p.hello();
        p
    };
    let start = job.start(
        "media.proxy",
        serde_json::to_value(&params).unwrap(),
        &["in/manifest.json", "out/"],
    );
    p.send(&HostMsg::Start(start));
    let run = p.drive(no_calls);
    for e in &run.events {
        match e {
            support::Ev::Item(i, Some(v)) if i == "fp-h264" => {
                return Ok(serde_json::from_value(v.clone()).unwrap());
            }
            support::Ev::ItemFailed(i, code) if i == "fp-h264" => {
                eprintln!(
                    "confined={confined}: the proxy failed {code}: {:?}",
                    run.events
                );
                return Err(code.clone());
            }
            _ => {}
        }
    }
    panic!("confined={confined}: no outcome: {:?}", run.end)
}

/// VideoToolbox decodes the H.264 original and encodes the H.264 proxy inside the `worker`
/// profile as it does outside (#189): the same backends, frames and size. On a VM (#228) the
/// confined worker has no VideoToolbox: an H.264 proxy of a software-made AV1 original ends as the OS codec's absence does
/// (`CODEC_UNAVAILABLE`, or another backend that says it fell back), never `ENCODE_FAILED`.
#[test]
fn videotoolbox_proxies_under_the_worker_profile_on_hardware_and_is_absent_on_a_vm() {
    let test = "videotoolbox_proxies_under_the_worker_profile_on_hardware_and_is_absent_on_a_vm";
    // On a VM the confined result is asserted whatever the unconfined control does (#228).
    let vm = on_a_vm();
    if !seatbelt(test) || (!vm && !gpu_or_skip(test)) {
        return;
    }
    // A real clip made outside the sandbox: H.264 by the OS encoder (VideoToolbox) on a Mac;
    // on a VM, where the gate may offer no VideoToolbox, AV1 by SVT-AV1 (software), decoded by
    // dav1d, so the confined H.264 proxy's encoder is what is asserted.
    let dir = tempfile::tempdir().unwrap();
    let clip = std::fs::canonicalize(dir.path()).unwrap().join("clip.mp4");
    let (codec, class) = if vm {
        (fin_media::VideoCodec::Av1, VendorClass::Software)
    } else {
        (fin_media::VideoCodec::H264, VendorClass::Os)
    };
    let spec = fin_codecs::fixture::ClipSpec {
        codec,
        frames: 12,
        size: fin_media::Size::new(320, 180),
        keyint: 6,
        ..Default::default()
    };
    std::fs::write(&clip, fin_codecs::fixture::pattern_clip(&spec).unwrap()).unwrap();
    let server = Server::new();
    if vm {
        match h264_proxy(&clip, class, &server, true, &vm_env()) {
            Err(code) => assert_eq!(code, "CODEC_UNAVAILABLE"),
            Ok(r) => {
                assert!(
                    r.backend != "videotoolbox" && r.decoder != "videotoolbox",
                    "{r:?}"
                );
                assert!(!r.fell_back.is_empty(), "{r:?}");
            }
        }
        return;
    }
    let open = h264_proxy(&clip, class, &server, false, &[]).expect("the unconfined proxy");
    if open.backend != "videotoolbox" {
        eprintln!("{test}: skipped, {open:?}");
        return;
    }
    let confined = h264_proxy(&clip, class, &server, true, &[]).expect("the confined proxy");
    assert_eq!(
        (confined.backend.as_str(), confined.decoder.as_str()),
        (open.backend.as_str(), open.decoder.as_str()),
        "{confined:?}"
    );
    assert_eq!(confined.decoder, "videotoolbox");
    assert_eq!((confined.frames, confined.size), (open.frames, open.size));
    assert!(confined.fell_back.is_empty(), "{confined:?}");
}

/// A file the test puts in the user's own Metal shader cache (`getconf DARWIN_USER_CACHE_DIR`'s
/// `com.apple.metal`, made if missing), so the cache's refusal is asked of a file it holds even
/// on a machine whose Metal has never written there (a fresh VM). The file is made new under a
/// random name (never one an earlier run left, or another file of the cache's) and removed on
/// drop; the cache directory goes too, if empty, only when this probe made it.
struct UsersMetalCacheProbe {
    file: tempfile::NamedTempFile,
    _dir: MadeDir,
}

/// A directory removed on drop if this test made it (and only if empty).
struct MadeDir(Option<PathBuf>);

impl Drop for MadeDir {
    fn drop(&mut self) {
        if let Some(dir) = &self.0 {
            let _ = std::fs::remove_dir(dir);
        }
    }
}

impl UsersMetalCacheProbe {
    fn new() -> Self {
        use std::io::Write;
        let out = std::process::Command::new("/usr/bin/getconf")
            .arg("DARWIN_USER_CACHE_DIR")
            .output()
            .unwrap();
        assert!(out.status.success(), "getconf DARWIN_USER_CACHE_DIR");
        let dir =
            PathBuf::from(String::from_utf8(out.stdout).unwrap().trim()).join("com.apple.metal");
        let made = match std::fs::create_dir(&dir) {
            Ok(()) => true,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => false,
            Err(e) => panic!("{dir:?}: {e}"),
        };
        let dir_guard = MadeDir(made.then(|| dir.clone()));
        let dir = std::fs::canonicalize(&dir).unwrap();
        // Owned (removed on drop) from its exclusive creation on, before anything is written.
        let mut file = tempfile::Builder::new()
            .prefix("finisher-sandbox-probe-")
            .tempfile_in(&dir)
            .unwrap();
        file.write_all(b"probe").unwrap();
        file.flush().unwrap();
        Self {
            file,
            _dir: dir_guard,
        }
    }

    fn path(&self) -> PathBuf {
        self.file.path().to_path_buf()
    }
}

/// A cold two-frame look of `fx` in a new job and a new process (confined, or not), with `extra`
/// in its environment and `caches` granted read-only: its wall time from the spawn.
fn cold_look(
    server: &Server,
    fx: &Fixture,
    confined: bool,
    caches: Vec<PathBuf>,
    extra: &[(&'static str, String)],
) -> std::time::Duration {
    let (run, took) = look_run(server, fx, confined, caches, extra);
    let res: LookResult = serde_json::from_value(run.result().clone()).unwrap();
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    assert_eq!(res.frames.len(), 2);
    took
}

/// [`cold_look`]'s run, whatever it ended with, and its wall time from the spawn.
fn look_run(
    server: &Server,
    fx: &Fixture,
    confined: bool,
    caches: Vec<PathBuf>,
    extra: &[(&'static str, String)],
) -> (Run, std::time::Duration) {
    let plain = fx.job(None);
    let job = server.job();
    for f in [
        "in/snapshot.json",
        "in/manifest.json",
        fin_media::jobs::INPUTS_FILE,
        fin_media::jobs::BINDING_FILE,
    ] {
        std::fs::copy(plain.path(f), job.path(f)).unwrap();
    }
    let sources = vec![
        std::fs::canonicalize(&fx.av1).unwrap(),
        std::fs::canonicalize(&fx.h264).unwrap(),
    ];
    let mut input = server.input(&job, sources);
    input.caches = caches;
    let mut env = worker_env();
    env.extend_from_slice(extra);
    let t0 = std::time::Instant::now();
    let mut p = if confined {
        sandboxed("media", &input, &env)
    } else {
        let mut p = spawn_with(&["media"], &env);
        p.hello();
        p
    };
    let times = [media_support::r("0"), media_support::r("1")];
    let start = job.start(
        "media.look",
        serde_json::to_value(fx.params(&times)).unwrap(),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    );
    p.send(&HostMsg::Start(start));
    let run = p.drive(no_calls);
    let took = t0.elapsed(); // wall-clock: the cold look's time is what the test measures
    (run, took)
}

/// 7C Task 21 (#876): Finisher's own Metal shader archive. `fin-workers media --metal-archive`
/// records it (unconfined, as `finisherd` runs it; no input read); a confined look given it read-only builds its pipelines
/// without compiling them (well under the same look without it, which compiles every one: the
/// profile reaches none of the user's Metal caches); the worker cannot write it; and the user's
/// own `com.apple.metal` cache is refused to it. On a VM (#228) a confined look given the
/// archive's path finds no GPU (`GPU_UNAVAILABLE`, not a file denial) whatever the unconfined
/// GPU or recording does there, and the user's cache is still refused.
#[test]
fn a_confined_media_worker_uses_finishers_metal_archive_and_not_the_users_cache() {
    let test = "a_confined_media_worker_uses_finishers_metal_archive_and_not_the_users_cache";
    let vm = on_a_vm();
    if !seatbelt(test) || (!vm && !gpu_or_skip(test)) {
        return;
    }
    let server = Server::new();
    if vm {
        return confined_look_on_a_vm(&server);
    }
    // The recording, as `finisherd` runs it: unconfined, no input, one new file.
    let rec = tempfile::tempdir().unwrap();
    let recorded = std::fs::canonicalize(rec.path())
        .unwrap()
        .join("metal.archive");
    let out = std::process::Command::new(support::BIN)
        .args(["media", "--metal-archive"])
        .arg(&recorded)
        .envs(worker_env())
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() && err.contains("cannot read back the archive it wrote") {
        // A paravirtual GPU (GitHub's macOS runners) writes archives it cannot open as a
        // library: the recorder refuses them and keeps no file, so workers compile from
        // source (#876, #228). Only such a device may answer so.
        let name = fin_compositor::Gpu::from_env(false).unwrap().info().name;
        assert!(name.contains("Paravirtual"), "{name}: {err}");
        assert!(!recorded.exists(), "no archive is kept");
        eprintln!("notice: {name} cannot read back a Metal archive; skipping the archive rows");
        return;
    }
    assert!(out.status.success(), "{err}");
    let answer: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(answer["pipelines"].as_u64() > Some(0), "{answer}");
    // Refused: a second recording over it, a relative path.
    for bad in [recorded.display().to_string(), "metal.archive".into()] {
        let st = std::process::Command::new(support::BIN)
            .args(["media", "--metal-archive", &bad])
            .output()
            .unwrap()
            .status;
        assert_eq!(st.code(), Some(2), "{bad}");
    }
    // Published under `gpu-shader-cache/` as `finisherd` does, but left writable by its mode
    // (`finisherd` makes it 0444), so a refused write below is the profile's.
    let generation = server.root.join("gpu-shader-cache/g-test");
    std::fs::create_dir_all(&generation).unwrap();
    let archive = generation.join("metal.archive");
    std::fs::copy(&recorded, &archive).unwrap();
    let bytes = std::fs::read(&archive).unwrap();

    let fx = Fixture::new();
    let env = [("FIN_METAL_ARCHIVE", archive.display().to_string())];
    // `FIN_TEST_LOOK_RUNS` (default 3) of each, interleaved: confined with the archive, confined
    // without it (every pipeline compiled), unconfined (the user's own Metal cache, warm).
    let runs: usize = std::env::var("FIN_TEST_LOOK_RUNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3);
    let (mut with, mut without, mut open) = (vec![], vec![], vec![]);
    for _ in 0..runs {
        with.push(cold_look(&server, &fx, true, vec![archive.clone()], &env));
        without.push(cold_look(&server, &fx, true, vec![], &[]));
        open.push(cold_look(&server, &fx, false, vec![], &[]));
    }
    let pct = |v: &mut Vec<std::time::Duration>, q: f64| {
        v.sort();
        v[((v.len() - 1) as f64 * q).round() as usize]
    };
    for (what, v) in [
        ("archive", &mut with),
        ("no archive", &mut without),
        ("unconfined", &mut open),
    ] {
        eprintln!(
            "cold two-frame look, {what}: p50 {:?} p95 {:?} ({runs} runs)",
            pct(v, 0.5),
            pct(v, 0.95)
        );
    }
    let (hit, miss) = (pct(&mut with, 0.5), pct(&mut without, 0.5));
    assert!(hit * 2 < miss, "with the archive {hit:?}, without {miss:?}");
    assert_eq!(std::fs::read(&archive).unwrap(), bytes, "never written");

    // Granted read-only: a write is refused.
    let job = server.job();
    let mut input = server.input(&job, vec![]);
    input.caches = vec![archive.clone()];
    let mut p = sandboxed("test", &input, &[]);
    let mut start: Start = job.start("test.files", json!({}), &[]);
    start.files = vec![grant("a", &archive, FileMode::Write)];
    p.send(&HostMsg::Start(start));
    assert_denied(&p.drive(no_calls), "a write to the archive");

    users_metal_cache_is_refused(&server);
}

/// [`a_confined_media_worker_uses_finishers_metal_archive_and_not_the_users_cache`] on a VM:
/// the archive is recorded unconfined where the VM's GPU can (its paravirtual GPU may have
/// none, or fail the archive's readback); where not, the path `finisherd` would grant holds an
/// unrecorded (empty) file. Either way the confined look given it finds no GPU, never writes it,
/// and the user's cache is refused.
fn confined_look_on_a_vm(server: &Server) {
    let generation = server.root.join("gpu-shader-cache/g-test");
    std::fs::create_dir_all(&generation).unwrap();
    let archive = generation.join("metal.archive");
    let recorded = std::process::Command::new(support::BIN)
        .args(["media", "--metal-archive"])
        .arg(&archive)
        .envs(worker_env())
        .output()
        .unwrap();
    if !recorded.status.success() {
        eprintln!(
            "no archive recorded on this VM: {}",
            String::from_utf8_lossy(&recorded.stderr)
        );
        let _ = std::fs::remove_file(&archive);
        std::fs::write(&archive, b"").unwrap();
    }
    let bytes = std::fs::read(&archive).unwrap();
    let fx = Fixture::new();
    let mut env = vec![("FIN_METAL_ARCHIVE", archive.display().to_string())];
    env.extend(vm_env());
    let (run, _) = look_run(server, &fx, true, vec![archive.clone()], &env);
    let e = run.error();
    assert_eq!(e.code, "GPU_UNAVAILABLE", "{e:?}");
    assert!(!e.message.contains("Operation not permitted"), "{e:?}");
    assert_eq!(std::fs::read(&archive).unwrap(), bytes, "never written");
    users_metal_cache_is_refused(server);
}

/// The user's own Metal cache (`com.apple.metal`): refused to a confined worker (read only;
/// nothing of it is written), readable unconfined. Asked of a file the test puts there.
fn users_metal_cache_is_refused(server: &Server) {
    let probe = UsersMetalCacheProbe::new();
    let file = probe.path();
    let run = run_files(
        server,
        &server.job(),
        vec![grant("x", &file, FileMode::Read)],
    );
    assert_denied(&run, "the user's com.apple.metal");
    let control = run_files_unsandboxed(&server.job(), vec![grant("x", &file, FileMode::Read)]);
    assert_eq!(control.result()["files"][0]["bytes"], 5, "{file:?}");
}

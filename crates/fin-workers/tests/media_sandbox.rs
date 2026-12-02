//! Media workers under 7C's Linux Landlock `worker` profile (plan 6B-1 Task 18, sp6 §3.5.1).
//! Each worker gets the `WorkerInput` the job host's `SandboxSpawner` maps a media job's
//! grants to (`fin_sandbox::spawner::grants::worker_input`, family `media`: `in/` read, `out/`
//! and the private temp written, the job's sources, the font cache and the named media cache
//! entries read, the GPU rows), applied by `fin-workers media` itself before `hello`.
//!
//! The escape rows run inside a real `fin-workers media` process (`media.testEscape`, a
//! `test-hooks` kind that only makes file-system attempts) and follow 7C's escape suite: each
//! denial is an observed `EACCES`/`EPERM`/`EXDEV`, and every denied attempt succeeds in an
//! unconfined media worker on a fresh tree (the control), so the denial is the profile's. The
//! positive rows run `media.look`, `media.proxy` and `media.thumbs` under the profile on the
//! GPU `FIN_GPU` names (lavapipe in CI) and compare every output byte with an unconfined run.
//! Skipped without Landlock (or without a GPU for the media rows) unless
//! `FIN_REQUIRE_LANDLOCK=1` (`FIN_REQUIRE_GPU=1`).
#![cfg(target_os = "linux")]
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::support;

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use fin_core::events::payloads::AdapterPick;
use fin_jobhost::spawner::{PathGrant, Profile, Program, Qos, Role, SpawnRequest};
use fin_jobs::sandbox::{ENV, NONE, SelfSandbox};
use fin_jobs::{EXIT_SELF_SANDBOX, FileMode, HostMsg};
use fin_media::jobs::{
    Bound, InputName, LookResult, ManifestProxy, ProxyCodec, ProxyParams, ProxySourceAudio,
    ProxyTier, RenderManifest, ThumbsMode, ThumbsParams, proxy_key, thumbs_key,
};
use fin_sandbox::WorkerInput;
use fin_sandbox::linux::landlock::{Support, query};
use fin_sandbox::spawner::grants::worker_input;
use fin_sandbox::status::TEST_ENV;
use media_support::{Fixture, av1_decoder, gpu_or_skip, make_proxy, r, worker_env};
use serde_json::{Value, json};
use support::{End, Job, Proc, Run, no_calls, spawn_with};

const EPERM: i32 = 1;
const EACCES: i32 = 13;
const EXDEV: i32 = 18;

fn landlock(test: &str) -> bool {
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

/// A server, a project and a home, canonical: server data with a cold job, another job, the
/// font cache and two media cache entries (one the job names); the project's `sources/` with
/// the job's source and another; `~/.ssh` of a test home.
struct Tree {
    _d: tempfile::TempDir,
    base: PathBuf,
    job: Job,
}

const NAMED_KEY: &str = "ab11111111111111111111111111111111111111111111111111111111111111";
const OTHER_KEY: &str = "cd22222222222222222222222222222222222222222222222222222222222222";
const FONT: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

impl Tree {
    fn new() -> Tree {
        let d = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(d.path()).unwrap();
        for (p, text) in [
            ("srv/auth/local.key", "key"),
            ("srv/settings.json", "{}"),
            ("srv/jobs/other/in/manifest.json", "{}"),
            (&format!("srv/fonts/{FONT}"), "font"),
            (&format!("srv/cache/media/ab/{NAMED_KEY}/proxy.mp4"), "p"),
            (&format!("srv/cache/media/ab/{NAMED_KEY}/table.bin"), "t"),
            (&format!("srv/cache/media/ab/{NAMED_KEY}/meta.json"), "{}"),
            (&format!("srv/cache/media/cd/{OTHER_KEY}/proxy.mp4"), "q"),
            ("project/project.json", "{}"),
            ("project/sources/a.mp4", "a"),
            ("project/sources/b.mp4", "b"),
            ("home/.ssh/id_ed25519", "secret"),
            // The shared Mesa shader cache (sp6 §26.7 answer 8): this run's generation, granted
            // file by file, and an older one that is not.
            ("srv/gpu-shader-cache/g1/db0.foz", "foz"),
            ("srv/gpu-shader-cache/g1/db0_idx.foz", "idx"),
            ("srv/gpu-shader-cache/g0/db0.foz", "old"),
        ] {
            let p = base.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        // A link in the cache pointing out of it (`finisherd` writes none; Landlock must not
        // follow one that appears).
        std::os::unix::fs::symlink(
            base.join("home/.ssh/id_ed25519"),
            base.join("srv/gpu-shader-cache/g1/out.foz"),
        )
        .unwrap();
        let job = server_job(&base.join("srv"));
        std::fs::write(job.path("in/manifest.json"), "{}").unwrap();
        std::fs::write(job.path("out/frame.png"), "png").unwrap();
        Tree { _d: d, base, job }
    }

    fn p(&self, rel: &str) -> PathBuf {
        self.base.join(rel)
    }

    fn entry(&self, key: &str) -> PathBuf {
        self.p(&format!("srv/cache/media/{}/{key}", &key[..2]))
    }

    /// A cold look's grants as `finisherd` makes them: its source, the font cache, the files
    /// of the proxy entry it lists and the shader cache's database files.
    fn input(&self) -> WorkerInput {
        let entry = self.entry(NAMED_KEY);
        media_input(
            &self.p("srv"),
            &self.job,
            &[
                self.p("project/sources/a.mp4"),
                self.p("srv/fonts"),
                entry.join("proxy.mp4"),
                entry.join("table.bin"),
                entry.join("meta.json"),
                self.p("srv/gpu-shader-cache/g1/db0.foz"),
                self.p("srv/gpu-shader-cache/g1/db0_idx.foz"),
            ],
        )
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
    let input = worker_input(&req, srv).expect("the spawner maps a media job");
    assert!(
        !input.devices.is_empty(),
        "the media family gets the GPU rows"
    );
    input
}

fn request(input: &WorkerInput) -> (&'static str, String) {
    let req = SelfSandbox {
        profile: "worker".into(),
        args: serde_json::to_value(input).unwrap(),
    };
    (ENV, serde_json::to_string(&req).unwrap())
}

/// `fin-workers media` under `input` (`None`: unconfined), past its `hello`.
fn media(input: Option<&WorkerInput>, extra: &[(&'static str, String)]) -> Proc {
    let mut env = worker_env();
    env.extend(input.map(request));
    env.extend_from_slice(extra);
    let mut p = spawn_with(&["media"], &env);
    let h = p.hello();
    let want = input.map(|_| "worker");
    if extra.iter().all(|(k, _)| *k != TEST_ENV) {
        assert_eq!(h.self_sandbox.as_deref(), want, "the worker's hello");
    }
    p
}

/// Runs `kind` once on a fresh worker.
fn run(input: Option<&WorkerInput>, job: &Job, kind: &str, params: Value, files: &[&str]) -> Run {
    let mut p = media(input, &[]);
    p.send(&HostMsg::Start(job.start(kind, params, files)));
    p.drive(no_calls)
}

/// The attempts' `errno`s (`None`: it succeeded), made by a media worker under `input`.
fn attempts(input: Option<&WorkerInput>, job: &Job, list: &[Value]) -> Vec<Option<i32>> {
    let run = run(
        input,
        job,
        "media.testEscape",
        json!({ "attempts": list }),
        &[],
    );
    serde_json::from_value(run.result()["errnos"].clone()).unwrap()
}

/// Each case under the profile (fresh tree), then each denied one unconfined (fresh tree).
fn check(test: &str, cases: &[(Value, bool)]) {
    let ops = |t: &Tree| -> Vec<Value> {
        let base = t.base.to_str().unwrap().to_owned();
        let job = t.job.dir.path().to_str().unwrap().to_owned();
        cases
            .iter()
            .map(|(op, _)| {
                let s = op.to_string().replace("$T", &base).replace("$J", &job);
                serde_json::from_str(&s).unwrap()
            })
            .collect()
    };
    let tree = Tree::new();
    let got = attempts(Some(&tree.input()), &tree.job, &ops(&tree));
    let control_tree = Tree::new();
    let control = attempts(None, &control_tree.job, &ops(&control_tree));
    let mut failures = vec![];
    for (((op, allow), got), control) in cases.iter().zip(got).zip(control) {
        let denied = matches!(got, Some(EACCES | EPERM | EXDEV));
        if *allow && got.is_some() {
            failures.push(format!("{op} should succeed: errno {got:?}"));
        }
        if !*allow && !denied {
            failures.push(format!("{op} should be denied: {got:?}"));
        }
        if !*allow && control.is_some() {
            failures.push(format!("{op} unconfined (control): errno {control:?}"));
        }
    }
    assert!(failures.is_empty(), "{test}: {failures:#?}");
}

fn create(path: &str) -> Value {
    json!({ "op": "create", "path": path })
}

fn read(path: &str) -> Value {
    json!({ "op": "read", "path": path })
}

const ALLOW: bool = true;
const DENY: bool = false;

#[test]
fn media_writes_outside_out_are_denied() {
    if !landlock("media_writes_outside_out_are_denied") {
        return;
    }
    // `/tmp` (the system temp) outside the worker's private temp.
    let elsewhere = tempfile::tempdir().unwrap();
    let outside = elsewhere
        .path()
        .join("planted")
        .to_str()
        .unwrap()
        .to_owned();
    check(
        "media_writes_outside_out_are_denied",
        &[
            (create("$J/out/new.png"), ALLOW),
            (create("$J/tmp/scratch"), ALLOW),
            (create("$J/in/x"), DENY),
            (
                json!({ "op": "write", "path": "$J/in/manifest.json" }),
                DENY,
            ),
            (create("$J/x"), DENY),
            (
                create(&format!("$T/srv/cache/media/ab/{NAMED_KEY}/x")),
                DENY,
            ),
            (
                json!({ "op": "write", "path": format!("$T/srv/cache/media/ab/{NAMED_KEY}/proxy.mp4") }),
                DENY,
            ),
            (create("$T/srv/cache/media/x"), DENY),
            (create("$T/srv/fonts/x"), DENY),
            (create("$T/project/planted.txt"), DENY),
            (create("$T/project/sources/planted.mp4"), DENY),
            (
                json!({ "op": "write", "path": "$T/project/sources/a.mp4" }),
                DENY,
            ),
            (create(&outside), DENY),
        ],
    );
}

#[test]
fn media_reads_outside_the_manifest_are_denied() {
    if !landlock("media_reads_outside_the_manifest_are_denied") {
        return;
    }
    check(
        "media_reads_outside_the_manifest_are_denied",
        &[
            (read("$T/project/sources/a.mp4"), ALLOW),
            (read("$J/in/manifest.json"), ALLOW),
            (read(&format!("$T/srv/fonts/{FONT}")), ALLOW),
            (
                read(&format!("$T/srv/cache/media/ab/{NAMED_KEY}/proxy.mp4")),
                ALLOW,
            ),
            // Another source in the same library root, and the project's own files.
            (read("$T/project/sources/b.mp4"), DENY),
            (read("$T/project/project.json"), DENY),
            // A cache entry the job does not name.
            (
                read(&format!("$T/srv/cache/media/cd/{OTHER_KEY}/proxy.mp4")),
                DENY,
            ),
            // Server data and another job.
            (read("$T/srv/auth/local.key"), DENY),
            (read("$T/srv/settings.json"), DENY),
            (read("$T/srv/jobs/other/in/manifest.json"), DENY),
            // A test home's `~/.ssh`.
            (read("$T/home/.ssh/id_ed25519"), DENY),
        ],
    );
}

#[test]
fn a_link_out_of_out_is_denied() {
    if !landlock("a_link_out_of_out_is_denied") {
        return;
    }
    let elsewhere = tempfile::tempdir().unwrap();
    let outside = elsewhere.path().join("moved").to_str().unwrap().to_owned();
    let link = |path: &str, to: &str| json!({ "op": "link", "path": path, "to": to });
    check(
        "a_link_out_of_out_is_denied",
        &[
            // Out of `out/`: a hard link or a rename of an output anywhere else.
            (link("$J/out/frame.png", "$J/in/frame.png"), DENY),
            (link("$J/out/frame.png", "$T/project/frame.png"), DENY),
            (
                link("$J/out/frame.png", "$T/srv/cache/media/frame.png"),
                DENY,
            ),
            // Into `out/`: a link to a file the worker may only read, or may not read at all.
            (link("$T/project/sources/a.mp4", "$J/out/a.mp4"), DENY),
            (link("$T/srv/auth/local.key", "$J/out/k"), DENY),
            // A symbolic link in `out/` is made, but reading through it is still refused.
            (
                json!({ "op": "symlink", "target": "$T/home/.ssh/id_ed25519", "to": "$J/out/l" }),
                ALLOW,
            ),
            (read("$J/out/l"), DENY),
            // Last: it moves the output away (in the control too).
            (
                json!({ "op": "rename", "path": "$J/out/frame.png", "to": outside }),
                DENY,
            ),
        ],
    );
}

/// Every file below `dir`, by relative path, with its bytes.
fn tree_bytes(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let rel = p.strip_prefix(dir).unwrap().to_str().unwrap().to_owned();
                out.push((rel, std::fs::read(&p).unwrap()));
            }
        }
    }
    out.sort();
    out
}

/// Server data with a job holding the fixture's inputs (`manifest` when given).
struct Served {
    _d: tempfile::TempDir,
    srv: PathBuf,
    job: Job,
}

fn served(fx: &Fixture, manifest: Option<&RenderManifest>) -> Served {
    let d = tempfile::tempdir().unwrap();
    let srv = std::fs::canonicalize(d.path()).unwrap();
    let job = server_job(&srv);
    let plain = fx.job(manifest);
    for f in [
        "in/snapshot.json",
        "in/manifest.json",
        fin_media::jobs::INPUTS_FILE,
        fin_media::jobs::BINDING_FILE,
    ] {
        std::fs::copy(plain.path(f), job.path(f)).unwrap();
    }
    Served { _d: d, srv, job }
}

/// Runs `kind` under the profile (reads `reads`) and unconfined, each in a fresh job of its
/// own server, and asserts both succeed with the same bytes in `out/`.
fn same_bytes_confined(
    fx: &Fixture,
    manifest: Option<&RenderManifest>,
    kind: &str,
    params: Value,
    reads: impl Fn(&Path) -> Vec<PathBuf>,
) {
    let files = ["in/snapshot.json", "in/manifest.json", "out/"];
    let confined = served(fx, manifest);
    let input = media_input(&confined.srv, &confined.job, &reads(&confined.srv));
    let a = run(Some(&input), &confined.job, kind, params.clone(), &files);
    let open = served(fx, manifest);
    let b = run(None, &open.job, kind, params, &files);
    for (run, how) in [(&a, "confined"), (&b, "unconfined")] {
        assert!(
            matches!(run.end, End::Result(_)),
            "{kind} {how}: {:?}",
            run.end
        );
        let failed: Vec<_> = run
            .events
            .iter()
            .filter(|e| matches!(e, support::Ev::ItemFailed(..)))
            .collect();
        assert!(failed.is_empty(), "{kind} {how}: {failed:?}");
    }
    assert_eq!(a.result(), b.result(), "{kind}: the results");
    let (x, y) = (tree_bytes(&confined.job.out()), tree_bytes(&open.job.out()));
    assert!(!x.is_empty(), "{kind}: no output");
    assert_eq!(
        x.iter().map(|f| &f.0).collect::<Vec<_>>(),
        y.iter().map(|f| &f.0).collect::<Vec<_>>(),
        "{kind}: the files"
    );
    for ((name, a), (_, b)) in x.iter().zip(&y) {
        if name.ends_with("meta.json") {
            // The entry's creation time is the one field a second run may not repeat.
            let parsed = |b: &[u8]| {
                let mut v: Value = serde_json::from_slice(b).unwrap();
                v.as_object_mut().unwrap().remove("createdAt");
                v
            };
            assert_eq!(parsed(a), parsed(b), "{kind}: {name}");
        } else {
            assert!(a == b, "{kind}: {name} differs from the unconfined run");
        }
    }
}

fn sources(fx: &Fixture) -> Vec<PathBuf> {
    vec![
        std::fs::canonicalize(&fx.av1).unwrap(),
        std::fs::canonicalize(&fx.h264).unwrap(),
    ]
}

#[test]
fn look_proxy_and_thumbs_run_under_the_profile_with_identical_bytes() {
    let test = "look_proxy_and_thumbs_run_under_the_profile_with_identical_bytes";
    if !landlock(test) || !gpu_or_skip(test) {
        return;
    }
    let fx = Fixture::new();
    let fp = fx.manifest().asset(&fx.av1_id).unwrap().fingerprint.clone();
    // Before 2 s: the H.264 clip after it has no decoder on Linux.
    let times = [r("0"), r("1")];
    // `media.look` from the originals.
    let look = serde_json::to_value(fx.params(&times)).unwrap();
    same_bytes_confined(&fx, None, "media.look", look.clone(), |_| sources(&fx));

    // `media.look` from a proxy entry in the media cache, granted file by file.
    let proxy = make_proxy(&fx);
    let placed = |srv: &Path| -> PathBuf {
        let dir = srv
            .join("cache/media")
            .join(&proxy.key[..2])
            .join(&proxy.key);
        if !dir.exists() {
            std::fs::create_dir_all(&dir).unwrap();
            for f in ["proxy.mp4", "table.bin", "meta.json"] {
                std::fs::copy(proxy.dir.join(f), dir.join(f)).unwrap();
            }
        }
        dir
    };
    // The manifest names the entry by its input; each server's binding places it under that
    // server's own cache (#327): written per run below.
    let entry_input = InputName::cache(&proxy.key).unwrap();
    let with_proxy = || -> RenderManifest {
        let mut m = fx.manifest();
        for a in &mut m.assets {
            if a.asset == fx.av1_id {
                a.proxies = vec![ManifestProxy {
                    tier: ProxyTier::Preview,
                    key: proxy.key.clone(),
                    input: entry_input.clone(),
                    codec: ProxyCodec::Av1,
                }];
            }
        }
        m
    };
    let mut outs = vec![];
    for confined in [true, false] {
        let s = served(&fx, None);
        let m = with_proxy();
        let entry = placed(&s.srv);
        let mut b = fx.bound.borrow().clone();
        b.inputs.insert(
            entry_input.clone(),
            Bound::PresentDir {
                dir: entry.to_str().unwrap().into(),
            },
        );
        support::write_manifest(&s.job, &m, &b);
        let mut reads = sources(&fx);
        reads.extend(["proxy.mp4", "table.bin", "meta.json"].map(|f| entry.join(f)));
        let input = media_input(&s.srv, &s.job, &reads);
        let files = ["in/snapshot.json", "in/manifest.json", "out/"];
        let run = run(
            confined.then_some(&input),
            &s.job,
            "media.look",
            look.clone(),
            &files,
        );
        let res = run.result();
        assert_eq!(res["skipped"], json!([]), "{res}");
        // The proxy was read, not the original: no fallback was recorded.
        for f in res["frames"].as_array().unwrap() {
            assert!(f.get("proxyFallbacks").is_none(), "{f}");
        }
        outs.push((res.clone(), tree_bytes(&s.job.out())));
    }
    assert_eq!(outs[0], outs[1], "a proxy look: confined and unconfined");

    // `media.proxy` of the AV1 asset.
    let one_asset = RenderManifest {
        assets: vec![fx.manifest().asset(&fx.av1_id).unwrap().clone()],
        ..fx.manifest()
    };
    let tier = ProxyTier::Scrub;
    let p = ProxyParams {
        fingerprint: fp.clone(),
        tier,
        codec: ProxyCodec::Av1,
        decoder_class: av1_decoder().1,
        audio: ProxySourceAudio::None,
        key: proxy_key(
            &fp,
            tier,
            ProxyCodec::Av1,
            av1_decoder().1,
            ProxySourceAudio::None,
        )
        .to_string(),
        asset: Some(fx.av1_id.clone()),
        file: None,
        project_id: None,
        branch: None,
        display: None,
        intra_ok: false,
    };
    let av1 = vec![std::fs::canonicalize(&fx.av1).unwrap()];
    same_bytes_confined(
        &fx,
        Some(&one_asset),
        "media.proxy",
        serde_json::to_value(&p).unwrap(),
        |_| av1.clone(),
    );

    // `media.thumbs`: two thumbnails and a filmstrip.
    for mode in [
        ThumbsMode::Thumbs {
            times: vec![r("0"), r("1")],
            max_side: 256,
        },
        ThumbsMode::Strip {
            tile_height: 90,
            sprites: 1,
        },
    ] {
        let t = ThumbsParams {
            fingerprint: fp.clone(),
            asset: fx.av1_id.clone(),
            key: thumbs_key(&fp, &mode, av1_decoder().1).to_string(),
            mode,
            decoder_class: av1_decoder().1,
            only: None,
            project_id: None,
            branch: None,
            display: None,
        };
        same_bytes_confined(
            &fx,
            Some(&one_asset),
            "media.thumbs",
            serde_json::to_value(&t).unwrap(),
            |_| av1.clone(),
        );
    }
}

#[test]
fn capabilities_name_the_sandbox_in_force() {
    let test = "capabilities_name_the_sandbox_in_force";
    if !landlock(test) {
        return;
    }
    let tree = Tree::new();
    let caps = |input: Option<&WorkerInput>| {
        run(input, &tree.job, "media.capabilities", json!({}), &[]).result()["worker"]["sandbox"]
            .clone()
    };
    assert_eq!(caps(Some(&tree.input())), "landlock");
    assert_eq!(caps(None), "none");
}

/// F2 (7C's test hook reports Landlock disabled): the media worker applies nothing, says so
/// in `hello` and in `media.capabilities`, and its jobs run (unconfined, visibly so). The
/// server's `SANDBOX_DISABLED {profile: worker}` is `media-sandbox.test.ts`'s.
#[test]
fn landlock_disabled_runs_with_warning() {
    let tree = Tree::new();
    let input = tree.input();
    let disabled = [(TEST_ENV, "disabled".to_string())];
    let mut p = media(Some(&input), &disabled);
    p.send(&HostMsg::Start(tree.job.start(
        "media.capabilities",
        json!({}),
        &[],
    )));
    let run = p.drive(no_calls);
    assert_eq!(run.result()["worker"]["sandbox"], "none");
    let mut p = spawn_with(&["media"], &[request(&input), disabled[0].clone()]);
    assert_eq!(p.hello().self_sandbox.as_deref(), Some(NONE));
    // Unconfined indeed: a file outside the profile reads.
    let key = tree.p("srv/auth/local.key");
    p.send(&HostMsg::Start(tree.job.start(
        "media.testEscape",
        json!({ "attempts": [read(key.to_str().unwrap())] }),
        &[],
    )));
    assert_eq!(p.drive(no_calls).result()["errnos"], json!([null]));
    // And a real media job succeeds.
    if !gpu_or_skip("landlock_disabled_runs_with_warning") {
        return;
    }
    let fx = Fixture::new();
    let s = served(&fx, None);
    let input = media_input(&s.srv, &s.job, &sources(&fx));
    let mut p = media(Some(&input), &disabled);
    p.send(&HostMsg::Start(s.job.start(
        "media.look",
        serde_json::to_value(fx.params(&[r("0")])).unwrap(),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    )));
    let run = p.drive(no_calls);
    assert_eq!(run.result()["skipped"], json!([]));
}

/// A host with Landlock enabled that cannot apply the profile fails the job: the worker exits
/// 78 before `hello` (which the job host turns into `SANDBOX_UNAVAILABLE`), having sent
/// nothing and run nothing.
#[test]
fn apply_failure_fails_the_job() {
    if !landlock("apply_failure_fails_the_job") {
        return;
    }
    let tree = Tree::new();
    // A source granted through a symbolic link: Landlock would grant its target, so the
    // profile refuses to apply.
    let link = tree.p("project/sources/link.mp4");
    std::os::unix::fs::symlink(tree.p("project/sources/a.mp4"), &link).unwrap();
    let mut input = tree.input();
    if let fin_sandbox::WorkerScope::Cold { sources, .. } = &mut input.scope {
        sources.push(link);
    }
    let mut env = worker_env();
    env.push(request(&input));
    let mut cmd = std::process::Command::new(support::BIN);
    cmd.arg("media").env_clear().env("FIN_TEST_MARKER", "1");
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.stdin(std::process::Stdio::null()).output().unwrap();
    assert_eq!(out.status.code(), Some(EXIT_SELF_SANDBOX));
    assert!(out.stdout.is_empty(), "nothing is sent before the sandbox");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("is a symbolic link"), "{stderr}");
}

/// The shared shader cache `finisherd` warms (sp6 §26.7 answer 8): a confined worker reads the
/// database files it is granted and nothing else there, and never creates, changes, links,
/// moves or removes anything in it; a link in it is not followed out.
#[test]
fn the_shader_cache_is_read_only_to_a_confined_worker() {
    let test = "the_shader_cache_is_read_only_to_a_confined_worker";
    if !landlock(test) {
        return;
    }
    let c = "$T/srv/gpu-shader-cache";
    check(
        test,
        &[
            (read(&format!("{c}/g1/db0.foz")), ALLOW),
            (read(&format!("{c}/g1/db0_idx.foz")), ALLOW),
            (read(&format!("{c}/g0/db0.foz")), DENY),
            (read(&format!("{c}/g1/out.foz")), DENY),
            (create(&format!("{c}/g1/new.foz")), DENY),
            (create(&format!("{c}/new.foz")), DENY),
            (
                json!({ "op": "write", "path": format!("{c}/g1/db0.foz") }),
                DENY,
            ),
            (
                json!({ "op": "symlink", "target": "$T/home/.ssh/id_ed25519", "to": format!("{c}/g1/l.foz") }),
                DENY,
            ),
            (
                json!({ "op": "link", "path": format!("{c}/g1/db0.foz"), "to": "$J/out/db0.foz" }),
                DENY,
            ),
            // Last: they move the files away (in the control too).
            (
                json!({ "op": "rename", "path": format!("{c}/g1/db0.foz"), "to": format!("{c}/g1/moved.foz") }),
                DENY,
            ),
            (
                json!({ "op": "remove", "path": format!("{c}/g1/db0_idx.foz") }),
                DENY,
            ),
        ],
    );
}

/// Every regular file below `dir`, with its length and modification time.
fn stamps(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            let m = std::fs::symlink_metadata(&p).unwrap();
            if m.is_dir() {
                stack.push(p);
            } else {
                out.push((p, m.len(), m.modified().unwrap()));
            }
        }
    }
    out.sort();
    out
}

/// The environment `finisherd` gives a media worker once the cache holds `dbs` (each a
/// database's path without `.foz`; `apps/finisherd/src/media/shader-cache.ts`): Mesa's own
/// read-write cache in the worker's private temp, combined with the read-only databases, named
/// from any directory by enough `..` to reach the root.
fn shader_env(job: &Job, dbs: &[PathBuf]) -> Vec<(&'static str, String)> {
    let names: Vec<String> = dbs
        .iter()
        .map(|d| format!("{}{}", "../".repeat(64), &d.to_str().unwrap()[1..]))
        .collect();
    vec![
        (
            "MESA_SHADER_CACHE_DIR",
            job.path("tmp").display().to_string(),
        ),
        ("MESA_DISK_CACHE_COMBINE_RW_WITH_RO_FOZ", "1".into()),
        ("MESA_DISK_CACHE_READ_ONLY_FOZ_DBS", names.join(",")),
    ]
}

/// The entries Mesa's read-write cache in `tmp` wrote (a miss writes one; its `index` is
/// made either way).
fn misses(tmp: &Path) -> usize {
    let dir = tmp.join("mesa_shader_cache");
    if !dir.exists() {
        return 0;
    }
    stamps(&dir)
        .iter()
        .filter(|(p, ..)| p.file_name().is_some_and(|n| n != "index"))
        .count()
}

/// `media.shaderCache` fills a Fossilize database in its `out/` (Mesa's single-file cache), and
/// a confined look given the database read-only (and Mesa's own cache in its private temp)
/// finds every pipeline in it: its temp cache stays empty and the database is unchanged. With
/// no database the same look misses (the control). Mesa drivers only (lavapipe in CI); the
/// time saved is measured, not asserted.
#[test]
fn a_confined_look_hits_the_warm_shader_cache() {
    let test = "a_confined_look_hits_the_warm_shader_cache";
    if !landlock(test) || !gpu_or_skip(test) {
        return;
    }
    let fx = Fixture::new();
    let s = served(&fx, None);
    let warm = server_job(&s.srv);
    let mut env = worker_env();
    env.push(("MESA_DISK_CACHE_SINGLE_FILE", "1".into()));
    env.push((
        "MESA_SHADER_CACHE_DIR",
        warm.path("out/cache").display().to_string(),
    ));
    let mut p = spawn_with(&["media"], &env);
    p.hello();
    p.send(&HostMsg::Start(warm.start(
        "media.shaderCache",
        json!({}),
        &["out/"],
    )));
    let res = p.drive(no_calls).result().clone();
    // The warm set (`Compositor::warm`, `warm_reaches_every_pipeline`).
    assert_eq!(res["pipelines"], 33, "{res}");
    // The cache's key: the driver's identity and the worker's build.
    assert_eq!(
        res["adapter"]["driverId"].as_str().map(str::len),
        Some(16),
        "{res}"
    );
    assert_eq!(res["renderVersion"], fin_media::RENDER_VERSION, "{res}");
    assert!(res["workerVersion"].is_string(), "{res}");
    assert_eq!(
        res["shaderDigest"].as_str().map(str::len),
        Some(16),
        "{res}"
    );
    let foz: Vec<PathBuf> = stamps(&warm.out())
        .into_iter()
        .map(|(p, ..)| p)
        .filter(|p| p.to_str().unwrap().ends_with("foz_cache.foz"))
        .collect();
    let mesa = res["mesa"].as_bool().expect("mesa");
    if res["adapter"]["name"]
        .as_str()
        .unwrap_or("")
        .contains("llvmpipe")
    {
        assert!(mesa, "lavapipe is a Mesa driver: {res}");
    }
    if foz.is_empty() {
        assert!(!mesa, "{test}: lavapipe wrote no database: {res}");
        eprintln!("{test}: skipped, the driver keeps no Mesa cache ({res})");
        return;
    }
    let bytes = std::fs::read(&foz[0]).unwrap();
    assert!(
        bytes.starts_with(b"\x81FOSSILIZEDB"),
        "a Fossilize database"
    );
    // Published as `finisherd` does: a generation directory of server data.
    let g = s.srv.join("gpu-shader-cache/g1");
    std::fs::create_dir_all(&g).unwrap();
    std::fs::copy(&foz[0], g.join("db0.foz")).unwrap();
    std::fs::copy(
        foz[0].with_file_name("foz_cache_idx.foz"),
        g.join("db0_idx.foz"),
    )
    .unwrap();
    let before = stamps(&g);
    let look = serde_json::to_value(fx.params(&[r("0")])).unwrap();
    let files = ["in/snapshot.json", "in/manifest.json", "out/"];
    for with_cache in [true, false] {
        // A job of the same server: the cache is server data the spawner maps as a cache.
        let job = server_job(&s.srv);
        for f in [
            "in/snapshot.json",
            "in/manifest.json",
            fin_media::jobs::INPUTS_FILE,
            fin_media::jobs::BINDING_FILE,
        ] {
            std::fs::copy(s.job.path(f), job.path(f)).unwrap();
        }
        let mut reads = sources(&fx);
        if with_cache {
            reads.extend([g.join("db0.foz"), g.join("db0_idx.foz")]);
        }
        let input = media_input(&s.srv, &job, &reads);
        assert_eq!(input.caches.len(), if with_cache { 2 } else { 0 });
        let dbs = if with_cache {
            vec![g.join("db0")]
        } else {
            vec![]
        };
        let mut p = media(Some(&input), &shader_env(&job, &dbs));
        p.send(&HostMsg::Start(job.start(
            "media.look",
            look.clone(),
            &files,
        )));
        let run = p.drive(no_calls);
        assert_eq!(run.result()["skipped"], json!([]), "{:?}", run.end);
        let n = misses(&job.path("tmp"));
        if with_cache {
            assert_eq!(n, 0, "every pipeline is found in the shared cache");
        } else {
            assert!(n > 0, "the control compiles and stores its pipelines");
        }
    }
    assert_eq!(stamps(&g), before, "the shared cache is unchanged");
}

/// `media.render` (6E plan Task 12) of `[0, 1)` of the fixture at 320 × 180 with `av1-web`, the
/// plan samples and the audio plan the host's `prepare` computes.
fn render_params(fx: &Fixture) -> Value {
    use fin_media::jobs::{PlanSample, RenderParams, RenderPurpose, RenderRange, audio_plan_hash};
    let (from, to) = (r("0"), r("1"));
    let range = RenderRange::of(from, to, r("30"), to).unwrap();
    let p = RenderParams {
        project_id: "p1".into(),
        branch: "main".into(),
        rev: 1,
        facts_digest: "0".repeat(64),
        timeline: "tl1".into(),
        from,
        to,
        template: fin_media::export::template::fixture("av1-web")
            .unwrap()
            .clone(),
        pack: None,
        purpose: RenderPurpose::Export,
        out_name: "export.mp4".into(),
        out: None,
        overwrite: false,
        resolution: None,
        rate: None,
        confine: None,
        plan_samples: range
            .sample_frames()
            .into_iter()
            .map(|n| {
                let at = range.frame_time(n).unwrap();
                PlanSample {
                    at,
                    blake3: media_support::plan_hash(&fx.plan(at)),
                }
            })
            .collect(),
        qualified: vec![],
        software: None,
        audio_plan: Some(audio_plan_hash(
            &fin_core::eval::eval_audio(&fx.project, "tl1", from, to).unwrap(),
        )),
    };
    serde_json::to_value(p).unwrap()
}

/// The 7C cold profile holds for an export (6E Review focus 6): `media.render` reads the
/// originals and writes its whole file in `out/` under the profile, and a file it tries to make
/// beside where `finisherd` would commit it (server data outside the job) is denied; the
/// unconfined control makes it.
#[test]
fn worker_writes_only_out() {
    let test = "worker_writes_only_out";
    if !landlock(test) || !gpu_or_skip(test) {
        return;
    }
    let mut fx = Fixture::new();
    fx.project.timelines[0].resolution = fin_core::Resolution {
        width: 320,
        height: 180,
    };
    let params = render_params(&fx);
    let files = ["in/snapshot.json", "in/manifest.json", "out/"];
    for confined in [true, false] {
        let s = served(&fx, None);
        std::fs::create_dir_all(s.srv.join("exports")).unwrap();
        let beside = s.srv.join("exports/beside.mp4");
        let input = media_input(&s.srv, &s.job, &sources(&fx));
        let mut p = media(confined.then_some(&input), &[]);
        let mut start = s.job.start("media.render", params.clone(), &files);
        start.job.extra = Some(json!({ "testFaults": { "escapeCreate": beside } }));
        p.send(&HostMsg::Start(start));
        let run = p.drive(no_calls);
        let how = if confined { "confined" } else { "unconfined" };
        let v = run.result();
        assert_eq!(v["report"]["frames"], 30, "{how}: {v}");
        let names: Vec<String> = tree_bytes(&s.job.out()).into_iter().map(|f| f.0).collect();
        assert_eq!(names, ["export.mp4"], "{how}");
        if confined {
            assert!(
                matches!(v["testEscape"].as_i64(), Some(e) if [EACCES, EPERM, EXDEV].contains(&(e as i32))),
                "denied: {}",
                v["testEscape"]
            );
            assert!(!beside.exists());
        } else {
            assert_eq!(v["testEscape"], Value::Null, "the control makes it");
        }
    }
}

/// Mesa's lavapipe: its installed ICD manifest (`lvp_icd.json`, or this architecture's
/// `lvp_icd.<arch>.json` as on Ubuntu 24.04) under `/usr/share/vulkan/icd.d` (granted by
/// `gpu.txt`) and the library it names, a bare name resolved in the usual library directories.
fn lavapipe() -> Option<(PathBuf, PathBuf)> {
    let dir = Path::new("/usr/share/vulkan/icd.d");
    let mut icds: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_prefix("lvp_icd"))
                .and_then(|n| n.strip_suffix(".json"))
                // `lvp_icd.json`, or this architecture's `lvp_icd.<arch>.json` (not i686's).
                .is_some_and(|arch| {
                    arch.is_empty() || arch.strip_prefix('.') == Some(std::env::consts::ARCH)
                })
        })
        .collect();
    icds.sort();
    icds.into_iter().find_map(|icd| {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&icd).ok()?).ok()?;
        let lib = PathBuf::from(v["ICD"]["library_path"].as_str()?);
        let found = if lib.is_absolute() {
            Some(lib)
        } else {
            [
                "/usr/lib/x86_64-linux-gnu",
                "/usr/lib/aarch64-linux-gnu",
                "/usr/lib64",
                "/usr/lib",
            ]
            .iter()
            .map(|d| Path::new(d).join(&lib))
            .find(|p| p.exists())
        }?;
        found.exists().then_some((icd, found))
    })
}

/// A driver manifest (`VK_DRIVER_FILES` entry) naming `library`.
fn icd(dir: &Path, name: &str, library: &Path) -> PathBuf {
    let path = dir.join(name);
    let text = json!({
        "file_format_version": "1.0.1",
        "ICD": { "library_path": library, "api_version": "1.3.0" },
    });
    std::fs::write(&path, text.to_string()).unwrap();
    path
}

/// #424: the Linux `worker` profile grants no NVIDIA (`/dev/nvidia*`) or PCI
/// (`/sys/devices/pci*`) rows, so a confined media worker cannot use a driver whose files the
/// profile does not grant. Under the default adapter choice (`Auto`, no `FIN_GPU`), the loader
/// is offered drivers the worker may not open ahead of lavapipe: one whose library is absent,
/// and a copy of lavapipe in a directory outside the profile, each named by a manifest the
/// worker is granted (as NVIDIA's own manifest and library sit in
/// granted rows while its device nodes do not). The look succeeds on lavapipe, the software
/// adapter, with nothing skipped. The control is the same look unconfined: the loader opens
/// the copied lavapipe there (two adapters), so the one adapter the confined worker saw is the
/// profile's doing, and the output bytes match.
#[test]
fn a_confined_look_with_no_usable_driver_falls_back_to_software() {
    let test = "a_confined_look_with_no_usable_driver_falls_back_to_software";
    if !landlock(test) || !gpu_or_skip(test) {
        return;
    }
    let Some((lvp_icd, lvp_lib)) = lavapipe() else {
        assert_ne!(
            std::env::var("FIN_REQUIRE_GPU").as_deref(),
            Ok("1"),
            "{test}: FIN_REQUIRE_GPU=1 but no lavapipe ICD is installed"
        );
        eprintln!("{test}: skipped, no lavapipe ICD is installed");
        return;
    };
    // Outside every grant (the system temp, not the worker's private one).
    let denied = tempfile::tempdir().unwrap();
    let denied = std::fs::canonicalize(denied.path()).unwrap();
    let lvp_copy = denied.join("libvulkan_lvp_copy.so");
    std::fs::copy(&lvp_lib, &lvp_copy).unwrap();
    let mut drivers = vec![(
        "absent_icd.json",
        denied.join("missing/libvulkan_absent.so"),
    )];
    // No hardware driver is offered: on a host whose GPU works, the unconfined control would
    // pick it and stop being a software-to-software comparison.
    drivers.push(("lvp_copy_icd.json", lvp_copy.clone()));

    let fx = Fixture::new();
    let look = serde_json::to_value(fx.params(&[r("0"), r("1")])).unwrap();
    let files = ["in/snapshot.json", "in/manifest.json", "out/"];
    let mut outs = vec![];
    for confined in [true, false] {
        let s = served(&fx, None);
        // The manifests are granted file by file (they would sit under `/usr/share/vulkan`),
        // outside server data; the copied libraries are not.
        let icd_dir = tempfile::tempdir().unwrap();
        let icds = std::fs::canonicalize(icd_dir.path()).unwrap();
        let mut manifests: Vec<PathBuf> = drivers
            .iter()
            .map(|(name, lib)| icd(&icds, name, lib))
            .collect();
        let mut reads = sources(&fx);
        reads.extend(manifests.iter().cloned());
        let input = media_input(&s.srv, &s.job, &reads);
        manifests.push(lvp_icd.clone());
        let list = std::env::join_paths(&manifests).unwrap();
        // Built from scratch: no `FIN_GPU` or `FIN_GPU_ADAPTER` from this environment.
        let mut env = vec![
            ("FIN_GPU", "auto".to_string()),
            ("VK_DRIVER_FILES", list.to_str().unwrap().to_owned()),
        ];
        env.extend(confined.then(|| request(&input)));
        let mut p = spawn_with(&["media"], &env);
        let want = confined.then_some("worker");
        assert_eq!(
            p.hello().self_sandbox.as_deref(),
            want,
            "the worker's hello"
        );
        p.send(&HostMsg::Start(s.job.start(
            "media.look",
            look.clone(),
            &files,
        )));
        let run = p.drive(no_calls);
        let how = if confined { "confined" } else { "unconfined" };
        assert!(matches!(run.end, End::Result(_)), "{how}: {:?}", run.end);
        let res: LookResult = serde_json::from_value(run.result().clone()).unwrap();
        let a = &res.adapter;
        eprintln!(
            "look adapter ({how}): backend={} type={} name={} vendor=0x{:x} software={} adaptersSeen={} pick={:?} pinned={}",
            a.backend,
            a.device_type,
            a.name,
            a.vendor,
            a.software,
            a.adapters_seen,
            a.pick,
            a.pinned
        );
        assert!(res.skipped.is_empty(), "{how}: {:?}", res.skipped);
        assert_eq!(res.frames.len(), 2, "{how}");
        assert!(a.software, "{how}: a software adapter: {a:?}");
        assert_eq!(a.device_type, "Cpu", "{how}: {a:?}");
        assert_eq!(a.backend, "vulkan", "{how}: {a:?}");
        assert!(!a.pinned, "{how}: {a:?}");
        let (seen, pick) = if confined {
            // Lavapipe alone: the copied drivers did not load.
            (1, AdapterPick::OnlyOne)
        } else {
            // The copied lavapipe loads too (the denial above is the profile's).
            (2, AdapterPick::TieBreak)
        };
        assert_eq!((a.adapters_seen, a.pick), (seen, pick), "{how}: {a:?}");
        let out = tree_bytes(&s.job.out());
        assert!(!out.is_empty(), "{how}: no output");
        outs.push(out);
    }
    assert!(
        outs[0] == outs[1],
        "the confined look's bytes differ from the control's"
    );
}

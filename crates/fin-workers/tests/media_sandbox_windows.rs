//! Media workers under the Windows `worker` profile (spec 7 §25.3, #189: the Windows `worker`
//! row): a real `fin-workers media` started by the job host in the `media` family's
//! AppContainer through `SandboxSpawner` (the profile forced ready by the test hook,
//! `FIN_TEST_SANDBOX_READY=worker`), its request's ACL table granted as `finisherd` grants it
//! through the broker. `media.look` and `media.thumbs` run there on the GPU `FIN_GPU` names
//! and their results and every output byte equal an unconfined run's; the worker's token is the
//! container's, and what it was not granted (server data's key, another job) is computed with
//! `AccessCheck` on it, never opened (plan 7C Decision 27). Skipped without a GPU adapter unless
//! `FIN_REQUIRE_GPU=1`. The gate of the Windows `worker` row (#870: inside the container
//! `fin-shm` walks from the job directory and `fin-library` opens a granted source by its full
//! path).
#![cfg(windows)]
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod container_support;
mod host_support;
mod media_support;
mod support;

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use container_support::{FILE_READ_DATA, FILE_WRITE_DATA, Granted, access, container_of, token_of};
use fin_jobhost::spawner::{PathGrant, Profile, Program, Qos, Role, SpawnRequest};
use fin_jobhost::{ExitReason, ProfileState};
use fin_jobs::{FileMode, HostMsg, WorkerMsg};
use fin_media::jobs::{RenderManifest, ThumbsMode, ThumbsParams, thumbs_key};
use fin_sandbox::SandboxSpawner;
use fin_sandbox::windows::capability;
use fin_sandbox::windows::sid::current_user;
use fin_sandbox::windows::{acl, appcontainer};
use host_support::{bin_dir, host_with};
use media_support::{Fixture, av1_decoder, gpu_or_skip, on_disk, r, worker_env};
use serde_json::{Value, json};
use support::{End, Job, no_calls, spawn_with};

/// The tests grant and revoke ACEs on the one `fin-workers.exe` and make fixed-name AppContainer
/// profiles: one at a time in this process, and across processes (cargo-nextest) through
/// `.config/nextest.toml`'s `win-sandbox-acl` group.
static SERIAL: Mutex<()> = Mutex::new(());

/// More environment for the confined worker, set by a test under `SERIAL`.
static WORKER_ENV: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// `TMP` and `TEMP` (what `std::env::temp_dir`, and so `tempfile`, reads) set for one test and
/// put back on drop.
struct TempEnv(Vec<(&'static str, Option<OsString>)>);

impl TempEnv {
    fn set(to: &Path) -> TempEnv {
        let keys = ["TMP", "TEMP"];
        let old = keys.iter().map(|k| (*k, std::env::var_os(k))).collect();
        for k in keys {
            // SAFETY: the tests of this binary run one at a time (`SERIAL`, held by the caller).
            unsafe { std::env::set_var(k, to) };
        }
        TempEnv(old)
    }
}

impl Drop for TempEnv {
    fn drop(&mut self) {
        for (k, v) in &self.0 {
            // SAFETY: as in `set`.
            unsafe {
                match v {
                    Some(v) => std::env::set_var(k, v),
                    None => std::env::remove_var(k),
                }
            }
        }
    }
}

/// The temp folder in its long form for this test: what server data, jobs and sources are made
/// in. `finisherd` hands a worker every path as the file system spells it (`canonicalServerData`,
/// the native real path); a hosted runner's `TEMP` is the 8.3 `C:\Users\RUNNER~1\…`. A contained
/// worker handed that spelling fails: `fin-library` refuses a source whose final path is not the
/// path it was handed (`link`, by design). The same rule as the TS tests' `longTmpdir` (#228).
fn long_temp() -> TempEnv {
    let real = std::fs::canonicalize(std::env::temp_dir()).unwrap();
    let s = real
        .to_str()
        .expect("a UTF-16 temp path that is valid Unicode");
    // `CreateProcessW` refuses a verbatim working directory: the drive form, as Node spells it.
    let plain = s
        .strip_prefix(r"\\?\")
        .filter(|p| !p.starts_with(r"UNC\"))
        .unwrap_or(s);
    TempEnv::set(Path::new(plain))
}

/// `path` through its 8.3 aliases (`GetShortPathNameW`), when its own name has one.
fn short_path(path: &Path) -> Option<PathBuf> {
    let w: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut buf = vec![0u16; 1024];
    // SAFETY: a NUL-terminated input and an output buffer of its length.
    let n = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetShortPathNameW(
            w.as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as u32,
        )
    } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    let short = PathBuf::from(OsString::from_wide(&buf[..n]));
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
    (name(&short) != name(path)).then_some(short)
}

/// A folder in the temp folder whose 8.3 alias is not its name, and the path through that alias:
/// a hosted runner's `TEMP` (`C:\Users\RUNNER~1\…`, #870) on any PC. Where the volume makes no
/// 8.3 names, the folder is given one (`fsutil file setshortname`, in an elevated shell);
/// failing both, the test fails saying how to enable them: it never passes untested.
fn aliased_temp() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::Builder::new()
        .prefix("fin-8dot3-alias-")
        .tempdir()
        .unwrap();
    if let Some(short) = short_path(dir.path()) {
        return (dir, short);
    }
    let name = format!("F{:05X}~1", std::process::id() & 0xF_FFFF);
    let set = Command::new("fsutil")
        .args(["file", "setshortname"])
        .arg(dir.path())
        .arg(&name)
        .output();
    if let Some(short) = short_path(dir.path()) {
        return (dir, short);
    }
    panic!(
        "{} has no 8.3 alias: 8.3 names are off on its volume, and `fsutil file setshortname` \
         failed ({set:?}). Enable them (elevated: `fsutil 8dot3name set <drive>: 0`) or run \
         the test from an elevated shell.",
        dir.path().display()
    );
}

/// Server data with a protected owner-only DACL (nothing inherited by a container), a key and
/// another job. Paths in Windows' own form (never `canonicalize`'s `\\?\` one).
struct Server {
    _d: tempfile::TempDir,
    sd: PathBuf,
}

impl Server {
    fn new() -> Server {
        let _d = tempfile::tempdir().unwrap();
        // The on-disk spelling, as `finisherd`'s server data is: a CI runner's temp folder is
        // under `RUNNER~1`, which the container's job-directory anchor and final-path checks
        // do not take (#228).
        let sd = on_disk(_d.path());
        let user = current_user().unwrap().string();
        acl::set_sddl(
            &sd,
            &format!("D:P(A;OICI;FA;;;{user})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"),
        )
        .unwrap();
        for d in ["auth", "jobs\\other\\in"] {
            std::fs::create_dir_all(sd.join(d)).unwrap();
        }
        std::fs::write(sd.join("auth\\local.key"), b"key").unwrap();
        std::fs::write(sd.join("jobs\\other\\in\\manifest.json"), b"{}").unwrap();
        Server { _d, sd }
    }

    /// A job directory under `jobs/` holding `plain`'s inputs.
    fn job(&self, plain: &Job) -> Job {
        let dir = tempfile::Builder::new()
            .prefix("job-")
            .tempdir_in(self.sd.join("jobs"))
            .unwrap();
        for d in ["in", "out", "tmp"] {
            std::fs::create_dir_all(dir.path().join(d)).unwrap();
        }
        let job = Job { dir };
        for f in [
            "in/snapshot.json",
            "in/manifest.json",
            fin_media::jobs::INPUTS_FILE,
            fin_media::jobs::BINDING_FILE,
        ] {
            if plain.path(f).exists() {
                std::fs::copy(plain.path(f), job.path(f)).unwrap();
            }
        }
        job
    }
}

/// The spawn request `finisherd` makes for a cold media job reading `reads`.
fn media_request(job: &Job, reads: &[PathBuf]) -> SpawnRequest {
    let g = |path: PathBuf, mode| PathGrant { path, mode };
    let mut grants = vec![
        g(job.path("in/manifest.json"), FileMode::Read),
        g(job.path("in/snapshot.json"), FileMode::Read),
        g(job.path(fin_media::jobs::INPUTS_FILE), FileMode::Read),
        g(job.path(fin_media::jobs::BINDING_FILE), FileMode::Read),
        g(job.out(), FileMode::ReadWrite),
        g(job.path("tmp"), FileMode::ReadWrite),
    ];
    grants.extend(reads.iter().map(|p| g(p.clone(), FileMode::Read)));
    let mut env: Vec<(OsString, OsString)> = worker_env()
        .into_iter()
        .map(|(k, v)| (OsString::from(k), OsString::from(v)))
        .collect();
    env.push((OsString::from("TMPDIR"), job.path("tmp").into_os_string()));
    let more = WORKER_ENV.lock().unwrap_or_else(|e| e.into_inner());
    env.extend(
        more.iter()
            .map(|(k, v)| (OsString::from(k), OsString::from(v))),
    );
    SpawnRequest {
        role: Role::Worker,
        profile: Profile::Worker,
        family: "media".into(),
        program: Program::Bundled("fin-workers".into()),
        args: vec!["media".into()],
        env,
        cwd: job.dir.path().to_path_buf(),
        grants,
        qos: Qos::Normal,
        label: "media".into(),
        limits: Default::default(),
    }
}

/// What a run gave: its result and every file below `out/`.
type Outcome = (Value, Vec<(String, Vec<u8>)>);

/// Every file below `dir`, by relative path, with its bytes (a cache entry's creation time
/// removed: the one field a second run may not repeat).
fn tree_bytes(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let rel = p
                .strip_prefix(dir)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            let mut bytes = std::fs::read(&p).unwrap();
            if rel.ends_with("meta.json") {
                let mut v: Value = serde_json::from_slice(&bytes).unwrap();
                v.as_object_mut().unwrap().remove("createdAt");
                bytes = serde_json::to_vec(&v).unwrap();
            }
            out.push((rel, bytes));
        }
    }
    out.sort();
    out
}

const FILES: [&str; 3] = ["in/snapshot.json", "in/manifest.json", "out/"];

/// `kind` in the `media` container, started by the job host through the real spawner.
fn confined(fx: &Fixture, manifest: Option<&RenderManifest>, kind: &str, params: Value) -> Outcome {
    let s = Server::new();
    let job = s.job(&fx.job(manifest));
    let req = media_request(&job, &[fx.av1.clone(), fx.h264.clone()]);
    // SAFETY: every test of this binary sets the same value before it reads it.
    unsafe { std::env::set_var("FIN_TEST_SANDBOX_READY", "worker") };
    let spawner = SandboxSpawner::new(Some(s.sd.clone()));
    let table = spawner
        .acl_grants(&req, &bin_dir().join("fin-workers.exe"))
        .expect("the spawner maps a media job");
    let family = capability::worker_container("media").unwrap();
    let _granted = Granted::new(&table, std::slice::from_ref(&family));
    let inner = spawner.clone();
    let mut h = host_with(move |o| o.spawner = Arc::new(inner));
    assert_eq!(h.host.caps().profiles.worker, ProfileState::Enforced);
    let g = h.group();
    let p = h.spawn(g, req).expect("spawns");
    let hello = h.hello(p);
    assert_eq!(hello.self_sandbox.as_deref(), Some("worker"), "{kind}");
    let tok = token_of(hello.pid);
    let (ac, _) = container_of(&tok).expect("an AppContainer token");
    assert_eq!(ac, appcontainer::sid(&family).unwrap().string(), "{kind}");
    // Its job's files are its own; server data's key and another job are not.
    assert_eq!(access(&tok, &job.out()) & FILE_WRITE_DATA, FILE_WRITE_DATA);
    assert_eq!(access(&tok, &fx.av1) & FILE_READ_DATA, FILE_READ_DATA);
    for path in [
        s.sd.join("auth\\local.key"),
        s.sd.join("jobs\\other\\in\\manifest.json"),
        s.sd.join("jobs"),
    ] {
        assert_eq!(
            access(&tok, &path) & (FILE_READ_DATA | FILE_WRITE_DATA),
            0,
            "{kind}: {}",
            path.display()
        );
    }
    drop(tok);
    let start = job.start(kind, params, &FILES);
    h.host.send(p, &HostMsg::Start(start)).unwrap();
    let value = loop {
        match h.message(p) {
            WorkerMsg::Result { value, .. } => break value,
            WorkerMsg::Error { error, .. } => panic!("{kind} confined: {error:?}"),
            WorkerMsg::Item {
                item,
                error: Some(e),
                ..
            } => panic!("{kind} confined: item {item} failed: {e:?}"),
            WorkerMsg::Call { id, .. } => h
                .host
                .send(
                    p,
                    &HostMsg::Reply {
                        id,
                        value: Some(json!({})),
                        error: None,
                    },
                )
                .unwrap(),
            _ => {}
        }
    };
    // A cold worker exits after its job; the host goes before the grants do.
    assert_eq!(h.exit(p).reason, ExitReason::Exited, "{kind}");
    drop(h);
    (value, tree_bytes(&job.out()))
}

/// `kind` in an unconfined media worker.
fn unconfined(
    fx: &Fixture,
    manifest: Option<&RenderManifest>,
    kind: &str,
    params: Value,
) -> Outcome {
    let job = fx.job(manifest);
    let mut p = spawn_with(&["media"], &worker_env());
    assert_eq!(p.hello().self_sandbox, None);
    p.send(&HostMsg::Start(job.start(kind, params, &FILES)));
    let run = p.drive(no_calls);
    let End::Result(value) = run.end else {
        panic!("{kind} unconfined: {:?}", run.end)
    };
    assert!(run.item_errors.is_empty(), "{kind}: {:?}", run.item_errors);
    (value, tree_bytes(&job.out()))
}

fn same_bytes(fx: &Fixture, manifest: Option<&RenderManifest>, kind: &str, params: Value) {
    let a = confined(fx, manifest, kind, params.clone());
    let b = unconfined(fx, manifest, kind, params);
    assert!(!a.1.is_empty(), "{kind}: no output");
    assert_eq!(a.0, b.0, "{kind}: the results");
    assert_eq!(
        a.1.iter().map(|f| &f.0).collect::<Vec<_>>(),
        b.1.iter().map(|f| &f.0).collect::<Vec<_>>(),
        "{kind}: the files"
    );
    for ((name, x), (_, y)) in a.1.iter().zip(&b.1) {
        assert!(x == y, "{kind}: {name} differs from the unconfined run");
    }
}

#[test]
fn look_and_thumbs_run_in_the_media_container_with_identical_bytes() {
    let test = "look_and_thumbs_run_in_the_media_container_with_identical_bytes";
    if !gpu_or_skip(test) {
        return;
    }
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _temp = long_temp();
    let fx = Fixture::new();
    let look = serde_json::to_value(fx.params(&[r("0"), r("1")])).unwrap();
    same_bytes(&fx, None, "media.look", look);
    let one_asset = RenderManifest {
        assets: vec![fx.manifest().asset(&fx.av1_id).unwrap().clone()],
        ..fx.manifest()
    };
    let fp = one_asset.assets[0].fingerprint.clone();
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
        same_bytes(
            &fx,
            Some(&one_asset),
            "media.thumbs",
            serde_json::to_value(&t).unwrap(),
        );
    }
}

/// A hosted runner's `TEMP` on any PC: the temp folder reached through an 8.3 alias. The harness
/// takes its long form (`long_temp`), as `finisherd` takes server data's, so the contained worker
/// is handed no alias; without it the run failed (on a Windows 11 PC, a source refused as a
/// link, `ORIGINALS_MISSING`).
#[test]
fn look_runs_in_the_media_container_when_temp_is_an_8dot3_alias() {
    let test = "look_runs_in_the_media_container_when_temp_is_an_8dot3_alias";
    if !gpu_or_skip(test) {
        return;
    }
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (_dir, short) = aliased_temp();
    let _alias = TempEnv::set(&short);
    let _temp = long_temp();
    let long = std::env::temp_dir();
    assert!(!long.starts_with(&short), "{}", long.display());
    let fx = Fixture::new();
    let look = serde_json::to_value(fx.params(&[r("0"), r("1")])).unwrap();
    same_bytes(&fx, None, "media.look", look);
}

/// The runner's container was refused every final-path query that names the volume by its
/// drive letter (#870, run 47194406821). With those refused in the worker itself
/// (`fin_shm::hooks::DENY_FINAL_PATH_ENV`, `FIN_LIBRARY_TEST_DENY_DOS_FINAL_PATH`), inside the
/// real container (which is refused the drive letters' lookup too), it anchors its job
/// directory through the NT path and the letter the job directory teaches, opens its sources
/// by their NT final paths, and its bytes are an unconfined run's.
#[test]
fn look_runs_in_the_media_container_when_the_dos_volume_name_is_refused() {
    let test = "look_runs_in_the_media_container_when_the_dos_volume_name_is_refused";
    if !gpu_or_skip(test) {
        return;
    }
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _temp = long_temp();
    let fx = Fixture::new();
    let look = serde_json::to_value(fx.params(&[r("0"), r("1")])).unwrap();
    let _env = WorkerEnv::set(&[
        (fin_shm::hooks::DENY_FINAL_PATH_ENV, "dos"),
        ("FIN_LIBRARY_TEST_DENY_DOS_FINAL_PATH", "1"),
    ]);
    same_bytes(&fx, None, "media.look", look);
}

/// `WORKER_ENV` holds `key=value` until dropped.
struct WorkerEnv;

impl WorkerEnv {
    fn set(pairs: &[(&str, &str)]) -> WorkerEnv {
        *WORKER_ENV.lock().unwrap_or_else(|e| e.into_inner()) = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        WorkerEnv
    }
}

impl Drop for WorkerEnv {
    fn drop(&mut self) {
        WORKER_ENV.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

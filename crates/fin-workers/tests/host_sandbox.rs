//! The job host with `SandboxSpawner` (plan 7C Task 7) over the real `fin-workers` binary: a
//! worker spawned from a cold job's grants applies the `worker` profile itself (Landlock and
//! the seccomp filter, plan Task 4, on Linux; Seatbelt on macOS, the macOS `worker` row, #189)
//! and says so in `hello`, reads what it was granted, is
//! refused what it was not, and cannot start a process (the `setsid` + `fork` escape of
//! sp5 §6.2). A helper (plan 7C Task 19) takes the same profile from its own grants.
#![cfg(any(target_os = "linux", target_os = "macos"))]
#![allow(clippy::disallowed_methods)]

use crate::host_support;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fin_jobhost::*;
use fin_jobs::{FileGrant, FileMode, HostMsg, WorkerMsg};
use fin_sandbox::spawner::{Decision, SandboxSpawner};
use host_support::{TestHost, host_with};
use serde_json::json;

/// What a denied read says: Landlock's `EACCES`, Seatbelt's `EPERM`.
const DENIED: &str = if cfg!(target_os = "macos") {
    "Operation not permitted"
} else {
    "Permission denied"
};

/// Whether the mechanism is here: Landlock (else skipped, or a failure under
/// `FIN_REQUIRE_LANDLOCK=1`); Seatbelt is on every supported Mac.
#[cfg(target_os = "macos")]
fn landlock(_test: &str) -> bool {
    assert!(
        Path::new("/usr/bin/sandbox-exec").is_file(),
        "Seatbelt is missing"
    );
    true
}

#[cfg(target_os = "linux")]
fn landlock(test: &str) -> bool {
    use fin_sandbox::linux::landlock::{Support, query};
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

/// Server data (canonical) with a key and one job directory.
struct Server {
    _d: tempfile::TempDir,
    sd: PathBuf,
    job: PathBuf,
}

impl Server {
    fn new() -> Server {
        let _d = tempfile::tempdir().unwrap();
        let sd = std::fs::canonicalize(_d.path()).unwrap();
        let job = sd.join("jobs/j1");
        for d in ["in", "out", "tmp"] {
            std::fs::create_dir_all(job.join(d)).unwrap();
        }
        std::fs::create_dir_all(sd.join("auth")).unwrap();
        std::fs::write(sd.join("auth/local.key"), b"key").unwrap();
        std::fs::write(job.join("in/a.bin"), b"hello").unwrap();
        // Two helpers' directories, the files of helper `h1` (sp5 §6.4) and one it is not given.
        for d in ["helpers/h1/tmp", "helpers/h2/tmp"] {
            std::fs::create_dir_all(job.join(d)).unwrap();
        }
        std::fs::write(job.join("out/mine.bin"), vec![0; 256]).unwrap();
        std::fs::write(job.join("out/other.bin"), vec![0; 256]).unwrap();
        Server { _d, sd, job }
    }

    /// `fin-workers --helper test:<variant>` as helper `h1` of the job, as `helpers.ts` asks
    /// for it: `cwd` its directory, its own `tmp/`, `in/a.bin` (read) and `out/mine.bin`
    /// (write).
    fn helper_req(&self, variant: &str) -> SpawnRequest {
        let dir = self.job.join("helpers/h1");
        let tmp = dir.join("tmp");
        let g = |p: PathBuf, mode| PathGrant { path: p, mode };
        SpawnRequest {
            role: Role::Helper {
                kind: fin_jobs::HelperKind::Codec,
                id: "h1".into(),
            },
            grants: vec![
                g(tmp.clone(), FileMode::ReadWrite),
                g(self.job.join("in/a.bin"), FileMode::Read),
                g(self.job.join("out/mine.bin"), FileMode::Write),
            ],
            args: vec!["--helper".into(), format!("test:{variant}").into()],
            env: vec![(OsString::from("TMPDIR"), tmp.into_os_string())],
            cwd: dir,
            ..self.req()
        }
    }

    /// Attaches helper `p` to the job with `files`.
    fn attach(&self, h: &TestHost, p: ProcId, files: &[(&str, FileMode)]) {
        let attach = fin_jobs::Attach {
            job: "j1".into(),
            files: files
                .iter()
                .map(|(name, mode)| FileGrant {
                    name: (*name).into(),
                    path: self.job.join(name),
                    mode: *mode,
                    bytes: None,
                })
                .collect(),
            dirs: fin_jobs::Dirs {
                job: self.job.clone(),
                tmp: self.job.join("helpers/h1/tmp"),
            },
        };
        h.host.send(p, &HostMsg::Attach(attach)).unwrap();
    }

    fn host(&self, worker: Decision) -> TestHost {
        let sd = self.sd.clone();
        host_with(move |o| {
            o.spawner = Arc::new(SandboxSpawner::with(Some(sd), None, worker, Decision::Pass));
        })
    }

    /// `fin-workers test` for the job, granted `tmp/`, `in/a.bin` and `out/`.
    fn req(&self) -> SpawnRequest {
        let tmp = self.job.join("tmp");
        let g = |p: PathBuf, mode| PathGrant { path: p, mode };
        SpawnRequest {
            role: Role::Worker,
            profile: Profile::Worker,
            family: "test".into(),
            program: Program::Bundled("fin-workers".into()),
            args: vec!["test".into()],
            env: vec![(OsString::from("TMPDIR"), tmp.clone().into_os_string())],
            cwd: self.job.clone(),
            grants: vec![
                g(tmp, FileMode::ReadWrite),
                g(self.job.join("in/a.bin"), FileMode::Read),
                g(self.job.join("out"), FileMode::Write),
            ],
            qos: Qos::Normal,
            label: "test".into(),
            limits: Default::default(),
        }
    }

    /// `test.files` over `files` in the job's directories.
    fn files(
        &self,
        h: &mut TestHost,
        p: ProcId,
        files: Vec<(&str, &Path, FileMode)>,
    ) -> serde_json::Value {
        let HostMsg::Start(mut start) = h.start_msg("j1", "test.files", json!({})) else {
            unreachable!()
        };
        start.dirs.job = self.job.clone();
        start.dirs.tmp = self.job.join("tmp");
        start.files = files
            .into_iter()
            .map(|(name, path, mode)| FileGrant {
                name: name.into(),
                path: path.to_path_buf(),
                mode,
                bytes: None,
            })
            .collect();
        h.host.send(p, &HostMsg::Start(start)).unwrap();
        loop {
            match h.message(p) {
                fin_jobs::WorkerMsg::Result { value, .. } => return value,
                fin_jobs::WorkerMsg::Error { error, .. } => {
                    return json!({ "error": { "code": error.code, "message": error.message } });
                }
                _ => {}
            }
        }
    }
}

#[test]
fn a_worker_applies_the_profile_from_its_grants() {
    if !landlock("a_worker_applies_the_profile_from_its_grants") {
        return;
    }
    let s = Server::new();
    let mut h = s.host(Decision::Apply);
    let caps = h.host.caps();
    assert_eq!(caps.sandbox, "fin-sandbox");
    assert_eq!(caps.profiles.worker, ProfileState::Enforced);
    assert!(!caps.sandboxed, "plugin is not applied");
    let g = h.group();
    let p = h.spawn(g, s.req()).expect("spawns");
    assert_eq!(h.hello(p).self_sandbox.as_deref(), Some("worker"));
    let ok = s.files(
        &mut h,
        p,
        vec![
            ("in/a.bin", &s.job.join("in/a.bin"), FileMode::Read),
            ("out/", &s.job.join("out"), FileMode::Write),
        ],
    );
    assert_eq!(ok["files"][0]["bytes"], 5, "{ok}");
}

#[test]
fn a_worker_is_refused_what_its_grants_do_not_hold() {
    if !landlock("a_worker_is_refused_what_its_grants_do_not_hold") {
        return;
    }
    let s = Server::new();
    // Control: under a spawner that passes, the same worker reads the key.
    let key = s.sd.join("auth/local.key");
    let read_key = |h: &mut TestHost| {
        let g = h.group();
        let p = h.spawn(g, s.req()).expect("spawns");
        let hello = h.hello(p);
        (hello, s.files(h, p, vec![("x", &key, FileMode::Read)]))
    };
    let (hello, plain) = read_key(&mut s.host(Decision::Pass));
    assert_eq!(hello.self_sandbox, None);
    assert_eq!(plain["files"][0]["bytes"], 3, "control: {plain}");
    let (_, denied) = read_key(&mut s.host(Decision::Apply));
    assert_eq!(denied["error"]["code"], "IO_ERROR", "{denied}");
    assert!(
        denied["error"]["message"]
            .as_str()
            .unwrap()
            .contains(DENIED),
        "{denied}"
    );
}

#[test]
fn a_request_the_profile_cannot_place_fails_the_spawn() {
    let s = Server::new();
    let h = s.host(Decision::Apply);
    let mut req = s.req();
    req.grants.push(PathGrant {
        path: s.sd.join("auth"),
        mode: FileMode::Read,
    });
    let g = h.group();
    let e = h.spawn(g, req).expect_err("refused");
    assert_eq!(e.code(), "SANDBOX_UNAVAILABLE", "{e:?}");
    // A ready profile on a host without the mechanism refuses every spawn.
    let h = s.host(Decision::Refuse("kernel ≥ 6.2".into()));
    assert_eq!(h.host.caps().profiles.worker, ProfileState::Unavailable);
    let g = h.group();
    assert_eq!(
        h.spawn(g, s.req()).unwrap_err().code(),
        "SANDBOX_UNAVAILABLE"
    );
}

/// Runs `test.spawn` (a `setsid` middle process and a sleeping grandchild) in the job; its
/// result or error.
fn spawn_job(s: &Server, h: &mut TestHost, p: ProcId) -> serde_json::Value {
    let params = json!({ "detach": "setsid", "out": "pids.json", "grandchildMs": 5000 });
    let HostMsg::Start(mut start) = h.start_msg("j1", "test.spawn", params) else {
        unreachable!()
    };
    start.dirs.job = s.job.clone();
    start.dirs.tmp = s.job.join("tmp");
    let out = s.job.join("out/pids.json");
    std::fs::write(&out, vec![0; 256]).unwrap();
    start.files = vec![FileGrant {
        name: "pids.json".into(),
        path: out,
        mode: FileMode::Write,
        bytes: Some(256),
    }];
    h.host.send(p, &HostMsg::Start(start)).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        for e in h.events_within(std::time::Duration::from_millis(100)) {
            if let HostEvent::Message {
                proc,
                msg: fin_jobs::WorkerMsg::Error { error, .. },
                ..
            } = e
                && proc == p
            {
                return json!({ "error": { "code": error.code, "message": error.message } });
            }
        }
        // The job never ends on its own once it spawned: the pids file says it did.
        let text = std::fs::read(s.job.join("out/pids.json")).unwrap_or_default();
        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(
            text.split(|b| *b == 0).next().unwrap_or_default(),
        ) {
            return json!({ "pids": v });
        }
    }
    panic!("test.spawn neither failed nor spawned");
}

#[test]
fn a_worker_cannot_start_a_process() {
    if !landlock("a_worker_cannot_start_a_process") {
        return;
    }
    let s = Server::new();
    // Control: unconfined, the worker starts a `setsid` child and a grandchild.
    let mut h = s.host(Decision::Pass);
    let g = h.group();
    let p = h.spawn(g, s.req()).expect("spawns");
    h.hello(p);
    let ran = spawn_job(&s, &mut h, p);
    let grandchild = ran["pids"]["grandchild"].as_i64().expect("{ran}");
    // SAFETY: a process this test's worker started, by pid.
    unsafe { libc::kill(grandchild as i32, libc::SIGKILL) };
    drop(h);
    // Under the profile the first `clone` is refused (`EPERM`: seccomp on Linux, plan 7C
    // Decision 8; Seatbelt's `process-fork` on macOS).
    let mut h = s.host(Decision::Apply);
    let g = h.group();
    let p = h.spawn(g, s.req()).expect("spawns");
    assert_eq!(h.hello(p).self_sandbox.as_deref(), Some("worker"));
    let refused = spawn_job(&s, &mut h, p);
    assert_eq!(refused["error"]["code"], "IO_ERROR", "{refused}");
    // The creation step itself (`fork`), not an `exec` after a process was made.
    let msg = refused["error"]["message"].as_str().unwrap();
    assert!(
        msg.starts_with("fork: ") && msg.ends_with("(os error 1)"),
        "{refused}"
    );
}

/// A spawner whose child-side step fails, as `landlock_restrict_self` or the seccomp install
/// can after `prepare` succeeded (#443). Linux only: macOS spawns with `posix_spawn`, no
/// child-side step (the worker applies Seatbelt itself, `self_sandbox_macos.rs`).
#[cfg(target_os = "linux")]
struct FailingStep;

#[cfg(target_os = "linux")]
impl Spawner for FailingStep {
    fn name(&self) -> &'static str {
        "failing-step"
    }
    fn sandboxed(&self) -> bool {
        false
    }
    fn prepare(&self, _: &SpawnRequest, cmd: &mut PlatformCommand) -> Result<(), SpawnError> {
        cmd.pre_exec.push(Box::new(|| {
            Err(std::io::Error::from_raw_os_error(libc::EPERM))
        }));
        Ok(())
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_profile_step_that_fails_in_the_child_is_a_sandbox_refusal() {
    let s = Server::new();
    let h = host_with(|o| o.spawner = Arc::new(FailingStep));
    let mut req = s.req();
    req.profile = Profile::Plugin;
    let g = h.group();
    let e = h.spawn(g, req).expect_err("refused");
    assert_eq!(e.code(), "SANDBOX_UNAVAILABLE", "{e:?}");
    let m = e.to_string();
    assert!(
        m.starts_with("spawner refused: SANDBOX_UNAVAILABLE: the plugin profile could not be applied in the child: ")
            && m.contains("Operation not permitted"),
        "{m}"
    );
    // A program that cannot start stays a spawn failure.
    let h = host_with(|_| {});
    let mut req = s.req();
    req.program = Program::Path(s.sd.join("missing"));
    let g = h.group();
    assert_eq!(h.spawn(g, req).unwrap_err().code(), "WORKER_UNAVAILABLE");
}

/// The pids `--helper test:spawn` wrote into `file` (its first writable file), if it did.
fn helper_pids(file: &Path) -> Option<serde_json::Value> {
    let text = std::fs::read(file).unwrap_or_default();
    serde_json::from_slice(text.split(|b| *b == 0).next().unwrap_or_default()).ok()
}

#[test]
fn a_helper_applies_the_profile_from_its_own_grants() {
    if !landlock("a_helper_applies_the_profile_from_its_own_grants") {
        return;
    }
    let s = Server::new();
    // Under the profile a helper starts, says so in `hello`, attaches and exits on `shutdown`.
    let mut h = s.host(Decision::Apply);
    let g = h.group();
    let p = h.spawn(g, s.helper_req("ok")).expect("spawns");
    let hello = h.hello(p);
    assert_eq!(hello.role, fin_jobs::Role::Helper);
    assert_eq!(hello.self_sandbox.as_deref(), Some("worker"));
    s.attach(&h, p, &[("in/a.bin", FileMode::Read)]);
    h.host.send(p, &HostMsg::Shutdown {}).unwrap();
    assert_eq!(h.exit(p).code, Some(0));
    // A helper whose request reaches beyond its own files is refused before it starts.
    for (path, mode) in [
        (s.job.join("out"), FileMode::Write),
        (s.job.join("helpers/h2/tmp"), FileMode::ReadWrite),
        (s.job.clone(), FileMode::Read),
    ] {
        let mut req = s.helper_req("ok");
        req.grants.push(PathGrant {
            path: path.clone(),
            mode,
        });
        let e = h.spawn(g, req).expect_err("refused");
        assert_eq!(e.code(), "SANDBOX_UNAVAILABLE", "{path:?}: {e:?}");
    }
}

#[test]
fn a_helper_cannot_start_a_process() {
    if !landlock("a_helper_cannot_start_a_process") {
        return;
    }
    let s = Server::new();
    let mine = s.job.join("out/mine.bin");
    // Control: unconfined, `test:spawn` starts a sleeper and writes the pids to its file.
    let mut h = s.host(Decision::Pass);
    let g = h.group();
    let p = h.spawn(g, s.helper_req("spawn")).expect("spawns");
    assert_eq!(h.hello(p).self_sandbox, None);
    s.attach(&h, p, &[("out/mine.bin", FileMode::Write)]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let pids = loop {
        if let Some(v) = helper_pids(&mine) {
            break v;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the control never spawned"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    let grandchild = pids["grandchild"].as_i64().expect("{pids}");
    // SAFETY: a process this test's helper started, by pid.
    unsafe { libc::kill(grandchild as i32, libc::SIGKILL) };
    drop(h);
    std::fs::write(&mine, vec![0; 256]).unwrap();
    // Under the profile its process creation itself is refused (one process, `EPERM` from the
    // seccomp filter): its error, the helper's own message about the job it was attached to
    // (#482), names the `fork` step, so an `exec` that failed after a process was made would
    // not pass.
    let mut h = s.host(Decision::Apply);
    let g = h.group();
    let p = h.spawn(g, s.helper_req("spawn")).expect("spawns");
    assert_eq!(h.hello(p).self_sandbox.as_deref(), Some("worker"));
    s.attach(&h, p, &[("out/mine.bin", FileMode::Write)]);
    match h.message(p) {
        WorkerMsg::Error { job, error, .. } => {
            assert_eq!(job, "j1");
            assert!(
                error.message.starts_with("fork: ") && error.message.ends_with("(os error 1)"),
                "{error:?}"
            );
        }
        m => panic!("the helper's error, got {m:?}"),
    }
    // Exit 1 is the helper runtime's for a failed `run` (78 would be a profile not applied).
    let exit = h.exit(p);
    assert_eq!(
        (&exit.reason, exit.code),
        (&ExitReason::Exited, Some(1)),
        "{exit:?}"
    );
    assert_eq!(helper_pids(&mine), None);
}

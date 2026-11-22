//! The job host with `SandboxSpawner` (plan 7C Task 7) over the real `fin-workers` binary: a
//! worker spawned from a cold job's grants applies the `worker` profile itself (Landlock and
//! the seccomp filter, plan Task 4) and says so in `hello`, reads what it was granted, is
//! refused what it was not, and cannot start a process (the `setsid` + `fork` escape of
//! sp5 §6.2).
#![cfg(target_os = "linux")]
#![allow(clippy::disallowed_methods)]

mod host_support;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fin_jobhost::*;
use fin_jobs::{FileGrant, FileMode, HostMsg};
use fin_sandbox::linux::landlock::{Support, query};
use fin_sandbox::spawner::{Decision, SandboxSpawner};
use host_support::{TestHost, host_with};
use serde_json::json;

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
        Server { _d, sd, job }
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
            .contains("Permission denied"),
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
    // Under the profile the first `clone` is refused (`EPERM`, seccomp, plan 7C Decision 8).
    let mut h = s.host(Decision::Apply);
    let g = h.group();
    let p = h.spawn(g, s.req()).expect("spawns");
    assert_eq!(h.hello(p).self_sandbox.as_deref(), Some("worker"));
    let refused = spawn_job(&s, &mut h, p);
    assert_eq!(refused["error"]["code"], "IO_ERROR", "{refused}");
    let msg = refused["error"]["message"].as_str().unwrap();
    assert!(msg.contains("Operation not permitted"), "{refused}");
}

/// A spawner whose child-side step fails, as `landlock_restrict_self` or the seccomp install
/// can after `prepare` succeeded (#443).
struct FailingStep;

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

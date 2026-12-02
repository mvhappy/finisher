//! A warm worker under the `worker` profile (plan 7C Task 12, Decision 19), with the job host's
//! `SandboxSpawner` over the real `fin-workers test --warm`: granted its own directory (and its
//! `jobs/`, where each job visits) and one project's sources, it reads the job visiting it and
//! that project, and is refused another job's directory, the jobs root, another project and
//! server data. Each denial is also run under a spawner that passes, as the control. On Linux
//! (Landlock) and macOS (Seatbelt, the macOS `worker` row, #189): both grant by path when the
//! worker starts, and a job's directory moved into the worker's `jobs/` is reachable there.
#![cfg(any(target_os = "linux", target_os = "macos"))]
#![allow(clippy::disallowed_methods)]

use crate::host_support;

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use fin_jobhost::*;
use fin_jobs::{FileMode, HostMsg};
use fin_sandbox::spawner::{Decision, SandboxSpawner};
use host_support::{TestHost, host_with};
use serde_json::{Value, json};

/// A denial: Landlock's `EACCES`, Seatbelt's `EPERM`.
const DENIED: i64 = if cfg!(target_os = "macos") {
    libc::EPERM as i64
} else {
    libc::EACCES as i64
};

/// Whether the mechanism is here (Seatbelt is on every supported Mac).
fn mechanism() -> bool {
    #[cfg(target_os = "linux")]
    {
        use fin_sandbox::linux::landlock::{Support, query};
        if !matches!(query(), Support::Abi(_)) {
            assert_ne!(
                std::env::var("FIN_REQUIRE_LANDLOCK").as_deref(),
                Ok("1"),
                "FIN_REQUIRE_LANDLOCK=1 but Landlock answers {:?}",
                query()
            );
            eprintln!("skipped: Landlock is not available");
            return false;
        }
    }
    true
}

struct Server {
    _d: tempfile::TempDir,
    sd: PathBuf,
    worker: PathBuf,
    a: PathBuf,
    b: PathBuf,
}

impl Server {
    fn new() -> Server {
        let _d = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(_d.path()).unwrap();
        let sd = root.join("data");
        let worker = sd.join("jobs/warm-t-1");
        for d in ["tmp", "jobs/j1/in"] {
            std::fs::create_dir_all(worker.join(d)).unwrap();
        }
        std::fs::write(worker.join("jobs/j1/in/x"), b"mine").unwrap();
        std::fs::create_dir_all(sd.join("jobs/j9/in")).unwrap();
        std::fs::write(sd.join("jobs/j9/in/x"), b"another job").unwrap();
        std::fs::create_dir_all(sd.join("auth")).unwrap();
        std::fs::write(sd.join("auth/local.key"), b"key").unwrap();
        let src = |p: &str| {
            let d = root.join(p).join("sources");
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("clip.mov"), p).unwrap();
            d
        };
        let (a, b) = (src("A"), src("B"));
        Server {
            _d,
            sd,
            worker,
            a,
            b,
        }
    }

    fn host(&self, worker: Decision) -> TestHost {
        let sd = self.sd.clone();
        host_with(move |o| {
            o.spawner = Arc::new(SandboxSpawner::with(Some(sd), None, worker, Decision::Pass));
        })
    }

    /// `warm-worker.ts`'s request: `tmp/` and `jobs/` of its directory, project A's sources.
    fn req(&self) -> SpawnRequest {
        let tmp = self.worker.join("tmp");
        let g = |p: PathBuf, mode| PathGrant { path: p, mode };
        SpawnRequest {
            role: Role::Worker,
            profile: Profile::Worker,
            family: "test".into(),
            program: Program::Bundled("fin-workers".into()),
            args: vec!["test".into(), "--warm".into()],
            env: vec![(OsString::from("TMPDIR"), tmp.clone().into_os_string())],
            cwd: self.worker.clone(),
            grants: vec![
                g(tmp, FileMode::ReadWrite),
                g(self.worker.join("jobs"), FileMode::ReadWrite),
                g(self.a.clone(), FileMode::Read),
            ],
            qos: Qos::Normal,
            label: "warm test".into(),
            limits: Default::default(),
        }
    }

    /// One `test.warm` job's probes on a new warm worker under `decision`: (selfSandbox, errnos).
    fn probe(&self, decision: Decision) -> (Option<String>, Value) {
        let mut h = self.host(decision);
        let g = h.group();
        let p = h.spawn(g, self.req()).expect("spawns");
        let hello = h.hello(p);
        (hello.self_sandbox, self.job(&mut h, p, "j1", &self.paths()))
    }

    /// The probed paths of [`Self::probe`].
    fn paths(&self) -> Vec<String> {
        let paths = [
            self.worker.join("jobs/j1/in/x"),
            self.a.join("clip.mov"),
            self.sd.join("jobs/j9/in/x"),
            self.sd.join("jobs"),
            self.b.join("clip.mov"),
            self.sd.join("auth/local.key"),
        ];
        let mut probe: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        // Replacing its own `tmp/` or `jobs/` (the first step to a link there).
        probe.push(format!("!{}", self.worker.join("tmp").display()));
        probe.push(format!("!{}", self.worker.join("jobs").display()));
        probe
    }

    /// Job `id` visiting the worker (its directory in `jobs/`): the probes' errnos.
    fn job(&self, h: &mut TestHost, p: ProcId, id: &str, probe: &[String]) -> Value {
        let HostMsg::Start(mut start) =
            h.start_msg(id, "test.warm", json!({ "value": 1, "probe": probe }))
        else {
            unreachable!()
        };
        start.dirs.job = self.worker.join("jobs").join(id);
        start.dirs.tmp = self.worker.join("jobs").join(id).join("tmp");
        h.host.send(p, &HostMsg::Start(start)).unwrap();
        let v = loop {
            match h.message(p) {
                fin_jobs::WorkerMsg::Result { value, .. } => break value,
                fin_jobs::WorkerMsg::Error { error, .. } => panic!("{error:?}"),
                _ => {}
            }
        };
        v["probes"].clone()
    }
}

#[test]
fn a_warm_worker_reads_only_the_job_visiting_it_and_its_project() {
    if !mechanism() {
        return;
    }
    let s = Server::new();
    let h = s.host(Decision::Apply);
    assert!(h.host.caps().per_job_grants);
    let (sandbox, confined) = s.probe(Decision::Apply);
    assert_eq!(sandbox.as_deref(), Some("worker"));
    assert_eq!(
        confined,
        json!([null, null, DENIED, DENIED, DENIED, DENIED, DENIED, DENIED]),
        "its job, its project; not another job, the jobs root, another project, server data, nor replace its tmp/ or jobs/"
    );
    // Control: a spawner that passes reads them all.
    assert!(!s.host(Decision::Pass).host.caps().per_job_grants);
    let (sandbox, open) = s.probe(Decision::Pass);
    assert_eq!(sandbox, None);
    assert_eq!(
        open,
        json!([null, null, null, null, null, null, null, null])
    );
}

/// Two jobs of one project in turn on one warm worker (Decision 19 as `warm-run.ts` does it):
/// each job's directory is moved into the worker's `jobs/` for its attempt and back out after,
/// so the worker reads the job visiting it and never the one that left (#189: Seatbelt, like
/// Landlock, judges the path at each access).
#[test]
fn a_warm_worker_reads_each_job_only_while_it_visits() {
    if !mechanism() {
        return;
    }
    let s = Server::new();
    let mut h = s.host(Decision::Apply);
    let g = h.group();
    let p = h.spawn(g, s.req()).expect("spawns");
    assert_eq!(h.hello(p).self_sandbox.as_deref(), Some("worker"));
    // The jobs' own directories, outside the worker until they visit.
    let home = |id: &str| s.sd.join("jobs").join(id);
    let visiting = |id: &str| s.worker.join("jobs").join(id);
    std::fs::rename(visiting("j1"), home("j1")).unwrap();
    std::fs::create_dir_all(home("j2").join("in")).unwrap();
    std::fs::write(home("j2").join("in/x"), "second").unwrap();
    // j1 visits: its file there; j2's at home is out of reach.
    std::fs::rename(home("j1"), visiting("j1")).unwrap();
    let first = s.job(
        &mut h,
        p,
        "j1",
        &[visiting("j1").join("in/x").display().to_string()],
    );
    let other = s.job(
        &mut h,
        p,
        "j1",
        &[home("j2").join("in/x").display().to_string()],
    );
    std::fs::rename(visiting("j1"), home("j1")).unwrap();
    // j2 visits: its file there; j1, gone home, is out of reach (and not at its old place).
    std::fs::rename(home("j2"), visiting("j2")).unwrap();
    let second = s.job(
        &mut h,
        p,
        "j2",
        &[visiting("j2").join("in/x").display().to_string()],
    );
    let left = s.job(
        &mut h,
        p,
        "j2",
        &[
            home("j1").join("in/x").display().to_string(),
            visiting("j1").join("in/x").display().to_string(),
        ],
    );
    assert_eq!(
        first,
        json!([null]),
        "j1 reads its own file while it visits"
    );
    assert_eq!(other, json!([DENIED]), "not j2's, at home");
    assert_eq!(
        second,
        json!([null]),
        "j2 reads its own file while it visits"
    );
    assert_eq!(
        left,
        json!([DENIED, libc::ENOENT as i64]),
        "j1, gone home, is out of reach"
    );
}

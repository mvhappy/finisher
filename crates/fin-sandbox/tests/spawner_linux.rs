//! `SandboxSpawner` (plan 7C Task 7) on Linux: what `prepare` makes of a request, and the
//! `plugin` profile's child-side steps applied for real. The steps run in a forked child as
//! the job host runs them (`pre_exec`, after the host's own), here around `fin-sandbox-probe`,
//! under an allocator that fails the child if the steps allocate (the seccomp programs are
//! compiled in `prepare` and only installed there). A denial passes only on an observed
//! `EACCES` (or the filter's `EPERM`) after an unconfined control succeeded.
#![cfg(target_os = "linux")]

mod linux_support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use fin_jobhost::spawner::{
    JobLimits, PathGrant, PlatformCommand, Profile, ProfileState, Program, Qos, Role, SpawnRequest,
    Spawner,
};
use fin_jobs::FileMode;
use fin_sandbox::spawner::{Decision, SandboxSpawner};
use fin_sandbox::{WorkerInput, WorkerScope};
use linux_support::{Outcome, PROBE, landlock_or_skip, listener, write};

/// Fails the process (exit 99, from a raw write) if anything allocates while it is armed.
struct Guard;
static ARMED: AtomicBool = AtomicBool::new(false);

// SAFETY: forwards to the system allocator; only adds a check.
unsafe impl GlobalAlloc for Guard {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if ARMED.load(Ordering::SeqCst) {
            // SAFETY: raw calls; the child ends here.
            unsafe {
                libc::write(2, b"allocated in pre_exec\n".as_ptr().cast(), 22);
                libc::_exit(99);
            }
        }
        // SAFETY: as `System`.
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        // SAFETY: as `System`.
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static GLOBAL: Guard = Guard;

/// Server data (canonical) with a key, a jobs root and a plugin store; a job directory.
struct Tree {
    _d: tempfile::TempDir,
    sd: PathBuf,
    job: PathBuf,
}

impl Tree {
    fn new() -> Tree {
        let _d = tempfile::tempdir().unwrap();
        let sd = std::fs::canonicalize(_d.path()).unwrap();
        let job = sd.join("jobs/j1");
        write(&sd.join("auth/local.key"), "key");
        write(&sd.join("plugins/store/acme.tool@1.0.0/main"), "m");
        write(&job.join("in/x.json"), "{}");
        for d in ["out", "tmp"] {
            std::fs::create_dir_all(job.join(d)).unwrap();
        }
        Tree { _d, sd, job }
    }

    fn req(&self, profile: Profile, family: &str, grants: Vec<PathGrant>) -> SpawnRequest {
        let tmp = self.job.join("tmp");
        let mut all = vec![g(&tmp, FileMode::ReadWrite)];
        all.extend(grants);
        SpawnRequest {
            role: Role::Worker,
            profile,
            family: family.into(),
            program: Program::Path(PROBE.into()),
            args: vec![],
            env: vec![(OsString::from("TMPDIR"), tmp.into_os_string())],
            cwd: self.job.clone(),
            grants: all,
            qos: Qos::Normal,
            label: "t".into(),
            limits: Default::default(),
        }
    }

    fn plugin_req(&self) -> SpawnRequest {
        // The probe stands for the package's binary; the system read roots are the profile's
        // own (`prepare` adds them, plan 7C Task 16), never the request's.
        let system = [std::fs::canonicalize(PROBE).unwrap()];
        let mut grants = vec![
            g(
                &self.sd.join("plugins/store/acme.tool@1.0.0"),
                FileMode::Read,
            ),
            g(&self.job.join("in"), FileMode::Read),
            g(&self.job.join("out"), FileMode::Write),
        ];
        grants.extend(system.iter().map(|p| g(p, FileMode::Read)));
        self.req(Profile::Plugin, "acme.tool", grants)
    }

    fn spawner(&self, worker: Decision, plugin: Decision) -> SandboxSpawner {
        SandboxSpawner::with(
            Some(self.sd.clone()),
            Some(self.sd.join("home")),
            worker,
            plugin,
        )
    }
}

fn g(p: &Path, mode: FileMode) -> PathGrant {
    PathGrant {
        path: p.to_path_buf(),
        mode,
    }
}

fn cmd(req: &SpawnRequest) -> PlatformCommand {
    PlatformCommand {
        program: PROBE.into(),
        args: req.args.clone(),
        env: req.env.clone(),
        cwd: req.cwd.clone(),
        job_limits: JobLimits::default(),
        self_sandbox: None,
        pre_exec: Vec::new(),
    }
}

#[test]
fn a_worker_gets_its_self_sandbox_from_the_grants() {
    let t = Tree::new();
    let fonts = t.sd.join("fonts");
    std::fs::create_dir_all(&fonts).unwrap();
    let source = t.sd.parent().unwrap().join("clip.mp4");
    let req = t.req(
        Profile::Worker,
        "media",
        vec![
            g(&t.job.join("in/x.json"), FileMode::Read),
            g(&t.job.join("out"), FileMode::Write),
            g(&fonts, FileMode::Read),
            g(&source, FileMode::Read),
        ],
    );
    let s = t.spawner(Decision::Apply, Decision::Pass);
    let mut c = cmd(&req);
    s.prepare(&req, &mut c).unwrap();
    let ss = c.self_sandbox.expect("a self-sandbox request");
    assert_eq!(ss.profile, "worker");
    let input: WorkerInput = serde_json::from_value(ss.args).unwrap();
    assert_eq!(input.tmp, t.job.join("tmp"));
    assert_eq!(input.caches, [fonts]);
    assert_eq!(
        input.scope,
        WorkerScope::Cold {
            job_dir: t.job.clone(),
            sources: vec![source],
        }
    );
    assert!(!input.devices.is_empty(), "media gets the GPU rows");
    assert_eq!(c.job_limits.active_processes, Some(1));
    assert!(c.pre_exec.is_empty());
    assert_eq!(s.profiles().worker, ProfileState::Enforced);
    assert_eq!(s.profiles().plugin, ProfileState::Disabled);
    assert!(!s.sandboxed());
}

#[test]
fn a_profile_that_passes_changes_nothing_and_a_refused_one_fails() {
    let t = Tree::new();
    let req = t.req(Profile::Worker, "test", vec![]);
    let mut c = cmd(&req);
    t.spawner(Decision::Pass, Decision::Pass)
        .prepare(&req, &mut c)
        .unwrap();
    assert!(c.self_sandbox.is_none() && c.job_limits == JobLimits::default());
    let e = t
        .spawner(Decision::Refuse("kernel ≥ 6.2".into()), Decision::Pass)
        .prepare(&req, &mut cmd(&req))
        .unwrap_err();
    assert!(
        e.0.starts_with("SANDBOX_UNAVAILABLE") && e.0.contains("kernel ≥ 6.2"),
        "{e}"
    );
    // An applied profile without server data, or with a grant it cannot place, refuses.
    let no_sd = SandboxSpawner::with(None, None, Decision::Apply, Decision::Apply);
    assert!(no_sd.prepare(&req, &mut cmd(&req)).is_err());
    let bad = t.req(
        Profile::Worker,
        "test",
        vec![g(&t.sd.join("auth/local.key"), FileMode::Read)],
    );
    let e = t
        .spawner(Decision::Apply, Decision::Pass)
        .prepare(&bad, &mut cmd(&bad))
        .unwrap_err();
    assert!(e.0.contains("not a cache"), "{e}");
    // Too many sources for one environment string: refused clearly, not `E2BIG` at exec.
    let many: Vec<PathGrant> = (0..6000)
        .map(|i| {
            g(
                &t.sd
                    .parent()
                    .unwrap()
                    .join(format!("src/a-long-name-{i:05}.mp4")),
                FileMode::Read,
            )
        })
        .collect();
    let big = t.req(Profile::Worker, "test", many);
    let e = t
        .spawner(Decision::Apply, Decision::Pass)
        .prepare(&big, &mut cmd(&big))
        .unwrap_err();
    assert!(e.0.contains("bytes, over"), "{e}");
    // A helper's input travels the same way: its own files under the same limit (plan 7C
    // Task 19), and a small one is a self-sandbox request with one process.
    let helper = |n: usize| {
        let dir = t.job.join("helpers/h1");
        let tmp = dir.join("tmp");
        let mut r = t.req(Profile::Worker, "media", vec![]);
        r.role = Role::Helper {
            kind: fin_jobs::HelperKind::Codec,
            id: "h1".into(),
        };
        r.program = Program::Bundled("fin-workers".into());
        r.env = vec![(OsString::from("TMPDIR"), tmp.clone().into_os_string())];
        r.cwd = dir;
        r.grants = vec![g(&tmp, FileMode::ReadWrite)];
        r.grants.extend((0..n).map(|i| {
            g(
                &t.job
                    .join(format!("out/a-long-helper-file-name-{i:05}.bin")),
                FileMode::Write,
            )
        }));
        r
    };
    let s = t.spawner(Decision::Apply, Decision::Pass);
    let big = helper(4000);
    let e = s.prepare(&big, &mut cmd(&big)).unwrap_err();
    assert!(
        e.0.starts_with("SANDBOX_UNAVAILABLE") && e.0.contains("bytes, over"),
        "{e}"
    );
    let small = helper(2);
    let mut c = cmd(&small);
    s.prepare(&small, &mut c).unwrap();
    let ss = c.self_sandbox.expect("a helper's self-sandbox request");
    assert_eq!(ss.profile, "worker");
    let input: WorkerInput = serde_json::from_value(ss.args).unwrap();
    assert!(matches!(input.scope, WorkerScope::Helper { ref write, .. } if write.len() == 2));
    assert!(input.devices.is_empty(), "no GPU rows for a helper");
    assert_eq!(c.job_limits.active_processes, Some(1));
    // The default spawner follows `READY`: `plugin` (2026-11-22, #189) and `worker`
    // (2026-11-23, #424) are ready on Linux, so each is applied where Landlock is enforced,
    // passes where it is off and is refused where it cannot apply.
    let default = SandboxSpawner::new(Some(t.sd.clone()));
    if std::env::var_os(fin_sandbox::status::TEST_READY_ENV).is_none() {
        let state = |p| match fin_sandbox::status(p) {
            fin_sandbox::Mechanism::Enforced { .. } => ProfileState::Enforced,
            fin_sandbox::Mechanism::Disabled { .. } => ProfileState::Disabled,
            fin_sandbox::Mechanism::Unavailable { .. } => ProfileState::Unavailable,
        };
        assert_eq!(
            default.profiles().worker,
            state(fin_sandbox::Profile::Worker)
        );
        assert_eq!(
            default.profiles().plugin,
            state(fin_sandbox::Profile::Plugin)
        );
    }
}

/// Runs the probe's `op` with `steps` as the host would run them in the child: armed
/// allocator, the steps, disarmed.
fn run_steps(c: PlatformCommand, op: &[&str]) -> Outcome {
    let steps = c.pre_exec;
    let mut cmd = Command::new(PROBE);
    cmd.arg("--none").args(op).env_clear();
    // SAFETY: the closure runs in the child; the steps promise async-signal-safety, which the
    // armed allocator checks for allocation.
    unsafe {
        cmd.pre_exec(move || {
            ARMED.store(true, Ordering::SeqCst);
            for s in &steps {
                s()?;
            }
            ARMED.store(false, Ordering::SeqCst);
            Ok(())
        });
    }
    let out = cmd.output().unwrap();
    assert_ne!(out.status.code(), Some(99), "the steps allocated: {out:?}");
    let v: serde_json::Value =
        serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("probe output: {out:?}"));
    Outcome::Ran(v["errno"].as_i64().map(|e| e as i32))
}

fn control(op: &[&str]) {
    let o: Vec<String> = op.iter().map(|x| x.to_string()).collect();
    assert_eq!(
        linux_support::probe(&["--none".into()], &o),
        Outcome::Ran(None),
        "control {op:?}"
    );
}

#[test]
fn a_plugin_is_confined_by_its_pre_exec_steps() {
    let Some(abi) = landlock_or_skip("a_plugin_is_confined_by_its_pre_exec_steps") else {
        return;
    };
    let t = Tree::new();
    let req = t.plugin_req();
    let s = t.spawner(Decision::Pass, Decision::Apply);
    let prepared = || {
        let mut c = cmd(&req);
        s.prepare(&req, &mut c).unwrap();
        assert!(c.self_sandbox.is_none(), "plugins are confined before exec");
        assert_eq!(c.pre_exec.len(), 1);
        // Eight processes on the leaf where limits are enforced (sp8 §3.3).
        assert_eq!(c.job_limits.active_processes, Some(8));
        c
    };
    let key = t.sd.join("auth/local.key");
    let s_ = |p: &Path| p.to_string_lossy().into_owned();
    // Allowed: its call's `in/`, its package, a write in `out/`.
    for op in [
        vec!["read".to_string(), s_(&t.job.join("in/x.json"))],
        vec![
            "read".into(),
            s_(&t.sd.join("plugins/store/acme.tool@1.0.0/main")),
        ],
        vec!["create".into(), s_(&t.job.join("out/r.txt"))],
    ] {
        let op: Vec<&str> = op.iter().map(String::as_str).collect();
        assert_eq!(run_steps(prepared(), &op), Outcome::Ran(None), "{op:?}");
    }
    // Denied after a control: server data, a write to its package (the store is read-only)
    // and, at ABI ≥ 4, any TCP connection.
    let pkg_file = s_(&t.sd.join("plugins/store/acme.tool@1.0.0/new"));
    for op in [
        vec!["read", &s_(&key)][..].to_vec(),
        vec!["create", &pkg_file],
    ] {
        control(&op);
        let _ = std::fs::remove_file(&pkg_file);
        assert_eq!(
            run_steps(prepared(), &op),
            Outcome::Ran(Some(libc::EACCES)),
            "{op:?}"
        );
    }
    if abi.0 >= 4 {
        let (_l, port) = listener();
        let port = port.to_string();
        control(&["connect-tcp", &port]);
        let got = run_steps(prepared(), &["connect-tcp", &port]);
        assert_eq!(got, Outcome::Ran(Some(libc::EACCES)));
    }
}

#[test]
fn the_plugin_steps_install_the_seccomp_filter() {
    let Some(_) = landlock_or_skip("the_plugin_steps_install_the_seccomp_filter") else {
        return;
    };
    // sp8 §16.1: no socket of any family (UDP, `AF_UNIX`, netlink, IPv6 here; TCP is also
    // Landlock's), `socketpair` kept, and the rest of Decision 11 (`io_uring`, `ptrace`).
    let t = Tree::new();
    let req = t.plugin_req();
    let s = t.spawner(Decision::Pass, Decision::Apply);
    let prepared = || {
        let mut c = cmd(&req);
        s.prepare(&req, &mut c).unwrap();
        c
    };
    let n = |v: i32| v.to_string();
    let (dgram, raw) = (n(libc::SOCK_DGRAM), n(libc::SOCK_RAW));
    for (op, want) in [
        (
            vec!["socket".to_string(), n(libc::AF_INET), dgram.clone()],
            libc::EACCES,
        ),
        (
            vec!["socket".into(), n(libc::AF_INET6), dgram.clone()],
            libc::EACCES,
        ),
        (
            vec!["socket".into(), n(libc::AF_UNIX), n(libc::SOCK_STREAM)],
            libc::EACCES,
        ),
        (
            vec!["socket".into(), n(libc::AF_NETLINK), raw, "0".into()],
            libc::EACCES,
        ),
        (vec!["sys".into(), "io-uring-setup".into()], libc::EPERM),
        (vec!["sys".into(), "ptrace-traceme".into()], libc::EPERM),
    ] {
        let op: Vec<&str> = op.iter().map(String::as_str).collect();
        control(&op);
        assert_eq!(
            run_steps(prepared(), &op),
            Outcome::Ran(Some(want)),
            "{op:?}"
        );
    }
    assert_eq!(run_steps(prepared(), &["socketpair"]), Outcome::Ran(None));
    assert_eq!(
        run_steps(prepared(), &["sys", "thread"]),
        Outcome::Ran(None)
    );
}

#[test]
fn the_plugin_steps_limit_open_files() {
    let Some(_) = landlock_or_skip("the_plugin_steps_limit_open_files") else {
        return;
    };
    let t = Tree::new();
    let req = t.plugin_req();
    let mut c = cmd(&req);
    t.spawner(Decision::Pass, Decision::Apply)
        .prepare(&req, &mut c)
        .unwrap();
    // `sh -c 'ulimit -n'` is not in the plugin's grants; the probe's own limit is read by
    // `/proc/self/limits`, which a plugin may not read either: check the step's effect from
    // inside the steps' child instead (getrlimit after the steps).
    let steps = c.pre_exec;
    let mut cmd = Command::new(PROBE);
    cmd.args(["--none", "read", "/dev/null"]).env_clear();
    let (r, w) = std::io::pipe().unwrap();
    // SAFETY: raw calls in the child.
    unsafe {
        use std::os::fd::AsRawFd;
        let w = w.as_raw_fd();
        cmd.pre_exec(move || {
            for s in &steps {
                s()?;
            }
            let mut l: libc::rlimit = std::mem::zeroed();
            libc::getrlimit(libc::RLIMIT_NOFILE, &mut l);
            let n = l.rlim_cur as u64;
            libc::write(w, (&raw const n).cast(), 8);
            Ok(())
        });
    }
    let _ = cmd.output().unwrap();
    drop(cmd);
    let mut b = [0u8; 8];
    std::io::Read::read_exact(&mut &r, &mut b).unwrap();
    assert_eq!(u64::from_ne_bytes(b), 1024);
}

/// The grants `finisherd`'s plugin family sends (`apps/finisherd/src/plugins/host/family.ts`
/// `pluginProgram`): the key's private temp (also `cwd` and `TMPDIR`), the one package in the
/// store and, for a `node` plugin, Node itself. No system library is granted: the profile
/// supplies them (plan 7C Task 16, decision A). A dynamically linked program must start.
fn finisherds_plugin_req(t: &Tree, node: Option<&Path>) -> (SpawnRequest, PathBuf) {
    let tmp = t.sd.join("plugins/tmp/k1");
    let pkg = t.sd.join("plugins/store/@acme/tool/1.0.0");
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::create_dir_all(pkg.join("bin")).unwrap();
    let exe = pkg.join("bin/probe");
    std::fs::copy(PROBE, &exe).unwrap();
    let mut grants = vec![g(&tmp, FileMode::ReadWrite), g(&pkg, FileMode::Read)];
    grants.extend(node.map(|n| g(n, FileMode::Read)));
    let req = SpawnRequest {
        role: Role::Worker,
        profile: Profile::Plugin,
        family: "plugin".into(),
        program: Program::Path(node.unwrap_or(&exe).into()),
        args: vec![],
        env: vec![(OsString::from("TMPDIR"), tmp.clone().into_os_string())],
        cwd: tmp,
        grants,
        qos: Qos::Normal,
        label: "t".into(),
        limits: Default::default(),
    };
    (req, exe)
}

/// Runs `program args` with the prepared steps in the child; its exit status and stdout.
fn run_prepared(c: PlatformCommand, program: &Path, args: &[&str]) -> std::process::Output {
    let steps = c.pre_exec;
    let mut cmd = Command::new(program);
    cmd.args(args).env_clear().current_dir(&c.cwd);
    // SAFETY: the steps are async-signal-safe (checked by the other tests' armed allocator).
    unsafe {
        cmd.pre_exec(move || {
            for s in &steps {
                s()?;
            }
            Ok(())
        });
    }
    // The copied binary can be `ETXTBSY` for a moment: another test's child, forked between
    // the copy's open and close, holds its write descriptor until it `exec`s.
    for _ in 0..50 {
        match cmd.output() {
            Err(e) if e.raw_os_error() == Some(libc::ETXTBSY) => {
                std::thread::sleep(std::time::Duration::from_millis(20))
            }
            r => return r.unwrap(),
        }
    }
    panic!("{} stayed busy", program.display())
}

#[test]
fn a_plugin_with_finisherds_grants_starts_native_and_node() {
    let Some(_) = landlock_or_skip("a_plugin_with_finisherds_grants_starts_native_and_node") else {
        return;
    };
    let t = Tree::new();
    let s = t.spawner(Decision::Pass, Decision::Apply);
    // Native: the package's own (dynamically linked) binary reads a file of its package.
    let (req, exe) = finisherds_plugin_req(&t, None);
    let mut c = cmd(&req);
    s.prepare(&req, &mut c).unwrap();
    let own = exe.to_string_lossy().into_owned();
    let out = run_prepared(c, &exe, &["--none", "read", &own]);
    assert!(out.status.success(), "native plugin: {out:?}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["errno"], serde_json::Value::Null, "{v}");
    // Node: `node -e` under the same grants plus Node itself.
    // The Node Finisher runs (`FIN_TEST_NODE`, D35's runtime, a real binary), else the first
    // on `PATH`, by its own `process.execPath`: a version manager's shim on `PATH` (mise links
    // `node` to `mise`, which picks the tool by its argv[0]) canonicalises to the manager, not
    // to Node.
    let node = std::env::var_os("FIN_TEST_NODE")
        .and_then(|n| std::fs::canonicalize(n).ok())
        .or_else(|| {
            which("node").map(|shim| {
                node_exec_path().unwrap_or_else(|| {
                    panic!("{} did not report its process.execPath", shim.display())
                })
            })
        });
    let Some(node) = node else {
        eprintln!(
            "a_plugin_with_finisherds_grants_starts_native_and_node: skipped node, no node on PATH"
        );
        return;
    };
    let (req, _) = finisherds_plugin_req(&t, Some(&node));
    let mut c = cmd(&req);
    s.prepare(&req, &mut c).unwrap();
    let out = run_prepared(c, &node, &["-e", "process.stdout.write('up')"]);
    assert!(out.status.success(), "node plugin: {out:?}");
    assert_eq!(out.stdout, b"up");
}

fn which(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|p| {
        std::env::split_paths(&p)
            .map(|d| d.join(name))
            .find(|c| c.is_file())
            .and_then(|c| std::fs::canonicalize(c).ok())
    })
}

/// The real Node binary of the `node` on `PATH`, as Node itself reports it.
fn node_exec_path() -> Option<PathBuf> {
    let out = std::process::Command::new("node")
        .args(["-p", "process.execPath"])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let p = String::from_utf8(out.stdout).ok()?;
    std::fs::canonicalize(p.trim()).ok()
}

#[test]
fn the_package_marker_never_reaches_the_plugin() {
    // `FIN_PLUGIN_PACKAGE` names the package to the mapping and is removed from the child's
    // environment, applied or passed through (sp8b Task 16, decision G).
    let t = Tree::new();
    let (mut req, _) = finisherds_plugin_req(&t, None);
    let pkg = t.sd.join("plugins/store/@acme/tool/1.0.0");
    req.env.push((
        OsString::from(fin_sandbox::spawner::grants::PACKAGE_ENV),
        pkg.into_os_string(),
    ));
    for d in [Decision::Pass, Decision::Apply] {
        let mut c = cmd(&req);
        let applied = d == Decision::Apply;
        let s = t.spawner(Decision::Pass, d);
        s.prepare(&req, &mut c).unwrap();
        assert_eq!(c.pre_exec.len(), usize::from(applied));
        assert!(
            !c.env
                .iter()
                .any(|(k, _)| k == fin_sandbox::spawner::grants::PACKAGE_ENV),
            "{:?}",
            c.env
        );
        assert!(c.env.iter().any(|(k, _)| k == "TMPDIR"));
    }
}

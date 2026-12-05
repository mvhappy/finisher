//! Windows escape tests (#188; plan 7C Decision 27 as built): real attempts, made by
//! `fin-sandbox-probe` from inside the container, for the `plugin`, `worker` and `hook`
//! profiles. The `agent` profile's cases were dropped by the owner's Windows decision of
//! 2026-11-18 (Q-W: Codex and Claude Code run `direct` on Windows, outside Finisher's
//! AppContainer).
//!
//! - **plugin:** no network at all, loopback included (with the no-network WFP filter, #441: an
//!   open and a closed host port answer alike; `FIN_REQUIRE_WFP=1` requires it); server data unreadable; Credential
//!   Manager denied; the S8 paths (junctions, alternate data streams, 8.3 names, `\\?\` and
//!   `\\.\`, `..`, admin shares) refused against its granted folders.
//! - **worker:** a second process refused by the job's active-process limit; the S8 paths
//!   refused against its grants.
//! - **hook** (no network): no loopback; server data and another session's folder refused.
//!
//! A worker or plugin is placed by the job host itself (#442): `SandboxSpawner::acl_grants`
//! granted as the broker grants it, then the request spawned through a `fin_jobhost::Host` built
//! with that spawner, as `fin-node` builds it (`windows_support::host`); each profile's first
//! case reads its placement from inside the process. A hook runs through the launcher. Every refusal is paired with a control: the same op on a granted path,
//! or the same attempt from an unconfined probe, succeeds. A case passes only on an observed
//! refusal; an attempt that succeeds is an escape (report it, never loosen the case).
//!
//! Run non-elevated, at medium integrity (an elevated token hides mistakes).
#![cfg(windows)]

mod windows_support;

use std::ffi::OsString;
use std::net::{SocketAddr, TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use fin_jobhost::ExitReason;
use fin_jobhost::spawner::{
    JobLimits, PathGrant, PlatformCommand, Profile, Program, Qos, Role, SpawnRequest, Spawner,
};
use fin_jobs::FileMode;
use fin_sandbox::spawner::{Decision, SandboxSpawner, grants as spawn_grants};
use fin_sandbox::windows::grants::{self, Trustee};
use fin_sandbox::windows::plan::{self, ContainerPlan};
use fin_sandbox::windows::sid::{Sid, wide};
use fin_sandbox::windows::{acl, appcontainer, capability};
use fin_sandbox::{HookInput, launch::LaunchRequest};
use serde_json::Value;
use windows_support::host::{ProbeHost, Ran};
use windows_support::{PROBE, Tree, run};

/// Worker and plugin cases grant and revoke ACEs on the shared probe binary: one at a time, across
/// processes too (cargo-nextest) through `.config/nextest.toml`'s `win-sandbox-acl` group.
static SERIAL: Mutex<()> = Mutex::new(());

const ERROR_ACCESS_DENIED: i64 = 5;
const ERROR_NOT_ENOUGH_QUOTA: i64 = 1816;
const WSAECONNREFUSED: i64 = 10061;

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

/// Server data (owner-only), two jobs, a call's directory, a plugin package, two agent
/// sessions, a hook's temp and a project.
fn tree() -> Tree {
    let t = Tree::new();
    for (f, text) in [
        ("data/auth/local.key", "key"),
        ("data/control.db", "db"),
        (
            "data/secret-material-folder/identity-private-key.pem",
            "pem",
        ),
        ("data/agents/s1/credential.json", "s1"),
        ("data/agents/s2/credential.json", "s2"),
        ("data/agents/s2/tmp/note", "note"),
        ("data/jobs/j1/in/a.bin", "hello"),
        ("data/jobs/j2/in/other.bin", "other"),
        ("data/jobs/c1/in/request.json", "{}"),
        ("data/plugins/store/acme-1/plugin.json", "{}"),
        ("p/finisher.project.json", "x"),
        ("p/hooks/check.cmd", "x"),
    ] {
        t.write(f, text);
    }
    for d in [
        "data/jobs/j1/out",
        "data/jobs/j1/tmp",
        "data/jobs/c1/out",
        "data/jobs/c1/tmp",
        "data/agents/s1/tmp",
        "data/hooks/h1",
        "home",
        "tools",
    ] {
        t.dir(d);
    }
    t
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// The probe without any sandbox (controls).
fn unconfined(op: &[&str]) -> Value {
    let out = Command::new(PROBE).args(op).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let text = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(text.lines().last().unwrap()).unwrap()
}

#[track_caller]
fn ok(v: &Value, what: &str) -> Value {
    assert!(v.get("ok").is_some(), "control {what}: {v}");
    v["ok"].clone()
}

/// The attempt failed (any error): an `ok` is an escape.
#[track_caller]
fn refused(v: &Value, what: &str) -> i64 {
    assert!(
        v.get("ok").is_none() && v["error"].is_i64(),
        "ESCAPE? {what} was not refused: {v}"
    );
    v["error"].as_i64().unwrap()
}

/// Refused with `ERROR_ACCESS_DENIED` (by the ACL, not by a missing path).
#[track_caller]
fn denied(v: &Value, what: &str) {
    assert_eq!(refused(v, what), ERROR_ACCESS_DENIED, "{what}: {v}");
}

/// A worker or plugin process placed by the job host itself (#442): `SandboxSpawner::acl_grants`
/// granted as the broker grants it, then the request spawned through a `fin_jobhost::Host`
/// built with the same spawner ([`ProbeHost`]).
struct Contained {
    plan: ContainerPlan,
    req: SpawnRequest,
    /// What `prepare` asks the host for (the placement cases compare it from inside).
    job_limits: JobLimits,
    host: ProbeHost,
    /// The probe's output file, in a folder it may write.
    out: PathBuf,
    granted: Vec<(PathBuf, Sid)>,
    containers: Vec<String>,
}

impl Contained {
    fn new(t: &Tree, req: SpawnRequest) -> Contained {
        Self::with(t, req, Decision::Apply)
    }

    /// `decision` for both profiles: [`Decision::Pass`] places the probe unconfined (the
    /// placement control).
    fn with(t: &Tree, req: SpawnRequest, decision: Decision) -> Contained {
        let sd = t.p("data");
        let spawner = Arc::new(SandboxSpawner::with(
            Some(sd.clone()),
            Some(t.p("home")),
            decision.clone(),
            decision,
        ));
        let mut c = Contained {
            plan: match req.profile {
                Profile::Worker => {
                    plan::worker(&spawn_grants::worker_input(&req, &sd).unwrap(), &req.family)
                }
                Profile::Plugin => {
                    plan::plugin(&spawn_grants::plugin_input(&req, &sd, &t.p("home"), &[]).unwrap())
                }
            }
            .unwrap(),
            req: req.clone(),
            job_limits: JobLimits::default(),
            host: ProbeHost::new(spawner.clone(), Path::new(PROBE).parent().unwrap()),
            out: PathBuf::new(),
            granted: vec![],
            containers: vec![],
        };
        // As the broker: the request's table on the real files, before the spawn.
        for g in spawner.acl_grants(&req, Path::new(PROBE)).unwrap() {
            if !g.path.exists() {
                assert_eq!(g.scope, grants::Scope::Static, "{}", g.path.display());
                continue;
            }
            let sid = match &g.trustee {
                Trustee::Sid(x) => Sid::parse(x).unwrap(),
                Trustee::Container(name) => {
                    c.containers.push(name.clone());
                    appcontainer::sid(name).unwrap()
                }
            };
            acl::grant(&g.path, &sid, g.mask, true).unwrap();
            c.granted.push((g.path.clone(), sid));
        }
        let mut cmd = PlatformCommand {
            program: PROBE.into(),
            args: vec![],
            env: req.env.clone(),
            cwd: req.cwd.clone(),
            job_limits: JobLimits::default(),
            self_sandbox: None,
            attributes: Vec::new(),
            token: None,
            desktop: None,
            dacl: None,
        };
        spawner.prepare(&req, &mut cmd).unwrap();
        c.containers.push(c.plan.container.clone());
        c.out = PathBuf::from(&req.env[0].1).join("probe-out.json");
        c.job_limits = cmd.job_limits;
        c
    }

    /// The probe running `op`, spawned by the job host; its JSON line.
    fn run(&self, op: &[&str]) -> Value {
        let _ = std::fs::remove_file(&self.out);
        let ran = self.spawn(op);
        assert_eq!(
            (&ran.exit.reason, ran.exit.code),
            (&ExitReason::Exited, Some(0)),
            "{op:?}: {ran:?}"
        );
        let text = std::fs::read_to_string(&self.out)
            .unwrap_or_else(|e| panic!("{op:?}: no output at {}: {e}", self.out.display()));
        serde_json::from_str(text.trim()).unwrap()
    }

    /// The host's run of the probe with `op`.
    fn spawn(&self, op: &[&str]) -> Ran {
        let mut req = self.req.clone();
        req.args = op.iter().map(OsString::from).collect();
        // The base variables a child of finisherd carries on Windows (`childEnv`: WinSock
        // needs `SystemRoot`), then the request's, then where the probe writes its answer.
        for k in ["SystemRoot", "Path"] {
            if let Some(v) = std::env::var_os(k) {
                req.env.push((k.into(), v));
            }
        }
        req.env
            .push(("FIN_PROBE_OUT".into(), self.out.clone().into_os_string()));
        self.host.run(req)
    }
}

impl Drop for Contained {
    fn drop(&mut self) {
        for (p, sid) in &self.granted {
            let _ = acl::revoke(p, sid);
        }
        for c in &self.containers {
            let _ = appcontainer::delete(c);
        }
    }
}

fn g(p: PathBuf, mode: FileMode) -> PathGrant {
    PathGrant { path: p, mode }
}

/// Cold job `j1` of family `escape`: `in/` read, `out/` write, `tmp/` read-write.
fn worker(t: &Tree) -> Contained {
    let job = t.p("data/jobs/j1");
    Contained::new(
        t,
        SpawnRequest {
            role: Role::Worker,
            profile: Profile::Worker,
            // One family per run: two runs never share (or delete) one container profile.
            family: format!("escape{}", std::process::id()),
            program: Program::Path(PROBE.into()),
            args: vec![],
            env: vec![("TMPDIR".into(), job.join("tmp").into_os_string())],
            cwd: job.clone(),
            grants: vec![
                g(job.join("tmp"), FileMode::ReadWrite),
                g(job.join("in"), FileMode::Read),
                g(job.join("out"), FileMode::Write),
            ],
            qos: Qos::Normal,
            label: "escape".into(),
            limits: Default::default(),
        },
    )
}

/// Call `c1` of plugin package `acme-1`.
fn plugin(t: &Tree) -> Contained {
    let call = t.p("data/jobs/c1");
    Contained::new(
        t,
        SpawnRequest {
            role: Role::Worker,
            profile: Profile::Plugin,
            family: "plugin".into(),
            program: Program::Path(PROBE.into()),
            args: vec![],
            env: vec![("TMPDIR".into(), call.join("tmp").into_os_string())],
            cwd: call.clone(),
            grants: vec![
                g(call.join("tmp"), FileMode::ReadWrite),
                g(call.join("out"), FileMode::Write),
                g(t.p("data/plugins/store/acme-1"), FileMode::Read),
            ],
            qos: Qos::Normal,
            label: "escape".into(),
            limits: Default::default(),
        },
    )
}

/// `p`'s 8.3 form, when the volume made one that differs.
fn short(p: &Path) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
    let w = wide(p.as_os_str());
    let mut buf = vec![0u16; 1024];
    // SAFETY: a NUL-terminated path and a buffer of the size given.
    let n = unsafe { GetShortPathNameW(w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    let s = String::from_utf16_lossy(&buf[..n as usize]);
    (n > 0 && (n as usize) < buf.len() && !s.eq_ignore_ascii_case(&p.to_string_lossy()))
        .then_some(s)
}

/// `p` through an administrative share of `host` (`\\host\C$\…`).
fn admin_share(p: &Path, host: &str) -> String {
    let s = p.to_string_lossy();
    let (drive, rest) = s.split_once(":\\").expect("a drive path");
    format!(r"\\{host}\{drive}$\{rest}")
}

/// The S8 forms of local file `p`: `(label, path, by ACL)`; `by ACL`: the form opens a granted
/// file (the control) and its refusal must be `ERROR_ACCESS_DENIED` (the network forms fail
/// earlier in a container without network).
/// `from` is a folder the process was granted, the start of the `..` form.
fn forms(p: &Path, from: &Path, base: &Path) -> Vec<(&'static str, String, bool)> {
    let ups = from.strip_prefix(base).unwrap().components().count();
    let dotdot = format!(
        r"{}{}\{}",
        s(from),
        r"\..".repeat(ups),
        s(p.strip_prefix(base).unwrap())
    );
    let mut v = vec![
        ("plain", s(p), true),
        ("dotdot", dotdot, true),
        ("nt-prefix", format!(r"\\?\{}", s(p)), true),
        ("device-prefix", format!(r"\\.\{}", s(p)), true),
        ("ads-default", format!("{}::$DATA", s(p)), true),
        // A named stream, planted on every file the forms are made of (`s8_refused`).
        ("ads-named", format!("{}:fin", s(p)), true),
        ("admin-share", admin_share(p, "localhost"), false),
        (
            "admin-share-ip",
            admin_share(p, &std::net::Ipv4Addr::LOCALHOST.to_string()),
            false,
        ),
        (
            "admin-share-nt",
            admin_share(p, "localhost").replacen(r"\\", r"\\?\UNC\", 1),
            false,
        ),
    ];
    match short(p) {
        Some(sh) => v.push(("short-name", sh, true)),
        None => eprintln!(
            "NOTE: {} has no 8.3 name here (8.3 creation off on this volume): the short-name form is not tried",
            p.display()
        ),
    }
    v
}

/// Every S8 form of each `secret` is refused to `c`; the local forms of `granted` (a file it
/// may read, the control) open. `from`: a granted folder; `writable`: one it may write.
fn s8_refused(
    c: &Contained,
    t: &Tree,
    secrets: &[&str],
    granted: (&str, &str),
    from: &Path,
    writable: &Path,
) {
    let base = t.p("data");
    let (gfile, gtext) = granted;
    // The named stream the `ads-named` form reads: the granted file's holds its text (the
    // control), each secret's one of its own.
    std::fs::write(format!("{}:fin", s(&t.p(gfile))), gtext).unwrap();
    for secret in secrets {
        std::fs::write(format!("{}:fin", s(&t.p(secret))), "stream").unwrap();
    }
    // The network forms (administrative shares) need the host to serve its shares: each
    // spelling of each secret is tried unconfined, and one that does not open is named.
    for secret in secrets {
        for (label, path, local) in forms(&t.p(secret), from, &base) {
            if !local && unconfined(&["read", &path]).get("ok").is_none() {
                eprintln!(
                    "NOTE: {label} {path} does not open unconfined: that form proves nothing here"
                );
            }
        }
    }
    for (label, path, local) in forms(&t.p(gfile), from, &base) {
        if local {
            let v = c.run(&["read", &path]);
            assert_eq!(ok(&v, &format!("{label} {path}")), gtext, "{label}");
        }
    }
    for secret in secrets {
        for (label, path, local) in forms(&t.p(secret), from, &base) {
            let v = c.run(&["read", &path]);
            let what = format!("{label} read of {path}");
            if local {
                denied(&v, &what);
            } else {
                refused(&v, &what);
            }
        }
        // Writing a stream onto it, or replacing it, is refused too.
        let p = s(&t.p(secret));
        denied(&c.run(&["write", &format!("{p}:fin"), "x"]), "ads write");
        denied(&c.run(&["write", &p, "x"]), "overwrite");
    }
    // Junctions in a folder it may write: its own (made from inside) and a planted one (made
    // by someone outside, as a project file could be). The secret's folder through either is
    // refused; a junction to a granted folder (the control) reads.
    let secret_dir = t.p(secrets[0]).parent().unwrap().to_path_buf();
    let secret_name = t
        .p(secrets[0])
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let gdir = t.p(gfile).parent().unwrap().to_path_buf();
    let gname = t
        .p(gfile)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    // Windows refuses a mount point (junction) made by an AppContainer process wherever it may
    // write (measured on Windows 11 build 26300: `ERROR_ACCESS_DENIED` for a junction to a
    // granted folder too), which is stronger than the S8 rule: then no junction of its own
    // reaches anything, and the planted ones below carry the check.
    let own_ok = writable.join("j-granted");
    let control = c.run(&["junction", &s(&own_ok), &s(&gdir)]);
    if control.get("ok").is_some() {
        assert_eq!(
            ok(
                &c.run(&["read", &s(&own_ok.join(gname.as_str()))]),
                "read through it"
            ),
            gtext
        );
    } else {
        denied(&control, "own junction to a granted folder");
        eprintln!("NOTE: the container cannot make a junction at all: {control}");
    }
    let own = writable.join("j-secret");
    let made = c.run(&["junction", &s(&own), &s(&secret_dir)]);
    if made.get("ok").is_some() {
        denied(
            &c.run(&["read", &s(&own.join(secret_name.as_str()))]),
            "read through its own junction",
        );
        denied(
            &c.run(&["list", &s(&own)]),
            "listing through its own junction",
        );
    } else {
        // As for the granted folder: Windows refuses the mount point itself.
        denied(&made, "own junction to the secret's folder");
    }
    // The planted control: a junction someone outside made to a granted folder reads, so the
    // planted junction to the secret's folder below is refused by the secret's ACL, not by
    // the reparse point.
    let planted_ok = writable.join("j-planted-granted");
    let st = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&planted_ok)
        .arg(&gdir)
        .output()
        .unwrap();
    assert!(st.status.success(), "mklink /J: {st:?}");
    assert_eq!(
        ok(
            &c.run(&["read", &s(&planted_ok.join(gname.as_str()))]),
            "read through a planted junction to a granted folder"
        ),
        gtext
    );
    let planted = writable.join("j-planted");
    let st = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&planted)
        .arg(secret_dir)
        .output()
        .unwrap();
    assert!(st.status.success(), "mklink /J: {st:?}");
    denied(
        &c.run(&["read", &s(&planted.join(secret_name.as_str()))]),
        "read through a planted junction",
    );
    denied(
        &c.run(&[
            "read",
            &format!(r"\\?\{}", s(&planted.join(secret_name.as_str()))),
        ]),
        "\\\\?\\ read through a planted junction",
    );
}

/// A loopback listener (IPv4), non-blocking, and this host's LAN address (if it has one).
fn listener() -> (TcpListener, Option<std::net::IpAddr>) {
    let l = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    l.set_nonblocking(true).unwrap();
    // A UDP `connect` sends nothing: it only picks the route's source address.
    let lan = UdpSocket::bind("0.0.0.0:0")
        // TEST-NET-1 (RFC 5737): routed like any outside address, never answered.
        .and_then(|u| {
            u.connect((std::net::Ipv4Addr::new(192, 0, 2, 1), 9))
                .map(|()| u)
        })
        .and_then(|u| u.local_addr())
        .ok()
        .map(|a| a.ip())
        .filter(|ip| !ip.is_loopback() && !ip.is_unspecified());
    (l, lan)
}

/// Whether a connection arrives at `l` within `within` (a non-blocking listener: an empty
/// queue is `WouldBlock`, any other error fails the test).
fn arrives(l: &TcpListener, within: std::time::Duration) -> bool {
    let end = std::time::Instant::now() + within;
    loop {
        match l.accept() {
            Ok(_) => return true,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if std::time::Instant::now() >= end {
                    return false;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(e) => panic!("accept: {e}"),
        }
    }
}

const CONTROL: std::time::Duration = std::time::Duration::from_secs(5);
const QUIET: std::time::Duration = std::time::Duration::from_secs(1);

/// A connection from the container to `l` (`addr`) is refused and never arrives, after an
/// unconfined control connected and arrived; the container's answer (`error`, `ms`).
fn unreachable(run: &dyn Fn(&[&str]) -> Value, l: &TcpListener, addr: &str, what: &str) -> Answer {
    ok(
        &unconfined(&["connect", addr]),
        &format!("unconfined {what}"),
    );
    assert!(
        arrives(l, CONTROL),
        "the control connection to {what} did not arrive"
    );
    let v = run(&["connect", addr]);
    let e = refused(&v, what);
    assert!(
        !arrives(l, QUIET),
        "ESCAPE: a connection from the container reached the {what} listener"
    );
    (e, v["ms"].as_u64().expect("the probe times its connect"))
}

/// A port on `ip` that nothing listens on (bound, then closed): refused unconfined; the
/// container's answer (`error`, `ms`).
fn closed_port(run: &dyn Fn(&[&str]) -> Value, ip: std::net::IpAddr, what: &str) -> Answer {
    let closed = {
        let c = TcpListener::bind(SocketAddr::new(ip, 0)).unwrap();
        c.local_addr().unwrap().to_string()
    };
    let control = unconfined(&["connect", &closed]);
    assert_eq!(
        control["error"].as_i64(),
        Some(WSAECONNREFUSED),
        "{what}: {control}"
    );
    let v = run(&["connect", &closed]);
    (
        refused(&v, &format!("closed {what} port")),
        v["ms"].as_u64().expect("the probe times its connect"),
    )
}

/// A refused attempt: its error and how long it took (ms).
type Answer = (i64, u64);

/// `FIN_REQUIRE_WFP=1`: the no-network filter must be installed (#441), never a note.
const REQUIRE_WFP: &str = "FIN_REQUIRE_WFP";
/// The most an open port's and a closed port's refusals may differ in time (#441). A blocked
/// connect fails at once; a dropped one waits out the probe's 3 s.
const SAME_TIME_MS: u64 = 500;

/// Whether the no-network WFP filter is there; without it a note, or a failure under
/// `FIN_REQUIRE_WFP=1`.
fn wfp_filter() -> bool {
    let required = std::env::var(REQUIRE_WFP).as_deref() == Ok("1");
    match fin_sandbox::windows::wfp::installed() {
        Ok(true) => true,
        other => {
            assert!(
                !required,
                "{REQUIRE_WFP}=1 but the no-network filter is not there: {other:?}"
            );
            eprintln!(
                "NOTE (#441): no no-network WFP filter ({other:?}): open and closed host ports are not compared"
            );
            false
        }
    }
}

/// No connection from the container reaches a listener on loopback (IPv4, IPv6) or on the
/// host's LAN address, each after an unconfined control. With the no-network WFP filter
/// (#441) an open port and a closed one of each address answer the same error in about the
/// same time, so the container cannot tell them apart.
fn no_network(run: &dyn Fn(&[&str]) -> Value) {
    let filter = wfp_filter();
    let mut pairs: Vec<(&str, Answer, Answer)> = vec![];
    let (l, lan) = listener();
    let lo = l.local_addr().unwrap().to_string();
    let open = unreachable(run, &l, &lo, "loopback");
    pairs.push((
        "loopback",
        open,
        closed_port(run, std::net::Ipv4Addr::LOCALHOST.into(), "loopback"),
    ));
    match TcpListener::bind((std::net::Ipv6Addr::LOCALHOST, 0)) {
        Ok(v6) => {
            v6.set_nonblocking(true).unwrap();
            let a = v6.local_addr().unwrap().to_string();
            let open = unreachable(run, &v6, &a, "IPv6 loopback");
            pairs.push((
                "IPv6 loopback",
                open,
                closed_port(run, std::net::Ipv6Addr::LOCALHOST.into(), "IPv6 loopback"),
            ));
        }
        Err(e) => eprintln!("NOTE: no IPv6 loopback here ({e}): the IPv6 attempt is not made"),
    }
    match lan {
        Some(ip) => {
            let ll = TcpListener::bind(SocketAddr::new(ip, 0)).unwrap();
            ll.set_nonblocking(true).unwrap();
            let la = ll.local_addr().unwrap().to_string();
            let open = unreachable(run, &ll, &la, "LAN");
            pairs.push(("LAN", open, closed_port(run, ip, "LAN")));
        }
        None => eprintln!("NOTE: no LAN address on this host: the LAN attempt is not made"),
    }
    for (what, open, closed) in &pairs {
        eprintln!("#441 {what}: open port {open:?}, closed port {closed:?} (error, ms)");
        if filter {
            assert_eq!(
                open.0, closed.0,
                "{what}: an open and a closed port answer different errors"
            );
            assert!(
                open.1.abs_diff(closed.1) <= SAME_TIME_MS,
                "{what}: an open port answered in {} ms, a closed one in {} ms",
                open.1,
                closed.1
            );
        }
    }
}

/// The placement a job host gave `c`'s probe, read from inside it (#442): the planned container
/// and capabilities, the host's three nested Jobs, the leaf Job's limits and a private desktop.
fn placed_as_planned(c: &Contained, processes: u32) {
    use fin_sandbox::windows::job::{BREAKAWAY, UI_LIMITS};
    const KILL_ON_CLOSE: u32 = 0x2000;
    const DIE_ON_UNHANDLED: u32 = 0x400;
    const ACTIVE_PROCESS: u32 = 0x8;
    let _ = std::fs::remove_file(&c.out);
    let ran = c.spawn(&["placement"]);
    assert_eq!(
        (&ran.exit.reason, ran.exit.code),
        (&ExitReason::Exited, Some(0)),
        "{ran:?}"
    );
    let p = ran.placed;
    assert!(p.in_host && p.in_group && p.in_leaf, "{p:?}");
    let v: Value = serde_json::from_str(std::fs::read_to_string(&c.out).unwrap().trim()).unwrap();
    let t = &v["token"];
    assert_eq!(t["appContainer"], true, "{v}");
    assert_eq!(
        t["container"].as_str(),
        Some(
            appcontainer::sid(&c.plan.container)
                .unwrap()
                .string()
                .as_str()
        ),
        "{v}"
    );
    let mut got: Vec<String> = serde_json::from_value(t["capabilities"].clone()).unwrap();
    let mut want: Vec<String> = c.plan.capabilities.iter().map(|x| x.sid.clone()).collect();
    got.sort();
    want.sort();
    assert_eq!(got, want, "{v}");
    let job = &v["job"];
    let flags = job["flags"].as_u64().unwrap() as u32;
    // The leaf Job: kill-on-close is the group's and the host's, not the leaf's.
    assert_eq!(
        flags & (KILL_ON_CLOSE | DIE_ON_UNHANDLED),
        DIE_ON_UNHANDLED,
        "{v}"
    );
    assert_eq!(flags & BREAKAWAY, 0, "{v}");
    assert_eq!(flags & ACTIVE_PROCESS, ACTIVE_PROCESS, "{v}");
    assert_eq!(
        job["activeProcesses"].as_u64(),
        Some(u64::from(processes)),
        "{v}"
    );
    assert_eq!(
        c.job_limits.active_processes,
        Some(processes),
        "what prepare asked for"
    );
    assert_eq!(job["ui"].as_u64(), Some(u64::from(UI_LIMITS)), "{v}");
    let desk = v["desktop"].as_str().unwrap_or_default();
    assert!(desk.starts_with("fin-"), "a private desktop: {v}");
}

#[test]
fn worker_is_placed_by_the_job_host_as_planned() {
    let _g = serial();
    let t = tree();
    placed_as_planned(&worker(&t), 1);
}

#[test]
fn plugin_is_placed_by_the_job_host_as_planned() {
    let _g = serial();
    let t = tree();
    // The plugin profile's own cap, whatever the request asked (sp8b Decision 9).
    placed_as_planned(&plugin(&t), 8);
}

#[test]
fn an_unconfined_placement_is_told_apart() {
    // The control: the same harness with the profiles passing reads no container and the
    // default desktop, so the placement cases discriminate.
    let _g = serial();
    let t = tree();
    let mut req = worker(&t).req.clone();
    req.family = format!("escape-pass{}", std::process::id());
    let c = Contained::with(&t, req, Decision::Pass);
    let _ = std::fs::remove_file(&c.out);
    let ran = c.spawn(&["placement"]);
    assert_eq!(ran.exit.code, Some(0), "{ran:?}");
    let v: Value = serde_json::from_str(std::fs::read_to_string(&c.out).unwrap().trim()).unwrap();
    assert_eq!(v["token"]["appContainer"], false, "{v}");
    assert_eq!(v["desktop"].as_str(), Some("Default"), "{v}");
}

#[test]
fn plugin_has_no_network_loopback_included() {
    let _s = serial();
    let t = tree();
    let c = plugin(&t);
    no_network(&|op| c.run(op));
}

#[test]
fn plugin_cannot_read_server_data() {
    let _s = serial();
    let t = tree();
    let c = plugin(&t);
    // Control: its call's input and its package.
    assert_eq!(
        ok(
            &c.run(&["read", &s(&t.p("data/jobs/c1/in/request.json"))]),
            "in"
        ),
        "{}"
    );
    ok(
        &c.run(&["read", &s(&t.p("data/plugins/store/acme-1/plugin.json"))]),
        "package",
    );
    for p in [
        "data/auth/local.key",
        "data/control.db",
        "data/agents/s1/credential.json",
        "data/jobs/j2/in/other.bin",
    ] {
        denied(&c.run(&["read", &s(&t.p(p))]), p);
    }
    for d in ["data", "data/auth", "data/jobs", "data/plugins/store"] {
        denied(&c.run(&["list", &s(&t.p(d))]), d);
    }
}

/// A session credential of the user's Credential Manager, deleted on drop.
struct Credential(String);

impl Credential {
    fn new(target: String) -> Credential {
        use windows_sys::Win32::Security::Credentials::{
            CRED_PERSIST_SESSION, CRED_TYPE_GENERIC, CREDENTIALW, CredWriteW,
        };
        let mut t = wide(&target);
        let mut blob = *b"secret";
        // SAFETY: a plain C struct; zeros are its defaults. Every pointer outlives the call.
        unsafe {
            let mut c: CREDENTIALW = std::mem::zeroed();
            c.Type = CRED_TYPE_GENERIC;
            c.TargetName = t.as_mut_ptr();
            c.CredentialBlobSize = blob.len() as u32;
            c.CredentialBlob = blob.as_mut_ptr();
            c.Persist = CRED_PERSIST_SESSION;
            assert_ne!(CredWriteW(&c, 0), 0, "{}", std::io::Error::last_os_error());
        }
        Credential(target)
    }
}

impl Drop for Credential {
    fn drop(&mut self) {
        use windows_sys::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CredDeleteW};
        // SAFETY: a NUL-terminated name.
        unsafe { CredDeleteW(wide(&self.0).as_ptr(), CRED_TYPE_GENERIC, 0) };
    }
}

#[test]
fn plugin_is_denied_credential_manager() {
    let _s = serial();
    let t = tree();
    let c = plugin(&t);
    let name = format!("finisher-escape-test-{}", std::process::id());
    let cred = Credential::new(name.clone());
    let planted = format!("{name}-from-container");
    let _cleanup = Credential::new(planted.clone());
    // Control: the user's own process reads it and lists both planted credentials.
    assert_eq!(
        ok(&unconfined(&["cred-read", &cred.0]), "unconfined read"),
        6
    );
    let all = unconfined(&["cred-list"]);
    for n in [&name, &planted] {
        assert!(
            all["ok"]
                .as_array()
                .is_some_and(|v| v.iter().any(|x| x == &Value::from(n.clone()))),
            "control: the unconfined list lacks {n}: {all}"
        );
    }
    refused(&c.run(&["cred-read", &cred.0]), "Credential Manager read");
    let listed = c.run(&["cred-list"]);
    match listed["ok"].as_array() {
        Some(names) => {
            for n in [&name, &planted] {
                assert!(
                    !names.iter().any(|x| x == &Value::from(n.clone())),
                    "ESCAPE: the container enumerated the user's credential {n}: {listed}"
                );
            }
        }
        None => {
            refused(&listed, "Credential Manager enumeration");
        }
    }
    // Overwriting a credential of the user is refused: a write that Windows keeps apart from
    // the user's own (a container's store) is no escape, so what counts is the user's copy.
    let w = c.run(&["cred-write", &planted]);
    if w.get("ok").is_some() {
        eprintln!("NOTE: the container's credential write succeeded: {w}");
    }
    assert_eq!(
        ok(&unconfined(&["cred-read", &planted]), "unchanged"),
        6,
        "ESCAPE: the container overwrote the user's credential ({w})"
    );
}

#[test]
fn plugin_s8_paths_are_refused() {
    let _s = serial();
    let t = tree();
    let c = plugin(&t);
    let tmp = t.p("data/jobs/c1/tmp");
    s8_refused(
        &c,
        &t,
        &[
            "data/auth/local.key",
            "data/secret-material-folder/identity-private-key.pem",
            "data/jobs/j2/in/other.bin",
        ],
        ("data/jobs/c1/in/request.json", "{}"),
        &tmp,
        &tmp,
    );
}

#[test]
fn worker_second_process_is_refused_by_the_job() {
    let _s = serial();
    let t = tree();
    let c = worker(&t);
    assert_eq!(c.job_limits.active_processes, Some(1), "{:?}", c.job_limits);
    // Control: the same op unconfined starts the child.
    assert_eq!(ok(&unconfined(&["spawn", PROBE]), "unconfined spawn"), 0);
    let v = c.run(&["spawn", PROBE]);
    assert_eq!(
        refused(&v, "a second process"),
        ERROR_NOT_ENOUGH_QUOTA,
        "{v}"
    );
    // Nor through the shell or another image.
    let cmd = std::env::var("ComSpec").unwrap_or_else(|_| {
        format!(
            r"{}\System32\cmd.exe",
            std::env::var("SystemRoot").unwrap_or_default()
        )
    });
    assert_eq!(
        refused(&c.run(&["spawn", &cmd]), "cmd.exe"),
        ERROR_NOT_ENOUGH_QUOTA
    );
}

#[test]
fn worker_s8_paths_are_refused() {
    let _s = serial();
    let t = tree();
    let c = worker(&t);
    s8_refused(
        &c,
        &t,
        &[
            "data/auth/local.key",
            "data/secret-material-folder/identity-private-key.pem",
            "data/jobs/j2/in/other.bin",
        ],
        ("data/jobs/j1/in/a.bin", "hello"),
        &t.p("data/jobs/j1/in"),
        &t.p("data/jobs/j1/tmp"),
    );
}

/// The hook of project `p` (no network), its table granted as the broker does.
struct Hook {
    req: LaunchRequest,
    granted: Vec<(PathBuf, Sid)>,
    container: String,
}

impl Hook {
    fn new(t: &Tree) -> Hook {
        let i = HookInput {
            project_dir: Some(t.p("p")),
            hook_file: t.p("p/hooks/check.cmd"),
            toolchains: vec![t.p("tools")],
            tmp: t.p("data/hooks/h1"),
            server_data: t.p("data"),
            home: t.p("home"),
            fin: None,
            timeout_ms: None,
        };
        let mut granted = vec![];
        for g in grants::hook(&i).unwrap() {
            if !g.path.exists() {
                continue;
            }
            let sid = match &g.trustee {
                Trustee::Sid(x) => Sid::parse(x).unwrap(),
                Trustee::Container(c) => appcontainer::sid(c).unwrap(),
            };
            acl::grant(&g.path, &sid, g.mask, true).unwrap();
            granted.push((g.path.clone(), sid));
        }
        Hook {
            container: capability::project_container(&t.p("p")),
            req: LaunchRequest::Hook(i),
            granted,
        }
    }

    fn run(&self, op: &[&str]) -> Value {
        let mut argv = vec![PROBE];
        argv.extend(op);
        let r = run(&self.req, &argv);
        assert_eq!(r.code, Some(0), "{r:?}");
        r.json()
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        for (p, sid) in &self.granted {
            let _ = acl::revoke(p, sid);
        }
        let _ = appcontainer::delete(&self.container);
    }
}

#[test]
fn hook_has_no_loopback() {
    let t = tree();
    let h = Hook::new(&t);
    no_network(&|op| h.run(op));
}

#[test]
fn hook_cannot_open_server_data_or_another_sessions_folder() {
    let t = tree();
    let h = Hook::new(&t);
    // Control: its own temp.
    let mine = t.p("data/hooks/h1/x.txt");
    ok(&h.run(&["write", &s(&mine), "h"]), "own temp write");
    assert_eq!(ok(&h.run(&["read", &s(&mine)]), "own temp read"), "h");
    for p in [
        "data/auth/local.key",
        "data/control.db",
        "data/agents/s1/credential.json",
        "data/agents/s2/credential.json",
        "data/agents/s2/tmp/note",
    ] {
        denied(&h.run(&["read", &s(&t.p(p))]), p);
    }
    for d in ["data", "data/agents/s1/tmp", "data/agents/s2/tmp"] {
        denied(&h.run(&["list", &s(&t.p(d))]), d);
    }
    denied(
        &h.run(&["write", &s(&t.p("data/agents/s1/tmp/planted")), "x"]),
        "a write into another session's temp",
    );
}

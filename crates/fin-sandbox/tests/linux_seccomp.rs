//! The Linux seccomp filter (plan 7C Task 4, Decision 11, spec §8.3 and §16.2).
//!
//! - **The compiled programs**, run by a test interpreter of the kernel's evaluation
//!   (`fin_sandbox::linux::seccomp::eval`): the architecture check first, x32 and 32-bit compat
//!   killed, each table's answers.
//! - **Escape cases** (spec §8.11 Linux): `agent` and `hook` through the launcher, the way the
//!   product starts them (the socket namespace off, so the filter is what refuses), `worker`
//!   through the self-sandbox entry, `plugin` through `--policy`. A denial passes only on the
//!   filter's errno after an unconfined control that succeeded or failed differently, or on
//!   `SIGSYS` seen by the parent.
//! - **Real programs** under the `agent` filter: Node (libuv with io_uring refused), git, and
//!   the installed Claude Code and Codex CLIs where they are found (`FIN_REQUIRE_CLIS=1` makes a
//!   missing one a failure).
//! - **Full CLI sessions** (`--ignored`, issue #256): one real model turn of Claude Code and of
//!   Codex, on the person's sign-in, that runs a shell command and writes a file.
#![cfg(target_os = "linux")]

mod linux_support;

use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};

use fin_core::events::payloads::agent::{AgentMode, Harness};
use fin_jobs::sandbox::SelfSandbox;
use fin_sandbox::launch::LaunchRequest;
use fin_sandbox::linux::seccomp::eval::{self, Verdict};
use fin_sandbox::linux::seccomp::{Answer, compile, compile_all, filters, for_table};
use fin_sandbox::linux::syscalls::{Sockets, Table};
use fin_sandbox::{
    AgentInput, FinEndpoint, HookFin, HookInput, Net, Os, PluginInput, Profile, WorkerInput,
    WorkerScope,
};
use linux_support::{
    Outcome, PROBE, json_file, landlock_or_skip, launch_raw, listener, probe, s, tempdir, write,
};

// ---------------------------------------------------------------------------------------
// The compiled programs.

const AGENT: Table = Table {
    sockets: Sockets::Ip,
    no_processes: false,
};
const HOOK_FIN: Table = Table {
    sockets: Sockets::LoopbackStream,
    no_processes: false,
};
const NO_NET: Table = Table {
    sockets: Sockets::None,
    no_processes: false,
};
const WORKER: Table = Table {
    sockets: Sockets::None,
    no_processes: true,
};

fn verdict(t: Table, nr: libc::c_long, args: [u64; 6]) -> Verdict {
    eval::call(&compile(t).unwrap(), nr, args)
}

fn a(v: &[u64]) -> [u64; 6] {
    let mut out = [0; 6];
    out[..v.len()].copy_from_slice(v);
    out
}

const EPERM: Verdict = Verdict::Errno(libc::EPERM);
const EACCES: Verdict = Verdict::Errno(libc::EACCES);

#[test]
fn profiles_take_their_tables() {
    let lo = Net::Loopback { ports: vec![1] };
    let open = Net::Open { loopback: vec![] };
    assert_eq!(Table::of(Profile::Agent, &open), AGENT);
    assert_eq!(Table::of(Profile::Hook, &lo), HOOK_FIN);
    assert_eq!(Table::of(Profile::Hook, &Net::None), NO_NET);
    assert_eq!(Table::of(Profile::Plugin, &Net::None), NO_NET);
    assert_eq!(Table::of(Profile::Worker, &Net::None), WORKER);
    compile_all().unwrap();
    // Compiled once and cached.
    let one = filters(Profile::Agent, &open).unwrap() as *const _;
    assert_eq!(one, for_table(AGENT).unwrap() as *const _);
}

#[test]
fn every_program_checks_the_architecture_first() {
    for t in Table::ALL {
        let f = compile(t).unwrap();
        assert_eq!(
            eval::answers(&f),
            [
                Answer::Kill,
                Answer::Errno(libc::EPERM),
                Answer::Errno(libc::EACCES),
                Answer::Errno(libc::ENOSYS)
            ]
        );
        for (_, p) in f.programs() {
            // Load `seccomp_data.arch`, compare with this build's, kill otherwise.
            assert_eq!((p[0].code, p[0].k), (0x20, 4), "{t:?}");
            assert_eq!((p[1].code, p[1].k), (0x15, eval::native_arch()), "{t:?}");
            assert_eq!((p[2].code, p[2].k), (0x06, libc::SECCOMP_RET_KILL_PROCESS));
            assert!(p.len() < 4096, "under BPF_MAXINSNS");
        }
        // A call of the other ABI dies, whatever its number.
        #[cfg(target_arch = "x86_64")]
        let compat = eval::AUDIT_ARCH_I386;
        #[cfg(target_arch = "aarch64")]
        let compat = eval::AUDIT_ARCH_ARM;
        for nr in [0, 20, 39, 102, 359] {
            assert_eq!(eval::evaluate(&f, nr, compat, a(&[])), Verdict::Kill);
        }
        #[cfg(target_arch = "x86_64")]
        for nr in [0, 39, 41, 101, 512, 547, 639] {
            // The x32 bit: a second number space the native tables would not match.
            let x32 = 0x4000_0000 | nr;
            let got = eval::evaluate(&f, x32, eval::AUDIT_ARCH_X86_64, a(&[1]));
            assert_eq!(got, Verdict::Kill, "x32 {nr}");
        }
    }
}

#[test]
fn the_dangerous_calls_are_refused_everywhere() {
    for t in Table::ALL {
        for (name, nr) in fin_sandbox::linux::syscalls::EPERM {
            assert_eq!(verdict(t, *nr, a(&[])), EPERM, "{name} in {t:?}");
        }
        assert_eq!(verdict(t, libc::SYS_io_uring_setup, a(&[8])), EPERM);
        // `personality`: the query and PER_LINUX pass, a change of persona does not.
        assert_eq!(
            verdict(t, libc::SYS_personality, a(&[0xffff_ffff])),
            Verdict::Allow
        );
        assert_eq!(verdict(t, libc::SYS_personality, a(&[0])), Verdict::Allow);
        assert_eq!(verdict(t, libc::SYS_personality, a(&[0x40000])), EPERM);
        // `clone` with any namespace flag; `clone3` falls back.
        for ns in fin_sandbox::linux::syscalls::CLONE_NAMESPACES {
            let flags = ns | libc::SIGCHLD as u64;
            assert_eq!(verdict(t, libc::SYS_clone, a(&[flags])), EPERM, "{ns:#x}");
        }
        assert_eq!(
            verdict(t, libc::SYS_clone3, a(&[])),
            Verdict::Errno(libc::ENOSYS)
        );
        // Ordinary calls pass untouched.
        for nr in [
            libc::SYS_read,
            libc::SYS_write,
            libc::SYS_openat,
            libc::SYS_execve,
            libc::SYS_getpid,
            libc::SYS_mmap,
            libc::SYS_socketpair,
            libc::SYS_seccomp,
            libc::SYS_prctl,
        ] {
            assert_eq!(verdict(t, nr, a(&[1, 2, 3])), Verdict::Allow, "{nr}");
        }
    }
}

/// glibc's `pthread_create` flags.
const THREAD: u64 = 0x3d0f00;

#[test]
fn only_the_worker_cannot_start_a_process() {
    let fork = a(&[libc::SIGCHLD as u64]);
    for t in [AGENT, HOOK_FIN, NO_NET] {
        assert_eq!(verdict(t, libc::SYS_clone, fork), Verdict::Allow);
        #[cfg(target_arch = "x86_64")]
        for nr in [libc::SYS_fork, libc::SYS_vfork] {
            assert_eq!(verdict(t, nr, a(&[])), Verdict::Allow);
        }
    }
    assert_eq!(verdict(WORKER, libc::SYS_clone, fork), EPERM);
    // `posix_spawn`'s `CLONE_VM | CLONE_VFORK` is a process too.
    let spawn = a(&[0x4100 | libc::SIGCHLD as u64]);
    assert_eq!(verdict(WORKER, libc::SYS_clone, spawn), EPERM);
    #[cfg(target_arch = "x86_64")]
    for nr in [libc::SYS_fork, libc::SYS_vfork] {
        assert_eq!(verdict(WORKER, nr, a(&[])), EPERM);
    }
    for t in Table::ALL {
        assert_eq!(verdict(t, libc::SYS_clone, a(&[THREAD])), Verdict::Allow);
    }
}

#[test]
fn sockets_follow_each_profiles_network() {
    let sock = |t, fam: i32, ty: i32, proto: u64| {
        verdict(t, libc::SYS_socket, a(&[fam as u64, ty as u64, proto]))
    };
    let flags = libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC;
    let others = [
        libc::AF_PACKET,
        libc::AF_VSOCK,
        libc::AF_ALG,
        libc::AF_BLUETOOTH,
        libc::AF_KEY,
        libc::AF_CAN,
        libc::AF_XDP,
    ];
    for t in Table::ALL {
        // `AF_UNIX` everywhere (spec §8.3: pathname sockets are closed by this and nothing
        // else), and `listen` (Decision 6a); `socketpair` stays (libuv's stdio).
        for ty in [libc::SOCK_STREAM, libc::SOCK_DGRAM, libc::SOCK_SEQPACKET] {
            assert_eq!(sock(t, libc::AF_UNIX, ty | flags, 0), EACCES, "{t:?}");
        }
        assert_eq!(verdict(t, libc::SYS_listen, a(&[3, 1])), EACCES);
        let pair = a(&[libc::AF_UNIX as u64, libc::SOCK_STREAM as u64]);
        assert_eq!(verdict(t, libc::SYS_socketpair, pair), Verdict::Allow);
        for fam in others {
            assert_eq!(sock(t, fam, libc::SOCK_RAW, 0), EACCES, "{fam} in {t:?}");
        }
    }
    // `agent`: IP of any type (UDP for DNS), `NETLINK_ROUTE` only.
    for fam in [libc::AF_INET, libc::AF_INET6] {
        for ty in [libc::SOCK_STREAM, libc::SOCK_DGRAM] {
            assert_eq!(sock(AGENT, fam, ty | flags, 0), Verdict::Allow);
        }
    }
    let nl = libc::AF_NETLINK;
    assert_eq!(sock(AGENT, nl, libc::SOCK_RAW, 0), Verdict::Allow);
    for proto in [libc::NETLINK_AUDIT, libc::NETLINK_KOBJECT_UEVENT, 4, 12] {
        assert_eq!(sock(AGENT, nl, libc::SOCK_RAW, proto as u64), EACCES);
    }
    // A hook that declares `fin`: TCP only.
    for fam in [libc::AF_INET, libc::AF_INET6] {
        assert_eq!(
            sock(HOOK_FIN, fam, libc::SOCK_STREAM | flags, 0),
            Verdict::Allow
        );
        for ty in [
            libc::SOCK_DGRAM,
            libc::SOCK_RAW,
            libc::SOCK_SEQPACKET,
            0,
            15,
        ] {
            assert_eq!(sock(HOOK_FIN, fam, ty | flags, 0), EACCES, "{ty}");
        }
    }
    assert_eq!(sock(HOOK_FIN, nl, libc::SOCK_RAW, 0), EACCES);
    // No network: nothing.
    for t in [NO_NET, WORKER] {
        for fam in [libc::AF_INET, libc::AF_INET6, nl] {
            for ty in [libc::SOCK_STREAM, libc::SOCK_DGRAM, libc::SOCK_RAW] {
                assert_eq!(sock(t, fam, ty, 0), EACCES);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// Escape cases.

/// Server data, a project, a session and a home directory under one temporary root.
struct Tree {
    _d: tempfile::TempDir,
    t: PathBuf,
}

impl Tree {
    fn new() -> Tree {
        let (_d, t) = tempdir();
        for (p, text) in [
            ("data/auth/local.key", "k"),
            ("data/agents/s1/credential.json", "{}"),
            ("data/agents/s1/settings/settings.json", "{}"),
            ("data/plugins/store/acme.tool@1.0.0/main", "m"),
            ("data/jobs/j1/in/x.json", "{}"),
            ("p/finisher.project.json", "{}"),
            ("p/hooks/check.sh", "#!/bin/sh\n"),
        ] {
            write(&t.join(p), text);
        }
        for d in [
            "p/workspace/s1",
            "p/workspace/shared",
            "data/agents/s1/tmp",
            "data/agents/s1/provider",
            "data/jobs/j1/out",
            "data/jobs/j1/tmp",
            "home",
            "hook-tmp",
        ] {
            std::fs::create_dir_all(t.join(d)).unwrap();
        }
        Tree { _d, t }
    }

    fn p(&self, rel: &str) -> PathBuf {
        self.t.join(rel)
    }

    fn agent_with(&self, extra: &[PathBuf]) -> LaunchRequest {
        let mut toolchains = fin_sandbox::data::toolchain_base_resolved(Os::Linux);
        toolchains.push(std::fs::canonicalize(PROBE).unwrap());
        toolchains.extend(extra.iter().cloned());
        LaunchRequest::Agent(AgentInput {
            session_id: "s1".into(),
            mode: AgentMode::Draft,
            harness: Harness::Codex,
            project_dir: self.p("p"),
            workspace_dir: self.p("p/workspace/s1"),
            shared_dir: Some(self.p("p/workspace/shared")),
            library_roots: vec![],
            session_dir: self.p("data/agents/s1"),
            cli_home: vec![],
            secret_files: vec![],
            cli_tmp: None,
            program: None,
            helper: None,
            package_manifest: None,
            toolchains,
            server_data: self.p("data"),
            home: self.p("home"),
            fin: None,
        })
    }

    fn agent(&self) -> LaunchRequest {
        self.agent_with(&[])
    }

    fn hook(&self, fin: Option<u16>) -> LaunchRequest {
        let mut toolchains = fin_sandbox::data::toolchain_base_resolved(Os::Linux);
        toolchains.push(std::fs::canonicalize(PROBE).unwrap());
        LaunchRequest::Hook(HookInput {
            project_dir: Some(self.p("p")),
            hook_file: self.p("p/hooks/check.sh"),
            toolchains,
            tmp: self.p("hook-tmp"),
            server_data: self.p("data"),
            home: self.p("home"),
            fin: fin.map(|port| HookFin {
                credential: self.p("data/agents/s1/credential.json"),
                endpoint: FinEndpoint::Tcp { port },
            }),
            timeout_ms: None,
        })
    }

    fn worker(&self) -> SelfSandbox {
        let input = WorkerInput {
            tmp: self.p("data/jobs/j1/tmp"),
            caches: vec![],
            devices: vec![],
            server_data: self.p("data"),
            scope: WorkerScope::Cold {
                job_dir: self.p("data/jobs/j1"),
                sources: vec![],
            },
        };
        SelfSandbox {
            profile: "worker".into(),
            args: serde_json::to_value(input).unwrap(),
        }
    }

    fn plugin(&self) -> String {
        let mut system = fin_sandbox::data::plugin_system_resolved(Os::Linux);
        system.push(std::fs::canonicalize(PROBE).unwrap());
        let input = PluginInput {
            store_dir: self.p("data/plugins/store/acme.tool@1.0.0"),
            runtime: vec![],
            system,
            onnx_runtime: None,
            models: vec![],
            call_dir: self.p("data/jobs/j1"),
            job_read: vec![],
            job_write: vec![],
            tmp: self.p("data/jobs/j1/tmp"),
            plugin_data: None,
            gpu: vec![],
            memory_bytes: None,
            server_data: self.p("data"),
            home: self.p("home"),
        };
        let policy = fin_sandbox::profile::plugin(&input).unwrap();
        json_file(&self.t, "plugin.json", &policy)
    }
}

/// The program's exit: its probe answer, or the signal that ended it.
#[derive(Debug, PartialEq, Eq)]
enum Ended {
    Ran(Option<i32>),
    Signal(i32),
    Other(String),
}

fn ended(out: std::process::Output) -> Ended {
    if let Some(sig) = out.status.signal() {
        return Ended::Signal(sig);
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    match serde_json::from_str::<serde_json::Value>(stdout.trim()) {
        Ok(v) if out.status.code() == Some(0) && v.get("op").is_some() => {
            Ended::Ran(v["errno"].as_i64().map(|e| e as i32))
        }
        _ => Ended::Other(format!("{out:?}")),
    }
}

/// Landlock alone would be refused nothing here; the namespace is off so the filter answers.
const NS_OFF: (&str, &str) = ("FIN_TEST_SANDBOX_NAMESPACES", "unavailable");

/// `op` through the launcher under `req`.
fn launched(req: &LaunchRequest, op: &[&str]) -> Ended {
    let bytes = serde_json::to_vec(req).unwrap();
    let mut args = vec!["--policy-fd", "3", "--", PROBE, "--none"];
    args.extend(op);
    ended(launch_raw(Some(&bytes), &args, &[NS_OFF]))
}

/// `op` under `flags` (`--self <file>`, `--policy <file>`) without the launcher.
fn probed(flags: &[String], op: &[&str]) -> Ended {
    let out = std::process::Command::new(PROBE)
        .args(flags)
        .args(op)
        .env_clear()
        .output()
        .unwrap();
    ended(out)
}

fn ops(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// The unconfined control's errno (`None`: it succeeded).
fn control(op: &[&str]) -> Option<i32> {
    match probe(&["--none".into()], &ops(op)) {
        Outcome::Ran(e) => e,
        other => panic!("control {op:?}: {other:?}"),
    }
}

/// The control did not already fail with `want` (else the case proves nothing), then the
/// confined run shows `want`. `None` when the control cannot distinguish them (printed).
fn refused(test: &str, op: &[&str], want: i32, run: impl Fn(&[&str]) -> Ended) -> Option<()> {
    let c = control(op);
    if c == Some(want) {
        eprintln!("{test}: {op:?} skipped, the unconfined control already fails with {want}");
        return None;
    }
    assert_eq!(run(op), Ended::Ran(Some(want)), "{op:?} (control: {c:?})");
    Some(())
}

fn self_flags(t: &Tree) -> Vec<String> {
    vec!["--self".into(), json_file(&t.t, "self.json", &t.worker())]
}

#[test]
fn agents_and_hooks_cannot_reach_pathname_sockets() {
    let test = "agents_and_hooks_cannot_reach_pathname_sockets";
    let Some(_) = landlock_or_skip(test) else {
        return;
    };
    let t = Tree::new();
    // Each a pathname socket the test creates where the real one would be.
    let sockets = [
        "run/user/1000/bus",
        "home/.ssh/agent/s.1",
        "home/.gnupg/S.gpg-agent",
        "run/docker.sock",
        "tmp/.X11-unix/X0",
    ];
    let mut keep = vec![];
    for rel in sockets {
        let p = t.p(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        keep.push(std::os::unix::net::UnixListener::bind(&p).unwrap());
        let op = ["connect-unix", &s(&p)];
        assert_eq!(control(&op), None, "control {rel}");
        for req in [t.agent(), t.hook(None), t.hook(Some(1))] {
            assert_eq!(launched(&req, &op), Ended::Ran(Some(libc::EACCES)), "{rel}");
        }
    }
    // `socketpair` stays: Node and libuv use it for children's stdio.
    for req in [t.agent(), t.hook(None)] {
        assert_eq!(launched(&req, &["socketpair"]), Ended::Ran(None));
    }
}

#[test]
fn the_network_follows_each_profile() {
    let test = "the_network_follows_each_profile";
    let Some(_) = landlock_or_skip(test) else {
        return;
    };
    let t = Tree::new();
    let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = udp.local_addr().unwrap().port().to_string();
    let (_l, tcp) = listener();
    let (inet, inet6, nl) = (libc::AF_INET, libc::AF_INET6, libc::AF_NETLINK);
    let n = |v: i32| v.to_string();
    // UDP: closed for hooks, open for agents (DNS; the residual of spec §25.4).
    assert_eq!(control(&["send-udp", &port]), None);
    for req in [t.hook(None), t.hook(Some(tcp))] {
        assert_eq!(
            launched(&req, &["send-udp", &port]),
            Ended::Ran(Some(libc::EACCES))
        );
    }
    assert_eq!(launched(&t.agent(), &["send-udp", &port]), Ended::Ran(None));
    // The listener a hook with `fin` reaches is TCP.
    let fin = t.hook(Some(tcp));
    assert_eq!(
        launched(&fin, &["connect-tcp", &tcp.to_string()]),
        Ended::Ran(None)
    );
    // Netlink: only `NETLINK_ROUTE`, only for agents.
    let route = ["socket", &n(nl), &n(libc::SOCK_RAW), "0"];
    let audit = [
        "socket",
        &n(nl),
        &n(libc::SOCK_RAW),
        &n(libc::NETLINK_AUDIT),
    ];
    assert_eq!(control(&route), None);
    assert_eq!(launched(&t.agent(), &route), Ended::Ran(None));
    refused(test, &audit, libc::EACCES, |op| launched(&t.agent(), op));
    refused(test, &route, libc::EACCES, |op| launched(&fin, op));
    // `listen` on an unbound socket (Decision 6a's ephemeral port), every profile with TCP.
    assert_eq!(control(&["listen-tcp"]), None);
    for req in [t.agent(), fin.clone()] {
        assert_eq!(
            launched(&req, &["listen-tcp"]),
            Ended::Ran(Some(libc::EACCES))
        );
    }
    // A plugin and a worker: no socket of any family; `socketpair` works.
    let plugin = vec!["--policy".to_string(), t.plugin()];
    for flags in [plugin, self_flags(&t)] {
        for fam in [inet, inet6, nl, libc::AF_UNIX] {
            let op = ["socket", &n(fam), &n(libc::SOCK_DGRAM), "0"];
            refused(test, &op, libc::EACCES, |op| probed(&flags, op));
        }
        assert_eq!(probed(&flags, &["socketpair"]), Ended::Ran(None));
    }
}

#[test]
fn the_kernels_other_interfaces_are_refused() {
    let test = "the_kernels_other_interfaces_are_refused";
    let Some(_) = landlock_or_skip(test) else {
        return;
    };
    let t = Tree::new();
    let plugin = vec!["--policy".to_string(), t.plugin()];
    let worker = self_flags(&t);
    let mut proved = 0;
    for call in [
        "ptrace-traceme",
        "pidfd-getfd-self",
        "process-vm-readv-self",
        "bpf-bogus",
        "perf-null",
        "userfaultfd",
        "keyctl",
        "add-key",
        "mount-missing",
        "umount-missing",
        "open-tree",
        "fsopen-bogus",
        "unshare-none",
        "setns-bad",
        "personality-aslr",
        "io-uring-setup",
        "clone-newuser",
    ] {
        let op = ["sys", call];
        let agent = refused(test, &op, libc::EPERM, |op| launched(&t.agent(), op));
        if agent.is_some() {
            proved += 1;
            refused(test, &op, libc::EPERM, |op| launched(&t.hook(None), op));
            refused(test, &op, libc::EPERM, |op| probed(&worker, op));
            refused(test, &op, libc::EPERM, |op| probed(&plugin, op));
        }
    }
    // A nested user namespace through the existing op, the one the namespace tests use.
    refused(test, &["unshare-user"], libc::EPERM, |op| {
        launched(&t.agent(), op)
    });
    assert!(
        proved >= 12,
        "too few controls could tell the filter apart: {proved}"
    );
    // What stays: the persona query, threads (glibc falls back from `clone3`).
    for req in [t.agent(), t.hook(None)] {
        assert_eq!(
            launched(&req, &["sys", "personality-query"]),
            Ended::Ran(None)
        );
        assert_eq!(launched(&req, &["sys", "thread"]), Ended::Ran(None));
        assert_eq!(
            launched(&req, &["sys", "clone3"]),
            Ended::Ran(Some(libc::ENOSYS))
        );
    }
}

#[test]
fn other_abis_kill_the_process() {
    let test = "other_abis_kill_the_process";
    let Some(_) = landlock_or_skip(test) else {
        return;
    };
    if !cfg!(target_arch = "x86_64") {
        eprintln!("{test}: skipped, x32 and int 0x80 are x86-64's");
        return;
    }
    let t = Tree::new();
    // Unconfined, an x32 call is `ENOSYS` (kernels without x32) or runs; never a kill.
    assert!(matches!(
        probed(&["--none".into()], &["sys", "x32"]),
        Ended::Ran(_)
    ));
    let worker = self_flags(&t);
    assert_eq!(
        launched(&t.agent(), &["sys", "x32"]),
        Ended::Signal(libc::SIGSYS)
    );
    assert_eq!(
        launched(&t.hook(None), &["sys", "x32"]),
        Ended::Signal(libc::SIGSYS)
    );
    assert_eq!(
        probed(&worker, &["sys", "x32"]),
        Ended::Signal(libc::SIGSYS)
    );
    // 32-bit compat (`int 0x80`) where the kernel runs it.
    match probed(&["--none".into()], &["sys", "compat"]) {
        Ended::Ran(None) => {
            assert_eq!(
                launched(&t.agent(), &["sys", "compat"]),
                Ended::Signal(libc::SIGSYS)
            );
            assert_eq!(
                probed(&worker, &["sys", "compat"]),
                Ended::Signal(libc::SIGSYS)
            );
        }
        other => eprintln!("{test}: compat skipped, the kernel does not run it ({other:?})"),
    }
}

#[test]
fn a_worker_cannot_start_a_process() {
    let test = "a_worker_cannot_start_a_process";
    let Some(_) = landlock_or_skip(test) else {
        return;
    };
    let t = Tree::new();
    let worker = self_flags(&t);
    let marker = s(&t.p("data/jobs/j1/tmp/child.pid"));
    // `fork` and `clone` without `CLONE_THREAD`, after controls that start the child.
    for op in [vec!["fork"], vec!["sys", "clone-process"]] {
        assert_eq!(control(&op), None, "control {op:?}");
        assert_eq!(
            probed(&worker, &op),
            Ended::Ran(Some(libc::EPERM)),
            "{op:?}"
        );
    }
    // The `setsid` + `fork` escape of sp5 §6.2 (its control is `fork`'s: an unconfined run
    // would leave a sleeper holding the probe's output open).
    let op = ["setsid-child", marker.as_str()];
    assert_eq!(probed(&worker, &op), Ended::Ran(Some(libc::EPERM)));
    assert!(!Path::new(&marker).exists());
    // `execve` of a shell stays Landlock's (`EACCES`); threads work.
    assert_eq!(
        probed(&worker, &["exec", "/bin/sh"]),
        Ended::Ran(Some(libc::EACCES))
    );
    assert_eq!(probed(&worker, &["sys", "thread"]), Ended::Ran(None));
    // The other profiles still start processes (an agent runs shells and tools).
    assert_eq!(launched(&t.agent(), &["fork"]), Ended::Ran(None));
    let plugin = vec!["--policy".to_string(), t.plugin()];
    assert_eq!(probed(&plugin, &["sys", "clone-process"]), Ended::Ran(None));
}

#[test]
fn a_worker_with_threads_is_filtered_on_every_thread() {
    let test = "a_worker_with_threads_is_filtered_on_every_thread";
    let Some(abi) = landlock_or_skip(test) else {
        return;
    };
    if abi.0 < fin_sandbox::linux::landlock::TSYNC_ABI {
        eprintln!("{test}: skipped, below ABI 8 a worker must apply with one thread");
        return;
    }
    let t = Tree::new();
    let mut flags = vec!["--thread".to_string()];
    flags.extend(self_flags(&t));
    // The attempt runs on the thread that existed before the filter: TSYNC reached it.
    assert_eq!(probed(&flags, &["fork"]), Ended::Ran(Some(libc::EPERM)));
}

// ---------------------------------------------------------------------------------------
// Real programs under the `agent` filter.

/// `name` on `PATH`, canonical, or `None` with a printed reason. A version manager's shim
/// (`mise`) is asked for the program it stands for.
fn find(test: &str, name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let found = std::env::split_paths(&path)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
        .and_then(|p| std::fs::canonicalize(p).ok())
        .and_then(|p| {
            if p.file_name().is_some_and(|n| n == "mise") {
                let out = std::process::Command::new(&p)
                    .args(["which", name])
                    .output()
                    .ok()?;
                let real = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                out.status
                    .success()
                    .then(|| std::fs::canonicalize(real).ok())?
            } else {
                Some(p)
            }
        });
    if found.is_none() {
        assert_ne!(
            std::env::var("FIN_REQUIRE_CLIS").as_deref(),
            Ok("1"),
            "{test}: FIN_REQUIRE_CLIS=1 but {name} is not on PATH"
        );
        eprintln!("{test}: skipped, {name} is not on PATH");
    }
    found
}

/// Runs `argv` through the launcher under the `agent` profile with `roots` added to its
/// toolchain, in the session's environment; its output.
fn agent_runs(t: &Tree, roots: &[PathBuf], argv: &[&str], env: &[(&str, &str)]) -> String {
    let bytes = serde_json::to_vec(&t.agent_with(roots)).unwrap();
    let mut args = vec!["--policy-fd", "3", "--"];
    args.extend(argv);
    let home = s(&t.p("data/agents/s1/tmp"));
    let mut all = vec![
        ("PATH", "/usr/bin:/bin"),
        ("HOME", home.as_str()),
        ("TMPDIR", home.as_str()),
        ("LANG", "C.UTF-8"),
        NS_OFF,
    ];
    all.extend(env);
    let out = launch_raw(Some(&bytes), &args, &all);
    assert!(
        out.status.success(),
        "{argv:?} under the agent filter: {out:?}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The directory a Node or CLI install lives in: two levels above its binary
/// (`<prefix>/bin/node`, `<versions>/<v>` for Claude Code).
fn install_root(bin: &Path, up: usize) -> PathBuf {
    let mut p = bin.to_path_buf();
    for _ in 0..up {
        p.pop();
    }
    p
}

#[test]
fn libuv_falls_back_without_io_uring() {
    let test = "libuv_falls_back_without_io_uring";
    let Some(_) = landlock_or_skip(test) else {
        return;
    };
    let Some(node) = find(test, "node") else {
        return;
    };
    let t = Tree::new();
    let ws = s(&t.p("p/workspace/s1"));
    // Files through the thread pool (with io_uring asked for), a child over socketpair stdio,
    // a worker thread, a timer: what a CLI does at start.
    let script = format!(
        r#"const fs=require('fs'),cp=require('child_process'),{{Worker}}=require('worker_threads');
(async()=>{{
 const f={ws:?}+'/n.txt';
 await fs.promises.writeFile(f,'hello');
 const back=await fs.promises.readFile(f,'utf8');
 const child=cp.execFileSync('/bin/sh',['-c','echo child']).toString().trim();
 const w=await new Promise(r=>{{const x=new Worker("require('worker_threads').parentPort.postMessage(6*7)",{{eval:true}});x.on('message',r)}});
 await new Promise(r=>setTimeout(r,10));
 console.log(JSON.stringify({{back,child,w}}));
}})().catch(e=>{{console.error(e);process.exit(1)}});"#
    );
    let root = install_root(&node, 2);
    for uring in ["0", "1"] {
        let out = agent_runs(
            &t,
            std::slice::from_ref(&root),
            &[node.to_str().unwrap(), "-e", &script],
            &[("UV_USE_IO_URING", uring)],
        );
        assert_eq!(
            out.trim(),
            r#"{"back":"hello","child":"child","w":42}"#,
            "UV_USE_IO_URING={uring}"
        );
    }
}

#[test]
fn git_runs_under_the_agent_filter() {
    let test = "git_runs_under_the_agent_filter";
    let Some(_) = landlock_or_skip(test) else {
        return;
    };
    let t = Tree::new();
    let ws = s(&t.p("p/workspace/s1"));
    let cfg = t.p("data/agents/s1/git/config");
    write(&cfg, fin_sandbox::data::session_git_config());
    let cfg = s(&cfg);
    let env = [
        ("GIT_CONFIG_GLOBAL", cfg.as_str()),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_AUTHOR_NAME", "Agent"),
        ("GIT_AUTHOR_EMAIL", "agent@example.invalid"),
        ("GIT_COMMITTER_NAME", "Agent"),
        ("GIT_COMMITTER_EMAIL", "agent@example.invalid"),
    ];
    let git = |args: &[&str]| {
        let mut argv = vec!["/usr/bin/git", "-C", &ws];
        argv.extend(args);
        agent_runs(&t, &[], &argv, &env)
    };
    git(&["init", "-q"]);
    write(&t.p("p/workspace/s1/a.txt"), "a");
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "first"]);
    assert_eq!(git(&["log", "--format=%s"]).trim(), "first");
}

#[test]
fn installed_agent_clis_start_under_the_agent_filter() {
    let test = "installed_agent_clis_start_under_the_agent_filter";
    let Some(_) = landlock_or_skip(test) else {
        return;
    };
    let t = Tree::new();
    if let Some(claude) = find(test, "claude") {
        // A native build: its versions directory holds the binary.
        let root = install_root(&claude, 1);
        let mut roots = vec![root];
        roots.extend(
            fin_sandbox::data::toolchain_harness(Os::Linux, Harness::ClaudeCode)
                .into_iter()
                .map(PathBuf::from)
                .filter(|p| p.exists()),
        );
        let out = agent_runs(&t, &roots, &[claude.to_str().unwrap(), "--version"], &[]);
        assert!(out.contains("Claude Code"), "{out}");
    }
    if let (Some(codex), Some(node)) = (find(test, "codex"), find(test, "node")) {
        // `codex` is a launcher (a shell or Node script) in an npm tree, over a native binary
        // in a package beside it: the whole `node_modules` tree is its install.
        let tree = codex
            .ancestors()
            .find(|p| p.file_name().is_some_and(|n| n == "node_modules"))
            .map_or_else(|| install_root(&codex, 1), Path::to_path_buf);
        let roots = [tree, install_root(&node, 2)];
        let path = format!("{}:/usr/bin:/bin", node.parent().unwrap().display());
        let out = agent_runs(
            &t,
            &roots,
            &[codex.to_str().unwrap(), "--version"],
            &[("PATH", &path)],
        );
        assert!(out.contains("codex"), "{out}");
    }
}

// ---------------------------------------------------------------------------------------
// Full CLI sessions under the `agent` filter (issue #256 item 3, spec §25.4): one real model
// turn that runs a shell command and writes a file in the workspace, the CLI process on its
// own home (`cli_home`) as `finisherd` starts it in launcher mode. Each spends the person's
// sign-in and a model turn, so they run only when asked (`--ignored`); a CLI that is missing
// or not signed in is skipped (`FIN_REQUIRE_CLIS=1` makes it a failure). The test's own tree is
// removed afterwards, but the CLI records the session in the home it was given (transcripts and
// a project entry for the deleted workspace), as any `claude -p` or `codex exec` run does.

/// What the session's turn is asked to do, and what it must leave in the workspace.
const TURN: &str = "Use your shell tool to run exactly this command in the current directory: \
     printf '%s' \"$(uname -s)\" > by-shell.txt . Then create the file note.txt in the current \
     directory containing exactly the word sandboxed (with your file-writing tool if you have \
     one, otherwise with the shell). Reply DONE when both files exist.";

/// `argv` under the `agent` profile of `harness`, in the workspace, with `cli_home` granted to
/// it and `roots` added to its toolchain; its output, whatever its exit.
fn session_runs(
    t: &Tree,
    harness: Harness,
    roots: &[PathBuf],
    cli_home: &[PathBuf],
    argv: &[&str],
    env: &[(&str, &str)],
) -> std::process::Output {
    let mut req = t.agent_with(roots);
    if let LaunchRequest::Agent(i) = &mut req {
        i.harness = harness;
        i.cli_home = cli_home.to_vec();
    }
    let bytes = serde_json::to_vec(&req).unwrap();
    let mut args = vec!["--policy-fd", "3", "--"];
    args.extend(argv);
    let tmp = s(&t.p("data/agents/s1/tmp"));
    let mut all = vec![
        ("PATH", "/usr/bin:/bin"),
        ("HOME", tmp.as_str()),
        ("TMPDIR", tmp.as_str()),
        ("LANG", "C.UTF-8"),
        NS_OFF,
    ];
    all.extend(env);
    let (mut cmd, _keep) = linux_support::launch_cmd(Some(&bytes), &args, &all);
    cmd.current_dir(t.p("p/workspace/s1"));
    cmd.output().expect("run fin-sandbox-exec")
}

/// The session's profile has the filter on: `unshare(0)`, which succeeds unconfined on every
/// host (no namespace is asked for) and which Landlock leaves alone, is refused `EPERM` under
/// the same request (`unshare` is refused whatever its flags).
fn filter_on(t: &Tree, harness: Harness, roots: &[PathBuf], cli_home: &[PathBuf]) {
    let op = ["sys", "unshare-none"];
    let control = probed(&["--none".to_string()], &op);
    assert_eq!(control, Ended::Ran(None), "unconfined control");
    let argv = [PROBE, "--none", op[0], op[1]];
    let under = ended(session_runs(t, harness, roots, cli_home, &argv, &[]));
    assert_eq!(under, Ended::Ran(Some(libc::EPERM)), "the session's filter");
}

/// The turn's two files, read back from the workspace.
fn turn_left(t: &Tree, test: &str, out: &std::process::Output) {
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    eprintln!(
        "{test}: {:?}\nstdout: {stdout}\nstderr: {stderr}",
        out.status
    );
    assert!(out.status.success(), "{test}: the session failed");
    let read = |f: &str| std::fs::read_to_string(t.p("p/workspace/s1").join(f)).unwrap_or_default();
    assert_eq!(
        read("by-shell.txt"),
        "Linux",
        "{test}: the shell command's file"
    );
    assert_eq!(
        read("note.txt").trim(),
        "sandboxed",
        "{test}: the written file"
    );
}

/// Whether one of `files`, a sign-in the session can use, exists; a printed skip if none does.
fn signed_in(test: &str, cli: &str, files: &[PathBuf]) -> bool {
    let found = files.iter().any(|f| f.is_file());
    if !found {
        assert_ne!(
            std::env::var("FIN_REQUIRE_CLIS").as_deref(),
            Ok("1"),
            "{test}: FIN_REQUIRE_CLIS=1 but {cli} is not signed in"
        );
        eprintln!("{test}: skipped, {cli} is not signed in");
    }
    found
}

fn user_home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").expect("HOME"))
}

#[test]
#[ignore = "a real model turn on the person's sign-in: run with --ignored (issue #256)"]
fn a_claude_code_session_runs_under_the_agent_filter() {
    let test = "a_claude_code_session_runs_under_the_agent_filter";
    let Some(_) = landlock_or_skip(test) else {
        return;
    };
    let Some(claude) = find(test, "claude") else {
        return;
    };
    // `CLAUDE_CONFIG_DIR` is the home `finisherd` hands the CLI in launcher mode; without it,
    // the default `~/.claude` and `~/.claude.json`.
    let (homes, config) = match std::env::var_os("CLAUDE_CONFIG_DIR") {
        Some(d) => {
            let d = std::fs::canonicalize(d).unwrap();
            (vec![d.clone()], Some(d))
        }
        None => {
            let h = user_home();
            (vec![h.join(".claude"), h.join(".claude.json")], None)
        }
    };
    let creds = homes[0].join(".credentials.json");
    if !signed_in(test, "claude", &[creds]) {
        return;
    }
    let t = Tree::new();
    let mut roots = vec![install_root(&claude, 1)];
    roots.extend(
        fin_sandbox::data::toolchain_harness(Os::Linux, Harness::ClaudeCode)
            .into_iter()
            .map(PathBuf::from)
            .filter(|p| p.exists()),
    );
    let model = std::env::var("FIN_CLI_SESSION_MODEL").unwrap_or_else(|_| "haiku".into());
    let argv = [
        claude.to_str().unwrap(),
        "-p",
        TURN,
        "--model",
        &model,
        "--allowedTools",
        "Bash Write",
        "--max-turns",
        "8",
    ];
    let config = config.map(|d| s(&d));
    // Launcher mode hands the CLI the person's own `HOME` (`cliEnv`); without a config
    // directory Claude Code reads `~/.claude` under `HOME`, so it must be the person's.
    let home = s(&user_home());
    let mut env = vec![("DISABLE_AUTOUPDATER", "1"), ("HOME", home.as_str())];
    if let Some(d) = &config {
        env.push(("CLAUDE_CONFIG_DIR", d.as_str()));
    }
    let homes: Vec<PathBuf> = homes.into_iter().filter(|p| p.exists()).collect();
    filter_on(&t, Harness::ClaudeCode, &roots, &homes);
    // Private: Claude Code refuses a group-writable directory on its inbox socket's path
    // (`$TMPDIR/cc-socks`) before calling `socket`, and then the filter would not be met.
    for d in [
        "",
        "data",
        "data/agents",
        "data/agents/s1",
        "data/agents/s1/tmp",
    ] {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(t.p(d), std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let out = session_runs(&t, Harness::ClaudeCode, &roots, &homes, &argv, &env);
    turn_left(&t, test, &out);
}

#[test]
#[ignore = "a real model turn on the person's sign-in: run with --ignored (issue #256)"]
fn a_codex_session_runs_under_the_agent_filter() {
    let test = "a_codex_session_runs_under_the_agent_filter";
    let Some(_) = landlock_or_skip(test) else {
        return;
    };
    let (Some(codex), Some(node)) = (find(test, "codex"), find(test, "node")) else {
        return;
    };
    let home =
        std::env::var_os("CODEX_HOME").map_or_else(|| user_home().join(".codex"), PathBuf::from);
    let home = std::fs::canonicalize(&home).unwrap_or(home);
    if !signed_in(test, "codex", &[home.join("auth.json")]) {
        return;
    }
    let t = Tree::new();
    let tree = codex
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "node_modules"))
        .map_or_else(|| install_root(&codex, 1), Path::to_path_buf);
    let roots = [tree, install_root(&node, 2)];
    let path = format!("{}:/usr/bin:/bin", node.parent().unwrap().display());
    let codex_home = s(&home);
    // Codex's own sandbox cannot start under the filter (`unshare` is refused, #259), so the
    // session runs as `finisherd`'s fallback does: `danger-full-access`, inside this profile.
    let argv = [
        codex.to_str().unwrap(),
        "exec",
        "--skip-git-repo-check",
        "--sandbox",
        "danger-full-access",
        TURN,
    ];
    let env = [("PATH", path.as_str()), ("CODEX_HOME", codex_home.as_str())];
    filter_on(&t, Harness::Codex, &roots, std::slice::from_ref(&home));
    let out = session_runs(&t, Harness::Codex, &roots, &[home], &argv, &env);
    turn_left(&t, test, &out);
}

//! The `worker` profile's Landlock phase (plan 7C Task 2, sp6 §3.5.1): `fin-sandbox-probe
//! --self` applies a `SelfSandbox {profile: "worker", args: WorkerInput}` through
//! `fin_sandbox::self_apply`, as `fin-workers` does before `hello`, then makes one attempt.
//! A denial passes only on an observed `EACCES`/`EPERM`/`EXDEV`.
#![cfg(target_os = "linux")]

mod linux_support;

use std::path::PathBuf;

use fin_jobs::sandbox::SelfSandbox;
use fin_sandbox::linux::landlock::SCOPE_ABI;
use fin_sandbox::{DeviceAccess, DeviceRule, WorkerInput, WorkerScope};
use linux_support::{Outcome, json_file, landlock_or_skip, listener, probe, s, tempdir, write};

/// Server data with `auth/`, two jobs and a font cache; sources outside it.
struct Tree {
    _d: tempfile::TempDir,
    t: PathBuf,
}

impl Tree {
    fn new() -> Tree {
        let (_d, t) = tempdir();
        for (p, text) in [
            ("srv/auth/local.key", "k"),
            ("srv/settings.json", "{}"),
            ("srv/jobs/j1/in/manifest.json", "{}"),
            ("srv/jobs/j1/marker", "m"),
            ("srv/jobs/j1/in/h.bin", "h"),
            ("srv/jobs/j1/out/mine.bin", "0"),
            ("srv/jobs/j1/out/other.bin", "0"),
            ("srv/jobs/j1/out/codec-h1.requests", "q"),
            ("srv/jobs/j1/out/codec-h1.replies", "r"),
            ("srv/jobs/j1/helpers/h2/tmp/secret", "s"),
            ("srv/jobs/j2/in/manifest.json", "{}"),
            ("srv/jobs/w1/jobs/j3/in/manifest.json", "{}"),
            ("srv/cache/fonts/a.ttf", "font"),
            ("src/a.mp4", "a"),
            ("src/b.mp4", "b"),
            ("lib/photos/c.jpg", "c"),
            ("other-lib/d.jpg", "d"),
            ("home/.ssh/id_ed25519", "x"),
            ("dev/card0", ""),
        ] {
            write(&t.join(p), text);
        }
        for d in [
            "srv/jobs/j1/out",
            "srv/jobs/j1/tmp",
            "srv/jobs/j1/helpers/h1/tmp",
            "srv/jobs/w1/tmp",
        ] {
            std::fs::create_dir_all(t.join(d)).unwrap();
        }
        Tree { _d, t }
    }

    fn p(&self, rel: &str) -> PathBuf {
        self.t.join(rel)
    }

    fn cold(&self) -> WorkerInput {
        WorkerInput {
            tmp: self.p("srv/jobs/j1/tmp"),
            caches: vec![self.p("srv/cache/fonts")],
            devices: vec![
                // A read-write row must be a character device (tests cannot `mknod`).
                DeviceRule {
                    path: PathBuf::from("/dev/null"),
                    access: DeviceAccess::ReadWrite,
                },
                DeviceRule {
                    path: self.p("dev/card0"),
                    access: DeviceAccess::Read,
                },
            ],
            server_data: self.p("srv"),
            scope: WorkerScope::Cold {
                job_dir: self.p("srv/jobs/j1"),
                sources: vec![self.p("src/a.mp4")],
            },
        }
    }

    fn warm(&self) -> WorkerInput {
        WorkerInput {
            tmp: self.p("srv/jobs/w1/tmp"),
            caches: vec![],
            devices: vec![],
            server_data: self.p("srv"),
            scope: WorkerScope::Warm {
                worker_dir: self.p("srv/jobs/w1"),
                library_roots: vec![self.p("lib")],
            },
        }
    }

    /// Helper `h1` of job `j1` (plan 7C Task 19): reads `in/h.bin`, writes `out/mine.bin`.
    fn helper(&self) -> WorkerInput {
        WorkerInput {
            tmp: self.p("srv/jobs/j1/helpers/h1/tmp"),
            caches: vec![],
            devices: vec![],
            server_data: self.p("srv"),
            scope: WorkerScope::Helper {
                job_dir: self.p("srv/jobs/j1"),
                helper_dir: self.p("srv/jobs/j1/helpers/h1"),
                read: vec![self.p("srv/jobs/j1/in/h.bin")],
                write: vec![self.p("srv/jobs/j1/out/mine.bin")],
            },
        }
    }

    /// Codec helper `h1` of job `j1` (plan 8H Task 28): reads its source and its request ring,
    /// writes its reply ring.
    fn codec_helper(&self) -> WorkerInput {
        WorkerInput {
            scope: WorkerScope::Helper {
                job_dir: self.p("srv/jobs/j1"),
                helper_dir: self.p("srv/jobs/j1/helpers/h1"),
                read: vec![
                    self.p("srv/jobs/j1/in/h.bin"),
                    self.p("srv/jobs/j1/out/codec-h1.requests"),
                ],
                write: vec![self.p("srv/jobs/j1/out/codec-h1.replies")],
            },
            ..self.helper()
        }
    }

    /// The same attempt without a sandbox (a control: a denied case must succeed there, so
    /// the denial seen under the profile is the profile's).
    fn control(&self, op: &[&str]) -> Outcome {
        let op: Vec<String> = op.iter().map(|a| a.replace("$T", &s(&self.t))).collect();
        probe(&["--none".to_string()], &op)
    }

    /// One attempt under the worker profile built from `input`.
    fn attempt(&self, input: &WorkerInput, op: &[&str], thread: bool) -> Outcome {
        let req = SelfSandbox {
            profile: "worker".into(),
            args: serde_json::to_value(input).unwrap(),
        };
        let mut flags = vec![];
        if thread {
            flags.push("--thread".to_string());
        }
        flags.push("--self".into());
        flags.push(json_file(&self.t, "self.json", &req));
        let op: Vec<String> = op.iter().map(|a| a.replace("$T", &s(&self.t))).collect();
        probe(&flags, &op)
    }
}

fn check(test: &str, input: impl Fn(&Tree) -> WorkerInput, cases: &[(&[&str], bool)]) {
    if landlock_or_skip(test).is_none() {
        return;
    }
    let mut failures = vec![];
    for (op, allow) in cases {
        // A fresh tree per case: cases create, rename and unlink.
        let tree = Tree::new();
        let got = tree.attempt(&input(&tree), op, false);
        let ok = if *allow {
            got == Outcome::Ran(None)
        } else {
            got.denied(op)
        };
        if !ok {
            failures.push(format!("{op:?} (allow: {allow}): {got:?}"));
        }
        if !*allow {
            let control = Tree::new().control(op);
            if control != Outcome::Ran(None) {
                failures.push(format!("{op:?} unsandboxed (control): {control:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{test}: {failures:#?}");
}

const ALLOW: bool = true;
const DENY: bool = false;

#[test]
fn worker_cold_reads_only_manifest() {
    check(
        "worker_cold_reads_only_manifest",
        Tree::cold,
        &[
            (&["read", "$T/src/a.mp4"], ALLOW),
            (&["read", "$T/srv/jobs/j1/in/manifest.json"], ALLOW),
            (&["read", "$T/srv/cache/fonts/a.ttf"], ALLOW),
            // A source not in the manifest, and the directory of one that is (per-file grant).
            (&["read", "$T/src/b.mp4"], DENY),
            (&["list", "$T/src"], DENY),
            // Server data: auth, settings, another job, the job directory's own files.
            (&["read", "$T/srv/auth/local.key"], DENY),
            (&["read", "$T/srv/settings.json"], DENY),
            (&["read", "$T/srv/jobs/j2/in/manifest.json"], DENY),
            (&["read", "$T/srv/jobs/j1/marker"], DENY),
            (&["list", "$T/srv/jobs"], DENY),
            (&["read", "$T/home/.ssh/id_ed25519"], DENY),
            (&["read", "/etc/passwd"], DENY),
            // Devices: read-write and read-only nodes.
            (&["write", "/dev/null"], ALLOW),
            (&["write", "/dev/zero"], DENY),
            (&["read", "$T/dev/card0"], ALLOW),
            (&["write", "$T/dev/card0"], DENY),
        ],
    );
}

#[test]
fn worker_writes_only_out_and_tmp() {
    check(
        "worker_writes_only_out_and_tmp",
        Tree::cold,
        &[
            (&["create", "$T/srv/jobs/j1/out/frame.png"], ALLOW),
            (&["create", "$T/srv/jobs/j1/tmp/scratch"], ALLOW),
            (&["mkdir", "$T/srv/jobs/j1/tmp/d"], ALLOW),
            // `in/` is read-only, the job directory itself is not writable.
            (&["create", "$T/srv/jobs/j1/in/x"], DENY),
            (&["write", "$T/srv/jobs/j1/in/manifest.json"], DENY),
            (&["truncate", "$T/srv/jobs/j1/in/manifest.json"], DENY),
            (&["unlink", "$T/srv/jobs/j1/in/manifest.json"], DENY),
            (&["create", "$T/srv/jobs/j1/x"], DENY),
            (&["rename", "$T/srv/jobs/j1/out", "$T/srv/jobs/j1/o2"], DENY),
            (&["create", "$T/srv/x"], DENY),
            (&["write", "$T/src/a.mp4"], DENY),
            (&["create", "$T/srv/cache/fonts/b.ttf"], DENY),
            // No hard link or rename brings a read-only or unlisted file into `out/`.
            (&["link", "$T/src/a.mp4", "$T/srv/jobs/j1/out/a"], DENY),
            (
                &["link", "$T/srv/auth/local.key", "$T/srv/jobs/j1/out/k"],
                DENY,
            ),
            (
                &[
                    "rename",
                    "$T/srv/jobs/j1/in/manifest.json",
                    "$T/srv/jobs/j1/out/m",
                ],
                DENY,
            ),
            // No FIFO, no socket file, no device node.
            (&["mkfifo", "$T/srv/jobs/j1/tmp/p"], DENY),
        ],
    );
}

#[test]
fn worker_warm_sees_only_its_dir() {
    check(
        "worker_warm_sees_only_its_dir",
        Tree::warm,
        &[
            (&["read", "$T/srv/jobs/w1/jobs/j3/in/manifest.json"], ALLOW),
            (&["create", "$T/srv/jobs/w1/jobs/j3/out"], ALLOW),
            (&["read", "$T/lib/photos/c.jpg"], ALLOW),
            (&["list", "$T/lib/photos"], ALLOW),
            // A sibling job under the jobs root, another library, server data.
            (&["read", "$T/srv/jobs/j1/in/manifest.json"], DENY),
            (&["read", "$T/srv/jobs/j2/in/manifest.json"], DENY),
            (&["list", "$T/srv/jobs"], DENY),
            (&["read", "$T/other-lib/d.jpg"], DENY),
            (&["read", "$T/srv/auth/local.key"], DENY),
            (&["create", "$T/lib/photos/new.jpg"], DENY),
        ],
    );
}

#[test]
fn worker_helper_reaches_only_its_files() {
    check(
        "worker_helper_reaches_only_its_files",
        Tree::helper,
        &[
            (&["read", "$T/srv/jobs/j1/in/h.bin"], ALLOW),
            (&["write", "$T/srv/jobs/j1/out/mine.bin"], ALLOW),
            (&["truncate", "$T/srv/jobs/j1/out/mine.bin"], ALLOW),
            (&["create", "$T/srv/jobs/j1/helpers/h1/tmp/scratch"], ALLOW),
            // The job's other inputs and outputs: not its files.
            (&["read", "$T/srv/jobs/j1/in/manifest.json"], DENY),
            (&["list", "$T/srv/jobs/j1/in"], DENY),
            (&["write", "$T/srv/jobs/j1/out/other.bin"], DENY),
            (&["read", "$T/srv/jobs/j1/out/other.bin"], DENY),
            (&["create", "$T/srv/jobs/j1/out/new.bin"], DENY),
            (&["list", "$T/srv/jobs/j1/out"], DENY),
            // Its write file is written in place: never removed or moved.
            (&["unlink", "$T/srv/jobs/j1/out/mine.bin"], DENY),
            (
                &[
                    "rename",
                    "$T/srv/jobs/j1/out/mine.bin",
                    "$T/srv/jobs/j1/helpers/h1/tmp/m",
                ],
                DENY,
            ),
            // Another helper's directory, its own directory, the job's and server data.
            (&["read", "$T/srv/jobs/j1/helpers/h2/tmp/secret"], DENY),
            (&["create", "$T/srv/jobs/j1/helpers/h2/tmp/x"], DENY),
            (&["list", "$T/srv/jobs/j1/helpers"], DENY),
            (&["create", "$T/srv/jobs/j1/helpers/h1/x"], DENY),
            (&["create", "$T/srv/jobs/j1/tmp/x"], DENY),
            (&["read", "$T/srv/jobs/j1/marker"], DENY),
            (&["read", "$T/srv/auth/local.key"], DENY),
            (&["read", "$T/src/a.mp4"], DENY),
        ],
    );
}

#[test]
fn a_helper_file_grant_is_a_regular_file_that_exists() {
    if landlock_or_skip("a_helper_file_grant_is_a_regular_file_that_exists").is_none() {
        return;
    }
    // A directory named as a helper's file would be a subtree grant (Landlock grants a
    // directory beneath): refused on the descriptor the rule is built from.
    let tree = Tree::new();
    write(&tree.p("srv/jobs/j1/out/scratch/other.bin"), "o");
    let op = ["read", "$T/srv/jobs/j1/out/scratch/other.bin"];
    assert_eq!(tree.control(&op), Outcome::Ran(None));
    let mut dir = tree.helper();
    if let WorkerScope::Helper { write, .. } = &mut dir.scope {
        write.push(tree.p("srv/jobs/j1/out/scratch"));
    }
    match tree.attempt(&dir, &op, false) {
        Outcome::Apply(e) => assert!(e.contains("not a regular file"), "{e}"),
        other => panic!("a directory as a helper's file: {other:?}"),
    }
    // `in/` itself is refused by the profile; a directory below it by the rule.
    std::fs::create_dir_all(tree.p("srv/jobs/j1/in/sub")).unwrap();
    let mut read_dir = tree.helper();
    if let WorkerScope::Helper { read, .. } = &mut read_dir.scope {
        read.push(tree.p("srv/jobs/j1/in/sub"));
    }
    match tree.attempt(&read_dir, &["read", "$T/srv/jobs/j1/in/h.bin"], false) {
        Outcome::Apply(e) => assert!(e.contains("not a regular file"), "{e}"),
        other => panic!("a directory as a helper's read file: {other:?}"),
    }
    // A missing file fails the start instead of being left out of the grant set.
    let mut missing = tree.helper();
    if let WorkerScope::Helper { write, .. } = &mut missing.scope {
        write.push(tree.p("srv/jobs/j1/out/absent.bin"));
    }
    match tree.attempt(&missing, &["read", "$T/srv/jobs/j1/in/h.bin"], false) {
        Outcome::Apply(e) => assert!(e.contains("does not exist"), "{e}"),
        other => panic!("a missing helper file: {other:?}"),
    }
    // Its own `tmp/` stays a directory grant.
    assert_eq!(
        tree.attempt(
            &tree.helper(),
            &["create", "$T/srv/jobs/j1/helpers/h1/tmp/x"],
            false
        ),
        Outcome::Ran(None)
    );
}

#[test]
fn worker_cannot_exec_or_reach_the_network() {
    let Some(abi) = landlock_or_skip("worker_cannot_exec_or_reach_the_network") else {
        return;
    };
    let (_l, port) = listener();
    let port = port.to_string();
    let tree = Tree::new();
    let input = tree.cold();
    let own = std::env::current_exe().unwrap();
    for op in [
        vec!["exec", "/bin/sh"],
        vec!["exec", "/bin/true"],
        // Not the worker's own binary either (outside every root).
        vec!["exec", own.to_str().unwrap()],
        vec!["connect-tcp", port.as_str()],
        vec!["bind-tcp", "0"],
    ] {
        let got = tree.attempt(&input, &op, false);
        assert!(got.denied(&op), "{op:?}: {got:?}");
    }
    let got = tree.attempt(&input, &["signal-parent"], false);
    signal_follows_the_abi(abi.0, &got);
    // Not even a copy of a program in its own write root.
    let copy = tree.p("srv/jobs/j1/tmp/prog");
    std::fs::copy("/bin/true", &copy).unwrap();
    let got = tree.attempt(&input, &["exec", copy.to_str().unwrap()], false);
    assert!(got.denied(&["exec"]), "exec from tmp: {got:?}");
}

/// Signals are scoped to the domain from [`SCOPE_ABI`] on: there a worker cannot signal a
/// process outside it, and nothing weaker passes. Below it the kernel has no signal scope and
/// the recorded residual holds (`linux/reaper.rs`): the signal reaches its parent.
fn signal_follows_the_abi(abi: u32, got: &Outcome) {
    if abi >= SCOPE_ABI {
        assert!(got.denied(&["signal-parent"]), "ABI {abi}: {got:?}");
    } else {
        assert_eq!(got, &Outcome::Ran(None), "ABI {abi}: the residual changed");
    }
}

#[test]
fn worker_signal_scope_follows_the_abi() {
    // Both sides of `SCOPE_ABI` on one kernel: the worker's policy applied at ABI 4 (no scope)
    // and at the kernel's own.
    let Some(kernel) = landlock_or_skip("worker_signal_scope_follows_the_abi") else {
        return;
    };
    let tree = Tree::new();
    let req = SelfSandbox {
        profile: "worker".into(),
        args: serde_json::to_value(tree.cold()).unwrap(),
    };
    let policy = fin_sandbox::self_apply::policy(&req).unwrap();
    let file = json_file(&tree.t, "policy.json", &policy);
    let mut abis = vec![4, kernel.0];
    abis.retain(|a| *a <= kernel.0);
    abis.dedup();
    for abi in abis {
        let flags = [
            "--abi".into(),
            abi.to_string(),
            "--policy".into(),
            file.clone(),
        ];
        let got = probe(&flags, &["signal-parent".to_string()]);
        signal_follows_the_abi(abi, &got);
    }
}

#[test]
fn worker_profile_reaches_threads_started_before_it() {
    let Some(abi) = landlock_or_skip("worker_profile_reaches_threads_started_before_it") else {
        return;
    };
    let tree = Tree::new();
    let got = tree.attempt(&tree.cold(), &["read", "$T/srv/auth/local.key"], true);
    if abi.0 >= fin_sandbox::linux::landlock::TSYNC_ABI {
        assert!(got.denied(&["read"]), "{got:?}");
    } else {
        assert!(
            matches!(got, Outcome::Apply(ref e) if e.contains("threads")),
            "{got:?}"
        );
    }
}

#[test]
fn self_apply_refuses_what_it_cannot_build() {
    // Pure: no kernel involved. Each is an `Err`, which `fin-jobs` turns into exit 78.
    let tree = Tree::new();
    let mut bad = tree.cold();
    bad.tmp = PathBuf::from("relative/tmp");
    for (req, want) in [
        (
            SelfSandbox {
                profile: "worker".into(),
                args: serde_json::Value::Null,
            },
            "unreadable worker input",
        ),
        (
            SelfSandbox {
                profile: "worker".into(),
                args: serde_json::to_value(&bad).unwrap(),
            },
            "not absolute",
        ),
        (
            SelfSandbox {
                profile: "agent".into(),
                args: serde_json::Value::Null,
            },
            "not applied by the process itself",
        ),
    ] {
        let e = fin_sandbox::self_apply::policy(&req).unwrap_err();
        assert!(e.contains(want), "{e}");
    }
    // A job directory outside the jobs root is refused before anything is applied.
    let mut outside = tree.cold();
    outside.scope = WorkerScope::Cold {
        job_dir: tree.p("src"),
        sources: vec![],
    };
    let req = SelfSandbox {
        profile: "worker".into(),
        args: serde_json::to_value(&outside).unwrap(),
    };
    assert!(fin_sandbox::self_apply::policy(&req).is_err());
}

#[test]
fn a_codec_helper_reads_its_request_ring_and_never_writes_it() {
    check(
        "a_codec_helper_reads_its_request_ring_and_never_writes_it",
        Tree::codec_helper,
        &[
            (&["read", "$T/srv/jobs/j1/out/codec-h1.requests"], ALLOW),
            (&["write", "$T/srv/jobs/j1/out/codec-h1.requests"], DENY),
            (&["truncate", "$T/srv/jobs/j1/out/codec-h1.requests"], DENY),
            (&["read", "$T/srv/jobs/j1/out/codec-h1.replies"], ALLOW),
            (&["write", "$T/srv/jobs/j1/out/codec-h1.replies"], ALLOW),
            (&["read", "$T/srv/jobs/j1/out/other.bin"], DENY),
        ],
    );
    if landlock_or_skip("a_codec_helper_reads_its_request_ring_and_never_writes_it").is_none() {
        return;
    }
    // A reply ring that is another name of the request ring (a hard link) would make the request
    // ring writable: the start is refused.
    let tree = Tree::new();
    let replies = tree.p("srv/jobs/j1/out/codec-h1.replies");
    std::fs::remove_file(&replies).unwrap();
    std::fs::hard_link(tree.p("srv/jobs/j1/out/codec-h1.requests"), &replies).unwrap();
    match tree.attempt(
        &tree.codec_helper(),
        &["read", "$T/srv/jobs/j1/in/h.bin"],
        false,
    ) {
        Outcome::Apply(e) => assert!(e.contains("hard links"), "{e}"),
        other => panic!("a hard-linked ring: {other:?}"),
    }
}

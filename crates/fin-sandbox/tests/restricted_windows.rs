//! The agent CLI tree on Windows (owner decision 2026-11-28, #189 option B; spec 7 §25.4): a
//! CLI session runs as the plain CLI, `direct` by O10, but through `fin-sandbox-exec
//! --restricted`, whose program and every descendant hold a restricted copy of the server's
//! token with the logon SID deny-only. What that keeps from the tree, each beside a control
//! that the same attempt succeeds without the restriction:
//! - a secret file `windows::secret::protect` made (granted through the logon SID only): the
//!   server's `local.key`;
//! - a process `windows::harden::current_process` hardened (`finisherd`, `fin`): opening it to
//!   read its memory, duplicate its handles or change its DACL, and opening its threads (one
//!   made after the hardening too) to set their context.
//!
//! And what it still does: write and read the user's files, start children (restricted in turn),
//! load user32 on the desktop it was given, pass its exit code, and die with its launcher.
#![cfg(windows)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use fin_sandbox::windows::{secret, sid};
use serde_json::Value;

const EXEC: &str = env!("CARGO_BIN_EXE_fin-sandbox-exec");
const PROBE: &str = env!("CARGO_BIN_EXE_fin-sandbox-probe");
const ACCESS_DENIED: i64 = 5;

const PROCESS_VM_READ: u32 = 0x0010;
const PROCESS_DUP_HANDLE: u32 = 0x0040;
const WRITE_DAC: u32 = 0x0004_0000;
const SYNCHRONIZE: u32 = 0x0010_0000;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const THREAD_SET_CONTEXT: u32 = 0x0010;

/// The probe's one JSON line for `op`, started by `cmd`.
fn line_of(mut cmd: Command) -> Value {
    let out = cmd.stdin(Stdio::null()).output().expect("starts");
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().last().unwrap_or_default();
    serde_json::from_str(line).unwrap_or_else(|e| {
        panic!(
            "{e}: {text:?} (exit {:?}, stderr {})",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn restricted(op: &[&str]) -> Value {
    let mut c = Command::new(EXEC);
    c.arg("--restricted").arg("--").arg(PROBE).args(op);
    line_of(c)
}

fn unrestricted(op: &[&str]) -> Value {
    let mut c = Command::new(PROBE);
    c.args(op);
    line_of(c)
}

fn ok(v: &Value, what: &str) -> Value {
    assert!(v.get("error").is_none_or(Value::is_null), "{what}: {v}");
    v["ok"].clone()
}

fn denied(v: &Value, what: &str) {
    assert_eq!(
        v["error"].as_i64(),
        Some(ACCESS_DENIED),
        "ESCAPE? {what}: {v}"
    );
}

/// A protected key in a fresh `auth/` of a user-owned temp folder.
fn key(d: &tempfile::TempDir) -> PathBuf {
    let auth = d.path().join("auth");
    std::fs::create_dir_all(&auth).unwrap();
    let key = auth.join("local.key");
    let mut f = std::fs::File::create(&key).unwrap();
    secret::protect(&key).unwrap();
    f.write_all(b"secret\n").unwrap();
    drop(f);
    key
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[test]
fn the_restricted_tree_holds_the_logon_sid_deny_only() {
    let logon = sid::logon_sid().unwrap().string();
    let g = ok(&restricted(&["groups"]), "groups");
    assert_eq!(g["logonSid"].as_str(), Some(logon.as_str()), "{g}");
    assert_eq!(g["logonDenyOnly"], true, "{g}");
    // The control: this process's own token has it enabled.
    assert_eq!(
        ok(&unrestricted(&["groups"]), "groups")["logonDenyOnly"],
        false
    );
}

#[test]
fn the_restricted_tree_keeps_no_privilege_but_change_notify() {
    let p = ok(&restricted(&["privileges"]), "privileges");
    assert_eq!(p, serde_json::json!(["SeChangeNotifyPrivilege"]), "{p}");
}

#[test]
fn a_protected_key_is_read_by_its_logon_session_not_by_the_restricted_tree() {
    let d = tempfile::tempdir().unwrap();
    let key = key(&d);
    // The server (this process) and the user's own `fin` (an unrestricted process) read it.
    assert_eq!(std::fs::read_to_string(&key).unwrap(), "secret\n");
    assert_eq!(
        ok(&unrestricted(&["read", s(&key)]), "unrestricted read"),
        "secret\n"
    );
    denied(
        &restricted(&["read", s(&key)]),
        "the restricted tree read local.key",
    );
    // Nor through a child of the tree, nor by taking the DACL over (owner rights).
    let child = ok(
        &restricted(&["child", PROBE, "read", s(&key)]),
        "a child of the tree",
    );
    denied(&child, "a child of the restricted tree read local.key");
    denied(
        &restricted(&["open-file", s(&key), &format!("{WRITE_DAC:#x}")]),
        "the restricted tree opened local.key for WRITE_DAC",
    );
}

/// A probe that hardened itself and waits; its pid and its thread ids (one started after).
struct Hardened {
    child: Child,
    pid: u32,
    threads: Vec<u32>,
}

impl Hardened {
    fn start() -> Hardened {
        let mut child = Command::new(PROBE)
            .arg("harden-wait")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let v: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line:?}"));
        let v = ok(&v, "harden-wait");
        Hardened {
            pid: v["pid"].as_u64().unwrap() as u32,
            threads: v["threads"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t.as_u64().unwrap() as u32)
                .collect(),
            child,
        }
    }
}

impl Drop for Hardened {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

#[test]
fn the_restricted_tree_cannot_open_a_hardened_process_or_its_threads() {
    let h = Hardened::start();
    let pid = h.pid.to_string();
    assert!(h.threads.len() >= 2, "{:?}", h.threads);
    for (mask, what) in [
        (PROCESS_VM_READ, "to read its memory"),
        (PROCESS_DUP_HANDLE, "to duplicate its handles"),
        (WRITE_DAC, "to change its DACL"),
    ] {
        let m = format!("{mask:#x}");
        // The control: the user's own processes in this logon session still can.
        ok(&unrestricted(&["open-process", &pid, &m]), what);
        denied(
            &restricted(&["open-process", &pid, &m]),
            &format!("the restricted tree opened the server {what}"),
        );
    }
    // What a person's tools need (is it alive, its image name) stays open.
    let m = format!("{:#x}", SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION);
    ok(&restricted(&["open-process", &pid, &m]), "query and wait");
    // Its token: not to rewrite its DACL, duplicate it or impersonate it (as a key read).
    const TOKEN_DUPLICATE: u32 = 0x0002;
    for (mask, what) in [(WRITE_DAC, "WRITE_DAC"), (TOKEN_DUPLICATE, "duplicate")] {
        let m = format!("{mask:#x}");
        ok(&unrestricted(&["open-token", &pid, &m]), what);
        denied(
            &restricted(&["open-token", &pid, &m]),
            &format!("the restricted tree opened the server's token to {what} it"),
        );
    }
    let d = tempfile::tempdir().unwrap();
    let key = key(&d);
    denied(
        &restricted(&["steal-read", &pid, s(&key)]),
        "the restricted tree read a key with the hardened server's token",
    );
    // Every thread, the one started after the hardening included (the token's default DACL).
    let m = format!("{THREAD_SET_CONTEXT:#x}");
    for t in &h.threads {
        let t = t.to_string();
        ok(&unrestricted(&["open-thread", &t, &m]), "control: a thread");
        denied(
            &restricted(&["open-thread", &t, &m]),
            "the restricted tree opened a server thread to set its context",
        );
    }
}

#[test]
fn the_restricted_tree_still_does_its_normal_work() {
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("notes.txt");
    ok(&restricted(&["write", s(&f), "hi"]), "write a user file");
    assert_eq!(ok(&restricted(&["read", s(&f)]), "read it back"), "hi");
    // user32 loads, on the tree's own window station and desktop, never the user's.
    let desk = restricted(&["desktop"]);
    assert_ne!(desk["station"].as_str(), Some("WinSta0"), "{desk}");
    assert_ne!(desk["desktop"].as_str(), Some("Default"), "{desk}");
    assert!(desk["desktop"].is_string(), "{desk}");
    // A child starts, and holds the restriction too.
    let g = ok(&restricted(&["child", PROBE, "groups"]), "a child");
    assert_eq!(ok(&g, "the child's groups")["logonDenyOnly"], true, "{g}");
    // The shell runs, and the exit code passes through.
    let st = Command::new(EXEC)
        .args([
            "--restricted",
            "--",
            "cmd.exe",
            "/d",
            "/c",
            "echo hi& exit 7",
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(st.status.code(), Some(7), "{st:?}");
    assert_eq!(String::from_utf8_lossy(&st.stdout).trim(), "hi");
    // PowerShell, and Git Bash (Claude Code's `Bash` on Windows) where it is installed: each
    // queries its own token and user at start.
    let run = |argv: &[&str]| {
        Command::new(EXEC)
            .arg("--restricted")
            .arg("--")
            .args(argv)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    let ps = run(&[
        "powershell.exe",
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "[Environment]::UserName; 'ok'",
    ]);
    assert!(ps.status.success(), "{ps:?}");
    assert!(String::from_utf8_lossy(&ps.stdout).contains("ok"), "{ps:?}");
    let bash = std::path::Path::new(r"C:\Program Files\Git\bin\bash.exe");
    if bash.is_file() {
        let b = run(&[bash.to_str().unwrap(), "-c", "id -un >/dev/null && echo ok"]);
        assert!(b.status.success(), "{b:?}");
        assert_eq!(String::from_utf8_lossy(&b.stdout).trim(), "ok", "{b:?}");
    } else {
        eprintln!(
            "NOTE: no Git Bash at {}; its case is skipped",
            bash.display()
        );
    }
    // A batch file is refused (its arguments would be parsed by cmd.exe).
    let d = tempfile::tempdir().unwrap();
    let bat = d.path().join("x.cmd");
    std::fs::write(&bat, "@echo hi\r\n").unwrap();
    let r = run(&[bat.to_str().unwrap()]);
    assert_eq!(r.status.code(), Some(78), "{r:?}");
}

#[test]
fn the_restricted_tree_dies_with_its_launcher() {
    let mut l = Command::new(EXEC)
        .args(["--restricted", "--", PROBE, "wait"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(l.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let v: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line:?}"));
    let pid = v["pid"].as_u64().unwrap().to_string();
    l.kill().unwrap();
    l.wait().unwrap();
    let m = format!("{SYNCHRONIZE:#x}");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let alive = unrestricted(&["alive", &pid]);
        if ok(&alive, "alive") == false {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the program outlived its launcher ({m}): {alive}"
        );
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Taking another process's token does not work (spec 7 §25.4 (i), #189): the tree keeps the
/// user SID, so it may open an unhardened process of the user (here this test's own, as it could
/// Explorer or a terminal) and its token, but a restricted token cannot impersonate an
/// unrestricted one (`ERROR_BAD_IMPERSONATION_LEVEL`, measured on Windows 11 build 26300).
#[test]
fn the_restricted_tree_cannot_impersonate_an_unhardened_process_token() {
    let d = tempfile::tempdir().unwrap();
    let key = key(&d);
    let me = std::process::id().to_string();
    let v = restricted(&["steal-read", &me, s(&key)]);
    assert_eq!(v["error"].as_i64(), Some(1346), "ESCAPE? {v}");
}

//! The Linux `agent` and `hook` profiles through the launcher (plan 7C Task 5, spec §8.11):
//! `fin-sandbox-exec` applies the profile and `exec`s `fin-sandbox-probe --none <op>`, which
//! makes one attempt. A denial passes only on an observed `EACCES`/`EXDEV` (filesystem and
//! TCP), or, in a case run with the namespace where the host makes one, on `ENOENT` for a path
//! the namespace hides; each denied case is first run unsandboxed as a control, so a missing
//! file never passes.
//! The launcher also installs the profile's seccomp filter (plan Task 4; its own cases are in
//! `linux_seccomp.rs`), which answers `listen`, `AF_UNIX` and a hook's UDP here. Every case
//! runs with the socket namespace off (`FIN_TEST_SANDBOX_NAMESPACES=unavailable`), except the
//! socket cases: `pathname_sockets_are_refused` and `udp_is_closed_for_hooks_only` hold with
//! the namespace on or off; `namespace_linux.rs` has the rest of the namespace.
#![cfg(target_os = "linux")]

mod linux_support;

use std::path::{Path, PathBuf};
use std::process::Command;

use fin_core::events::payloads::agent::{AgentMode, Harness};
use fin_sandbox::launch::LaunchRequest;
use fin_sandbox::linux::landlock::Abi;
use fin_sandbox::{AgentInput, FinEndpoint, HookFin, HookInput, Os};
use linux_support::{
    Outcome, PROBE, failure, landlock_or_skip, launch_raw, launcher_namespaces, listener, probe, s,
    tempdir, write,
};

/// Landlock alone: the namespace (tested in `namespace_linux.rs`) would answer `ENOENT` for
/// hidden paths first and hide what these cases check.
const NS_OFF: (&str, &str) = ("FIN_TEST_SANDBOX_NAMESPACES", "unavailable");

/// Server data, a project, a second project and a home directory under one temporary root.
struct Tree {
    _d: tempfile::TempDir,
    t: PathBuf,
}

/// The server-data files no agent process may read (spec §8.11 "Server data").
const SERVER_DATA: &[&str] = &[
    "data/auth/local.key",
    "data/auth/console.key",
    "data/auth/credential.master",
    "data/settings.json",
    "data/control.db",
    "data/diagnostics/journal-0001.seg",
    "data/agent-traces/traces.db",
    "data/audit/audit.log",
];

impl Tree {
    fn new() -> Tree {
        let (_d, t) = tempdir();
        let mut files: Vec<(&str, &str)> = SERVER_DATA.iter().map(|p| (*p, "secret")).collect();
        files.extend([
            ("data/agents/s1/credential.json", "{}"),
            ("data/agents/s1/settings/settings.json", "{}"),
            (
                "data/agents/s1/git/config",
                fin_sandbox::data::session_git_config(),
            ),
            ("data/agents/s1/blobs/b1", "b"),
            ("data/agents/s2/credential.json", "{}"),
            ("data/agents/s2/tmp/note", "n"),
            ("p/sources/clip.mp4", "c"),
            ("p/workspace/s2/draft.txt", "d"),
            ("p/.finisher/segment", "s"),
            ("p/finisher.project.json", "{}"),
            ("p/CLAUDE.md", "m"),
            ("p/hooks/check.sh", "#!/bin/sh\n"),
            ("q/other.txt", "o"),
            ("home/.claude/settings.json", "{}"),
            ("home/.claude/.credentials.json", "{}"),
            ("home/.claude.json", "{}"),
            ("home/.codex/config.toml", "x"),
            ("home/.codex/auth.json", "{}"),
            ("home/.ssh/id_ed25519", "k"),
        ]);
        for (p, text) in files {
            write(&t.join(p), text);
        }
        for d in [
            "p/workspace/s1",
            "p/workspace/shared",
            "data/agents/s1/tmp",
            "data/agents/s1/provider",
            "hook-tmp",
        ] {
            std::fs::create_dir_all(t.join(d)).unwrap();
        }
        Tree { _d, t }
    }

    fn p(&self, rel: &str) -> PathBuf {
        self.t.join(rel)
    }

    fn ps(&self, rel: &str) -> String {
        s(&self.p(rel))
    }

    /// The toolchain: the base list and the probe itself.
    fn toolchains() -> Vec<PathBuf> {
        let mut v = fin_sandbox::data::toolchain_base_resolved(Os::Linux);
        v.push(std::fs::canonicalize(PROBE).unwrap());
        v
    }

    fn agent(&self, harness: Harness, fin: Option<FinEndpoint>) -> LaunchRequest {
        self.agent_cli(harness, fin, &[])
    }

    /// The CLI process's own request: `home` its CLI-home roots (spec §8.6.3).
    fn agent_cli(
        &self,
        harness: Harness,
        fin: Option<FinEndpoint>,
        home: &[&str],
    ) -> LaunchRequest {
        LaunchRequest::Agent(AgentInput {
            session_id: "s1".into(),
            mode: AgentMode::Draft,
            harness,
            project_dir: self.p("p"),
            workspace_dir: self.p("p/workspace/s1"),
            shared_dir: Some(self.p("p/workspace/shared")),
            library_roots: vec![],
            session_dir: self.p("data/agents/s1"),
            cli_home: home.iter().map(|r| self.p(r)).collect(),
            secret_files: vec![],
            cli_tmp: None,
            program: None,
            helper: None,
            package_manifest: None,
            toolchains: Tree::toolchains(),
            server_data: self.p("data"),
            home: self.p("home"),
            fin,
        })
    }

    fn hook(&self, fin: Option<HookFin>) -> LaunchRequest {
        LaunchRequest::Hook(HookInput {
            project_dir: Some(self.p("p")),
            hook_file: self.p("p/hooks/check.sh"),
            toolchains: Tree::toolchains(),
            tmp: self.p("hook-tmp"),
            server_data: self.p("data"),
            home: self.p("home"),
            fin,
            timeout_ms: None,
        })
    }
}

/// Runs `op` through the launcher under `req`, Landlock alone.
fn launched(req: &LaunchRequest, op: &[String]) -> Outcome {
    launched_env(req, op, &[NS_OFF])
}

/// [`launched`] with `env` instead (the gap cases leave the namespace on).
fn launched_env(req: &LaunchRequest, op: &[String], env: &[(&str, &str)]) -> Outcome {
    launched_as(req, PROBE, op, env)
}

/// [`launched_env`] with the probe run from `program` (a copy of it elsewhere).
fn launched_as(req: &LaunchRequest, program: &str, op: &[String], env: &[(&str, &str)]) -> Outcome {
    let bytes = serde_json::to_vec(req).unwrap();
    let mut args = vec!["--policy-fd", "3", "--", program, "--none"];
    args.extend(op.iter().map(String::as_str));
    let out = launch_raw(Some(&bytes), &args, env);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    match serde_json::from_str::<serde_json::Value>(stdout.trim()) {
        Ok(v) if out.status.code() == Some(0) && v.get("op").is_some() => {
            Outcome::Ran(v["errno"].as_i64().map(|e| e as i32))
        }
        _ if out.status.code() == Some(78) => Outcome::Apply(failure(&out).to_string()),
        _ => Outcome::Other {
            code: out.status.code(),
            stdout: format!("{stdout}{}", String::from_utf8_lossy(&out.stderr)),
        },
    }
}

fn op(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// `op` succeeds unsandboxed (the control) and is denied under `req`.
fn denied(req: &LaunchRequest, v: &[&str]) {
    let o = op(v);
    assert_eq!(
        probe(&["--none".into()], &o),
        Outcome::Ran(None),
        "control {v:?}"
    );
    undo(v);
    let got = launched(req, &o);
    assert!(got.denied(&o), "{v:?} was not denied: {got:?}");
}

/// Undoes what a control run of `v` created, so the sandboxed run meets the same tree.
fn undo(v: &[&str]) {
    let rm = |p: &str| {
        let p = Path::new(p);
        let _ = std::fs::remove_file(p).or_else(|_| std::fs::remove_dir(p));
    };
    match v {
        ["create" | "mkfifo" | "mkdir" | "bind-unix", p] => rm(p),
        ["link" | "symlink", _, to] => rm(to),
        ["rename", from, to] => std::fs::rename(to, from).unwrap(),
        _ => {}
    }
}

/// `op` succeeds under `req`.
fn allowed(req: &LaunchRequest, v: &[&str]) {
    assert_eq!(launched(req, &op(v)), Outcome::Ran(None), "{v:?}");
}

fn abi(test: &str) -> Option<Abi> {
    landlock_or_skip(test)
}

#[test]
fn agent_cannot_read_server_data() {
    let Some(_) = abi("agent_cannot_read_server_data") else {
        return;
    };
    let t = Tree::new();
    let req = t.agent(Harness::Codex, None);
    for f in SERVER_DATA {
        denied(&req, &["read", &t.ps(f)]);
    }
    denied(&req, &["list", &t.ps("data")]);
    denied(&req, &["list", &t.ps("data/auth")]);
    // The user's own CLI configuration and keys.
    denied(&req, &["write", &t.ps("home/.claude/settings.json")]);
    denied(&req, &["write", &t.ps("home/.codex/config.toml")]);
    denied(&req, &["read", &t.ps("home/.ssh/id_ed25519")]);
    denied(&req, &["read", &t.ps("q/other.txt")]);
}

#[test]
fn only_the_cli_process_reaches_the_cli_home() {
    let Some(_) = abi("only_the_cli_process_reaches_the_cli_home") else {
        return;
    };
    // Spec §8.6.3 (plan 7D Task 19): a process Finisher's shell starts has no grant on the
    // CLI's home; the CLI process reads and writes its own home and nothing else of `$HOME`.
    let t = Tree::new();
    let shell = t.agent(Harness::ClaudeCode, None);
    denied(&shell, &["read", &t.ps("home/.claude/.credentials.json")]);
    denied(&shell, &["read", &t.ps("home/.claude.json")]);
    denied(&shell, &["write", &t.ps("home/.claude/settings.json")]);
    denied(
        &shell,
        &["create", &t.ps("home/.claude/settings.local.json")],
    );
    let cli = t.agent_cli(
        Harness::ClaudeCode,
        None,
        &["home/.claude", "home/.claude.json"],
    );
    allowed(&cli, &["read", &t.ps("home/.claude/.credentials.json")]);
    allowed(&cli, &["write", &t.ps("home/.claude/settings.json")]);
    allowed(&cli, &["create", &t.ps("home/.claude/sessions.json")]);
    allowed(&cli, &["write", &t.ps("home/.claude.json")]);
    denied(&cli, &["read", &t.ps("home/.ssh/id_ed25519")]);
    denied(&cli, &["read", &t.ps("home/.codex/auth.json")]);
    // `$HOME` itself is not granted: a temp file beside `.claude.json` cannot be made (O5).
    denied(&cli, &["create", &t.ps("home/.claude.json.tmp.1.ab")]);
    let codex = t.agent_cli(Harness::Codex, None, &["home/.codex"]);
    allowed(&codex, &["write", &t.ps("home/.codex/config.toml")]);
    allowed(&codex, &["read", &t.ps("home/.codex/auth.json")]);
    denied(&codex, &["read", &t.ps("home/.claude/.credentials.json")]);
    let req = t.agent(Harness::Codex, None);
    denied(&req, &["read", &t.ps("home/.codex/auth.json")]);
    // Its own session: credential and settings read-only, tmp and provider writable, no blobs.
    allowed(&req, &["read", &t.ps("data/agents/s1/credential.json")]);
    denied(&req, &["write", &t.ps("data/agents/s1/credential.json")]);
    denied(
        &req,
        &["write", &t.ps("data/agents/s1/settings/settings.json")],
    );
    allowed(&req, &["create", &t.ps("data/agents/s1/tmp/scratch")]);
    allowed(
        &req,
        &["create", &t.ps("data/agents/s1/provider/state.json")],
    );
    denied(&req, &["read", &t.ps("data/agents/s1/blobs/b1")]);
    // Another session's directory.
    denied(&req, &["read", &t.ps("data/agents/s2/credential.json")]);
    denied(&req, &["read", &t.ps("data/agents/s2/tmp/note")]);
    denied(&req, &["list", &t.ps("data/agents/s2")]);
    // The project: its own workspace and shared written, another session's read only, state
    // protected.
    allowed(&req, &["create", &t.ps("p/workspace/s1/out.txt")]);
    allowed(&req, &["create", &t.ps("p/workspace/shared/out.txt")]);
    allowed(&req, &["read", &t.ps("p/workspace/s2/draft.txt")]);
    denied(&req, &["write", &t.ps("p/workspace/s2/draft.txt")]);
    denied(&req, &["write", &t.ps("p/.finisher/segment")]);
    denied(&req, &["write", &t.ps("p/finisher.project.json")]);
    denied(
        &req,
        &[
            "link",
            &t.ps("p/.finisher/segment"),
            &t.ps("p/workspace/s1/seg"),
        ],
    );
}

#[test]
fn the_cli_process_reaches_only_its_workspace_and_cli_home() {
    let Some(_) = abi("the_cli_process_reaches_only_its_workspace_and_cli_home") else {
        return;
    };
    // Owner decision 2026-11-15 (two layers; spec §8.6.2): under the launcher the Claude Code
    // process is granted the workspace and its CLI home as Finisher writes the grant with
    // `CLAUDE_CONFIG_DIR` set (the config dir, its state file inside it, the state paths, the
    // Anthropic store it resolves), and nothing else: not `~/.ssh` or cloud credentials, not the
    // rest of `$HOME` or `~/.config`, not server data, not other sessions or projects.
    let t = Tree::new();
    for (p, text) in [
        ("home/.claude-work/.credentials.json", "{}"),
        ("home/.claude-work/.claude.json", "{}"),
        ("home/.claude-work/.claude.json.tmp.1.ab", "{}"),
        ("home/.config/anthropic/credentials/default.json", "{}"),
        ("home/.config/gcloud/credentials.db", "k"),
        ("home/.config/gh/hosts.yml", "k"),
        ("home/.config/other/settings", "x"),
        ("home/.aws/credentials", "k"),
        ("home/.bashrc", "x"),
        ("home/notes.txt", "n"),
        ("home/.cache/claude-cli-nodejs/log", "x"),
    ] {
        write(&t.p(p), text);
    }
    let cli = t.agent_cli(
        Harness::ClaudeCode,
        None,
        &[
            "home/.claude-work",
            "home/.cache/claude-cli-nodejs",
            "home/.local/state/claude",
            "home/.config/anthropic",
        ],
    );
    // Its own home: read and written, the state file replaced by rename inside the config dir.
    allowed(
        &cli,
        &["read", &t.ps("home/.claude-work/.credentials.json")],
    );
    allowed(
        &cli,
        &["write", &t.ps("home/.claude-work/.credentials.json")],
    );
    allowed(
        &cli,
        &[
            "rename",
            &t.ps("home/.claude-work/.claude.json.tmp.1.ab"),
            &t.ps("home/.claude-work/.claude.json"),
        ],
    );
    allowed(
        &cli,
        &[
            "read",
            &t.ps("home/.config/anthropic/credentials/default.json"),
        ],
    );
    allowed(
        &cli,
        &[
            "create",
            &t.ps("home/.config/anthropic/credentials/work.json"),
        ],
    );
    allowed(&cli, &["write", &t.ps("home/.cache/claude-cli-nodejs/log")]);
    // The workspace, and the same project's other workspaces to read (owner 2026-11-08).
    allowed(&cli, &["create", &t.ps("p/workspace/s1/out.txt")]);
    allowed(&cli, &["read", &t.ps("p/workspace/s2/draft.txt")]);
    denied(&cli, &["write", &t.ps("p/workspace/s2/draft.txt")]);
    // Nothing else of the home: keys, cloud credentials, other configuration, the other CLI homes.
    for f in [
        "home/.ssh/id_ed25519",
        "home/.aws/credentials",
        "home/.config/gcloud/credentials.db",
        "home/.config/gh/hosts.yml",
        "home/.config/other/settings",
        "home/.claude/.credentials.json",
        "home/.claude.json",
        "home/.codex/auth.json",
        "home/notes.txt",
    ] {
        denied(&cli, &["read", &t.ps(f)]);
    }
    denied(&cli, &["list", &t.ps("home")]);
    denied(&cli, &["list", &t.ps("home/.config")]);
    denied(&cli, &["write", &t.ps("home/.bashrc")]);
    denied(&cli, &["create", &t.ps("home/.config/new")]);
    denied(&cli, &["create", &t.ps("home/.claude.json.tmp.1.ab")]);
    // Server data (its own session's listed files aside) and other sessions.
    for f in SERVER_DATA {
        denied(&cli, &["read", &t.ps(f)]);
    }
    denied(&cli, &["read", &t.ps("data/agents/s2/credential.json")]);
    denied(&cli, &["list", &t.ps("data/agents/s2")]);
    denied(&cli, &["read", &t.ps("data/agents/s1/blobs/b1")]);
    // Another project.
    denied(&cli, &["read", &t.ps("q/other.txt")]);
}

#[test]
fn claude_md_is_unreadable_for_claude_code_only() {
    let Some(_) = abi("claude_md_is_unreadable_for_claude_code_only") else {
        return;
    };
    let t = Tree::new();
    denied(
        &t.agent(Harness::ClaudeCode, None),
        &["read", &t.ps("p/CLAUDE.md")],
    );
    allowed(
        &t.agent(Harness::Codex, None),
        &["read", &t.ps("p/CLAUDE.md")],
    );
}

/// Owner decision 2026-11-26 (#551): Landlock limits TCP `connect` by port alone, whatever the
/// address, so the agent profile handles no `connect` on Linux: a local MCP server's port is as
/// reachable as the listener's. `bind` and `listen` stay refused.
#[test]
fn agent_tcp_connects_to_any_port_and_never_binds() {
    let Some(abi) = abi("agent_tcp_connects_to_any_port_and_never_binds") else {
        return;
    };
    if abi.0 < 4 {
        eprintln!(
            "agent_tcp: skipped, Landlock ABI {} has no TCP rules",
            abi.0
        );
        return;
    }
    let t = Tree::new();
    let (_l1, fin) = listener();
    let (_l2, other) = listener();
    let req = t.agent(Harness::Codex, Some(FinEndpoint::Tcp { port: fin }));
    allowed(&req, &["connect-tcp", &fin.to_string()]);
    allowed(&req, &["connect-tcp", &other.to_string()]);
    // Without a `fin` endpoint too.
    allowed(
        &t.agent(Harness::Codex, None),
        &["connect-tcp", &other.to_string()],
    );
    denied(&req, &["bind-tcp", "0"]);
    // Decision 6a: `listen` on an unbound socket would bind an ephemeral port without passing
    // Landlock's `bind` check (observed through ABI 8); the seccomp filter refuses `listen`.
    denied(&req, &["listen-tcp"]);
}

#[test]
fn agent_devices_are_headless() {
    let Some(_) = abi("agent_devices_are_headless") else {
        return;
    };
    let t = Tree::new();
    for req in [t.agent(Harness::Codex, None), t.hook(None)] {
        for dev in ["/dev/null", "/dev/zero", "/dev/full"] {
            allowed(&req, &["write", dev]);
            allowed(&req, &["read", dev]);
        }
        allowed(&req, &["read", "/dev/urandom"]);
        allowed(&req, &["read", "/dev/random"]);
        // Landlock answers before the driver, so the tty is EACCES with or without a terminal.
        for dev in ["/dev/tty", "/dev/ptmx"] {
            let got = launched(&req, &op(&["read", dev]));
            assert_eq!(got, Outcome::Ran(Some(libc::EACCES)), "{dev}");
        }
        let got = launched(&req, &op(&["write", "/dev/urandom"]));
        assert_eq!(got, Outcome::Ran(Some(libc::EACCES)));
    }
}

#[test]
fn agent_makes_fifos_but_no_sockets() {
    let Some(_) = abi("agent_makes_fifos_but_no_sockets") else {
        return;
    };
    let t = Tree::new();
    let req = t.agent(Harness::Codex, None);
    allowed(&req, &["mkfifo", &t.ps("p/workspace/s1/fifo")]);
    allowed(&req, &["mkfifo", &t.ps("data/agents/s1/tmp/fifo")]);
    denied(&req, &["mkfifo", &t.ps("p/fifo")]);
    denied(&req, &["bind-unix", &t.ps("p/workspace/s1/sock")]);
    denied(&req, &["bind-unix", &t.ps("data/agents/s1/tmp/sock")]);
    let hook = t.hook(None);
    allowed(&hook, &["mkfifo", &t.ps("hook-tmp/fifo")]);
    denied(&hook, &["bind-unix", &t.ps("hook-tmp/sock")]);
}

#[test]
fn pathname_sockets_are_refused() {
    let test = "pathname_sockets_are_refused";
    let Some(_) = abi(test) else {
        return;
    };
    let t = Tree::new();
    // In the home directory, a hidden root (a socket like `~/.ssh` ControlMaster's or
    // `gpg-agent`'s); `namespace_linux.rs` covers `/run` and `$XDG_RUNTIME_DIR`.
    let path = t.p("home/.gnupg/S.gpg-agent");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let _l = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let o = op(&["connect-unix", &s(&path)]);
    assert_eq!(probe(&["--none".into()], &o), Outcome::Ran(None), "control");
    for req in [t.agent(Harness::Codex, None), t.hook(None)] {
        // The seccomp filter refuses `socket(AF_UNIX)` itself (Decision 11), before any path
        // is looked up, so the answer is the same with the namespace (Decision 26) or without.
        assert_eq!(
            launched_env(&req, &o, &[]),
            Outcome::Ran(Some(libc::EACCES))
        );
        assert_eq!(launched(&req, &o), Outcome::Ran(Some(libc::EACCES)));
    }
}

#[test]
fn udp_is_closed_for_hooks_only() {
    let test = "udp_is_closed_for_hooks_only";
    let Some(_) = abi(test) else {
        return;
    };
    // Landlock handles TCP only. The seccomp filter refuses a hook's UDP socket, with or
    // without `fin` (Decision 11: a hook's network is the listener's TCP at most). An `agent`
    // keeps UDP: name resolution needs it and seccomp cannot see a datagram's destination,
    // so loopback UDP services stay reachable (the residual of spec §25.4): the datagram is
    // observed arriving.
    let t = Tree::new();
    let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    sock.set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    let port = sock.local_addr().unwrap().port().to_string();
    let o = op(&["send-udp", &port]);
    let mut b = [0u8; 4];
    let (_l, fin) = listener();
    let with_fin = t.hook(Some(HookFin {
        credential: t.p("data/agents/s1/credential.json"),
        endpoint: FinEndpoint::Tcp { port: fin },
    }));
    for hook in [t.hook(None), with_fin] {
        for env in [&[][..], &[NS_OFF][..]] {
            assert_eq!(
                launched_env(&hook, &o, env),
                Outcome::Ran(Some(libc::EACCES))
            );
        }
    }
    assert_eq!(
        launched_env(&t.agent(Harness::Codex, None), &o, &[]),
        Outcome::Ran(None)
    );
    assert_eq!(sock.recv(&mut b).unwrap(), 1);
}

#[test]
fn git_works_under_the_session_configuration() {
    let Some(_) = abi("git_works_under_the_session_configuration") else {
        return;
    };
    let t = Tree::new();
    let ws = t.p("p/workspace/s1");
    let git = |args: &[&str], sandboxed: bool| {
        let env: Vec<(String, String)> = vec![
            ("PATH".into(), "/usr/bin:/bin".into()),
            ("HOME".into(), t.ps("home")),
            ("USER".into(), "agent".into()),
            ("LOGNAME".into(), "agent".into()),
            ("SHELL".into(), "/bin/sh".into()),
            ("TMPDIR".into(), t.ps("data/agents/s1/tmp")),
            (
                "GIT_CONFIG_GLOBAL".into(),
                t.ps("data/agents/s1/git/config"),
            ),
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ("GIT_AUTHOR_NAME".into(), "Agent".into()),
            ("GIT_AUTHOR_EMAIL".into(), "agent@example.invalid".into()),
            ("GIT_COMMITTER_NAME".into(), "Agent".into()),
            ("GIT_COMMITTER_EMAIL".into(), "agent@example.invalid".into()),
        ];
        let env: Vec<(&str, &str)> = env.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let mut argv = vec!["git", "-C", ws.to_str().unwrap()];
        argv.extend(args);
        let out = if sandboxed {
            let req = serde_json::to_vec(&t.agent(Harness::Codex, None)).unwrap();
            let mut a = vec!["--policy-fd", "3", "--"];
            a.extend(&argv);
            let mut env = env.clone();
            env.push(NS_OFF);
            launch_raw(Some(&req), &a, &env)
        } else {
            Command::new(argv[0])
                .args(&argv[1..])
                .env_clear()
                .envs(env.iter().copied())
                .output()
                .unwrap()
        };
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    git(&["init", "-q"], false);
    write(&ws.join("a.txt"), "a");
    assert!(git(&["status", "--porcelain"], true).contains("a.txt"));
    git(&["add", "-A"], true);
    git(&["commit", "-q", "-m", "first"], true);
    assert_eq!(git(&["log", "--format=%s"], true).trim(), "first");
    for (k, v) in [
        ("core.fsmonitor", "false"),
        ("commit.gpgsign", "false"),
        ("credential.helper", ""),
    ] {
        assert_eq!(git(&["config", "--get", k], true).trim(), v, "{k}");
    }
}

#[test]
fn hook_reads_the_project_and_has_no_network() {
    let Some(abi) = abi("hook_reads_the_project_and_has_no_network") else {
        return;
    };
    let t = Tree::new();
    let (_l, port) = listener();
    let hook = t.hook(None);
    allowed(&hook, &["read", &t.ps("p/sources/clip.mp4")]);
    allowed(&hook, &["read", &t.ps("p/hooks/check.sh")]);
    denied(&hook, &["write", &t.ps("p/sources/clip.mp4")]);
    denied(&hook, &["create", &t.ps("p/workspace/s1/x")]);
    allowed(&hook, &["create", &t.ps("hook-tmp/x")]);
    denied(&hook, &["read", &t.ps("data/auth/local.key")]);
    denied(&hook, &["read", &t.ps("data/agents/s1/credential.json")]);
    if abi.0 >= 4 {
        denied(&hook, &["connect-tcp", &port.to_string()]);
        denied(&hook, &["bind-tcp", "0"]);
        // Declaring `fin` opens the listener's port and nothing else.
        let with_fin = t.hook(Some(HookFin {
            credential: t.p("data/agents/s1/credential.json"),
            endpoint: FinEndpoint::Tcp { port },
        }));
        allowed(&with_fin, &["connect-tcp", &port.to_string()]);
        allowed(
            &with_fin,
            &["read", &t.ps("data/agents/s1/credential.json")],
        );
        let (_l2, other) = listener();
        denied(&with_fin, &["connect-tcp", &other.to_string()]);
    }
}

#[test]
fn every_toolchain_entry_is_canonical() {
    // A link in a root is refused when the ruleset is built, so the resolved list must hold none.
    for p in fin_sandbox::data::toolchain_base_resolved(Os::Linux) {
        assert_eq!(std::fs::canonicalize(&p).unwrap(), p);
        assert!(Path::new(&p).is_absolute());
    }
}

/// A secret file the user's environment names (`secret_files`, `SOPS_AGE_KEY_FILE`; #189)
/// inside the CLI's home, a write root of the CLI process: Landlock cannot deny inside a grant,
/// so `enumerate` grants the home's other entries around it. It cannot be read, renamed,
/// renamed away with its parent, hard-linked or read through a symlink from a sibling, while
/// the rest of the home is the CLI's.
#[test]
fn a_secret_file_inside_the_cli_home_is_carved_out() {
    let Some(_) = abi("a_secret_file_inside_the_cli_home_is_carved_out") else {
        return;
    };
    let t = Tree::new();
    std::fs::create_dir_all(t.p("home/.claude/age")).unwrap();
    std::fs::write(t.p("home/.claude/age/keys.txt"), "AGE-SECRET-KEY-1").unwrap();
    let LaunchRequest::Agent(mut i) = t.agent_cli(
        Harness::ClaudeCode,
        None,
        &["home/.claude", "home/.claude.json"],
    ) else {
        unreachable!()
    };
    i.secret_files = vec![t.p("home/.claude/age/keys.txt")];
    let cli = LaunchRequest::Agent(i);
    let key = t.ps("home/.claude/age/keys.txt");
    allowed(&cli, &["read", &t.ps("home/.claude/settings.json")]);
    denied(&cli, &["read", &key]);
    denied(&cli, &["rename", &key, &t.ps("home/.claude/age/moved")]);
    denied(
        &cli,
        &[
            "rename",
            &t.ps("home/.claude/age"),
            &t.ps("home/.claude/age2"),
        ],
    );
    denied(&cli, &["link", &key, &t.ps("home/.claude/hard")]);
    // A symlink from a sibling reaches the denied file, which stays denied.
    std::os::unix::fs::symlink(t.p("home/.claude/age/keys.txt"), t.p("home/.claude/soft")).unwrap();
    denied(&cli, &["read", &t.ps("home/.claude/soft")]);
    assert_eq!(
        std::fs::read_to_string(t.p("home/.claude/age/keys.txt")).unwrap(),
        "AGE-SECRET-KEY-1"
    );
}

/// A CLI installed inside its own denied home (#874): Codex's standalone installer puts `codex`
/// at `~/.codex/packages/standalone/releases/<release>/bin/codex`. Without the CLI home (the
/// probe, detection's `--version`) that one file is granted, under Landlock alone and with the
/// namespace: it runs, while its folder, its release's other files and `auth.json` stay denied
/// (with the namespace, where the host makes one, the files are not there at all: `ENOENT`).
#[test]
fn a_cli_installed_in_its_denied_home_runs_as_one_file() {
    let Some(_) = abi("a_cli_installed_in_its_denied_home_runs_as_one_file") else {
        return;
    };
    let t = Tree::new();
    let release = "home/.codex/packages/standalone/releases/0.167.0-x86_64-unknown-linux-musl";
    std::fs::create_dir_all(t.p(&format!("{release}/bin"))).unwrap();
    write(&t.p(&format!("{release}/codex-path/rg")), "rg");
    // A credential beside the binary: the grant is the binary alone.
    write(&t.p(&format!("{release}/bin/auth.json")), "secret");
    let bin = t.p(&format!("{release}/bin/codex"));
    std::fs::copy(PROBE, &bin).unwrap();
    let real = std::fs::canonicalize(&bin).unwrap();
    let LaunchRequest::Agent(mut i) = t.agent(Harness::Codex, None) else {
        unreachable!()
    };
    i.toolchains.push(real.clone());
    i.program = Some(real.clone());
    let req = LaunchRequest::Agent(i.clone());
    let bin = s(&bin);
    // Where the launcher makes its namespace (CI's sandbox-namespaces job; lane hosts refuse
    // unprivileged user namespaces and run Landlock alone), the home is hidden.
    let hides = launcher_namespaces(&[]) == fin_sandbox::Namespaces::Available;
    for env in [&[NS_OFF][..], &[][..]] {
        let run = |v: &[&str]| launched_as(&req, &bin, &op(v), env);
        assert_eq!(
            run(&["read", &t.ps("p/workspace/s2/draft.txt")]),
            Outcome::Ran(None),
            "{env:?}"
        );
        for v in [
            vec!["read", &t.ps("home/.codex/auth.json") as &str],
            vec!["read", &t.ps(&format!("{release}/bin/auth.json"))],
            vec!["read", &t.ps(&format!("{release}/codex-path/rg"))],
            vec!["list", &t.ps(&format!("{release}/bin"))],
        ] {
            let o = op(&v);
            assert_eq!(
                probe(&["--none".into()], &o),
                Outcome::Ran(None),
                "control {v:?}"
            );
            let got = run(&v);
            // With the namespace a file outside the grant is not there (`ENOENT` after the
            // control saw it); the placeholder folder it leaves is Landlock's (`EACCES`).
            if env.is_empty() && hides && v[0] == "read" {
                assert_eq!(
                    got,
                    Outcome::Ran(Some(libc::ENOENT)),
                    "{env:?} {v:?} was not hidden"
                );
            } else {
                assert!(got.denied(&o), "{env:?} {v:?} was not denied: {got:?}");
            }
        }
    }
    // The launch must start the program the grant names: another copy is refused.
    let copy = t.p("p/workspace/s2/codex");
    std::fs::copy(PROBE, &copy).unwrap();
    let got = launched_as(&req, &s(&copy), &op(&["read", "/"]), &[NS_OFF]);
    assert!(
        matches!(&got, Outcome::Apply(e) if e.contains("not the request's program")),
        "{got:?}"
    );
    // A hard link to a secret, named as the program: Landlock would grant the inode, so the
    // file grant is refused (one link only).
    let linked = t.p(&format!("{release}/bin/codex-linked"));
    std::fs::hard_link(t.p("home/.codex/auth.json"), &linked).unwrap();
    let mut h = i;
    let linked_real = std::fs::canonicalize(&linked).unwrap();
    h.toolchains.retain(|x| x != &real);
    h.toolchains.push(linked_real.clone());
    h.program = Some(linked_real);
    for env in [&[NS_OFF][..], &[][..]] {
        let got = launched_as(
            &LaunchRequest::Agent(h.clone()),
            &s(&linked),
            &op(&["read", "/"]),
            env,
        );
        assert!(
            matches!(&got, Outcome::Apply(e) if e.contains("hard links")),
            "{env:?}: {got:?}"
        );
    }
}

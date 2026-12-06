//! A real `finisherd` for `fin`'s online tests, and a `fin` runner.
//!
//! `Server::start()` spawns `node apps/finisherd/src/main.ts --server-data <tmp>` and waits for
//! `finisherd.json`. When Node 26+, `pnpm install` or the fin-node binary is missing it returns
//! `None` (after printing why) — but never silently: each test binary also has
//! `server_tests_ran_or_explicitly_skipped`, which fails in that case (or when the test-hooks
//! binary is missing) with one message naming the build to run (`SETUP_COMMAND`), unless
//! `FIN_SKIP_SERVER_TESTS=1` says the skip is intended. With `FIN_REQUIRE_SERVER=1` (CI) every
//! server test panics instead of skipping. The server is killed when the guard drops,
//! including when a test panics.

#![allow(dead_code)]

pub mod agent_host;
pub mod analysis;
pub mod auth;
pub mod console;
pub mod fontserver;
pub mod registry;
pub mod scripted;
pub mod settings;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;
use tempfile::TempDir;

/// Where a fake server listens: `<root>/<file>` (a socket file) on Unix, a named pipe unique to
/// this process and call on Windows, whose local sockets are named pipes only (`fin` takes a
/// `\\.\pipe\` path in `FIN_SERVER` or `finisherd.json`). Tests in one binary run in parallel,
/// so a pipe name shared by two of them makes the second listener fail with access denied.
pub fn fake_endpoint(root: &Path, file: &str) -> PathBuf {
    if cfg!(windows) {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stem = file.trim_end_matches(".sock");
        PathBuf::from(format!(
            r"\\.\pipe\fin-test-{stem}-{}-{n}",
            std::process::id()
        ))
    } else {
        root.join(file)
    }
}

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// A temp dir as the file system spells it, so it compares equal to what the child sees as its
/// working directory and to what finisherd resolves: symlinks resolved (macOS `/var` is
/// `/private/var`) and, on Windows, each component's long name without the verbatim `\\?\`
/// prefix (a hosted runner's `TEMP` is the 8.3 `C:\Users\RUNNER~1\…`, #228).
pub fn real_tempdir() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let real = dunce::canonicalize(dir.path()).unwrap();
    (dir, real)
}

/// The one command that builds what the server tests need, run from the repository root: cargo
/// cannot run it from inside its own tests (each test binary would start it, while cargo holds its
/// lock on the target dir), so a missing build fails with this command instead (#507).
pub const SETUP_COMMAND: &str = "pnpm install && pnpm --filter @finisher/fin-node build && pnpm --filter @finisher/fin-node build:test";

/// Why this machine's Node cannot run finisherd, if it cannot.
fn node_problem() -> Option<String> {
    let version = match Command::new("node").arg("--version").output() {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().to_string(),
        _ => return Some("`node` is not on PATH (source .superpowers/env.sh)".into()),
    };
    let major: u32 = version
        .trim_start_matches('v')
        .split('.')
        .next()
        .and_then(|m| m.parse().ok())
        .unwrap_or(0);
    (major < 26)
        .then(|| format!("finisherd needs Node 26+, found {version} (source .superpowers/env.sh)"))
}

/// Whether `dir` holds a napi `.node` binary.
fn has_node_binary(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .any(|e| e.file_name().to_string_lossy().ends_with(".node"))
        })
        .unwrap_or(false)
}

/// What finisherd itself needs and `root` lacks: its packages and the fin-node binary.
fn missing_server_builds(root: &Path) -> Vec<String> {
    let mut missing = Vec::new();
    if !root.join("apps/finisherd/node_modules").is_dir() {
        missing.push("apps/finisherd/node_modules is missing".to_string());
    }
    if !has_node_binary(&root.join("packages/fin-node")) {
        missing.push("no fin-node binary in packages/fin-node".to_string());
    }
    missing
}

/// Every build the server tests need that `root` lacks: finisherd's, and the test-hooks fin-node
/// binary in `packages/fin-node/test/native` that the font, alias, plugin and agent tests load.
pub fn missing_builds(root: &Path) -> Vec<String> {
    let mut missing = missing_server_builds(root);
    if !has_node_binary(&root.join("packages/fin-node/test/native")) {
        missing.push("no test-hooks fin-node binary in packages/fin-node/test/native".to_string());
    }
    missing
}

/// The one setup failure for `missing`: each gap and the command that fills them all.
pub fn setup_failure(missing: &[String]) -> String {
    format!(
        "fin's server tests cannot run: {}. Build the JS side once from the repository root: `{SETUP_COMMAND}`; or set {SKIP_ENV}=1 to skip them on purpose",
        missing.join("; ")
    )
}

/// The setup failure for a Node problem and the missing builds: the build command only when a
/// build is missing (it does not fix the Node version).
pub fn server_failure(node: Option<String>, builds: &[String]) -> Option<String> {
    match (node, builds.is_empty()) {
        (None, true) => None,
        (Some(node), true) => Some(format!(
            "fin's server tests cannot run: {node}; or set {SKIP_ENV}=1 to skip them on purpose"
        )),
        (node, false) => Some(setup_failure(
            &node
                .into_iter()
                .chain(builds.iter().cloned())
                .collect::<Vec<_>>(),
        )),
    }
}

fn why_unavailable(root: &Path) -> Option<String> {
    node_problem().or_else(|| {
        let missing = missing_server_builds(root);
        (!missing.is_empty()).then(|| format!("{} (run `{SETUP_COMMAND}`)", missing.join("; ")))
    })
}

/// Set (to `1`) in CI: a missing Node or fin-node binary fails every server test.
pub const REQUIRE_ENV: &str = "FIN_REQUIRE_SERVER";
/// Set (to `1`) to skip the server tests on purpose on a machine without the JS side.
pub const SKIP_ENV: &str = "FIN_SKIP_SERVER_TESTS";

fn env_on(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v == "1")
}

/// How long a condition wait in the server tests (the server's `finisherd.json`, a journal
/// entry, a released `db.lock`) runs before the test calls it hung. Each wait ends on its
/// condition; this bound only guards against a hang, it is no latency budget. Loading finisherd
/// takes a CPU-second or two, but four starting at once took 23-36 s at load about 70 on 8 cores
/// (#1022), past the 30 s these bounds once were.
pub const HANG_GUARD: Duration = Duration::from_secs(300);

/// How long a server start takes before its log is printed: a notice, the wait goes on to
/// [`HANG_GUARD`] (#1016).
const SLOW_START: Duration = Duration::from_secs(30);

/// The body of each test binary's `server_tests_ran_or_explicitly_skipped`: passes when the
/// server tests can run (the test-hooks binary included, so none of them skips silently), or
/// when `FIN_SKIP_SERVER_TESTS=1` asks to skip them.
pub fn server_tests_ran_or_explicitly_skipped() {
    let Some(failure) = server_failure(node_problem(), &missing_builds(&repo_root())) else {
        return;
    };
    if env_on(SKIP_ENV) && !env_on(REQUIRE_ENV) {
        eprintln!("SKIPPED ({SKIP_ENV}=1) {failure}");
        return;
    }
    panic!("{failure}");
}

/// A check that needs the JS side and cannot run (`why`): skipped where
/// `FIN_SKIP_SERVER_TESTS=1` asks for it (not under `FIN_REQUIRE_SERVER=1`), failed otherwise.
pub fn skip_or_fail(why: &str) {
    if env_on(SKIP_ENV) && !env_on(REQUIRE_ENV) {
        eprintln!("SKIPPED ({SKIP_ENV}=1) {why}");
        return;
    }
    panic!("{why}; or set {SKIP_ENV}=1 to skip it on purpose");
}

/// A running finisherd with its own server-data directory.
pub struct Server {
    child: Option<Child>,
    _tmp: TempDir,
    /// The temp root (symlinks resolved); `sd` lives inside it, tests may use the rest.
    pub root: PathBuf,
    pub sd: PathBuf,
    pub socket: String,
    /// Extra environment for finisherd (kept across restarts).
    pub env: Vec<(String, OsString)>,
    /// The script node runs (default `apps/finisherd/src/main.ts`) and its extra arguments.
    pub script: PathBuf,
    pub args: Vec<OsString>,
}

impl Server {
    /// Starts a server, or prints why it cannot and returns `None`.
    pub fn start(test: &str) -> Option<Server> {
        Server::start_with(test, Vec::new(), None)
    }

    /// Starts a server with extra environment; `extra` is one more reason it may be unable to
    /// run (a missing test-hooks binary), treated like the others.
    pub fn start_with(
        test: &str,
        env: Vec<(String, OsString)>,
        extra: Option<String>,
    ) -> Option<Server> {
        let repo = repo_root();
        if let Some(reason) = why_unavailable(&repo).or(extra) {
            assert!(!env_on(REQUIRE_ENV), "{test}: {REQUIRE_ENV}=1 but {reason}");
            eprintln!("SKIPPED {test}: {reason}");
            return None;
        }
        let (tmp, root) = real_tempdir();
        let sd = root.join("server-data");
        let mut server = Server {
            child: None,
            _tmp: tmp,
            root,
            sd,
            socket: String::new(),
            env,
            script: repo.join("apps/finisherd/src/main.ts"),
            args: Vec::new(),
        };
        server.spawn();
        Some(server)
    }

    /// Like [`Server::start`], but node runs `script` (relative to the repository) with `args`
    /// after `--server-data <sd>`; `args` may name paths under `root` (`{root}` is replaced).
    pub fn start_script(test: &str, script: &str, args: &[&str]) -> Option<Server> {
        Server::start_script_with(test, script, args, Vec::new(), None)
    }

    /// [`Server::start_script`] with extra environment and one more reason it may be unable to
    /// run, as [`Server::start_with`].
    pub fn start_script_with(
        test: &str,
        script: &str,
        args: &[&str],
        env: Vec<(String, OsString)>,
        extra: Option<String>,
    ) -> Option<Server> {
        let repo = repo_root();
        if let Some(reason) = why_unavailable(&repo).or(extra) {
            assert!(!env_on(REQUIRE_ENV), "{test}: {REQUIRE_ENV}=1 but {reason}");
            eprintln!("SKIPPED {test}: {reason}");
            return None;
        }
        let (tmp, root) = real_tempdir();
        let sd = root.join("server-data");
        let args = args
            .iter()
            .map(|a| OsString::from(a.replace("{root}", &root.display().to_string())))
            .collect();
        let mut server = Server {
            child: None,
            _tmp: tmp,
            root,
            sd,
            socket: String::new(),
            env,
            script: repo.join(script),
            args,
        };
        server.spawn();
        Some(server)
    }

    /// Starts the server again on the same server data (after [`Server::stop`]).
    pub fn restart(&mut self) {
        self.stop();
        self.spawn();
    }

    fn spawn(&mut self) {
        let info = self.sd.join("finisherd.json");
        // A killed server leaves its finisherd.json behind: wait for the new one.
        let _ = std::fs::remove_file(&info);
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.root.join("finisherd.log"))
            .unwrap();
        let child = Command::new("node")
            .arg(&self.script)
            .arg("--server-data")
            .arg(&self.sd)
            .args(&self.args)
            .env_remove("FIN_SERVER")
            // Writers are strict in tests (arch D51, #323): the server checks every error it sends
            // against the error catalogue; a refused one answers `INTERNAL` naming code and path.
            .env("FIN_STRICT_ERRORS", "1")
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            // Tests never touch the OS keychain (5B Decision 4; 6F Task 25): set after the test's
            // own env, so nothing overrides it (`scripts/check-test-secrets.mjs`).
            .env("FIN_SECRETS", "file")
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .expect("spawn finisherd");
        self.child = Some(child);
        // A start the host slows down (a cold target, a loaded run) shows its log after
        // `SLOW_START`, written to the process's stderr itself (libtest captures only
        // `eprintln!`), so a run that sits here says why (#1016).
        use std::io::Write as _;
        let started = Instant::now();
        let deadline = started + HANG_GUARD;
        let mut noted = false;
        loop {
            if let Ok(text) = std::fs::read_to_string(&info)
                && let Ok(json) = serde_json::from_str::<Value>(&text)
            {
                self.socket = json["socket"].as_str().unwrap().to_string();
                return;
            }
            if let Some(status) = self.child.as_mut().unwrap().try_wait().unwrap() {
                panic!("finisherd exited with {status}: {}", self.log());
            }
            assert!(
                Instant::now() < deadline,
                "finisherd did not start within {HANG_GUARD:?}: {}",
                self.log()
            );
            if !noted && started.elapsed() > SLOW_START {
                noted = true;
                let _ = writeln!(
                    std::io::stderr(),
                    "notice: finisherd has not started after {SLOW_START:?}; still waiting. Its log so far:\n{}",
                    self.log()
                );
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    pub fn log(&self) -> String {
        std::fs::read_to_string(self.root.join("finisherd.log")).unwrap_or_default()
    }

    /// Stops the server now (the guard would otherwise do it on drop).
    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// [`Server::stop`], then waits until no process has a project database of its server data
    /// open (each `projects/<id>/db.lock` free), for a test that opens a project in-process right
    /// after. A worker the server forked just before the kill holds a copy of the server's
    /// descriptors, that lock's among them, until it execs or exits; under load that outlasts
    /// the server's exit (#257).
    pub fn stop_and_release(&mut self) {
        self.stop();
        let Ok(projects) = std::fs::read_dir(self.sd.join("projects")) else {
            return;
        };
        let deadline = Instant::now() + HANG_GUARD;
        for p in projects.flatten() {
            let lock = p.path().join("db.lock");
            let Ok(f) = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&lock)
            else {
                continue;
            };
            while let Err(std::fs::TryLockError::WouldBlock) = f.try_lock() {
                assert!(
                    Instant::now() < deadline,
                    "{} is still held {HANG_GUARD:?} after the server stopped",
                    lock.display()
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

pub struct Run {
    pub code: i32,
    pub json: Value,
    pub stdout: String,
    pub stderr: String,
}

/// A `fin` invocation with a clean environment for the variables fin reads.
pub fn fin_cmd(sd: &Path, cwd: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fin"));
    cmd.args(args)
        .current_dir(cwd)
        .env("FIN_SERVER_DATA", sd)
        // A server `fin` starts keeps its secrets in files, never the OS keychain (5B Decision 4).
        .env("FIN_SECRETS", "file")
        .env_remove("FIN_SERVER")
        .env_remove("FIN_OFFLINE_SNAPSHOT")
        .env_remove("FIN_TEST_COMMIT_GATE")
        .env_remove("FIN_DEADLINE_S")
        // What `fin` tells the server about itself follows these (plan D, Task D6).
        .env_remove("DO_NOT_TRACK")
        .env_remove("FIN_DIAGNOSTICS")
        .env_remove("FIN_SESSION")
        .env_remove("FIN_CALL")
        .env_remove("FIN_CALL_IDEM")
        .env_remove("FIN_TEST_PANIC")
        .env_remove("FIN_CREDENTIAL")
        .env_remove("FIN_PROJECT_DIR")
        .env_remove("FIN_TEST_AUTH_GATE")
        .env_remove("FIN_TEST_ALIASES")
        .env_remove("FIN_TEST_TERMINAL")
        // Every success document is checked against the command's declared output (arch D54).
        .env("FIN_TEST_CHECK_OUTPUT", "1")
        .env_remove("FIN_TEST_OUTPUT_FIXTURE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

pub fn finish(args: &[&str], out: Output) -> Run {
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(
        stdout.lines().count(),
        1,
        "exactly one JSON document for {args:?}: {stdout}"
    );
    let json = serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("{args:?}: {e}: {stdout}"));
    let code = out.status.code().unwrap();
    if code == 0 {
        assert!(
            stderr.is_empty(),
            "stderr on success for {args:?}: {stderr}"
        );
    } else {
        check_error_details(args, &json);
    }
    Run {
        code,
        json,
        stdout,
        stderr,
    }
}

/// Writers are strict (arch D51, #323): the error a failed run printed carries details its code's
/// catalogue row takes (a typed code's declared fields and no other, an untyped code's any
/// object). A code the catalogue does not list is refused (#100, #669): every code `fin` prints
/// has a row, so none falls back to `internal` (exit 6) unseen.
pub fn check_error_details(args: &[&str], doc: &Value) {
    let Some(error) = doc.get("error") else {
        return;
    };
    let Some(code) = error.get("code").and_then(Value::as_str) else {
        return;
    };
    let Some(row) = fin_errors::find(code) else {
        panic!(
            "{args:?}: error code {code} has no row in the error catalogue (crates/fin-errors/src/codes/): {doc}"
        );
    };
    let details = error.get("details").cloned().unwrap_or(Value::Null);
    if let Err(reason) = (row.check)(&details) {
        panic!(
            "{args:?}: error.details of {code} are not what its catalogue row declares: {reason}: {doc}"
        );
    }
}

pub fn fin_env(sd: &Path, cwd: &Path, args: &[&str], env: &[(&str, &OsStr)]) -> Run {
    let mut cmd = fin_cmd(sd, cwd, args);
    for (k, v) in env {
        cmd.env(k, v);
    }
    finish(args, cmd.output().unwrap())
}

pub fn fin(sd: &Path, cwd: &Path, args: &[&str]) -> Run {
    fin_env(sd, cwd, args, &[])
}

/// Asserts success and returns the document.
pub fn ok(run: Run) -> Value {
    assert_eq!(run.code, 0, "{}", run.stdout);
    run.json
}

pub fn assert_error(run: &Run, code: i32, error: &str) {
    assert_eq!(run.code, code, "{}", run.stdout);
    assert_eq!(run.json["error"]["code"], error, "{}", run.stdout);
    assert!(
        run.json["error"]["fix"]
            .as_str()
            .is_some_and(|f| !f.is_empty()),
        "no fix: {}",
        run.stdout
    );
}

/// Writes a small video-only MP4 (H.264) the server can probe: `fin clip insert` of it adds no
/// linked audio (plan 4C Decision 21), so tests about other things keep one item per insert.
pub fn media(path: &Path, seconds: u32) {
    write_media(path, seconds, false);
}

/// Writes a small MP4 with H.264 video and AAC audio: `fin clip insert` of it on a video track
/// adds a linked audio clip by default.
pub fn media_av(path: &Path, seconds: u32) {
    write_media(path, seconds, true);
}

fn write_media(path: &Path, seconds: u32, audio: bool) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    fin_probe::fixtures::write_fixture_mp4(
        path,
        fin_probe::fixtures::FixtureOpts {
            seconds,
            audio,
            ..Default::default()
        },
    );
}

/// Runs `fin` against the `FIN_OFFLINE_SNAPSHOT` hook holding `snapshot` (every write is a dry
/// run), with server data pointed at an empty folder so no real finisherd is reached.
pub fn offline(snapshot: &Value, args: &[&str]) -> Run {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("snapshot.json");
    std::fs::write(&file, snapshot.to_string()).unwrap();
    let mut cmd = fin_cmd(&dir.path().join("no-server"), dir.path(), args);
    cmd.env("FIN_OFFLINE_SNAPSHOT", &file);
    finish(args, cmd.output().unwrap())
}

/// The item lines of a `fin view` answer as `(id, start, end)`, the times as the lines print
/// them (`00:01.0`); headers, markers and transitions are skipped.
#[allow(dead_code)]
pub fn view_items(view: &Value) -> Vec<(String, String, String)> {
    view["lines"]
        .as_array()
        .unwrap_or_else(|| panic!("no lines: {view}"))
        .iter()
        .filter_map(|l| {
            let l = l.as_str()?;
            let mut cols = l.splitn(3, "  ");
            let (span, label, body) = (cols.next()?, cols.next()?, cols.next()?);
            let id = body.split(' ').next()?;
            let transition = body.contains('→');
            if l.starts_with("== ") || label == "──" || transition {
                return None;
            }
            let (start, end) = span.split_once('–').unwrap_or((span, span));
            Some((id.to_string(), start.to_string(), end.to_string()))
        })
        .collect()
}

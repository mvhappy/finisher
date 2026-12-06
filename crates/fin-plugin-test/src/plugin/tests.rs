use super::*;

fn need(req: &str) -> semver::VersionReq {
    semver::VersionReq::parse(req).unwrap()
}

/// A fake `node` at `dir/<name>` running `body` under `#!/bin/sh`, written, synced and closed
/// before its execute bits are set.
#[cfg(unix)]
fn fake_node(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::io::Write as _;
    use std::os::unix::fs::PermissionsExt as _;

    let node = dir.join(name);
    {
        let mut file = std::fs::File::create(&node).unwrap();
        write!(file, "#!/bin/sh\n{body}").unwrap();
        file.sync_all().unwrap();
    }
    std::fs::set_permissions(&node, std::fs::Permissions::from_mode(0o755)).unwrap();
    absolute(&node).unwrap()
}

/// Retries [`probe_version`] when the spawn hits `ETXTBSY` (`ExecutableFileBusy`): another test
/// thread can fork while a freshly written script is open for writing, holding its write
/// descriptor until `exec` (as `fin-agent-fakes/tests/common/mod.rs` does).
#[cfg(unix)]
fn probe_version_retry(node: &Path, wait: Duration) -> (Duration, io::Result<String>) {
    for _ in 0..100 {
        let t = std::time::Instant::now();
        match probe_version(node, wait) {
            Err(e) if e.kind() == io::ErrorKind::ExecutableFileBusy => {
                // wall-clock: wait out another test thread's fork-to-exec window (ETXTBSY).
                std::thread::sleep(Duration::from_millis(10));
            }
            r => return (t.elapsed(), r),
        }
    }
    let t = std::time::Instant::now();
    (t.elapsed(), probe_version(node, wait))
}

/// Retries [`check_node`] when the underlying spawn hits `ETXTBSY` (`Text file busy`).
#[cfg(unix)]
fn check_node_retry(node: &Path, req: &semver::VersionReq) -> Result<PathBuf, HarnessError> {
    for _ in 0..100 {
        match check_node(node, req) {
            Err(e)
                if e.code == "PLUGIN_RUNTIME_UNAVAILABLE"
                    && (e.message.contains("Text file busy")
                        || e.message.contains("os error 26")) =>
            {
                // wall-clock: wait out another test thread's fork-to-exec window (ETXTBSY).
                std::thread::sleep(Duration::from_millis(10));
            }
            r => return r,
        }
    }
    check_node(node, req)
}

/// A fake `node` that answers `--version` with `v24.30.0` only when it runs as the plugin's
/// launch runs it: in a process group of its own (a [`ProcessTree`]), not as std's `Command`
/// starts it.
#[cfg(unix)]
#[test]
fn the_version_probe_runs_as_the_plugin_launch_runs() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = fake_node(
        dir.path(),
        "node",
        "[ \"$(ps -o pgid= -p $$ | tr -d ' ')\" = \"$$\" ] && echo v24.30.0 || echo not-a-tree\n",
    );
    assert_eq!(check_node_retry(&node, &need(">=24.22")).unwrap(), node);
    let e = check_node_retry(&node, &need(">=25")).unwrap_err();
    assert!(e.message.contains("does not satisfy"), "{e:?}");
}

/// A `node` that never answers is given up on, and killed, within the bound.
#[cfg(unix)]
#[test]
fn a_silent_node_is_not_awaited_forever() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = fake_node(dir.path(), "node", "exec sleep 60\n");
    let (elapsed, res) = probe_version_retry(&node, Duration::from_millis(300));
    let e = res.unwrap_err();
    assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
    assert_eq!(e.kind(), io::ErrorKind::TimedOut, "{e:?}");
}

/// A `set -e` shim that writes a startup diagnostic to stderr before the version: the probe
/// keeps its stderr open (and reads it), so the write does not kill it.
#[cfg(unix)]
#[test]
fn a_node_writing_to_stderr_first_still_answers() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = fake_node(
        dir.path(),
        "node",
        "set -e\nsleep 0.2\necho 'shim: starting node' >&2\necho v24.30.0\n",
    );
    assert_eq!(check_node_retry(&node, &need(">=24.22")).unwrap(), node);
}

/// A padded version followed by junk past the 4096-byte cap is not a version: never cut short
/// at the cap and read as `v24.30.0`.
#[cfg(unix)]
#[test]
fn version_output_over_the_cap_is_an_error() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = fake_node(
        dir.path(),
        "node-over",
        "echo v24.30.0\ni=0\nwhile [ $i -lt 600 ]; do printf '        '; i=$((i+1)); done\n\
         echo junk\n",
    );
    let e = check_node_retry(&node, &need(">=24.22")).unwrap_err();
    assert_eq!(e.code, "PLUGIN_RUNTIME_UNAVAILABLE", "{e:?}");
    assert!(e.message.contains("more than 4096 bytes"), "{e:?}");
    // Exactly at the cap is still read.
    let at_cap = fake_node(
        dir.path(),
        "node-at-cap",
        "printf 'v24.30.0'\ni=0\nwhile [ $i -lt 511 ]; do printf '        '; i=$((i+1)); done\n",
    );
    assert_eq!(check_node_retry(&at_cap, &need(">=24.22")).unwrap(), at_cap);
}

/// A `node.cmd` with a `node.cmd.exe` beside it: the probe runs `node.cmd` itself, the file the
/// plugin later runs, never the `.exe` sibling std's `Command` would try first (here a copy of
/// `cmd.exe`, which answers no version).
#[cfg(windows)]
#[test]
fn the_version_probe_runs_the_batch_script_not_its_exe_sibling() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = dir.path().join("node.cmd");
    std::fs::write(&node, "@echo v24.30.0\r\n").unwrap();
    let root = std::env::var_os("SystemRoot").expect("SystemRoot");
    let cmd = Path::new(&root).join("System32").join("cmd.exe");
    std::fs::copy(&cmd, dir.path().join("node.cmd.exe")).unwrap();
    let node = absolute(&node).unwrap();
    assert_eq!(check_node(&node, &need(">=24.22")).unwrap(), node);
}

/// A plain `node.cmd` answers through the same launch path.
#[cfg(windows)]
#[test]
fn the_version_probe_runs_a_batch_script() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = dir.path().join("node.cmd");
    std::fs::write(&node, "@echo v24.30.0\r\n").unwrap();
    let node = absolute(&node).unwrap();
    assert_eq!(check_node(&node, &need(">=24.22")).unwrap(), node);
    assert!(check_node(&node, &need(">=25")).is_err());
}

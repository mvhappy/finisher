//! Runs one unit test alone, in a process of its own (tests only): what it measures of the
//! whole process, such as its memory, is then that test's, not the other tests' running beside
//! it in this one (#364). The media family's own sources start no process (spec §2.9), so this
//! lives outside `media`.

use std::process::Command;

/// Set in the process [`run`] starts.
const CHILD: &str = "FIN_TEST_ALONE";

/// Whether this process is one [`run`] started.
pub fn is_child() -> bool {
    std::env::var_os(CHILD).is_some()
}

/// Runs the test `name` (its path below the crate, as `cargo test` lists it) alone in a new
/// process of this test binary, and returns what it printed; panics if it failed or did not run.
pub fn run(name: &str) -> String {
    let out = Command::new(std::env::current_exe().unwrap())
        .args([name, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && log.contains("1 passed"), "{log}");
    log.into_owned()
}

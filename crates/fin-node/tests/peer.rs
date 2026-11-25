//! Who is at the other end of a local connection (`src/peer.rs`, plan 7D/7E auto modes, Task
//! AM-Q6): a Unix socket's peer pid, a process's parent and start time. The crate is a napi
//! `cdylib`, so this includes the napi-free module by path. A child process here is this test
//! binary run again with `FIN_PEER_TEST_CONNECT` set: it connects (or waits) and stays until
//! its stdin closes.

#[path = "../src/peer.rs"]
#[cfg_attr(
    not(unix),
    expect(dead_code, reason = "the unix_peer_pid tests are unix-only")
)]
mod peer;

use std::io::Read;
use std::process::{Child, Command, Stdio};

const CONNECT: &str = "FIN_PEER_TEST_CONNECT";

/// The child's half: connects to the socket named by `FIN_PEER_TEST_CONNECT` (if any), then
/// waits for its stdin to close. A plain run of the suite passes it at once.
#[test]
fn child_helper() {
    let Some(target) = std::env::var_os(CONNECT) else {
        return;
    };
    #[cfg(unix)]
    let _conn = (!target.is_empty())
        .then(|| std::os::unix::net::UnixStream::connect(&target).expect("the child connects"));
    #[cfg(not(unix))]
    let _ = target;
    let mut sink = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut sink);
}

/// This test binary again, as the child half; `connect`: a socket path, or empty to only wait.
fn child(connect: &std::ffi::OsStr) -> Child {
    Command::new(std::env::current_exe().expect("the test binary"))
        .args(["--exact", "child_helper", "--nocapture", "--test-threads=1"])
        .env(CONNECT, connect)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("the child starts")
}

fn end(mut c: Child) {
    drop(c.stdin.take());
    let _ = c.wait();
}

#[cfg(unix)]
#[test]
fn unix_peer_pid_is_the_client() {
    use std::os::fd::AsRawFd;
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("p.sock");
    let listener = std::os::unix::net::UnixListener::bind(&path).expect("bind");
    let c = child(path.as_os_str());
    let (conn, _) = listener.accept().expect("accept");
    let got = peer::unix_peer_pid(conn.as_raw_fd()).expect("the peer pid");
    assert_eq!(
        got,
        c.id(),
        "the connecting process, not this one ({})",
        std::process::id()
    );
    end(c);
}

#[cfg(unix)]
#[test]
fn unix_peer_pid_of_a_non_socket_is_an_error() {
    use std::os::fd::AsRawFd;
    let f = tempfile::tempfile().expect("a temp file");
    assert!(peer::unix_peer_pid(f.as_raw_fd()).is_err());
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[test]
fn parent_and_start_time_read() {
    let me = std::process::id();
    let mine = peer::process_info(me).expect("this process");
    #[cfg(unix)]
    assert_eq!(mine.ppid, std::os::unix::process::parent_id());
    let c = child(std::ffi::OsStr::new(""));
    let theirs = peer::process_info(c.id()).expect("the child");
    assert_eq!(theirs.ppid, me, "the child's parent is this process");
    assert!(
        theirs.start >= mine.start,
        "a child starts after its parent: {theirs:?} {mine:?}"
    );
    // Read twice, the same start (it identifies the process).
    assert_eq!(
        peer::process_info(c.id()).expect("the child").start,
        theirs.start
    );
    let pid = c.id();
    end(c);
    // Gone (reaped): nothing to read.
    assert_eq!(peer::process_info(pid), None);
}

#[test]
fn no_process_reads_as_none() {
    assert_eq!(peer::process_info(0x7fff_fff0), None);
}

#[test]
fn start_time_alone_is_the_info_start() {
    // The sweep's and the record's start (Windows: the creation time without a process
    // snapshot) is the start `process_info` reads.
    let me = std::process::id();
    let info = peer::process_info(me).expect("this process");
    assert_eq!(peer::process_start(me), Some(info.start));
    assert_eq!(peer::process_start(0x7fff_fff0), None);
}

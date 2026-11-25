//! A process's environment read structurally (`src/proc_env.rs`, issue #527): the parser on
//! synthetic `KERN_PROCARGS2` buffers everywhere, and on macOS the live read of a child with a
//! known environment and an argument equal to a marker entry. The crate is a napi `cdylib`, so
//! this includes the napi-free module by path. The child is this test binary run again with
//! `FIN_PROC_ENV_TEST_CHILD` set: it stays until its stdin closes.

#[path = "../src/proc_env.rs"]
mod proc_env;

use proc_env::{LIST_ATTEMPTS, ProcArgs, list_with_room, parse_procargs2};

/// A `KERN_PROCARGS2` buffer: `argc`, the path, `pad` NULs after its own, the arguments, the
/// environment, then `tail` (the kernel's trailing bytes).
fn buffer(path: &str, pad: usize, argv: &[&str], env: &[&str], tail: &[u8]) -> Vec<u8> {
    let mut b = i32::try_from(argv.len()).unwrap().to_ne_bytes().to_vec();
    b.extend_from_slice(path.as_bytes());
    b.push(0);
    b.extend(std::iter::repeat_n(0, pad));
    for s in argv.iter().chain(env) {
        b.extend_from_slice(s.as_bytes());
        b.push(0);
    }
    b.extend_from_slice(tail);
    b
}

fn strings(v: &[&str]) -> Vec<Vec<u8>> {
    v.iter().map(|s| s.as_bytes().to_vec()).collect()
}

const ENTRY: &str = "FIN_SANDBOX_SCOPE=0123456789abcdef0123456789abcdef";

#[test]
fn parses_argc_path_padding_argv_and_env() {
    let argv = ["/bin/sleep", ENTRY, "", "300"];
    let env = ["A=1", "B="];
    for pad in [0, 1, 7, 64] {
        for tail in [&b""[..], &[0; 9][..], b"\0\0ptr_munge=1\0"] {
            let got = parse_procargs2(&buffer("/bin/sleep", pad, &argv, &env, tail)).unwrap();
            assert_eq!(
                got,
                ProcArgs {
                    exec_path: b"/bin/sleep".to_vec(),
                    argv: strings(&argv),
                    env: strings(&env),
                },
                "pad {pad}, tail {tail:?}"
            );
            // The marker as an argument is never an entry.
            assert!(!got.env.contains(&ENTRY.as_bytes().to_vec()));
        }
    }
}

#[test]
fn the_marker_as_an_entry_is_read_as_one() {
    let got = parse_procargs2(&buffer("/bin/sh", 3, &["sh"], &["A=1", ENTRY], &[0; 4])).unwrap();
    assert_eq!(got.argv, strings(&["sh"]));
    assert_eq!(got.env, strings(&["A=1", ENTRY]));
    // No arguments at all: the environment follows the padding.
    let got = parse_procargs2(&buffer("/x", 5, &[], &[ENTRY], b"")).unwrap();
    assert_eq!((got.argv.len(), got.env), (0, strings(&[ENTRY])));
}

#[test]
fn ambiguities_only_ever_miss() {
    // A leading empty argument reads as padding: the first entry is taken for the last argument.
    let got = parse_procargs2(&buffer("/x", 2, &["", ENTRY], &["A=1", "B=2"], b"")).unwrap();
    assert_eq!(got.argv, strings(&[ENTRY, "A=1"]));
    assert_eq!(got.env, strings(&["B=2"]));
    // An entry after an empty one is not read.
    let got = parse_procargs2(&buffer("/x", 1, &["x"], &["A=1", "", ENTRY], b"")).unwrap();
    assert_eq!(got.env, strings(&["A=1"]));
    // An unterminated last entry is dropped.
    let mut b = buffer("/x", 1, &["x"], &["A=1"], b"");
    b.extend_from_slice(ENTRY.as_bytes());
    assert_eq!(parse_procargs2(&b).unwrap().env, strings(&["A=1"]));
}

#[test]
fn a_short_or_negative_buffer_is_refused() {
    assert_eq!(parse_procargs2(b""), None);
    assert_eq!(parse_procargs2(&[1, 0, 0]), None);
    // A negative argc.
    let mut b = (-1i32).to_ne_bytes().to_vec();
    b.extend_from_slice(b"/x\0a\0");
    assert_eq!(parse_procargs2(&b), None);
    // An unterminated path.
    let mut b = 0i32.to_ne_bytes().to_vec();
    b.extend_from_slice(b"/x");
    assert_eq!(parse_procargs2(&b), None);
    // Fewer arguments than argc: truncated, never an environment made of arguments.
    let mut b = buffer("/x", 1, &["a", ENTRY], &[], b"");
    b[..4].copy_from_slice(&3i32.to_ne_bytes());
    assert_eq!(parse_procargs2(&b), None);
}

/// A lister over `total` pids (1..=total, with a 0 and a negative one among them, as the kernel
/// never reports): it writes as many as fit and says how many it wrote; `sizes` records each
/// buffer it was given.
fn lister(
    total: i32,
    sizes: &mut Vec<usize>,
) -> impl FnMut(&mut [i32]) -> std::io::Result<usize> + '_ {
    move |buf: &mut [i32]| {
        sizes.push(buf.len());
        let all: Vec<i32> = (1..=total).chain([0, -5]).collect();
        let n = all.len().min(buf.len());
        buf[..n].copy_from_slice(&all[..n]);
        Ok(n)
    }
}

#[test]
fn a_pid_list_that_fills_its_buffer_is_listed_again_with_more_room() {
    // Room to spare: one listing, the positive pids only.
    let mut sizes = Vec::new();
    let got = list_with_room(16, lister(5, &mut sizes)).unwrap();
    assert_eq!((got, sizes), ((1..=5).collect::<Vec<u32>>(), vec![16]));
    // Exactly full (it may have been cut short): listed again, twice the room each time.
    let mut sizes = Vec::new();
    let got = list_with_room(4, lister(10, &mut sizes)).unwrap();
    assert_eq!(
        (got, sizes),
        ((1..=10).collect::<Vec<u32>>(), vec![4, 8, 16])
    );
    // Still full after every attempt: an error, never a short list.
    let mut sizes = Vec::new();
    assert!(list_with_room(1, lister(1000, &mut sizes)).is_err());
    assert_eq!(sizes.len(), LIST_ATTEMPTS);
    // The lister's own failure is the caller's.
    let e = list_with_room(8, |_: &mut [i32]| Err(std::io::Error::other("no"))).unwrap_err();
    assert_eq!(e.to_string(), "no");
}

#[cfg(target_os = "macos")]
mod live {
    use super::ENTRY;
    use std::io::Read;
    use std::process::{Command, Stdio};

    const CHILD: &str = "FIN_PROC_ENV_TEST_CHILD";
    /// Another marker, given only as an argument.
    const ARG_ENTRY: &str = "FIN_SANDBOX_SCOPE=fedcba9876543210fedcba9876543210";

    /// The child's half: waits for its stdin to close. A plain run of the suite passes at once.
    #[test]
    fn child_helper() {
        if std::env::var_os(CHILD).is_none() {
            return;
        }
        let mut sink = Vec::new();
        let _ = std::io::stdin().read_to_end(&mut sink);
    }

    fn child() -> std::process::Child {
        Command::new(std::env::current_exe().expect("the test binary"))
            // A positional argument is one more name filter: `child_helper` still runs alone.
            .args(["--exact", "live::child_helper", ARG_ENTRY])
            .env_clear()
            .env(CHILD, "1")
            .env("FIN_PROC_ENV_TEST_A", "1")
            .env("FIN_SANDBOX_SCOPE", &ENTRY["FIN_SANDBOX_SCOPE=".len()..])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the child starts")
    }

    #[test]
    fn reads_a_live_childs_environment_not_its_arguments() {
        let mut c = child();
        let pid = c.id();
        // The child's own image is in place once its environment carries `CHILD`.
        let mut env = None;
        for _ in 0..200 {
            env = super::proc_env::process_environment(pid).expect("readable");
            if env
                .as_ref()
                .is_some_and(|e| e.contains(&format!("{CHILD}=1").into_bytes()))
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let env = env.expect("our own child is ours");
        assert!(env.contains(&ENTRY.as_bytes().to_vec()), "the marker entry");
        assert!(env.contains(&b"FIN_PROC_ENV_TEST_A=1".to_vec()));
        assert!(
            !env.contains(&ARG_ENTRY.as_bytes().to_vec()),
            "never an argument"
        );
        assert!(
            super::proc_env::process_ids()
                .expect("listed")
                .contains(&pid)
        );
        drop(c.stdin.take());
        // A zombie (exited, not yet reaped) is not ours to read.
        for _ in 0..200 {
            if super::proc_env::process_environment(pid)
                .expect("no error")
                .is_none()
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(
            super::proc_env::process_environment(pid).expect("a zombie"),
            None
        );
        c.wait().expect("reaped");
        // Gone (`ESRCH`).
        assert_eq!(
            super::proc_env::process_environment(pid).expect("gone"),
            None
        );
    }

    #[test]
    fn another_users_or_no_process_is_not_ours() {
        // launchd (root): another user's, unless the suite runs as root.
        // SAFETY: `geteuid` has no preconditions.
        if unsafe { libc::geteuid() } != 0 {
            assert_eq!(
                super::proc_env::process_environment(1).expect("pid 1"),
                None
            );
        }
        assert_eq!(
            super::proc_env::process_environment(0).expect("pid 0"),
            None
        );
        assert_eq!(
            super::proc_env::process_environment(u32::MAX).expect("no such pid"),
            None
        );
    }
}

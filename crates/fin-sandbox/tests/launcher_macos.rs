//! The launcher on macOS hands the program its standard streams and nothing else (the request
//! descriptor and any descriptor its parent leaked are closed at `exec`): Seatbelt, like
//! Landlock, does not stop reads through a descriptor opened before it. The launcher finds them
//! by listing the open ones (`fin_sandbox::macos::fds`, #190), so a leaked descriptor far above
//! the low numbers is closed too. Confined and unconfined (the mechanism stubbed disabled).
#![cfg(target_os = "macos")]

mod macos_support;

use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::Command;

use macos_support::{agent, launch_cmd, tempdir};

const PATH: (&str, &str) = ("PATH", "/usr/bin:/bin");
/// Exits 1 when any of the leaked descriptors is open in the program.
const CHECK: &str = "for (4, 900) { exit 1 if open(my $f, '<&=', $_) } exit 0";

/// Makes `cmd`'s process inherit `file` as descriptors 4 and 900, without close-on-exec.
fn leak(cmd: &mut Command, file: &std::fs::File) {
    let raw = file.as_raw_fd();
    // SAFETY: only async-signal-safe calls in the child; `file` lives until the spawn.
    unsafe {
        cmd.pre_exec(move || {
            for to in [4, 900] {
                if libc::dup2(raw, to) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
}

#[test]
fn the_program_inherits_no_leaked_descriptor() {
    let (_d, t) = tempdir();
    // `agent` writes the key the leaked descriptors are open on.
    let req = serde_json::to_vec(&agent(&t)).unwrap();
    let key = std::fs::File::open(t.join("data/auth/local.key")).unwrap();
    // Control: without the launcher both descriptors reach the program.
    let mut plain = Command::new("perl");
    plain.args(["-e", CHECK]).env_clear().env(PATH.0, PATH.1);
    leak(&mut plain, &key);
    assert_eq!(plain.status().unwrap().code(), Some(1), "control");
    for env in [
        vec![PATH],
        vec![PATH, (fin_sandbox::status::TEST_ENV, "disabled")],
    ] {
        let (mut cmd, keep) =
            launch_cmd(&req, &["--policy-fd", "3", "--", "perl", "-e", CHECK], &env);
        leak(&mut cmd, &key);
        let out = cmd.output().unwrap();
        drop(keep);
        assert_eq!(out.status.code(), Some(0), "{env:?}: {out:?}");
    }
}

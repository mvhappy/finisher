//! [`ProcessTree`]: one child process in a kill domain of its own, for callers outside the
//! [`crate::Host`] (the plugin test harness) that must end a process and everything it started.
//! The type owns the child for its whole life and offers no raw pid, pgid or Job operations, so a
//! caller can neither signal a process that is not its own nor observe another child's exit.
//!
//! - Unix: the child leads a new process group. Its exit is observed with
//!   `waitid(P_PID, … WNOWAIT | WNOHANG)`, which leaves it a zombie, so its pid and the group id
//!   stay its own until [`ProcessTree::kill`] has signalled the group and reaped it. If another
//!   reaper takes the child (`ECHILD`), its id may already name another process: the group is
//!   never signalled again and the error is returned.
//! - Windows: the child is created suspended, placed in a new kill-on-close Job Object and only
//!   then resumed, so none of its code (and none of its descendants) runs outside the Job. A
//!   failed placement ends the child and fails the spawn.

use std::io;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus};

use crate::os::tree as os_tree;

/// A child process and its descendants, ended together (see the module docs).
pub struct ProcessTree {
    child: Child,
    os: os_tree::OsTree,
    exit: Option<ExitStatus>,
    /// The leader is reaped, by [`ProcessTree::kill`] or (Unix, `ECHILD`) by someone else: its id
    /// no longer names it, so nothing is signalled through it again.
    released: bool,
}

impl ProcessTree {
    /// Spawns `cmd` in a kill domain of its own. It sets `cmd`'s process group (Unix) or its
    /// creation flags (Windows); any the caller set are replaced.
    pub fn spawn(cmd: &mut Command) -> io::Result<ProcessTree> {
        let (child, os) = os_tree::spawn(cmd)?;
        Ok(ProcessTree {
            child,
            os,
            exit: None,
            released: false,
        })
    }

    /// The child's stdin, if piped and not taken yet.
    pub fn take_stdin(&mut self) -> Option<ChildStdin> {
        self.child.stdin.take()
    }

    /// The child's stdout, if piped and not taken yet.
    pub fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.child.stdout.take()
    }

    /// The child's stderr, if piped and not taken yet.
    pub fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.child.stderr.take()
    }

    /// The child's exit status once it has exited, without blocking and (Unix) without reaping
    /// it. An error when the child was reaped by someone else (Unix `ECHILD`): from then on the
    /// tree is never signalled.
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        if let Some(s) = self.exit {
            return Ok(Some(s));
        }
        if self.released {
            return Err(lost());
        }
        match os_tree::peek_exit(&mut self.child) {
            Ok(s) => {
                self.exit = s;
                Ok(s)
            }
            Err(e) => {
                if os_tree::is_lost(&e) {
                    self.released = true;
                }
                Err(e)
            }
        }
    }

    /// Kills the child and every descendant still in its domain, then reaps the child. Calling it
    /// again does nothing. An error when the domain could not be signalled or the child was lost
    /// to another reaper.
    pub fn kill(&mut self) -> io::Result<()> {
        if self.released {
            return if self.exit.is_some() {
                Ok(())
            } else {
                Err(lost())
            };
        }
        let killed = os_tree::kill_tree(&self.os, &self.child);
        if killed.is_err() {
            // The leader at least: its pid is still its own (not reaped).
            let _ = self.child.kill();
        }
        let waited = self.child.wait();
        self.released = true;
        match waited {
            Ok(s) => {
                self.exit.get_or_insert(s);
                killed
            }
            Err(e) => killed.and(Err(e)),
        }
    }
}

impl Drop for ProcessTree {
    fn drop(&mut self) {
        let _ = self.kill();
    }
}

fn lost() -> io::Error {
    io::Error::other("the child was reaped outside its ProcessTree")
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::{BufRead as _, BufReader};
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    use super::*;

    fn gone(pid: i32) -> bool {
        // SAFETY: signal 0 only checks that the pid exists.
        unsafe {
            libc::kill(pid, 0) == -1
                && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
        }
    }

    /// The child starts a grandchild and exits; the exit is observed without reaping, and
    /// `kill` still ends the grandchild through the group.
    #[test]
    fn kill_ends_descendants_after_the_leader_exited() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "sleep 30 & echo $!; exit 3"])
            .stdout(Stdio::piped());
        let mut tree = ProcessTree::spawn(&mut cmd).unwrap();
        let mut line = String::new();
        BufReader::new(tree.take_stdout().unwrap())
            .read_line(&mut line)
            .unwrap();
        let grandchild: i32 = line.trim().parse().unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Some(s) = tree.try_wait().unwrap() {
                break s;
            }
            assert!(Instant::now() < until, "the leader did not exit");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(status.code(), Some(3));
        // Observed, not reaped: the leader is a zombie of ours and still answers signal 0.
        assert!(!gone(tree.child.id() as i32));
        assert!(!gone(grandchild), "the grandchild should still run");
        tree.kill().unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while !gone(grandchild) {
            assert!(
                Instant::now() < until,
                "grandchild {grandchild} survived kill"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(tree.try_wait().unwrap().and_then(|s| s.code()), Some(3));
        tree.kill().unwrap();
    }

    /// A child reaped behind the tree's back (`ECHILD`) is reported, never signalled again.
    #[test]
    fn echild_is_reported_and_releases_the_tree() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "exit 0"]);
        let mut tree = ProcessTree::spawn(&mut cmd).unwrap();
        let pid = tree.child.id() as libc::pid_t;
        let mut status = 0;
        // SAFETY: our own child; `status` is a valid out-pointer.
        assert_eq!(unsafe { libc::waitpid(pid, &mut status, 0) }, pid);
        let e = tree.try_wait().unwrap_err();
        assert_eq!(e.raw_os_error(), Some(libc::ECHILD));
        assert!(tree.released);
        assert!(tree.kill().is_err(), "a lost child is not reported killed");
        assert!(tree.try_wait().is_err());
    }
}

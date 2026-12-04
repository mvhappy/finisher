//! [`ProcessTree`]: one child process in a kill domain of its own, for callers outside the
//! [`crate::Host`] (the plugin test harness) that must end a process and everything it started.
//! The type owns the child for its whole life and offers no raw pid, pgid or Job operations, so a
//! caller can neither signal a process that is not its own nor observe another child's exit.
//!
//! - Unix: the child leads a new process group. Its exit is observed with
//!   `waitid(P_PID, … WNOWAIT | WNOHANG)`, which leaves it a zombie, so its pid and the group id
//!   stay its own until [`ProcessTree::kill`] has signalled them and reaped it. The same check
//!   runs immediately before every signal (the group's and the leader's), a cached exit
//!   included. The leader is also signalled directly, since it may have left its group.
//! - Windows: the child is created suspended (`CreateProcessW`, keeping its primary thread's
//!   handle) through the spawn broker (so this process never holds an inheritable handle),
//!   placed in a new kill-on-close Job Object and only then resumed, so none of its code (and
//!   none of its descendants) runs outside the Job. A failed placement, or a primary thread
//!   whose suspend count was not 1, ends the child and fails the spawn.
//!
//! **Precondition (Unix):** a [`ProcessTree`] is the sole reaper of its child. The embedding
//! process must not call `wait()` or `waitpid(-1, …)`, install a `SIGCHLD` handler that reaps any
//! child, or set `SIGCHLD` to `SIG_IGN` or `SA_NOCLDWAIT`. A violation is detected best-effort
//! through `ECHILD`: from then on the tree is lost and nothing is signalled through its ids
//! again. The window between that check and the signal that follows it cannot be closed
//! portably.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::{ChildStderr, ChildStdin, ChildStdout, ExitStatus};

use crate::os::tree as os_tree;

/// What [`ProcessTree::spawn`] starts: `program` with `args`, in `cwd`, with exactly `env`
/// (nothing is inherited) and its stdin, stdout and stderr piped. `program` is run at the path
/// [`crate::resolve_program`] gives for it (a bare name is searched in this process's `PATH`,
/// never in the current directory); an absolute `program`, such as one `resolve_program`
/// returned, is run verbatim, with no suffix tried. A caller that validated that path runs the
/// same pathname; whether it is still the same file is not checked.
#[derive(Clone, Debug)]
pub struct TreeCommand {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
    pub cwd: PathBuf,
}

/// A child process and its descendants, ended together (see the module docs, and on Unix its
/// precondition: the tree is its child's sole reaper).
pub struct ProcessTree {
    child: os_tree::Child,
    os: os_tree::OsTree,
    exit: Option<ExitStatus>,
    /// [`ProcessTree::kill`] reaped the leader: its id no longer names it.
    reaped: bool,
    /// Unix: someone else reaped the leader (`ECHILD`); nothing is signalled through it again.
    lost: bool,
}

impl ProcessTree {
    /// The tree's live processes and their images (Windows tests).
    #[cfg(all(test, windows))]
    pub(crate) fn os_processes(&self) -> Vec<(u32, String)> {
        os_tree::job_processes(&self.os)
    }

    /// Spawns `cmd` in a kill domain of its own.
    pub fn spawn(cmd: &TreeCommand) -> io::Result<ProcessTree> {
        let resolved = TreeCommand {
            program: crate::resolve_program(&cmd.program)?,
            ..cmd.clone()
        };
        let (child, os) = os_tree::spawn(&resolved)?;
        Ok(ProcessTree::new(child, os))
    }

    fn new(child: os_tree::Child, os: os_tree::OsTree) -> ProcessTree {
        ProcessTree {
            child,
            os,
            exit: None,
            reaped: false,
            lost: false,
        }
    }

    /// The child's stdin, if not taken yet.
    pub fn take_stdin(&mut self) -> Option<ChildStdin> {
        self.child.stdin.take()
    }

    /// The child's stdout, if not taken yet.
    pub fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.child.stdout.take()
    }

    /// The child's stderr, if not taken yet.
    pub fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.child.stderr.take()
    }

    /// The child's exit status once it has exited, without blocking and (Unix) without reaping
    /// it. A status once seen is kept. Without one, an error when the child was reaped by someone
    /// else (Unix `ECHILD`): from then on the tree is never signalled.
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        if let Some(s) = self.exit {
            return Ok(Some(s));
        }
        if self.lost {
            return Err(lost());
        }
        if self.reaped {
            return Ok(self.exit);
        }
        self.check_ours()?;
        Ok(self.exit)
    }

    /// Kills the child and every descendant still in its domain, then reaps the child. Calling it
    /// again after a reap does nothing. An error when the domain could not be signalled, or
    /// whenever the child was lost to another reaper (Unix `ECHILD`), a cached exit included.
    pub fn kill(&mut self) -> io::Result<()> {
        if self.lost {
            return Err(lost());
        }
        if self.reaped {
            return Ok(());
        }
        self.check_ours()?;
        let group = os_tree::kill_tree(&self.os, &self.child);
        // The leader directly too: it may have left its group (Unix `setpgid`), and a group with
        // no member left is not an error. Not once it has exited: a zombie needs no signal.
        self.check_ours()?;
        let leader = if self.exit.is_none() {
            self.child.kill()
        } else {
            Ok(())
        };
        let waited = self.child.wait();
        self.reaped = true;
        let killed = group.and(leader);
        match waited {
            Ok(s) => {
                self.exit.get_or_insert(s);
                killed
            }
            Err(e) => killed.and(Err(e)),
        }
    }

    /// Immediately before a signal: the child is still ours and unreaped (Unix
    /// `waitid(… WNOWAIT | WNOHANG)`), caching its exit if it has one. `ECHILD` marks the tree
    /// lost.
    fn check_ours(&mut self) -> io::Result<()> {
        match os_tree::peek_exit(&mut self.child) {
            Ok(s) => {
                if self.exit.is_none() {
                    self.exit = s;
                }
                Ok(())
            }
            Err(e) => {
                if os_tree::is_lost(&e) {
                    self.lost = true;
                }
                Err(e)
            }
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
    use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use super::*;

    fn tree_of(cmd: &mut Command) -> ProcessTree {
        let (child, os) = os_tree::spawn_command(cmd).unwrap();
        ProcessTree::new(child, os)
    }

    /// The pid names a process, a zombie included (signal 0 only checks that it exists).
    fn exists(pid: i32) -> bool {
        // SAFETY: signal 0 only checks that the pid exists.
        unsafe { libc::kill(pid, 0) == 0 }
    }

    /// The pid names a live process: gone (`ESRCH`) or a zombie nobody reaped yet (a container's
    /// pid 1 may never reap) both count as ended.
    fn running(pid: i32) -> bool {
        if !exists(pid) {
            return false;
        }
        let out = Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        let stat = String::from_utf8_lossy(&out.stdout);
        let stat = stat.trim();
        !stat.is_empty() && !stat.starts_with('Z')
    }

    /// The child starts a grandchild and exits; the exit is observed without reaping, and
    /// `kill` still ends the grandchild through the group.
    #[test]
    fn kill_ends_descendants_after_the_leader_exited() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "sleep 30 & echo $!; exit 3"])
            .stdout(Stdio::piped());
        let mut tree = tree_of(&mut cmd);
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
        assert!(exists(tree.child.id() as i32));
        assert!(running(grandchild), "the grandchild should still run");
        tree.kill().unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while running(grandchild) {
            assert!(
                Instant::now() < until,
                "grandchild {grandchild} survived kill"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(tree.try_wait().unwrap().and_then(|s| s.code()), Some(3));
        tree.kill().unwrap();
    }

    /// A leader that leaves its group (here: joins the test's) and hangs still ends: the group
    /// signal misses it, so `kill` signals it directly too, within the bound.
    #[test]
    fn kill_ends_a_leader_that_left_its_group() {
        // SAFETY: getpgrp has no preconditions.
        let ours = unsafe { libc::getpgrp() };
        let mut cmd = Command::new("/bin/sleep");
        cmd.arg("30");
        // SAFETY: setpgid is async-signal-safe; std runs this after it set the child's group.
        unsafe {
            cmd.pre_exec(move || {
                if libc::setpgid(0, ours) == -1 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut tree = tree_of(&mut cmd);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let r = tree.kill().map_err(|e| e.to_string());
            let _ = tx.send((r, tree.try_wait().ok().flatten()));
        });
        let (killed, status) = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("kill did not finish within 5 s");
        killed.unwrap();
        assert_eq!(status.and_then(|s| s.signal()), Some(libc::SIGKILL));
    }

    /// A child reaped behind the tree's back (`ECHILD`) is reported, never signalled again.
    #[test]
    fn echild_is_reported_and_releases_the_tree() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "exit 0"]);
        let mut tree = tree_of(&mut cmd);
        let pid = tree.child.id() as libc::pid_t;
        let mut status = 0;
        // SAFETY: our own child; `status` is a valid out-pointer.
        assert_eq!(unsafe { libc::waitpid(pid, &mut status, 0) }, pid);
        let e = tree.try_wait().unwrap_err();
        assert_eq!(e.raw_os_error(), Some(libc::ECHILD));
        assert!(tree.lost);
        assert!(tree.kill().is_err(), "a lost child is not reported killed");
        assert!(tree.try_wait().is_err());
    }

    /// An exit cached by `try_wait` does not let `kill` (or `Drop`) skip the check: reaped
    /// behind the tree's back, `kill` fails every time and signals nothing, while `try_wait`
    /// keeps the status it saw.
    #[test]
    fn a_cached_exit_still_checks_before_signalling() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "exit 5"]);
        let mut tree = tree_of(&mut cmd);
        let until = Instant::now() + Duration::from_secs(5);
        let seen = loop {
            if let Some(s) = tree.try_wait().unwrap() {
                break s;
            }
            assert!(Instant::now() < until, "the child did not exit");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(seen.code(), Some(5));
        let pid = tree.child.id() as libc::pid_t;
        let mut status = 0;
        // SAFETY: our own (zombie) child; `status` is a valid out-pointer.
        assert_eq!(unsafe { libc::waitpid(pid, &mut status, 0) }, pid);
        let first = tree.kill().unwrap_err();
        assert_eq!(first.raw_os_error(), Some(libc::ECHILD));
        assert!(tree.lost && !tree.reaped, "nothing was waited for");
        assert!(tree.kill().is_err(), "lost stays lost");
        assert_eq!(tree.try_wait().unwrap().and_then(|s| s.code()), Some(5));
        // `Drop` runs the same `kill`: it returns at once and signals nothing.
        drop(tree);
    }
}

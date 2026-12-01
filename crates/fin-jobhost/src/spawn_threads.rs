//! The threads of a spawned process: its waiter, its stdout and stderr readers and its stdin
//! writer, and what happens when one does not start (`EAGAIN` on a host short of threads, #267).

use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use crate::commands::kill_for;
use crate::exit::{ExitReason, RawExit};
use crate::framing::Expect;
use crate::host::Inner;
use crate::os;
use crate::proc::{self, Proc};

/// What a thread takes when it starts; still here if it did not.
type Slot<T> = Arc<Mutex<Option<T>>>;

fn slot<T>(v: T) -> Slot<T> {
    Arc::new(Mutex::new(Some(v)))
}

fn take<T>(s: &Slot<T>) -> Option<T> {
    s.lock().unwrap_or_else(PoisonError::into_inner).take()
}

/// Starts the process's threads. Should one not start, the process is killed
/// (`SpawnFailed("thread")`) before that thread's pipe closes, so it ends on the kill, never
/// first on a pipe closed under it; a reader's pipe is then drained, so the waiter still sends
/// the `Exit`.
pub(crate) fn start(
    inner: &Arc<Inner>,
    p: &Arc<Proc>,
    spawned: os::Spawned,
    expect: Expect,
    drain: Duration,
    reap: Option<Receiver<()>>,
) {
    let w: Weak<Inner> = Arc::downgrade(inner);
    let os::Spawned {
        stdin,
        stdout,
        stderr,
        os: os_proc,
        ..
    } = spawned;
    // The waiter's view of each pipe's unread bytes (the exit drain).
    if let Ok(probe) = stdout.try_clone() {
        p.out.set_probe(probe);
    }
    if let Ok(probe) = stderr.try_clone() {
        p.err.set_probe(probe);
    }
    let (os_proc, stdout, stderr, stdin) = (slot(os_proc), slot(stdout), slot(stderr), slot(stdin));
    let waiter = thread(inner, "jobhost-wait", {
        let (p, w, os_proc) = (p.clone(), w.clone(), os_proc.clone());
        move || {
            if let Some(os) = take(&os_proc) {
                proc::wait_exit(p, w, os, drain, reap);
            }
        }
    });
    let out = thread(inner, "jobhost-out", {
        let (p, pipe) = (p.clone(), stdout.clone());
        move || {
            if let Some(pipe) = take(&pipe) {
                proc::read_stdout(p, w, pipe, expect);
            }
        }
    });
    let err = thread(inner, "jobhost-err", {
        let (p, pipe) = (p.clone(), stderr.clone());
        move || {
            if let Some(pipe) = take(&pipe) {
                proc::read_stderr(p, pipe);
            }
        }
    });
    let input = thread(inner, "jobhost-in", {
        let (p, pipe) = (p.clone(), stdin.clone());
        move || {
            if let Some(pipe) = take(&pipe) {
                p.writer.run(pipe);
            }
        }
    });
    if !waiter {
        no_waiter(inner, p, take(&os_proc));
    } else if !(out && err && input) {
        inner.log(&format!("{}: a thread did not start; killing it", p.id));
        kill_for(inner, p.id, ExitReason::SpawnFailed("thread".into()));
    }
    // After the kill, the pipes nobody serves close; a reader's counts as drained (the waiter
    // waiting for its EOF would never send the `Exit`).
    if !out {
        drop(take(&stdout));
        p.out.set_eof();
    }
    if !err {
        drop(take(&stderr));
        p.err.set_eof();
    }
    if !input {
        drop(take(&stdin));
    }
}

/// The waiter did not start: kill the process and do the waiter's work here, so its `Exit`
/// still goes out. A Unix leader stays a zombie until its group is released.
fn no_waiter(inner: &Arc<Inner>, p: &Arc<Proc>, os: Option<os::OsProc>) {
    inner.log(&format!("{}: no waiter thread; killing it", p.id));
    p.mark_kill(ExitReason::SpawnFailed("thread".into()));
    let raw = match os {
        Some(os) => {
            os::kill_one(&os, p.pid);
            os::wait(&os, p.pid, !p.leader).unwrap_or_default()
        }
        None => RawExit::default(),
    };
    p.state().exited = true;
    p.writer.kill();
    #[cfg(unix)]
    if p.leader
        && let Some(g) = inner.tables().groups.get_mut(&p.group)
    {
        g.reap = None;
        g.orphan_leader = Some(p.pid);
    }
    let info = inner.exit_info(p, raw);
    p.emit_exit(info);
    inner.exited(p);
}

#[cfg_attr(not(feature = "test-hooks"), allow(unused_variables))]
fn thread(inner: &Inner, name: &'static str, f: impl FnOnce() + Send + 'static) -> bool {
    #[cfg(feature = "test-hooks")]
    if inner.opts.fail_thread_for_test == Some(name) {
        return false;
    }
    std::thread::Builder::new()
        .name(name.into())
        .spawn(f)
        .is_ok()
}

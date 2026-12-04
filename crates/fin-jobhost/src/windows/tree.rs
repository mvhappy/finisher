//! [`crate::ProcessTree`] on Windows: the child is created suspended with `CreateProcessW`, which
//! hands back its primary thread's handle; it is placed in a new kill-on-close Job Object and only
//! then resumed through that handle (a previous suspend count other than 1 is an error). A failed
//! placement or resume terminates the suspended child and waits for it, so none of its code runs
//! outside the Job. Killing the tree terminates the Job.
//!
//! The program is always named by its absolute path as `lpApplicationName` (resolved by
//! [`crate::resolve_program`]), so `CreateProcessW` never searches for it (its search looks in the
//! current directory first). A batch script runs in the system's `cmd.exe` with the command line
//! std builds for one ([`crate::bat_line`]).
//!
//! The pipes are made as std's `Command` makes them ([`super::std_pipe`]): our ends asynchronous,
//! as std's `ChildStdin`/`ChildStdout`/`ChildStderr` need, the child's synchronous.
//!
//! The child gets its pipe ends through the spawn broker (Decision 10, [`super::broker`]): they
//! are copied into a suspended, never-resumed broker process, inheritable only there and only
//! for the `CreateProcessW` call, and the child is created with the broker as its parent and a
//! handle list naming the three ([`super::spawn::create_in_broker`]). No handle of this process
//! is ever inheritable, so a `std::process::Command` spawned on another thread meanwhile
//! inherits none of them. Without a broker there is no spawn: the broker's prerequisites (an
//! AppLocker policy that allows `cmd.exe`, and one slot of an outer Job's active-process limit)
//! are Decision 10's deliberate cost, with no inheritable fallback. The child is born in the broker's
//! Job and nested into its own Job before it runs; the process and thread handles are the ones
//! `CreateProcessW` returned here, whoever the parent is.
//!
//! A console child is created with `CREATE_NO_WINDOW`, so it gets a hidden console of its own,
//! and its `conhost.exe` is started from the child as the console attaches. The child's pipe
//! ends are inheritable in the child (an inherited handle keeps its inheritance), so that
//! console host can hold copies of them: while the console has a client, the child closing its
//! own stdout does not end the pipe. The harness never relies on that EOF; it watches the
//! child's exit while reading (`fin-plugin-test`'s drain).

use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::io::OwnedHandle;
use std::os::windows::process::ExitStatusExt as _;
use std::path::{Path, PathBuf};
use std::process::{ChildStderr, ChildStdin, ChildStdout, ExitStatus};
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::JobObjects::{
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, INFINITE, ResumeThread, TerminateProcess, WaitForSingleObject,
};

use super::broker::{self, Broker};
use super::env_block::{command_line, env_block, wide};
use super::spawn::{Creation, create_in_broker};
use super::std_pipe;
use super::{KILLED_EXIT_CODE, check, jobapi, raw};
use crate::bat_line::bat_command_line;
use crate::tree::TreeCommand;

/// The child's Job: closing it (the tree dropped, or the harness gone) ends every process in it.
pub(crate) struct OsTree {
    job: OwnedHandle,
}

/// A child made by [`spawn`]: its process handle (which keeps its pid its own) and its pipes.
pub(crate) struct Child {
    process: OwnedHandle,
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    pub stderr: Option<ChildStderr>,
}

impl Child {
    /// Its exit status once it has exited, waiting up to `ms`.
    fn status(&self, ms: u32) -> io::Result<Option<ExitStatus>> {
        // SAFETY: a process handle we own, with SYNCHRONIZE access.
        match unsafe { WaitForSingleObject(raw(&self.process), ms) } {
            WAIT_OBJECT_0 => {
                let mut code = 0u32;
                // SAFETY: as above, with query access; `code` is a valid out-pointer.
                check(unsafe { GetExitCodeProcess(raw(&self.process), &mut code) })?;
                Ok(Some(ExitStatus::from_raw(code)))
            }
            WAIT_TIMEOUT => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }

    pub(crate) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.status(0)
    }

    pub(crate) fn wait(&mut self) -> io::Result<ExitStatus> {
        self.status(INFINITE)?
            .ok_or_else(|| io::Error::other("an unbounded wait timed out"))
    }

    /// Terminates it; an exited process is not an error, nor is one already exiting. A process
    /// that is exiting (its own exit, or its Job's termination just before) refuses
    /// `TerminateProcess` with `ERROR_ACCESS_DENIED` before its handle is signalled, so a failure
    /// waits up to [`KILL_SETTLE_MS`] for the exit before it is reported.
    pub(crate) fn kill(&mut self) -> io::Result<()> {
        // SAFETY: a process handle we own, with PROCESS_TERMINATE access.
        if unsafe { TerminateProcess(raw(&self.process), KILLED_EXIT_CODE) } != 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if self.status(KILL_SETTLE_MS)?.is_some() {
            Ok(())
        } else {
            Err(e)
        }
    }
}

/// How long [`Child::kill`] waits for a process that refused `TerminateProcess` to finish
/// exiting.
const KILL_SETTLE_MS: u32 = 5_000;

/// A created, not yet resumed process. Dropped unresumed, it is terminated and waited for.
pub(crate) struct Suspended {
    process: Option<OwnedHandle>,
    thread: OwnedHandle,
}

impl Suspended {
    fn process(&self) -> HANDLE {
        raw(self.process.as_ref().expect("unresumed"))
    }

    /// Resumes the primary thread through the handle `CreateProcessW` gave. Its previous suspend
    /// count must be 1 (only `CREATE_SUSPENDED`'s); otherwise, or on failure, the process is
    /// terminated (dropped) and the error returned.
    fn resume(mut self) -> io::Result<OwnedHandle> {
        // SAFETY: the primary thread of our suspended process, with THREAD_SUSPEND_RESUME access.
        let previous = unsafe { ResumeThread(raw(&self.thread)) };
        if previous == u32::MAX {
            return Err(io::Error::last_os_error());
        }
        if previous != 1 {
            return Err(io::Error::other(format!(
                "the child's primary thread had suspend count {previous}, not 1"
            )));
        }
        Ok(self.process.take().expect("unresumed"))
    }
}

impl Drop for Suspended {
    fn drop(&mut self) {
        if let Some(p) = &self.process {
            // SAFETY: our own process handle, with PROCESS_TERMINATE and SYNCHRONIZE access.
            unsafe {
                TerminateProcess(raw(p), KILLED_EXIT_CODE);
                WaitForSingleObject(raw(p), 5_000);
            }
        }
    }
}

pub(crate) fn spawn(cmd: &TreeCommand) -> io::Result<(Child, OsTree)> {
    spawn_with(cmd, |job, sp| jobapi::assign(job, sp.process()))
}

/// [`spawn`] with the placement step given: `place` runs while the child is suspended, and an
/// error from it terminates the child (never resumed) and fails the spawn.
fn spawn_with(
    cmd: &TreeCommand,
    place: impl FnOnce(&OwnedHandle, &Suspended) -> io::Result<()>,
) -> io::Result<(Child, OsTree)> {
    let job = jobapi::create()?;
    jobapi::set_limits(
        &job,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
        None,
        None,
    )?;
    // std's own wiring: our ends asynchronous (std's `Child*` types need that), the child's
    // synchronous.
    let (stdin_w, stdin_r) = std_pipe::pipe(false)?;
    let (stdout_r, stdout_w) = std_pipe::pipe(true)?;
    let (stderr_r, stderr_w) = std_pipe::pipe(true)?;
    let sp = create_suspended(cmd, [raw(&stdin_r), raw(&stdout_w), raw(&stderr_w)])?;
    // Our copies of the child's ends close here, so EOF reaches both sides.
    drop((stdin_r, stdout_w, stderr_w));
    // An error drops `sp`, which terminates the suspended child.
    place(&job, &sp)?;
    let process = sp.resume()?;
    let child = Child {
        process,
        stdin: Some(ChildStdin::from(stdin_w)),
        stdout: Some(ChildStdout::from(stdout_r)),
        stderr: Some(ChildStderr::from(stderr_r)),
    };
    Ok((child, OsTree { job }))
}

fn is_batch(program: &Path) -> bool {
    program
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

fn system_dir() -> io::Result<PathBuf> {
    let mut buf = vec![0u16; 512];
    // SAFETY: `buf` holds `buf.len()` u16s.
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return Err(io::Error::last_os_error());
    }
    use std::os::windows::ffi::OsStringExt as _;
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])))
}

/// The application name (always an absolute path, never searched for) and the NUL-terminated
/// command line. A batch script runs in the system's `cmd.exe`, as std runs one.
fn program_line(cmd: &TreeCommand) -> io::Result<(Vec<u16>, Vec<u16>)> {
    let program = &cmd.program;
    if !program.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{program:?} is not resolved to an absolute path"),
        ));
    }
    if !is_batch(program) {
        let line = command_line(program, &cmd.args)?;
        return Ok((wide(program.as_os_str())?, line));
    }
    let script: Vec<u16> = program.as_os_str().encode_wide().collect();
    let args: Vec<Vec<u16>> = cmd.args.iter().map(|a| a.encode_wide().collect()).collect();
    let mut line = bat_command_line(&script, &args)?;
    line.push(0);
    let shell = system_dir()?.join("cmd.exe");
    Ok((wide(shell.as_os_str())?, line))
}

/// The broker every [`crate::ProcessTree`] spawn in this process goes through, in a
/// kill-on-close Job of its own: made at the first spawn and kept for the life of the process
/// (the Job's handle closes, and the broker dies, when the process ends).
struct Shared {
    job: OwnedHandle,
    broker: Broker,
}

fn shared() -> io::Result<&'static Shared> {
    static SLOT: Mutex<Option<&'static Shared>> = Mutex::new(None);
    let mut slot = SLOT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = *slot {
        return Ok(s);
    }
    let job = jobapi::create()?;
    jobapi::set_limits(&job, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, None, None)?;
    let log: crate::LogFn = Arc::new(|_| {});
    // A failure here is retried by the first spawn (`Broker::with`), which refuses without one.
    let broker = Broker::new(broker::system_image().into_iter().collect(), &job, log);
    let s: &'static Shared = Box::leak(Box::new(Shared { job, broker }));
    *slot = Some(s);
    Ok(s)
}

/// Creates `cmd` suspended, with `stdio` (stdin, stdout, stderr) as its only inherited handles,
/// through the shared broker (refused with `noBroker` when none can be made).
fn create_suspended(cmd: &TreeCommand, stdio: [HANDLE; 3]) -> io::Result<Suspended> {
    let (app, mut line) = program_line(cmd)?;
    let env = env_block(&cmd.env)?;
    let cwd = wide(cmd.cwd.as_os_str())?;
    let shared = shared()?;
    let created = shared.broker.with(&shared.job, |broker| {
        create_in_broker(
            Creation {
                app: &app,
                line: &mut line,
                env: &env,
                cwd: &cwd,
                flags: 0,
                attributes: &[],
                token: None,
                sa: std::ptr::null(),
                desktop: None,
            },
            stdio,
            broker,
        )
    })?;
    Ok(Suspended {
        process: Some(created.process),
        thread: created.thread,
    })
}

/// The handle keeps the child's pid its own, so observing its exit is harmless.
pub(crate) fn peek_exit(child: &mut Child) -> io::Result<Option<ExitStatus>> {
    child.try_wait()
}

/// Windows has no other reaper.
pub(crate) fn is_lost(_e: &io::Error) -> bool {
    false
}

/// The Job's live processes with their image paths (tests: what holds a pipe open).
#[cfg(test)]
pub(crate) fn job_processes(os: &OsTree) -> Vec<(u32, String)> {
    super::conhost::live_pids(&os.job)
        .into_iter()
        .map(|pid| (pid, super::conhost::image_of(pid).unwrap_or_default()))
        .collect()
}

/// Terminates every process in the Job, the child's descendants included.
pub(crate) fn kill_tree(os: &OsTree, _child: &Child) -> io::Result<()> {
    jobapi::terminate(&os.job)
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;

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
//! The child's pipe ends are inherited as inheritable duplicates named in
//! `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`, so the child inherits nothing else. They are made
//! immediately before `CreateProcessW` and closed right after it, but std's spawn lock is not
//! reachable: a `std::process::Command` spawned on another thread in that window inherits every
//! inheritable handle, and may keep a copy of the child's stdout write end open after the child
//! exits. Callers therefore watch the child's exit, not only EOF (`fin-plugin-test` does).

use std::ffi::OsStr;
use std::io;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::io::OwnedHandle;
use std::os::windows::process::ExitStatusExt as _;
use std::path::{Path, PathBuf};
use std::process::{ChildStderr, ChildStdin, ChildStdout, ExitStatus};

use windows_sys::Win32::Foundation::{
    DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::JobObjects::{
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
    EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, GetExitCodeProcess, INFINITE,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES,
    STARTUPINFOEXW, TerminateProcess, WaitForSingleObject,
};

use super::env_block::{command_line, env_block, wide};
use super::spawn::AttrList;
use super::std_pipe;
use super::{KILLED_EXIT_CODE, check, jobapi, owned, raw};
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

    /// Terminates it; an exited process is not an error.
    pub(crate) fn kill(&mut self) -> io::Result<()> {
        // SAFETY: a process handle we own, with PROCESS_TERMINATE access.
        if unsafe { TerminateProcess(raw(&self.process), KILLED_EXIT_CODE) } != 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if self.status(0)?.is_some() {
            Ok(())
        } else {
            Err(e)
        }
    }
}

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

/// An inheritable duplicate of `h`, for the child to inherit through the handle list.
fn inheritable(h: HANDLE) -> io::Result<OwnedHandle> {
    let mut out: HANDLE = std::ptr::null_mut();
    // SAFETY: duplicates a handle we own within our own process; `out` is a valid out-pointer.
    check(unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            h,
            GetCurrentProcess(),
            &mut out,
            0,
            1,
            DUPLICATE_SAME_ACCESS,
        )
    })?;
    owned(out)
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

/// Creates `cmd` suspended, with `stdio` (stdin, stdout, stderr) as its only inherited handles.
fn create_suspended(cmd: &TreeCommand, stdio: [HANDLE; 3]) -> io::Result<Suspended> {
    let (app, mut line) = program_line(cmd)?;
    let env = env_block(&cmd.env)?;
    let cwd = wide(cmd.cwd.as_os_str())?;
    let flags = CREATE_SUSPENDED
        | CREATE_NO_WINDOW
        | CREATE_UNICODE_ENVIRONMENT
        | EXTENDED_STARTUPINFO_PRESENT;
    // SAFETY: a plain C struct, filled by the call.
    let mut pi: PROCESS_INFORMATION = unsafe { zeroed() };
    // The inheritable window: from the first duplicate to the drop right after the call.
    let dups = [
        inheritable(stdio[0])?,
        inheritable(stdio[1])?,
        inheritable(stdio[2])?,
    ];
    let handles: [HANDLE; 3] = [raw(&dups[0]), raw(&dups[1]), raw(&dups[2])];
    let mut list = AttrList::new(1)?;
    list.set(
        PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
        handles.as_ptr().cast(),
        size_of::<[HANDLE; 3]>(),
    )?;
    // SAFETY: a plain C struct; zeros are its defaults.
    let mut si: STARTUPINFOEXW = unsafe { zeroed() };
    si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = handles[0];
    si.StartupInfo.hStdOutput = handles[1];
    si.StartupInfo.hStdError = handles[2];
    si.lpAttributeList = list.ptr();
    // SAFETY: every pointer is valid and NUL-terminated where it must be, `line` is writable,
    // and the attribute list and the handles it names outlive the call.
    let ok = unsafe {
        CreateProcessW(
            app.as_ptr(),
            line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            flags,
            env.as_ptr().cast(),
            cwd.as_ptr(),
            &si.StartupInfo,
            &mut pi,
        )
    };
    // The call's own error, read before anything else can overwrite it.
    let failed = (ok == 0).then(io::Error::last_os_error);
    drop(dups);
    drop(list);
    if let Some(e) = failed {
        return Err(e);
    }
    Ok(Suspended {
        process: Some(owned(pi.hProcess)?),
        thread: owned(pi.hThread)?,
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

/// Terminates every process in the Job, the child's descendants included.
pub(crate) fn kill_tree(os: &OsTree, _child: &Child) -> io::Result<()> {
    jobapi::terminate(&os.job)
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;

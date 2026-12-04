//! [`crate::ProcessTree`] on Windows: the child is created suspended, placed in a new
//! kill-on-close Job Object and only then resumed; killing it terminates the Job.

use std::io;
use std::mem::{size_of, zeroed};
use std::os::windows::io::OwnedHandle;
use std::os::windows::process::CommandExt as _;
use std::process::{Child, Command, ExitStatus};

use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
};

use super::{jobapi, owned, raw};

/// The child's Job: closing it (the tree dropped, or the harness gone) ends every process in it.
pub(crate) struct OsTree {
    job: OwnedHandle,
}

pub(crate) fn spawn(cmd: &mut Command) -> io::Result<(Child, OsTree)> {
    let job = jobapi::create()?;
    jobapi::set_limits(
        &job,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
        None,
        None,
    )?;
    cmd.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
    let mut child = cmd.spawn()?;
    let placed = jobapi::assign(&job, raw(&child)).and_then(|()| resume(child.id()));
    if let Err(e) = placed {
        // It never ran (or, resumed, it is in the Job): end it before failing.
        let _ = jobapi::terminate(&job);
        let _ = child.kill();
        let _ = child.wait();
        return Err(e);
    }
    Ok((child, OsTree { job }))
}

/// Resumes the primary thread of our suspended child: the only thread a process created
/// suspended has (std does not expose its handle).
fn resume(pid: u32) -> io::Result<()> {
    // SAFETY: a snapshot of the system's threads; the handle is ours to close.
    let snap = owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) })?;
    // SAFETY: a plain C struct; zeros with its size set are what Thread32First takes.
    let mut entry: THREADENTRY32 = unsafe { zeroed() };
    entry.dwSize = size_of::<THREADENTRY32>() as u32;
    // SAFETY: our snapshot and an entry with its size set.
    let mut more = unsafe { Thread32First(raw(&snap), &mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == pid {
            // SAFETY: a thread id of our unreaped (so not reused) suspended child.
            let thread =
                owned(unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) })?;
            // SAFETY: a thread handle we own, with THREAD_SUSPEND_RESUME access.
            if unsafe { ResumeThread(raw(&thread)) } == u32::MAX {
                return Err(io::Error::last_os_error());
            }
            return Ok(());
        }
        // SAFETY: as for Thread32First.
        more = unsafe { Thread32Next(raw(&snap), &mut entry) } != 0;
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "the suspended child has no thread to resume",
    ))
}

/// The handle keeps the child's pid its own, so reaping here is harmless.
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

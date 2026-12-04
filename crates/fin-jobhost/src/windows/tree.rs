//! [`crate::ProcessTree`] on Windows: the child is created suspended with `CreateProcessW`, which
//! hands back its primary thread's handle; it is placed in a new kill-on-close Job Object and only
//! then resumed through that handle (a previous suspend count other than 1 is an error). A failed
//! placement or resume terminates the suspended child and waits for it, so none of its code runs
//! outside the Job. Killing the tree terminates the Job.
//!
//! The child's pipe ends are inherited as inheritable duplicates named in
//! `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`, so the child inherits nothing else; they are closed right
//! after the call. A `std::process::Command` spawned concurrently on another thread inherits every
//! inheritable handle, so it may get copies of them made in that window.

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
use super::{KILLED_EXIT_CODE, check, jobapi, owned, raw};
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
    let (stdin_r, stdin_w) = io::pipe()?;
    let (stdout_r, stdout_w) = io::pipe()?;
    let (stderr_r, stderr_w) = io::pipe()?;
    let sp = create_suspended(cmd, [raw(&stdin_r), raw(&stdout_w), raw(&stderr_w)])?;
    // Our copies of the child's ends close here, so EOF reaches both sides.
    drop((stdin_r, stdout_w, stderr_w));
    // An error drops `sp`, which terminates the suspended child.
    place(&job, &sp)?;
    let process = sp.resume()?;
    let child = Child {
        process,
        stdin: Some(ChildStdin::from(OwnedHandle::from(stdin_w))),
        stdout: Some(ChildStdout::from(OwnedHandle::from(stdout_r))),
        stderr: Some(ChildStderr::from(OwnedHandle::from(stderr_r))),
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

/// The application name (`None`: searched for) and the NUL-terminated command line. A batch file
/// runs in the system's `cmd.exe` (`/d /e:ON /v:OFF /s /c "…"`); its path and arguments may not
/// hold characters `cmd.exe` would interpret.
fn program_line(cmd: &TreeCommand) -> io::Result<(Option<Vec<u16>>, Vec<u16>)> {
    let mut line = command_line(&cmd.program, &cmd.args)?;
    if !is_batch(&cmd.program) {
        let app = if cmd.program.is_absolute() {
            Some(wide(cmd.program.as_os_str())?)
        } else {
            None
        };
        return Ok((app, line));
    }
    let special = |c: u16| c < 0x20 || "\"%!^&|<>()".encode_utf16().any(|m| m == c);
    let words = std::iter::once(cmd.program.as_os_str()).chain(cmd.args.iter().map(|a| &**a));
    for w in words {
        if w.encode_wide().any(special) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{w:?} holds a character cmd.exe would interpret"),
            ));
        }
    }
    let shell = system_dir()?.join("cmd.exe");
    line.pop(); // its NUL
    let mut full = command_line(&shell, &[])?;
    full.pop();
    full.extend(" /d /e:ON /v:OFF /s /c \"".encode_utf16());
    full.extend_from_slice(&line);
    full.extend("\"".encode_utf16());
    full.push(0);
    Ok((Some(wide(shell.as_os_str())?), full))
}

/// Creates `cmd` suspended, with `stdio` (stdin, stdout, stderr) as its only inherited handles.
fn create_suspended(cmd: &TreeCommand, stdio: [HANDLE; 3]) -> io::Result<Suspended> {
    let (app, mut line) = program_line(cmd)?;
    let env = env_block(&cmd.env)?;
    let cwd = wide(cmd.cwd.as_os_str())?;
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
    let flags = CREATE_SUSPENDED
        | CREATE_NO_WINDOW
        | CREATE_UNICODE_ENVIRONMENT
        | EXTENDED_STARTUPINFO_PRESENT;
    // SAFETY: a plain C struct, filled by the call.
    let mut pi: PROCESS_INFORMATION = unsafe { zeroed() };
    // SAFETY: every pointer is valid and NUL-terminated where it must be, `line` is writable,
    // and the attribute list and the handles it names outlive the call.
    let ok = unsafe {
        CreateProcessW(
            app.as_ref().map_or(std::ptr::null(), |a| a.as_ptr()),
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
    drop(list);
    drop(dups);
    check(ok)?;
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
mod tests {
    use std::ffi::OsString;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    use windows_sys::Win32::System::Threading::SuspendThread;

    use super::*;

    /// A fresh path in the temp dir, not created.
    fn marker() -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("fin-tree-{}-{n}.marker", std::process::id()))
    }

    /// `cmd.exe` whose first act is creating `marker`.
    fn writes(marker: &Path) -> TreeCommand {
        let env = std::env::var_os("SystemRoot")
            .map(|root| (OsString::from("SystemRoot"), root))
            .into_iter()
            .collect();
        let mut args: Vec<OsString> = ["/d", "/c", "copy", "nul"].map(OsString::from).into();
        args.push(marker.as_os_str().to_owned());
        TreeCommand {
            program: system_dir().unwrap().join("cmd.exe"),
            args,
            env,
            cwd: std::env::temp_dir(),
        }
    }

    /// A duplicate of the suspended child's process handle, to observe it after the spawn.
    fn keep(sp: &Suspended) -> OwnedHandle {
        let mut out: HANDLE = std::ptr::null_mut();
        // SAFETY: duplicates our child's handle within our own process.
        check(unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                sp.process(),
                GetCurrentProcess(),
                &mut out,
                0,
                0,
                DUPLICATE_SAME_ACCESS,
            )
        })
        .unwrap();
        owned(out).unwrap()
    }

    /// The process ended within 5 s, terminated by us.
    fn assert_terminated(h: &OwnedHandle) {
        // SAFETY: a process handle we own.
        let waited = unsafe { WaitForSingleObject(raw(h), 5_000) };
        assert_eq!(waited, WAIT_OBJECT_0, "the child still runs");
        let mut code = 0u32;
        // SAFETY: as above; `code` is a valid out-pointer.
        check(unsafe { GetExitCodeProcess(raw(h), &mut code) }).unwrap();
        assert_eq!(code, KILLED_EXIT_CODE);
    }

    /// The child's first act (creating the marker) has not happened while it waits to be placed;
    /// it happens once it is in the Job and resumed.
    #[test]
    fn nothing_runs_before_the_child_is_in_its_job() {
        let m = marker();
        let (mut child, os) = spawn_with(&writes(&m), |job, sp| {
            std::thread::sleep(Duration::from_millis(500));
            assert!(!m.exists(), "the suspended child ran");
            jobapi::assign(job, sp.process())
        })
        .unwrap();
        assert!(jobapi::in_job(raw(&child.process), &os.job));
        assert_eq!(child.wait().unwrap().code(), Some(0));
        assert!(m.exists(), "the resumed child did not run");
        let _ = std::fs::remove_file(&m);
    }

    /// A failed placement terminates the child and waits for it; it is never resumed.
    #[test]
    fn a_failed_placement_ends_the_child_unresumed() {
        let m = marker();
        let mut kept = None;
        let r = spawn_with(&writes(&m), |_job, sp| {
            kept = Some(keep(sp));
            Err(io::Error::other("placement refused"))
        });
        assert_eq!(r.err().unwrap().to_string(), "placement refused");
        assert_terminated(kept.as_ref().unwrap());
        assert!(!m.exists(), "the child ran");
    }

    /// A primary thread suspended more than once is not resumed into running code: the spawn
    /// fails and the child is terminated.
    #[test]
    fn a_suspend_count_other_than_one_is_an_error() {
        let m = marker();
        let mut kept = None;
        let r = spawn_with(&writes(&m), |job, sp| {
            kept = Some(keep(sp));
            // SAFETY: our suspended child's primary thread.
            assert_eq!(unsafe { SuspendThread(raw(&sp.thread)) }, 1);
            jobapi::assign(job, sp.process())
        });
        let e = r.err().expect("a doubly suspended child is refused");
        assert!(e.to_string().contains("suspend count 2"), "{e}");
        assert_terminated(kept.as_ref().unwrap());
        assert!(!m.exists(), "the child ran");
    }
}

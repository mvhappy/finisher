//! Windows spawning (Decisions 10, 14, 21). Each process is made with `CreateProcessW` (or
//! `CreateProcessAsUserW` with a spawner's token) and
//! `CREATE_SUSPENDED | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT |
//! EXTENDED_STARTUPINFO_PRESENT` plus its QoS priority class, an explicit environment block,
//! the host's broker as its parent (`PROC_THREAD_ATTRIBUTE_PARENT_PROCESS`, `broker.rs`) and its
//! three pipe ends, copied into the broker for the call only and named as its standard handles;
//! no handle is inherited. Without a broker there is no spawn (`noBroker`); an outer Job's
//! active-process limit refuses it as `processLimit`. The suspended process is then placed in
//! its Jobs (host → group →
//! leaf) and only then resumed: none of its code runs outside them. A failure at any step
//! after the creation terminates the suspended process before the error is returned.

use std::ffi::c_void;
use std::io::{self, PipeReader, PipeWriter};
use std::mem::{size_of, zeroed};
use std::os::windows::io::{AsRawHandle, OwnedHandle};

use windows_sys::Win32::Foundation::{ERROR_NOT_ENOUGH_QUOTA, HANDLE};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
    CreateProcessAsUserW, CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    NORMAL_PRIORITY_CLASS, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS,
    PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES,
    STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};

use super::broker::InBroker;
use super::env_block::{command_line, env_block, wide};
use super::{KILLED_EXIT_CODE, OsProc, SpawnCtx, Spawned, check, owned, raw};
use crate::domain::Placement;
use crate::spawner::{PlatformCommand, Qos, WinAttribute};

/// The child's ends of its three pipes.
pub(crate) struct ChildStdio<'a> {
    pub stdin: &'a PipeReader,
    pub stdout: &'a PipeWriter,
    pub stderr: &'a PipeWriter,
}

/// A created, not yet resumed process. Dropped unresumed, it is terminated.
pub(crate) struct SuspendedProcess {
    process: Option<OwnedHandle>,
    thread: OwnedHandle,
    pub pid: u32,
}

impl SuspendedProcess {
    fn placement(&self) -> Placement {
        Placement {
            process: self.process.as_ref().expect("unresumed").as_raw_handle(),
            thread: self.thread.as_raw_handle(),
            pid: self.pid,
        }
    }

    /// Lets it run; its process handle is the waiter's.
    pub fn resume(mut self) -> io::Result<OwnedHandle> {
        // SAFETY: the primary thread of our suspended process.
        if unsafe { ResumeThread(raw(&self.thread)) } == u32::MAX {
            return Err(io::Error::last_os_error());
        }
        Ok(self.process.take().expect("unresumed"))
    }
}

impl Drop for SuspendedProcess {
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

fn priority(qos: Qos) -> PROCESS_CREATION_FLAGS {
    match qos {
        Qos::Normal => NORMAL_PRIORITY_CLASS,
        Qos::Utility | Qos::Background => BELOW_NORMAL_PRIORITY_CLASS,
    }
}

/// A `PROC_THREAD_ATTRIBUTE_LIST`. The values it points to must outlive its use.
struct AttrList {
    buf: Vec<usize>,
}

impl AttrList {
    fn new(count: u32) -> io::Result<AttrList> {
        let mut size = 0usize;
        // SAFETY: a size query (it fails with ERROR_INSUFFICIENT_BUFFER and sets `size`).
        unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), count, 0, &mut size) };
        if size == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut buf = vec![0usize; size.div_ceil(size_of::<usize>())];
        // SAFETY: `buf` is at least `size` bytes, pointer-aligned.
        check(unsafe {
            InitializeProcThreadAttributeList(buf.as_mut_ptr().cast(), count, 0, &mut size)
        })?;
        Ok(AttrList { buf })
    }

    fn ptr(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.buf.as_mut_ptr().cast()
    }

    /// Adds one attribute; `value` must stay valid until the list is used.
    fn set(&mut self, attribute: usize, value: *const c_void, len: usize) -> io::Result<()> {
        let list = self.ptr();
        // SAFETY: an initialised list with room for this attribute; `value` is `len` bytes.
        check(unsafe {
            UpdateProcThreadAttribute(
                list,
                0,
                attribute,
                value,
                len,
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        })
    }
}

impl Drop for AttrList {
    fn drop(&mut self) {
        // SAFETY: an initialised list, deleted once.
        unsafe { DeleteProcThreadAttributeList(self.ptr()) };
    }
}

/// The reason a spawn an outer Job's active-process limit refused is reported with.
pub(crate) const PROCESS_LIMIT: &str = "processLimit";

/// One suspended creation's inputs besides the broker and the child's three pipe ends. The
/// strings are NUL-terminated (`line` writable, as `CreateProcessW` requires); `flags` gets
/// `CREATE_SUSPENDED | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT |
/// EXTENDED_STARTUPINFO_PRESENT` added.
pub(crate) struct Creation<'a> {
    pub app: &'a [u16],
    pub line: &'a mut [u16],
    pub env: &'a [u16],
    pub cwd: &'a [u16],
    pub flags: PROCESS_CREATION_FLAGS,
    /// A spawner's own attributes (never the handle list or the parent).
    pub attributes: &'a [WinAttribute],
    /// `CreateProcessAsUserW` with this token; `None`: `CreateProcessW`.
    pub token: Option<HANDLE>,
    /// The process's and its thread's security attributes (null: the token's default).
    pub sa: *const SECURITY_ATTRIBUTES,
    /// `STARTUPINFO.lpDesktop`, NUL-terminated.
    pub desktop: Option<&'a [u16]>,
}

/// A process [`create_in_broker`] made, still suspended: the handles `CreateProcessW` gave the
/// caller (full access, whoever its parent is) and its pid.
pub(crate) struct Created {
    pub process: OwnedHandle,
    pub thread: OwnedHandle,
    pub pid: u32,
}

/// Creates a process suspended with `stdio` (stdin, stdout, stderr) as its standard handles:
/// they are copied into `broker` (not inheritable) for the call only, `broker` is its parent
/// (`PROC_THREAD_ATTRIBUTE_PARENT_PROCESS`), and the copies are named in `STARTUPINFO`, from
/// which Windows duplicates them out of the parent's table into the child's. Nothing is
/// inherited (`bInheritHandles` is false, no handle list): an inherited copy would be a second
/// one the child never uses, holding each pipe open until it exits. No handle anywhere is ever
/// inheritable.
pub(crate) fn create_in_broker(
    c: Creation<'_>,
    stdio: [HANDLE; 3],
    broker: HANDLE,
) -> io::Result<Created> {
    let handle_list = PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize;
    let parent_attr = PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize;
    if c.attributes
        .iter()
        .any(|a| a.attribute == handle_list || a.attribute == parent_attr)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a spawner may not set PROC_THREAD_ATTRIBUTE_HANDLE_LIST or _PARENT_PROCESS",
        ));
    }
    // Dropped after the call: the broker's copies close.
    let in_broker = InBroker::new(broker, &stdio)?;
    let handles: [HANDLE; 3] = [
        in_broker.handles[0],
        in_broker.handles[1],
        in_broker.handles[2],
    ];
    let mut list = AttrList::new(1 + c.attributes.len() as u32)?;
    list.set(parent_attr, (&raw const broker).cast(), size_of::<HANDLE>())?;
    for a in c.attributes {
        if a.size > a.value.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a process attribute's size is larger than its value",
            ));
        }
        list.set(a.attribute, a.value.as_ptr().cast(), a.size)?;
    }
    // SAFETY: a plain C struct; zeros are its defaults.
    let mut si: STARTUPINFOEXW = unsafe { zeroed() };
    si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = handles[0];
    si.StartupInfo.hStdOutput = handles[1];
    si.StartupInfo.hStdError = handles[2];
    if let Some(d) = c.desktop {
        si.StartupInfo.lpDesktop = d.as_ptr().cast_mut();
    }
    si.lpAttributeList = list.ptr();
    let flags = c.flags
        | CREATE_SUSPENDED
        | CREATE_NO_WINDOW
        | CREATE_UNICODE_ENVIRONMENT
        | EXTENDED_STARTUPINFO_PRESENT;
    // SAFETY: a plain C struct, filled by the call.
    let mut pi: PROCESS_INFORMATION = unsafe { zeroed() };
    let ok = {
        // SAFETY: every pointer is valid and NUL-terminated where it must be, `line` is
        // writable, the attribute list and the broker's copies outlive the call. Nothing is
        // inherited: the standard handles are duplicated from the broker.
        unsafe {
            match c.token {
                Some(token) => CreateProcessAsUserW(
                    token,
                    c.app.as_ptr(),
                    c.line.as_mut_ptr(),
                    c.sa,
                    c.sa,
                    0,
                    flags,
                    c.env.as_ptr().cast(),
                    c.cwd.as_ptr(),
                    &si.StartupInfo,
                    &mut pi,
                ),
                None => CreateProcessW(
                    c.app.as_ptr(),
                    c.line.as_mut_ptr(),
                    c.sa,
                    c.sa,
                    0,
                    flags,
                    c.env.as_ptr().cast(),
                    c.cwd.as_ptr(),
                    &si.StartupInfo,
                    &mut pi,
                ),
            }
        }
    };
    // The call's own error, read before anything else can overwrite it.
    let failed = check(ok).err();
    drop(in_broker);
    drop(list);
    if let Some(e) = failed {
        if e.raw_os_error() == Some(ERROR_NOT_ENOUGH_QUOTA as i32) {
            return Err(crate::Refusal::io(PROCESS_LIMIT, e.to_string()));
        }
        return Err(e);
    }
    Ok(Created {
        process: owned(pi.hProcess)?,
        thread: owned(pi.hThread)?,
        pid: pi.dwProcessId,
    })
}

/// Creates `cmd` suspended with `stdio` as its standard handles, through `broker`
/// ([`create_in_broker`]).
pub(crate) fn spawn_suspended(
    cmd: &PlatformCommand,
    stdio: ChildStdio<'_>,
    flags: PROCESS_CREATION_FLAGS,
    broker: HANDLE,
) -> io::Result<SuspendedProcess> {
    let app = wide(cmd.program.as_os_str())?;
    let mut line = command_line(&cmd.program, &cmd.args)?;
    let env = env_block(&cmd.env)?;
    let cwd = wide(cmd.cwd.as_os_str())?;
    let desktop = cmd.desktop.as_deref().map(wide).transpose()?;
    let dacl = cmd
        .dacl
        .as_deref()
        .map(super::process_dacl::Descriptor::parse)
        .transpose()?;
    let sa = dacl.as_ref().map(|d| d.attributes());
    let sa_ptr = sa.as_ref().map_or(std::ptr::null(), |a| a as *const _);
    let created = create_in_broker(
        Creation {
            app: &app,
            line: &mut line,
            env: &env,
            cwd: &cwd,
            flags,
            attributes: &cmd.attributes,
            token: cmd.token.as_ref().map(raw),
            sa: sa_ptr,
            desktop: desktop.as_deref(),
        },
        [raw(stdio.stdin), raw(stdio.stdout), raw(stdio.stderr)],
        broker,
    )?;
    let sp = SuspendedProcess {
        process: Some(created.process),
        thread: created.thread,
        pid: created.pid,
    };
    // Before it runs (dropped on failure: terminated).
    if let Some(d) = &dacl {
        d.set_default_dacl(sp.process.as_ref().expect("unresumed"))?;
    }
    Ok(sp)
}

pub(super) fn spawn(cmd: PlatformCommand, ctx: &SpawnCtx<'_>) -> io::Result<Spawned> {
    let (stdin_r, stdin_w) = io::pipe()?;
    let (stdout_r, stdout_w) = io::pipe()?;
    let (stderr_r, stderr_w) = io::pipe()?;
    let stdio = ChildStdio {
        stdin: &stdin_r,
        stdout: &stdout_w,
        stderr: &stderr_w,
    };
    let host = &super::job::group_job(ctx.group).host;
    let sp = host.broker.with(&host.job, |broker| {
        spawn_suspended(&cmd, stdio, priority(ctx.qos), broker)
    })?;
    // Our copies of the child's ends close here, so EOF reaches both sides.
    drop((stdin_r, stdout_w, stderr_w));
    let mut place = sp.placement();
    // An error drops `sp`, which terminates the suspended process.
    ctx.domain.place(ctx.group, ctx.leaf, &mut place)?;
    ctx.domain.placed(ctx.group, ctx.leaf, sp.pid)?;
    #[cfg(feature = "test-hooks")]
    if let Some(d) = ctx.resume_delay {
        std::thread::sleep(d);
    }
    let pid = sp.pid;
    let process = sp.resume()?;
    Ok(Spawned {
        pid,
        stdin: stdin_w,
        stdout: stdout_r,
        stderr: stderr_r,
        os: OsProc { process },
    })
}

//! The server's and `fin`'s own process objects on Windows (owner decision 2026-11-28, #189
//! option B): closed to the user SID, so the agent CLI tree, which runs as the same user with
//! the logon SID deny-only ([`super::restricted`]), cannot open them to read their memory,
//! duplicate their handles, inject a thread or take their token, while the user's own
//! processes in the same logon session (the logon SID) still can.
//!
//! [`current_process`] sets, in this order: the token's default DACL (so every thread and object
//! made from now on gets it), the token's own DACL (no duplicating it to impersonate), the
//! process's DACL, and the DACL of every thread already running. Each grants the logon SID and
//! `SYSTEM` full access and the user SID only `SYNCHRONIZE` and limited query (is it alive, its
//! image name); `OWNER RIGHTS` gets the same, which replaces the owner's implicit `WRITE_DAC`.
//! Child processes are unaffected where their creator names a DACL (the job host's workers,
//! the restricted launcher's program); others inherit the default and so belong to this logon
//! session alone.

use std::io;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{ERROR_INVALID_PARAMETER, HANDLE};
use windows_sys::Win32::Security::Authorization::{SE_KERNEL_OBJECT, SetSecurityInfo};
use windows_sys::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, PROTECTED_DACL_SECURITY_INFORMATION,
    TOKEN_ADJUST_DEFAULT, TOKEN_QUERY,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcessToken, OpenThread,
};

use super::sid::{current_user, logon_sid};
use super::{owned, raw};
use fin_jobhost::process_dacl::Descriptor;

/// `READ_CONTROL | WRITE_DAC`.
const DACL_ACCESS: u32 = 0x0002_0000 | 0x0004_0000;
/// What the user SID keeps on a hardened process: `SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION`.
pub const USER_PROCESS: u32 = 0x0010_0000 | 0x1000;
/// …and on its threads: `SYNCHRONIZE | THREAD_QUERY_LIMITED_INFORMATION`. (The token's default
/// DACL is the process's descriptor, so a thread made later gives the user `0x101000`, which on
/// a thread is `SYNCHRONIZE | THREAD_RESUME`: harmless on a running thread.)
pub const USER_THREAD: u32 = 0x0010_0000 | 0x0800;

/// The SDDL of a hardened object: `full` for the logon SID and `SYSTEM`, `user` for the user
/// SID and `OWNER RIGHTS`.
pub fn sddl(logon: &str, user_sid: &str, full: &str, user: u32) -> String {
    format!(
        "D:P(A;;{full};;;{logon})(A;;{full};;;SY)(A;;{user:#x};;;{user_sid})(A;;{user:#x};;;OW)"
    )
}

fn set_dacl(handle: HANDLE, d: &Descriptor) -> io::Result<()> {
    let dacl = dacl_of(d)?;
    // SAFETY: a handle opened with WRITE_DAC and a DACL that lives in `d`.
    let e = unsafe {
        SetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            dacl,
            null_mut(),
        )
    };
    if e != 0 {
        return Err(io::Error::from_raw_os_error(e as i32));
    }
    Ok(())
}

fn dacl_of(d: &Descriptor) -> io::Result<*mut ACL> {
    let (mut present, mut defaulted) = (0, 0);
    let mut dacl: *mut ACL = null_mut();
    // SAFETY: a descriptor parsed from SDDL and valid out-pointers.
    if unsafe { GetSecurityDescriptorDacl(d.as_ptr(), &mut present, &mut dacl, &mut defaulted) }
        == 0
        || present == 0
    {
        return Err(io::Error::from_raw_os_error(ERROR_INVALID_PARAMETER as i32));
    }
    Ok(dacl)
}

/// Hardens this process (module docs). Idempotent; call it before any secret is read.
pub fn current_process() -> io::Result<()> {
    let logon = logon_sid()?.string();
    let user = current_user()?.string();
    let process = Descriptor::parse(&sddl(&logon, &user, "GA", USER_PROCESS))?;
    let thread = Descriptor::parse(&sddl(&logon, &user, "GA", USER_THREAD))?;
    // New threads, processes and objects first, so none is made with the old default between
    // the steps.
    // SAFETY: the pseudo-handle of this process.
    process.set_default_dacl(&unsafe {
        std::os::windows::io::BorrowedHandle::borrow_raw(GetCurrentProcess() as _)
    })?;
    let token = {
        let mut tok: HANDLE = null_mut();
        // SAFETY: the pseudo-handle of this process and a valid out-pointer.
        if unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_QUERY | TOKEN_ADJUST_DEFAULT | DACL_ACCESS,
                &mut tok,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        owned(tok)?
    };
    // The token: nothing for the user SID, and `OWNER RIGHTS` read-control only (no implicit
    // `WRITE_DAC` for its owner): the tree cannot rewrite it, duplicate it and impersonate it.
    let token_dacl = Descriptor::parse(&format!("D:P(A;;GA;;;{logon})(A;;GA;;;SY)(A;;RC;;;OW)"))?;
    set_dacl(raw(&token), &token_dacl)?;
    // SAFETY: the pseudo-handle of this process carries every access, WRITE_DAC included.
    set_dacl(unsafe { GetCurrentProcess() }, &process)?;
    for_each_thread(|h| set_dacl(h, &thread))
}

/// Runs `f` on a `WRITE_DAC` handle of every thread of this process.
fn for_each_thread(mut f: impl FnMut(HANDLE) -> io::Result<()>) -> io::Result<()> {
    // SAFETY: a snapshot of every thread in the system.
    let snap = owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) })?;
    // SAFETY: a plain C struct; zeros are its defaults.
    let mut e: THREADENTRY32 = unsafe { std::mem::zeroed() };
    e.dwSize = size_of::<THREADENTRY32>() as u32;
    // SAFETY: our snapshot and a sized entry.
    let mut more = unsafe { Thread32First(raw(&snap), &mut e) } != 0;
    // SAFETY: no failure mode.
    let me = unsafe { GetCurrentProcessId() };
    while more {
        if e.th32OwnerProcessID == me {
            // SAFETY: a thread id of this process; a null result is skipped (it has exited).
            let h = unsafe { OpenThread(DACL_ACCESS, 0, e.th32ThreadID) };
            if !h.is_null() {
                let h = owned(h)?;
                f(raw(&h))?;
            }
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(raw(&snap), &mut e) } != 0;
    }
    Ok(())
}

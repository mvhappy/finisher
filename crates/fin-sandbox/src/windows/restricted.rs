//! `fin-sandbox-exec --restricted -- <argv>` (owner decision 2026-11-28, #189 option B): the
//! agent CLI tree on Windows, which runs as the plain CLI (O10, not in a container), in a
//! restricted copy of the launcher's token with the logon SID deny-only. Every process of the
//! tree inherits it, so none can open what is granted through the logon session's SID alone:
//! the server's per-start keys ([`super::secret`]) and the server's and `fin`'s process objects
//! ([`super::harden`]). The user SID, the groups and the privileges are unchanged, so the CLI
//! reads and writes the user's files as before.
//!
//! 1. The token: `CreateRestrictedToken` with every privilege but `SeChangeNotifyPrivilege`
//!    deleted, the logon SID to disable (deny-only), restricting
//!    SIDs of the user, its enabled groups and the marker of [`super::secret`] (#189 option (d):
//!    the secret set denies the marker, so the second access check refuses the tree there, in
//!    every logon session), and
//!    a default DACL of the user SID and `SYSTEM`, which the token object itself gets too (the source token's names the logon SID, which the tree
//!    could not use, so its own processes could not open each other).
//! 2. The window station and desktop the launcher runs on admit the logon SID; they get an ACE
//!    for the user SID too, or user32 fails to start in the tree (the residual of the shared
//!    desktop, spec 7 §25.4).
//! 3. The program starts suspended in a kill-on-close job of the launcher's (no breakaway), with
//!    the launcher's standard handles alone and its environment, then runs; the launcher waits
//!    and exits with its code. When the launcher ends, killed or not, the job ends the tree.

use std::ffi::OsString;
use std::io;
use std::mem::{size_of, zeroed};
use std::os::windows::io::OwnedHandle;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::Security::{
    CreateRestrictedToken, DACL_SECURITY_INFORMATION, DISABLE_MAX_PRIVILEGE, SID_AND_ATTRIBUTES,
    SetKernelObjectSecurity, TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
    TOKEN_QUERY,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows_sys::Win32::System::StationsAndDesktops::{GetProcessWindowStation, GetThreadDesktop};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW,
    EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, GetCurrentThreadId, GetExitCodeProcess,
    INFINITE, OpenProcessToken, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION,
    ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess, WaitForSingleObject,
};

use super::apply::{AttrList, command_line, std_handles};
use super::secret;
use super::sid::{
    SE_GROUP_ENABLED, SE_GROUP_LOGON_ID, SE_GROUP_USE_FOR_DENY_ONLY, Sid, current_user, logon_sid,
    token_groups,
};
use super::{acl, check, owned, raw};
use fin_jobhost::process_dacl::Descriptor;

/// `WINSTA_ALL_ACCESS` and `DESKTOP` all access (`GENERIC_ALL` is not mapped for USER objects
/// by `SetEntriesInAclW`).
const WINSTA_ALL: u32 = 0x037F;
/// `READ_CONTROL` and `WRITE_DAC`.
const READ_CONTROL: u32 = 0x0002_0000;
const WRITE_DAC: u32 = 0x0004_0000;
const DESKTOP_ALL: u32 = 0x01FF;

/// The SDDL of the tree's default DACL (and of its program's process).
fn tree_sddl(user: &str) -> String {
    format!("D:P(A;;GA;;;{user})(A;;GA;;;SY)")
}

/// `r` with the Win32 call that failed named (the launcher reports it as `need`).
fn at<T>(what: &str, r: io::Result<T>) -> io::Result<T> {
    r.map_err(|e| io::Error::new(e.kind(), format!("{what}: {e}")))
}

/// A restricted primary copy of this process's token: the logon SID deny-only, the default
/// DACL the user's and `SYSTEM`'s (module docs).
pub fn token() -> io::Result<OwnedHandle> {
    let mut tok: HANDLE = null_mut();
    // SAFETY: the pseudo-handle of this process and a valid out-pointer.
    at(
        "OpenProcessToken",
        check(unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_DUPLICATE
                    | TOKEN_QUERY
                    | TOKEN_ASSIGN_PRIMARY
                    | TOKEN_ADJUST_DEFAULT
                    | READ_CONTROL
                    | WRITE_DAC,
                &mut tok,
            )
        }),
    )?;
    let tok = owned(tok)?;
    let tree = Descriptor::parse(&tree_sddl(&current_user()?.string()))?;
    // This launcher's own default DACL first: the restricted token object and the program's
    // process take it, and a hardened `finisherd`'s (the logon SID only) would leave the tree
    // unable to query its own token (#189 review).
    at(
        "the launcher's default DACL",
        set_token_default_dacl(&tok, &tree),
    )?;
    let logon = logon_sid()?;
    let disable = [SID_AND_ATTRIBUTES {
        Sid: logon.as_psid(),
        Attributes: 0,
    }];
    // The restricting SIDs (#189 option (d)): what the token already uses (the user and its
    // enabled groups but the logon SID), so the second access check passes wherever the first
    // does, and the marker the secret set denies (`super::secret`).
    let user = current_user()?;
    let mut restricting: Vec<Sid> = vec![user];
    for (sid, attrs) in token_groups()? {
        if attrs & SE_GROUP_ENABLED != 0
            && attrs & SE_GROUP_USE_FOR_DENY_ONLY == 0
            && attrs & SE_GROUP_LOGON_ID != SE_GROUP_LOGON_ID
        {
            restricting.push(sid);
        }
    }
    restricting.push(Sid::parse(&secret::marker_sid())?);
    let restricting_list: Vec<SID_AND_ATTRIBUTES> = restricting
        .iter()
        .map(|s| SID_AND_ATTRIBUTES {
            Sid: s.as_psid(),
            Attributes: 0,
        })
        .collect();
    let mut restricted: HANDLE = null_mut();
    // SAFETY: our token, one SID to disable and the restricting SIDs, which outlive the call,
    // every privilege but `SeChangeNotifyPrivilege` deleted (an elevated `finisherd` would
    // otherwise hand the tree SeDebug, SeBackup and the rest), a valid out-pointer.
    at(
        "CreateRestrictedToken",
        check(unsafe {
            CreateRestrictedToken(
                raw(&tok),
                DISABLE_MAX_PRIVILEGE,
                1,
                disable.as_ptr(),
                0,
                null(),
                restricting_list.len() as u32,
                restricting_list.as_ptr(),
                &mut restricted,
            )
        }),
    )?;
    let restricted = owned(restricted)?;
    at(
        "the tree's default DACL",
        set_token_default_dacl(&restricted, &tree),
    )?;
    // The token object itself: the tree may query and duplicate its own token.
    // SAFETY: our token handle (WRITE_DAC, as the source's) and a parsed descriptor.
    at(
        "SetKernelObjectSecurity",
        check(unsafe {
            SetKernelObjectSecurity(raw(&restricted), DACL_SECURITY_INFORMATION, tree.as_ptr())
        }),
    )?;
    Ok(restricted)
}

fn set_token_default_dacl(token: &OwnedHandle, d: &Descriptor) -> io::Result<()> {
    use windows_sys::Win32::Security::{
        ACL, GetSecurityDescriptorDacl, SetTokenInformation, TOKEN_DEFAULT_DACL, TokenDefaultDacl,
    };
    let (mut present, mut defaulted) = (0, 0);
    let mut dacl: *mut ACL = null_mut();
    // SAFETY: a parsed descriptor and valid out-pointers.
    check(unsafe {
        GetSecurityDescriptorDacl(d.as_ptr(), &mut present, &mut dacl, &mut defaulted)
    })?;
    let info = TOKEN_DEFAULT_DACL { DefaultDacl: dacl };
    // SAFETY: a token with TOKEN_ADJUST_DEFAULT and a value of the class's type.
    check(unsafe {
        SetTokenInformation(
            raw(token),
            TokenDefaultDacl,
            (&raw const info).cast(),
            size_of::<TOKEN_DEFAULT_DACL>() as u32,
        )
    })
}

/// Gives the user SID access to the window station and desktop this process runs on (they
/// admit its logon SID; module docs, step 2). Idempotent.
pub fn admit_desktop() -> io::Result<()> {
    let user = current_user()?;
    // SAFETY: handles of this process's own window station and thread desktop (not to be
    // closed); `grant_object` needs READ_CONTROL and WRITE_DAC, which the logon SID has there.
    unsafe {
        let ws = GetProcessWindowStation();
        if ws.is_null() {
            return Err(io::Error::last_os_error());
        }
        acl::grant_object(ws as HANDLE, &user, WINSTA_ALL)?;
        let desk = GetThreadDesktop(GetCurrentThreadId());
        if desk.is_null() {
            return Err(io::Error::last_os_error());
        }
        acl::grant_object(desk as HANDLE, &user, DESKTOP_ALL)
    }
}

/// A kill-on-close job without breakaway.
fn job() -> io::Result<OwnedHandle> {
    // SAFETY: an unnamed job with the default descriptor.
    let job = owned(unsafe { CreateJobObjectW(null(), null()) })?;
    // SAFETY: a plain C struct; zeros are its defaults.
    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: our job and a value of the class's type.
    check(unsafe {
        SetInformationJobObject(
            raw(&job),
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    })?;
    Ok(job)
}

/// Whether `program` is a batch file, which `CreateProcess` runs through `cmd.exe` with its
/// own parsing of the arguments (CVE-2024-27980, "BatBadBut"): refused, as Node refuses it.
pub fn is_batch(program: &std::ffi::OsStr) -> bool {
    std::path::Path::new(program)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("bat") || e.eq_ignore_ascii_case("cmd"))
}

/// Runs `argv` in the restricted tree (module docs) and answers its exit code.
pub fn run(argv: &[OsString]) -> io::Result<u32> {
    if argv.first().is_some_and(|p| is_batch(p)) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a batch file is not started (its arguments would be parsed by cmd.exe)",
        ));
    }
    let token = token()?;
    admit_desktop()?;
    let job = job()?;
    let dacl = Descriptor::parse(&tree_sddl(&current_user()?.string()))?;
    let sa = dacl.attributes();
    let mut line = command_line(argv)?;
    let (std, handles) = std_handles()?;
    let mut list = AttrList::new(1)?;
    if !handles.is_empty() {
        list.set(
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            handles.as_ptr().cast(),
            handles.len() * size_of::<HANDLE>(),
        )?;
    }
    // SAFETY: a plain C struct; zeros are its defaults.
    let mut si: STARTUPINFOEXW = unsafe { zeroed() };
    si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = std[0];
    si.StartupInfo.hStdOutput = std[1];
    si.StartupInfo.hStdError = std[2];
    si.lpAttributeList = list.ptr();
    // SAFETY: a plain C struct, filled by the call.
    let mut pi: PROCESS_INFORMATION = unsafe { zeroed() };
    // SAFETY: a restricted copy of this process's own primary token (no privilege needed), a
    // writable NUL-terminated command line, and an attribute list that outlives the call; the
    // environment and directory are the launcher's.
    check(unsafe {
        CreateProcessAsUserW(
            raw(&token),
            null(),
            line.as_mut_ptr(),
            &sa,
            &sa,
            i32::from(!handles.is_empty()),
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED,
            null(),
            null(),
            &si.StartupInfo,
            &mut pi,
        )
    })?;
    let thread = owned(pi.hThread)?;
    let process = owned(pi.hProcess)?;
    // SAFETY: our job and our suspended process.
    let ready =
        check(unsafe { AssignProcessToJobObject(raw(&job), raw(&process)) }).and_then(|()| {
            // SAFETY: the primary thread of our suspended process.
            if unsafe { ResumeThread(raw(&thread)) } == u32::MAX {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    if let Err(e) = ready {
        // SAFETY: our own process handle; it never ran.
        unsafe { TerminateProcess(raw(&process), 1) };
        return Err(e);
    }
    drop(thread);
    // SAFETY: our process handle.
    if unsafe { WaitForSingleObject(raw(&process), INFINITE) } != WAIT_OBJECT_0 {
        return Err(io::Error::last_os_error());
    }
    let mut code = 0u32;
    // SAFETY: our process handle and a valid out-pointer.
    check(unsafe { GetExitCodeProcess(raw(&process), &mut code) })?;
    // The job closes with the launcher: what the program left running ends with it.
    drop(job);
    Ok(code)
}

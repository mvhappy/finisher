//! What the Windows container tests share (`host_sandbox_windows.rs`, `media_sandbox_windows.rs`):
//! a request's ACL table granted as the broker grants it, and a process's token read back from
//! its pid, with what it is granted on a path computed by `AccessCheck` (never opened).
#![allow(dead_code)]

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use fin_sandbox::windows::grants::{AclGrant, Scope, Trustee};
use fin_sandbox::windows::sid::{Sid, string_of, wide};
use fin_sandbox::windows::{acl, appcontainer};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Security::{
    AccessCheck, DACL_SECURITY_INFORMATION, DuplicateTokenEx, GENERIC_MAPPING,
    GROUP_SECURITY_INFORMATION, GetFileSecurityW, GetTokenInformation, MapGenericMask,
    OWNER_SECURITY_INFORMATION, PRIVILEGE_SET, PSID, SecurityImpersonation, TOKEN_DUPLICATE,
    TOKEN_GROUPS, TOKEN_IMPERSONATE, TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TokenAppContainerSid,
    TokenCapabilities, TokenImpersonation, TokenIsAppContainer,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};

pub const FILE_READ_DATA: u32 = 0x1;
pub const FILE_WRITE_DATA: u32 = 0x2;
pub const FILE_MAPPING: GENERIC_MAPPING = GENERIC_MAPPING {
    GenericRead: 0x0012_0089,
    GenericWrite: 0x0012_0116,
    GenericExecute: 0x0012_00A0,
    GenericAll: 0x001F_01FF,
};

/// The request's table granted as the broker grants it; every ACE revoked, and every
/// container profile it named deleted, on drop.
pub struct Granted {
    made: Vec<(PathBuf, Sid)>,
    containers: Vec<String>,
}

impl Granted {
    pub fn new(table: &[AclGrant], also: &[String]) -> Granted {
        let mut g = Granted {
            made: vec![],
            containers: also.to_vec(),
        };
        for a in table {
            // The process's own roots exist (a wrong entry must not pass unseen); a kept one
            // may not yet, as the broker skips it.
            if !a.path.exists() {
                assert_eq!(a.scope, Scope::Static, "{} is missing", a.path.display());
                continue;
            }
            let sid = match &a.trustee {
                Trustee::Sid(s) => Sid::parse(s).unwrap(),
                Trustee::Container(c) => {
                    g.containers.push(c.clone());
                    appcontainer::sid(c).unwrap()
                }
            };
            acl::grant(&a.path, &sid, a.mask, a.inherit).unwrap_or_else(|e| {
                panic!(
                    "grant {} mask {:#x} inherit {}: {e}",
                    a.path.display(),
                    a.mask,
                    a.inherit
                )
            });
            g.made.push((a.path.clone(), sid));
        }
        g
    }
}

impl Drop for Granted {
    fn drop(&mut self) {
        for (p, sid) in &self.made {
            let _ = acl::revoke(p, sid);
        }
        for c in &self.containers {
            let _ = appcontainer::delete(c);
        }
    }
}

pub fn owned(h: HANDLE) -> OwnedHandle {
    assert!(!h.is_null(), "{}", std::io::Error::last_os_error());
    // SAFETY: a fresh handle we own.
    unsafe { OwnedHandle::from_raw_handle(h as _) }
}

/// An impersonation copy of process `pid`'s token (its DACL admits this user).
pub fn token_of(pid: u32) -> OwnedHandle {
    // SAFETY: plain handle calls with valid out-pointers; each handle is owned once.
    unsafe {
        let p = owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid));
        let mut tok: HANDLE = null_mut();
        assert_ne!(
            OpenProcessToken(
                p.as_raw_handle() as HANDLE,
                TOKEN_DUPLICATE | TOKEN_QUERY,
                &mut tok
            ),
            0,
            "OpenProcessToken: {}",
            std::io::Error::last_os_error()
        );
        let tok = owned(tok);
        let mut dup: HANDLE = null_mut();
        assert_ne!(
            DuplicateTokenEx(
                tok.as_raw_handle() as HANDLE,
                TOKEN_QUERY | TOKEN_IMPERSONATE,
                std::ptr::null(),
                SecurityImpersonation,
                TokenImpersonation,
                &mut dup,
            ),
            0,
            "DuplicateTokenEx: {}",
            std::io::Error::last_os_error()
        );
        owned(dup)
    }
}

pub fn info(tok: &OwnedHandle, class: TOKEN_INFORMATION_CLASS) -> Vec<u64> {
    let h = tok.as_raw_handle() as HANDLE;
    let mut len = 0u32;
    // SAFETY: a size query.
    unsafe { GetTokenInformation(h, class, null_mut(), 0, &mut len) };
    let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
    // SAFETY: a buffer of at least `len` bytes.
    let ok = unsafe { GetTokenInformation(h, class, buf.as_mut_ptr().cast(), len, &mut len) };
    assert_ne!(ok, 0, "{}", std::io::Error::last_os_error());
    buf
}

/// The token's container SID and capability SIDs (`None` when it is not an AppContainer).
pub fn container_of(tok: &OwnedHandle) -> Option<(String, Vec<String>)> {
    // SAFETY: each call wrote the structure named by its class into its buffer.
    unsafe {
        let is = info(tok, TokenIsAppContainer);
        if *is.as_ptr().cast::<u32>() == 0 {
            return None;
        }
        let ac = info(tok, TokenAppContainerSid);
        let container = string_of(*ac.as_ptr().cast::<PSID>()).unwrap();
        let caps = info(tok, TokenCapabilities);
        let g = caps.as_ptr().cast::<TOKEN_GROUPS>();
        let caps = std::slice::from_raw_parts((*g).Groups.as_ptr(), (*g).GroupCount as usize)
            .iter()
            .map(|a| string_of(a.Sid).unwrap())
            .collect();
        Some((container, caps))
    }
}

/// What `tok` is granted on `path` (`MAXIMUM_ALLOWED`, computed by `AccessCheck`; 0: none).
pub fn access(tok: &OwnedHandle, path: &Path) -> u32 {
    let si = OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let p = wide(path);
    let mut len = 0u32;
    // SAFETY: a size query.
    unsafe { GetFileSecurityW(p.as_ptr(), si, null_mut(), 0, &mut len) };
    let mut sd = vec![0u64; (len as usize).div_ceil(8).max(1)];
    // SAFETY: a buffer of `len` bytes.
    let ok = unsafe { GetFileSecurityW(p.as_ptr(), si, sd.as_mut_ptr().cast(), len, &mut len) };
    assert_ne!(
        ok,
        0,
        "{}: {}",
        path.display(),
        std::io::Error::last_os_error()
    );
    let mut desired = 0x0200_0000u32;
    // SAFETY: valid pointers.
    unsafe { MapGenericMask(&mut desired, &FILE_MAPPING) };
    let mut privs = vec![0u64; 32];
    let mut privs_len = (privs.len() * 8) as u32;
    let (mut granted, mut status) = (0u32, 0i32);
    // SAFETY: the descriptor read above, our token, buffers of the sizes given.
    let ok = unsafe {
        AccessCheck(
            sd.as_mut_ptr().cast(),
            tok.as_raw_handle() as HANDLE,
            desired,
            &FILE_MAPPING,
            privs.as_mut_ptr().cast::<PRIVILEGE_SET>(),
            &mut privs_len,
            &mut granted,
            &mut status,
        )
    };
    assert_ne!(ok, 0, "AccessCheck: {}", std::io::Error::last_os_error());
    if status == 0 { 0 } else { granted }
}

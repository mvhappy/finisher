//! The probe's ops for the restricted CLI tree (#189 option B, `tests/restricted_windows.rs`):
//!
//! ```text
//! groups | child <exe> <op> [args…] | open-file <path> <mask> | open-process <pid> <mask>
//!        | open-thread <tid> <mask> | open-token <pid> <mask> | privileges | alive <pid>
//!        | harden-wait | steal-read <pid> <path>
//! ```
//! `open-*` answer `{ok: true}` or the OS error of the open; `child` runs another probe and
//! answers its JSON line; `harden-wait` hardens this process, starts one more thread, prints
//! `{ok: {pid, threads}}` and waits for its stdin to close.

use std::io::{self, Read, Write};
use std::ptr::null_mut;

use serde_json::{Value, json};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_TIMEOUT};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, OpenThread, PROCESS_QUERY_LIMITED_INFORMATION, WaitForSingleObject,
};

use fin_sandbox::windows::sid::{SE_GROUP_USE_FOR_DENY_ONLY, logon_group, wide};

fn mask(s: &str) -> u32 {
    u32::from_str_radix(s.trim_start_matches("0x"), 16)
        .unwrap_or_else(|_| super::usage("a hex mask"))
}

fn opened(op: &str, h: HANDLE) -> Value {
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        let e = io::Error::last_os_error();
        return json!({ "op": op, "error": e.raw_os_error(), "message": e.to_string() });
    }
    // SAFETY: the handle just opened.
    unsafe { CloseHandle(h) };
    json!({ "op": op, "ok": true })
}

/// The threads of process `pid`.
fn threads_of(pid: u32) -> Vec<u32> {
    let mut out = vec![];
    // SAFETY: a snapshot of every thread; closed below.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snap == INVALID_HANDLE_VALUE {
        return out;
    }
    // SAFETY: a plain C struct; zeros are its defaults.
    let mut e: THREADENTRY32 = unsafe { std::mem::zeroed() };
    e.dwSize = size_of::<THREADENTRY32>() as u32;
    // SAFETY: our snapshot and a sized entry.
    let mut more = unsafe { Thread32First(snap, &mut e) } != 0;
    while more {
        if e.th32OwnerProcessID == pid {
            out.push(e.th32ThreadID);
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(snap, &mut e) } != 0;
    }
    // SAFETY: our snapshot.
    unsafe { CloseHandle(snap) };
    out
}

/// Impersonates process `pid`'s token on this thread, reads `path`, and reverts.
fn steal_read(pid: u32, path: &str) -> io::Result<String> {
    use windows_sys::Win32::Security::{
        DuplicateTokenEx, RevertToSelf, SecurityImpersonation, TOKEN_DUPLICATE, TOKEN_IMPERSONATE,
        TOKEN_QUERY, TokenImpersonation,
    };
    use windows_sys::Win32::System::Threading::{OpenProcessToken, SetThreadToken};
    let check = |ok: i32| {
        if ok != 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    };
    // SAFETY: plain handle calls with valid out-pointers; each handle is closed below.
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut tok: HANDLE = null_mut();
        let r = check(OpenProcessToken(p, TOKEN_DUPLICATE | TOKEN_QUERY, &mut tok));
        CloseHandle(p);
        r?;
        let mut dup: HANDLE = null_mut();
        let r = check(DuplicateTokenEx(
            tok,
            TOKEN_IMPERSONATE | TOKEN_QUERY,
            std::ptr::null(),
            SecurityImpersonation,
            TokenImpersonation,
            &mut dup,
        ));
        CloseHandle(tok);
        r?;
        let r = check(SetThreadToken(std::ptr::null(), dup));
        CloseHandle(dup);
        r?;
        let text = std::fs::read_to_string(path);
        RevertToSelf();
        text
    }
}

/// Opens process `pid` for limited query, then its token for `mask`.
fn open_token(op: &str, pid: u32, mask: u32) -> Value {
    use windows_sys::Win32::System::Threading::OpenProcessToken;
    // SAFETY: plain handle calls with a valid out-pointer; each handle is closed.
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            let e = io::Error::last_os_error();
            return json!({ "op": op, "error": e.raw_os_error(), "message": e.to_string() });
        }
        let mut tok: HANDLE = null_mut();
        let ok = OpenProcessToken(p, mask, &mut tok);
        let e = io::Error::last_os_error();
        CloseHandle(p);
        if ok == 0 {
            return json!({ "op": op, "error": e.raw_os_error(), "message": e.to_string() });
        }
        CloseHandle(tok);
        json!({ "op": op, "ok": true })
    }
}

/// The names of this process's token privileges.
fn privileges() -> io::Result<Vec<String>> {
    use windows_sys::Win32::Security::{
        GetTokenInformation, LookupPrivilegeNameW, TOKEN_PRIVILEGES, TOKEN_QUERY, TokenPrivileges,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // SAFETY: this process's token, buffers of the sizes given; the handle is closed.
    unsafe {
        let mut tok: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut len = 0u32;
        GetTokenInformation(tok, TokenPrivileges, null_mut(), 0, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
        let ok = GetTokenInformation(tok, TokenPrivileges, buf.as_mut_ptr().cast(), len, &mut len);
        let e = io::Error::last_os_error();
        CloseHandle(tok);
        if ok == 0 {
            return Err(e);
        }
        let p = buf.as_ptr().cast::<TOKEN_PRIVILEGES>();
        let list =
            std::slice::from_raw_parts((*p).Privileges.as_ptr(), (*p).PrivilegeCount as usize);
        let mut out = vec![];
        for l in list {
            let mut name = [0u16; 128];
            let mut n = name.len() as u32;
            if LookupPrivilegeNameW(std::ptr::null(), &l.Luid, name.as_mut_ptr(), &mut n) != 0 {
                out.push(String::from_utf16_lossy(&name[..n as usize]));
            }
        }
        Ok(out)
    }
}

/// Runs restricted-tree op `op` (`None`: not one of these).
pub fn run(op: &str, a: &dyn Fn(usize) -> String, rest: &[String]) -> Option<Value> {
    Some(match op {
        "groups" => match logon_group() {
            Ok((sid, attrs)) => json!({ "op": op, "ok": {
                "logonSid": sid.string(),
                "logonDenyOnly": attrs & SE_GROUP_USE_FOR_DENY_ONLY != 0,
            } }),
            Err(e) => json!({ "op": op, "error": e.raw_os_error(), "message": e.to_string() }),
        },
        "child" => {
            let out = std::process::Command::new(a(1))
                .args(rest.iter().skip(1))
                .stdin(std::process::Stdio::piped())
                .output();
            match out {
                Ok(o) => {
                    let text = String::from_utf8_lossy(&o.stdout);
                    let line = text.lines().last().unwrap_or_default();
                    json!({ "op": op, "ok": serde_json::from_str::<Value>(line).unwrap_or(json!(line)) })
                }
                Err(e) => json!({ "op": op, "error": e.raw_os_error(), "message": e.to_string() }),
            }
        }
        "open-file" => {
            let p = wide(a(1));
            // SAFETY: a NUL-terminated path; the handle is closed by `opened`.
            let h = unsafe {
                CreateFileW(
                    p.as_ptr(),
                    mask(&a(2)),
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    null_mut(),
                )
            };
            opened(op, h)
        }
        "open-process" => {
            let pid = a(1).parse().unwrap_or_else(|_| super::usage("a pid"));
            // SAFETY: plain open; closed by `opened`.
            opened(op, unsafe { OpenProcess(mask(&a(2)), 0, pid) })
        }
        "open-thread" => {
            let tid = a(1).parse().unwrap_or_else(|_| super::usage("a thread id"));
            // SAFETY: plain open; closed by `opened`.
            opened(op, unsafe { OpenThread(mask(&a(2)), 0, tid) })
        }
        "alive" => {
            let pid = a(1).parse().unwrap_or_else(|_| super::usage("a pid"));
            // SAFETY: plain open and wait; closed below.
            let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | 0x0010_0000, 0, pid) };
            let alive = !h.is_null() && unsafe { WaitForSingleObject(h, 0) } == WAIT_TIMEOUT;
            if !h.is_null() {
                // SAFETY: the handle just opened.
                unsafe { CloseHandle(h) };
            }
            json!({ "op": op, "ok": alive })
        }
        // The residual of spec 7 §25.4 (#189): reads `path` while impersonating the token of
        // process `pid`, one the tree may open (any unhardened process of the user).
        "steal-read" => match steal_read(
            a(1).parse().unwrap_or_else(|_| super::usage("a pid")),
            &a(2),
        ) {
            Ok(text) => json!({ "op": op, "ok": text }),
            Err(e) => json!({ "op": op, "error": e.raw_os_error(), "message": e.to_string() }),
        },
        "open-token" => {
            let pid = a(1).parse().unwrap_or_else(|_| super::usage("a pid"));
            open_token(op, pid, mask(&a(2)))
        }
        // This process's token privileges, by name (the tree keeps SeChangeNotifyPrivilege alone).
        "privileges" => match privileges() {
            Ok(p) => json!({ "op": op, "ok": p }),
            Err(e) => json!({ "op": op, "error": e.raw_os_error(), "message": e.to_string() }),
        },
        "harden-wait" => {
            if let Err(e) = fin_sandbox::windows::harden::current_process() {
                return Some(
                    json!({ "op": op, "error": e.raw_os_error(), "message": e.to_string() }),
                );
            }
            // A thread made after the hardening: it gets the token's new default DACL.
            let (tx, rx) = std::sync::mpsc::channel::<()>();
            let t = std::thread::spawn(move || {
                let _ = rx.recv();
            });
            let pid = std::process::id();
            println!(
                "{}",
                json!({ "op": op, "ok": { "pid": pid, "threads": threads_of(pid) } })
            );
            let _ = io::stdout().flush();
            let mut sink = Vec::new();
            let _ = io::stdin().read_to_end(&mut sink);
            drop(tx);
            let _ = t.join();
            json!({ "op": op, "ok": true })
        }
        _ => return None,
    })
}

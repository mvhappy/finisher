//! The Windows probe's escape attempts (#188, plan 7C Decision 27 as built): run inside a
//! container, each op tries to reach something and reports what Windows answered. The suites
//! (`tests/escape_windows.rs`) pass a case only on an observed refusal, next to a control that
//! shows the same op works where it is allowed.
//!
//! ```text
//! connect <ip:port> | cred-read <target> | cred-write <target> | cred-list
//!   | spawn <exe> | junction <link> <target>
//! ```

use std::ffi::c_void;
use std::io;
use std::mem::zeroed;
use std::net::{SocketAddr, TcpStream};
use std::os::windows::ffi::OsStrExt;
use std::ptr::null_mut;
use std::time::Duration;

use serde_json::{Value, json};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_SESSION, CRED_TYPE_GENERIC, CREDENTIALW, CredEnumerateW, CredFree, CredReadW,
    CredWriteW,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

const GENERIC_WRITE: u32 = 0x4000_0000;
const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;

fn wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(Some(0))
        .collect()
}

/// `{op, ok}` or `{op, error, message}` (the Win32 or WinSock error).
pub fn result(op: &str, r: io::Result<Value>) -> Value {
    match r {
        Ok(v) => json!({ "op": op, "ok": v }),
        Err(e) => json!({ "op": op, "error": e.raw_os_error(), "message": e.to_string() }),
    }
}

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// A TCP connection to `addr` (3 s at most), closed at once.
fn connect(addr: &str) -> io::Result<Value> {
    let a: SocketAddr = addr
        .parse()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, format!("{addr}: {e}")))?;
    // A connection the container's filter drops times out with no OS code: report it as
    // `WSAETIMEDOUT` (10060), so a dropped attempt reads as refused, as a rejected one does
    // (the caller still checks that nothing reached its listener).
    let s = TcpStream::connect_timeout(&a, Duration::from_secs(3)).map_err(|e| {
        if e.kind() == io::ErrorKind::TimedOut && e.raw_os_error().is_none() {
            io::Error::from_raw_os_error(10060)
        } else {
            e
        }
    })?;
    drop(s);
    Ok(json!(true))
}

/// Reads the generic credential `target` of the user's Credential Manager.
fn cred_read(target: &str) -> io::Result<Value> {
    let t = wide(target);
    let mut c: *mut CREDENTIALW = null_mut();
    // SAFETY: a NUL-terminated name and a valid out-pointer; the result is freed once.
    unsafe {
        check(CredReadW(t.as_ptr(), CRED_TYPE_GENERIC, 0, &mut c))?;
        let n = (*c).CredentialBlobSize;
        CredFree(c as *const c_void);
        Ok(json!(n))
    }
}

/// Writes a session generic credential `target` (blob `x`).
fn cred_write(target: &str) -> io::Result<Value> {
    let mut t = wide(target);
    let mut blob = *b"x";
    // SAFETY: a plain C struct; zeros are its defaults. Every pointer outlives the call.
    unsafe {
        let mut c: CREDENTIALW = zeroed();
        c.Type = CRED_TYPE_GENERIC;
        c.TargetName = t.as_mut_ptr();
        c.CredentialBlobSize = 1;
        c.CredentialBlob = blob.as_mut_ptr();
        c.Persist = CRED_PERSIST_SESSION;
        check(CredWriteW(&c, 0))?;
    }
    Ok(json!(true))
}

/// The targets of every credential the caller can enumerate.
fn cred_list() -> io::Result<Value> {
    let mut n = 0u32;
    let mut list: *mut *mut CREDENTIALW = null_mut();
    // SAFETY: valid out-pointers; the array is freed once.
    unsafe {
        check(CredEnumerateW(std::ptr::null(), 0, &mut n, &mut list))?;
        let mut out = Vec::new();
        for i in 0..n as usize {
            let c = *list.add(i);
            let p = (*c).TargetName;
            let len = (0..).take_while(|&k| *p.add(k) != 0).count();
            out.push(String::from_utf16_lossy(std::slice::from_raw_parts(p, len)));
        }
        CredFree(list as *const c_void);
        Ok(json!(out))
    }
}

/// Starts `<exe> token` and waits for it: a second process in the container.
fn spawn(exe: &str) -> io::Result<Value> {
    // Anonymous pipes, not `Stdio::null()`: opening NUL is denied in a container on images whose
    // NUL lacks the ALL APPLICATION PACKAGES ACE (GitHub's Server 2025, spec 7 §25.5), which would
    // refuse the attempt before CreateProcess. With pipes the job's ActiveProcessLimit is what
    // refuses it on every image; the probe's own handles are not handed to the child.
    let out = std::process::Command::new(exe)
        .arg("token")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()?;
    Ok(json!(out.status.code()))
}

/// Makes `link` (a new directory) a junction to `target` (an absolute path).
fn junction(link: &str, target: &str) -> io::Result<Value> {
    std::fs::create_dir(link)?;
    let subst: Vec<u16> = format!(r"\??\{target}").encode_utf16().collect();
    let print: Vec<u16> = target.encode_utf16().collect();
    // Mount point: offsets and lengths of the two names (bytes), then both, NUL-terminated.
    let (sl, pl) = (subst.len() * 2, print.len() * 2);
    let mut path = Vec::with_capacity(subst.len() + print.len() + 2);
    path.extend_from_slice(&subst);
    path.push(0);
    path.extend_from_slice(&print);
    path.push(0);
    let data_len = 8 + path.len() * 2;
    let mut buf = Vec::with_capacity(8 + data_len);
    buf.extend_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    buf.extend_from_slice(&(data_len as u16).to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    for v in [0, sl, sl + 2, pl] {
        buf.extend_from_slice(&(v as u16).to_le_bytes());
    }
    for u in path {
        buf.extend_from_slice(&u.to_le_bytes());
    }
    let w = wide(link);
    // SAFETY: a NUL-terminated path; the handle is closed below.
    let h = unsafe {
        CreateFileW(
            w.as_ptr(),
            GENERIC_WRITE,
            0,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let mut got = 0u32;
    // SAFETY: our directory handle and a buffer of the size given.
    let ok = unsafe {
        DeviceIoControl(
            h,
            FSCTL_SET_REPARSE_POINT,
            buf.as_ptr().cast(),
            buf.len() as u32,
            null_mut(),
            0,
            &mut got,
            null_mut(),
        )
    };
    let r = check(ok);
    // SAFETY: the handle opened above.
    unsafe { CloseHandle(h) };
    r.map(|()| json!(true))
}

/// Runs escape op `op` (`None`: not one of these).
pub fn run(op: &str, a: &dyn Fn(usize) -> String) -> Option<Value> {
    Some(match op {
        "connect" => {
            // How long the attempt took (#441: a closed port must not answer sooner than an open one).
            let t = std::time::Instant::now();
            let mut v = result(op, connect(&a(1)));
            v["ms"] = json!(t.elapsed().as_millis() as u64);
            v
        }
        "cred-read" => result(op, cred_read(&a(1))),
        "cred-write" => result(op, cred_write(&a(1))),
        "cred-list" => result(op, cred_list()),
        "spawn" => result(op, spawn(&a(1))),
        "junction" => result(op, junction(&a(1), &a(2))),
        _ => return None,
    })
}

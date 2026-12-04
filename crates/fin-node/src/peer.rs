//! Who is at the other end of a local connection, and whose child it is (plan 7D/7E auto modes,
//! Task AM-Q6, AM-16): `finisherd` refuses a human-only call, and a WebSocket ticket, to a
//! connection whose peer process descends from a live agent session's CLI process, whatever key
//! it proved (`apps/finisherd/src/agent/cli-lineage.ts` walks the parents).
//!
//! - [`unix_peer_pid`]: the pid the kernel reports for the other end of an accepted Unix socket.
//!   Linux, `SO_PEERCRED`: the process that connected, recorded at `connect` (translated into the
//!   caller's PID namespace by the kernel). macOS, `LOCAL_PEERPID`: the last process to use (send,
//!   receive, poll) that end (`last_pid`), so the connector only until it hands the socket to a
//!   process that uses it; `LOCAL_PEERTOKEN` follows it the same way. Windows has no Unix socket
//!   here: its pipe listener reads the client pid itself (`pipe_loop.rs`).
//! - [`process_info`]: a live process's parent and start time. Linux: `/proc/<pid>/stat` (start
//!   in clock ticks since boot); macOS: `proc_pidinfo(PROC_PIDTBSDINFO)` (microseconds since the
//!   epoch); Windows: the parent from a `CreateToolhelp32Snapshot` of the processes, the start
//!   from `GetProcessTimes` (100 ns units since 1601). Starts compare only within one OS; a
//!   zombie, an exited process or one that cannot be read is `None`.
//!
//! napi-free: `tests/peer.rs` includes it by path; `lib.rs` binds it.

/// A live process's parent and when it started (units per OS: module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessInfo {
    pub ppid: u32,
    pub start: u64,
}

/// The pid of the process that connected the accepted Unix socket `fd`.
#[cfg(target_os = "linux")]
pub fn unix_peer_pid(fd: i32) -> std::io::Result<u32> {
    let mut cred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `cred` is a `ucred` and `len` its size; the kernel writes at most `len` bytes.
    let rc = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut cred).cast(),
            &raw mut len,
        )
    };
    if rc != 0 {
        return Err(std::io::Error::last_os_error());
    }
    positive(cred.pid)
}

/// The pid of the last process to use (send, receive, poll) the other end of the accepted Unix
/// socket `fd`: the connector until it hands the socket to a process that uses it (module docs).
#[cfg(target_os = "macos")]
pub fn unix_peer_pid(fd: i32) -> std::io::Result<u32> {
    let mut pid: libc::pid_t = 0;
    let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: `pid` is a `pid_t` and `len` its size; the kernel writes at most `len` bytes.
    let rc = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            (&raw mut pid).cast(),
            &raw mut len,
        )
    };
    if rc != 0 {
        return Err(std::io::Error::last_os_error());
    }
    positive(pid)
}

/// Elsewhere there is no Unix socket peer to read here.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn unix_peer_pid(_fd: i32) -> std::io::Result<u32> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "Unix socket peers are read on Linux and macOS only",
    ))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn positive(pid: i32) -> std::io::Result<u32> {
    u32::try_from(pid)
        .ok()
        .filter(|p| *p > 0)
        .ok_or_else(|| std::io::Error::other("the socket has no peer process"))
}

/// The parent and start time of process `pid`, while it runs.
#[cfg(target_os = "linux")]
#[allow(clippy::disallowed_methods)] // `/proc`, never a library path
pub fn process_info(pid: u32) -> Option<ProcessInfo> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // After the command name (which may hold spaces and parentheses): the state is field 3, the
    // parent field 4, the start time field 22.
    let rest = stat.get(stat.rfind(')')? + 2..)?;
    let f: Vec<&str> = rest.split(' ').collect();
    if matches!(f.first(), Some(&"Z") | Some(&"X") | None) {
        return None;
    }
    Some(ProcessInfo {
        ppid: f.get(1)?.parse().ok()?,
        start: f.get(19)?.parse().ok()?,
    })
}

/// The parent and start time of process `pid`, while it runs.
#[cfg(target_os = "macos")]
pub fn process_info(pid: u32) -> Option<ProcessInfo> {
    const SZOMB: u32 = 5;
    let pid = i32::try_from(pid).ok().filter(|p| *p > 0)?;
    // SAFETY: an all-zero `proc_bsdinfo` is a valid value of this plain C struct.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: the kernel writes at most `size` bytes into `info`.
    let got =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    if got != size || info.pbi_status == SZOMB {
        return None;
    }
    Some(ProcessInfo {
        ppid: info.pbi_ppid,
        start: info
            .pbi_start_tvsec
            .saturating_mul(1_000_000)
            .saturating_add(info.pbi_start_tvusec),
    })
}

/// The parent and start time of process `pid`, while it runs.
#[cfg(windows)]
pub fn process_info(pid: u32) -> Option<ProcessInfo> {
    let start = windows::creation_time(pid)?;
    Some(ProcessInfo {
        ppid: windows::parent_of(pid)?,
        start,
    })
}

/// Elsewhere nothing is read.
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub fn process_info(_pid: u32) -> Option<ProcessInfo> {
    None
}

#[cfg(windows)]
mod windows {
    use windows_sys::Win32::Foundation::{
        CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        WaitForSingleObject,
    };

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: a handle this module opened, closed once.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// When `pid` was created (100 ns units since 1601), while it runs.
    pub fn creation_time(pid: u32) -> Option<u64> {
        // SAFETY: query and wait access; a null handle is checked.
        let h = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                pid,
            )
        };
        if h.is_null() {
            return None;
        }
        let h = Handle(h);
        // SAFETY: `h` is a live process handle; a zero timeout only polls. Signalled: it ended
        // (an exit code of 259 cannot pass for a running process here).
        if unsafe { WaitForSingleObject(h.0, 0) } != WAIT_TIMEOUT {
            return None;
        }
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: `h` is a live process handle; each out pointer is a `FILETIME`.
        if unsafe { GetProcessTimes(h.0, &mut created, &mut exited, &mut kernel, &mut user) } == 0 {
            return None;
        }
        Some((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
    }

    /// The parent pid the process table records for `pid` (it may name a process since ended).
    pub fn parent_of(pid: u32) -> Option<u32> {
        // SAFETY: a process snapshot; the invalid handle is checked.
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap == INVALID_HANDLE_VALUE {
            return None;
        }
        let snap = Handle(snap);
        // SAFETY: an all-zero `PROCESSENTRY32W` is valid; `dwSize` is set before the first call.
        let mut e: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        // SAFETY: `snap` is a live snapshot and `e` a sized entry.
        let mut more = unsafe { Process32FirstW(snap.0, &mut e) } != 0;
        while more {
            if e.th32ProcessID == pid {
                return Some(e.th32ParentProcessID);
            }
            // SAFETY: as above.
            more = unsafe { Process32NextW(snap.0, &mut e) } != 0;
        }
        None
    }
}

/// The start `process_info` reads, alone: on Windows the creation time, without a snapshot of
/// the processes (the orphan sweep's and the accepted peer's start).
#[cfg(windows)]
pub fn process_start(pid: u32) -> Option<u64> {
    windows::creation_time(pid)
}

/// The start `process_info` reads, alone.
#[cfg(not(windows))]
pub fn process_start(pid: u32) -> Option<u64> {
    process_info(pid).map(|p| p.start)
}

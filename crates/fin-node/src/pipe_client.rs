//! `PipeClient`: the console's end of finisherd's named pipe on Windows (CTRL-2), the napi
//! twin of `fin`'s `pipe_client.rs` (5A Task 11, spec §4.3).
//!
//! - **`SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION`:** whoever holds the pipe may learn
//!   who connected but never act as the console's user. Node's `net.connect` opens a pipe at
//!   the default `SecurityImpersonation` level, so a squatter could impersonate the owner
//!   before the handshake refuses it.
//! - **Access:** `GENERIC_READ | FILE_WRITE_DATA`, as `fin` (no `FILE_CREATE_PIPE_INSTANCE`).
//! - **Overlapped:** a read and a write may be outstanding at once (a synchronous handle would
//!   serialise them, and a waiting read would hold every write back). Each runs on a thread of
//!   its own and waits for its completion; `close` cancels what is outstanding.
//! - **Busy:** every instance taken waits in `WaitNamedPipeW` until `waitMs` has passed.
//!
//! Elsewhere the constructor fails with `PIPE_UNSUPPORTED` (Unix keeps its socket).

use fin_core::CoreError;
use napi::bindgen_prelude::*;
use napi_derive::napi;

use crate::{guarded, reject};

/// `GENERIC_READ | FILE_WRITE_DATA`.
pub const OPEN_ACCESS: u32 = 0x8000_0000 | 0x0000_0002;
/// `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION | FILE_FLAG_OVERLAPPED`.
pub const OPEN_FLAGS: u32 = 0x0010_0000 | 0x0001_0000 | 0x4000_0000;
const DEFAULT_WAIT_MS: u32 = 2_000;

/// What `CreateFileW` is given (tests check it on every platform).
#[napi(object)]
pub struct PipeOpenFlags {
    pub access: u32,
    pub flags: u32,
}

/// The access and flags the console opens finisherd's pipe with.
#[napi]
pub fn pipe_client_open_flags() -> PipeOpenFlags {
    PipeOpenFlags {
        access: OPEN_ACCESS,
        flags: OPEN_FLAGS,
    }
}

#[napi]
pub struct PipeClient {
    #[cfg(windows)]
    conn: std::sync::Arc<imp::Conn>,
}

fn io_reject(e: &std::io::Error) -> Error {
    let code = match e.raw_os_error() {
        // ERROR_FILE_NOT_FOUND: nothing listens on that name.
        Some(2) => "PIPE_NOT_FOUND",
        Some(109 | 232 | 233) => "ERROR_BROKEN_PIPE",
        _ if e.kind() == std::io::ErrorKind::TimedOut => "PIPE_BUSY",
        _ => "IO_ERROR",
    };
    reject(CoreError::new(code, format!("pipe I/O failed: {e}")))
}

#[napi]
impl PipeClient {
    /// Opens the client end of `path` (`\\.\pipe\…`), waiting at most `waitMs` (default
    /// 2,000) for a free instance. Throws `PIPE_NOT_FOUND`, `PIPE_BUSY`, `IO_ERROR`, or
    /// `PIPE_UNSUPPORTED` off Windows.
    #[napi(constructor, catch_unwind)]
    pub fn new(path: String, wait_ms: Option<u32>) -> Result<Self> {
        guarded(
            || imp::open(&path, wait_ms.unwrap_or(DEFAULT_WAIT_MS)),
            || {},
        )
    }

    /// The next bytes (at most 64 KiB), or `null` once the server closed the pipe.
    #[napi(catch_unwind, ts_return_type = "Promise<Buffer | null>")]
    pub fn read<'e>(&self, env: &'e Env) -> Result<Object<'e>> {
        let (deferred, promise) = env.create_deferred::<Option<Buffer>, _>()?;
        imp::read(
            self,
            Box::new(move |r| match r {
                Ok(data) => deferred.resolve(move |_| Ok(data.map(Buffer::from))),
                Err(e) => deferred.reject(io_reject(&e)),
            }),
        );
        Ok(promise)
    }

    /// Resolves once all of `data` is in the pipe.
    #[napi(catch_unwind, ts_return_type = "Promise<void>")]
    pub fn write<'e>(&self, env: &'e Env, data: Buffer) -> Result<Object<'e>> {
        let (deferred, promise) = env.create_deferred::<(), _>()?;
        imp::write(
            self,
            data.to_vec(),
            Box::new(move |r| match r {
                Ok(()) => deferred.resolve(|_| Ok(())),
                Err(e) => deferred.reject(io_reject(&e)),
            }),
        );
        Ok(promise)
    }

    /// Cancels what is outstanding (a read then resolves `null`) and closes the handle once
    /// nothing uses it. Idempotent.
    #[napi(catch_unwind)]
    pub fn close(&self) {
        imp::close(self);
    }
}

type ReadDone = Box<dyn FnOnce(std::io::Result<Option<Vec<u8>>>) + Send>;
type WriteDone = Box<dyn FnOnce(std::io::Result<()>) + Send>;

#[cfg(windows)]
mod imp {
    use std::io;
    use std::mem::zeroed;
    use std::ptr::{null, null_mut};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_OPERATION_ABORTED,
        ERROR_PIPE_BUSY, ERROR_PIPE_NOT_CONNECTED, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, OPEN_EXISTING, ReadFile, WriteFile,
    };
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::System::Pipes::WaitNamedPipeW;
    use windows_sys::Win32::System::Threading::CreateEventW;

    use super::*;

    const READ_CHUNK: usize = 64 * 1024;

    /// The open handle; closed when the last user (the client, an outstanding op) drops it.
    pub struct Conn {
        handle: HANDLE,
        closed: AtomicBool,
    }

    // SAFETY: a pipe handle may be used from any thread; overlapped ops are independent.
    unsafe impl Send for Conn {}
    // SAFETY: as above.
    unsafe impl Sync for Conn {}

    impl Drop for Conn {
        fn drop(&mut self) {
            // SAFETY: this `Conn` owns the handle, and no op holds it any more.
            unsafe { CloseHandle(self.handle) };
        }
    }

    pub fn open(path: &str, wait_ms: u32) -> Result<PipeClient> {
        let name: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let until = Instant::now() + Duration::from_millis(u64::from(wait_ms));
        loop {
            // SAFETY: `name` is NUL-terminated; no security attributes or template.
            let h = unsafe {
                CreateFileW(
                    name.as_ptr(),
                    OPEN_ACCESS,
                    0,
                    null(),
                    OPEN_EXISTING,
                    OPEN_FLAGS,
                    null_mut(),
                )
            };
            if h != INVALID_HANDLE_VALUE {
                return Ok(PipeClient {
                    conn: Arc::new(Conn {
                        handle: h,
                        closed: AtomicBool::new(false),
                    }),
                });
            }
            let e = io::Error::last_os_error();
            if e.raw_os_error() != Some(ERROR_PIPE_BUSY as i32) {
                return Err(io_reject(&e));
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io_reject(&io::ErrorKind::TimedOut.into()));
            }
            let ms = u32::try_from(left.as_millis()).unwrap_or(u32::MAX).max(1);
            // SAFETY: as above; a false return loops back to `CreateFileW`, which says why.
            unsafe { WaitNamedPipeW(name.as_ptr(), ms) };
        }
    }

    /// The end of the server's stream (it closed, or `close` cancelled the op).
    fn is_end(code: u32) -> bool {
        matches!(
            code,
            ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED | ERROR_NO_DATA | ERROR_OPERATION_ABORTED
        )
    }

    /// Runs one overlapped op (`start` issues it) to its end: the bytes moved, or the error.
    fn overlapped(
        conn: &Conn,
        start: impl FnOnce(*mut OVERLAPPED) -> i32,
    ) -> std::result::Result<u32, u32> {
        // SAFETY: a manual-reset event with no name, closed below.
        let event = unsafe { CreateEventW(null(), 1, 0, null()) };
        if event.is_null() {
            // SAFETY: reads this thread's last error.
            return Err(unsafe { GetLastError() });
        }
        // SAFETY: a zeroed OVERLAPPED is valid; it lives on this thread until the op ends.
        let mut ov: OVERLAPPED = unsafe { zeroed() };
        ov.hEvent = event;
        let mut moved = 0u32;
        let started = start(&mut ov) != 0;
        // SAFETY: reads this thread's last error.
        let pending = !started && unsafe { GetLastError() } == ERROR_IO_PENDING;
        let r = if started || pending {
            // SAFETY: waits for this op, whose OVERLAPPED is `ov`, to end.
            unsafe { GetOverlappedResult(conn.handle, &ov, &mut moved, 1) }
        } else {
            0
        };
        // SAFETY: reads this thread's last error (the start's or the wait's).
        let err = if r == 0 { unsafe { GetLastError() } } else { 0 };
        // SAFETY: the op ended (or never started); nothing waits on the event any more.
        unsafe { CloseHandle(event) };
        if r == 0 { Err(err) } else { Ok(moved) }
    }

    pub fn read(c: &PipeClient, done: ReadDone) {
        let conn = c.conn.clone();
        std::thread::spawn(move || {
            if conn.closed.load(Ordering::Acquire) {
                return done(Ok(None));
            }
            let mut buf = vec![0u8; READ_CHUNK];
            let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
            let ptr = buf.as_mut_ptr();
            // SAFETY: `buf` outlives the op, which `overlapped` waits for.
            match overlapped(&conn, |ov| unsafe {
                ReadFile(conn.handle, ptr, len, null_mut(), ov)
            }) {
                Ok(0) if conn.closed.load(Ordering::Acquire) => done(Ok(None)),
                Ok(n) => {
                    buf.truncate(n as usize);
                    done(Ok(Some(buf)));
                }
                Err(e) if is_end(e) => done(Ok(None)),
                Err(e) => done(Err(io::Error::from_raw_os_error(e as i32))),
            }
        });
    }

    pub fn write(c: &PipeClient, data: Vec<u8>, done: WriteDone) {
        let conn = c.conn.clone();
        std::thread::spawn(move || {
            let mut at = 0usize;
            while at < data.len() {
                if conn.closed.load(Ordering::Acquire) {
                    return done(Err(io::ErrorKind::BrokenPipe.into()));
                }
                let rest = &data[at..];
                let len = u32::try_from(rest.len()).unwrap_or(u32::MAX);
                let ptr = rest.as_ptr();
                // SAFETY: `data` outlives the op, which `overlapped` waits for.
                match overlapped(&conn, |ov| unsafe {
                    WriteFile(conn.handle, ptr, len, null_mut(), ov)
                }) {
                    Ok(n) => at += n as usize,
                    Err(e) => return done(Err(io::Error::from_raw_os_error(e as i32))),
                }
            }
            done(Ok(()));
        });
    }

    pub fn close(c: &PipeClient) {
        if c.conn.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        // SAFETY: cancels every op outstanding on the handle; each thread then sees its end
        // and drops its reference, and the last one closes the handle.
        unsafe { CancelIoEx(c.conn.handle, null()) };
    }
}

#[cfg(not(windows))]
mod imp {
    use serde_json::json;

    use super::*;

    pub fn open(path: &str, _wait_ms: u32) -> Result<PipeClient> {
        Err(reject(
            CoreError::new("PIPE_UNSUPPORTED", "named pipes exist only on Windows")
                .with_details(json!({ "pipe": path })),
        ))
    }

    // A `PipeClient` cannot be made here, so the rest is never reached.
    pub fn read(_: &PipeClient, done: ReadDone) {
        done(Ok(None));
    }
    pub fn write(_: &PipeClient, _: Vec<u8>, done: WriteDone) {
        done(Err(std::io::ErrorKind::BrokenPipe.into()));
    }
    pub fn close(_: &PipeClient) {}
}

// The flags, checked where the crate builds (its lib has no unit tests: napi resolves only
// inside Node). SECURITY_SQOS_PRESENT with the level SECURITY_IDENTIFICATION (1 << 16), never
// SECURITY_IMPERSONATION (2 << 16) or SECURITY_DELEGATION (3 << 16); overlapped; no
// FILE_APPEND_DATA (FILE_CREATE_PIPE_INSTANCE on a pipe) and no GENERIC_WRITE.
const _: () = assert!(OPEN_FLAGS & 0x0010_0000 != 0);
const _: () = assert!(OPEN_FLAGS & 0x0003_0000 == 0x0001_0000);
const _: () = assert!(OPEN_FLAGS & 0x4000_0000 != 0);
const _: () = assert!(OPEN_ACCESS & 0x0000_0004 == 0 && OPEN_ACCESS & 0x4000_0000 == 0);
#[cfg(windows)]
const _: () = {
    use windows_sys::Win32::Foundation::GENERIC_READ;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_OVERLAPPED, FILE_WRITE_DATA, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    };
    assert!(OPEN_FLAGS == SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION | FILE_FLAG_OVERLAPPED);
    assert!(OPEN_ACCESS == GENERIC_READ | FILE_WRITE_DATA);
};

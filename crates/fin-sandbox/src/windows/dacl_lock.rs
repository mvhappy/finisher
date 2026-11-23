//! One DACL writer at a time across the logon session (#454): every read-modify-write of a
//! file's DACL in [`super::acl`] holds the named mutex [`NAME`] for its read, merge and write.
//! Each server has its own ACL broker, whose path lock is in-process, so two servers (or two
//! test workers) granting on one shared file, such as the runtime, would otherwise interleave
//! and lose an ACE. One mutex for every path, because a grant that inherits rewrites its
//! descendants' DACLs too.
//!
//! - The mutex is thread-owned: taken and released inside one synchronous call.
//! - An abandoned mutex (its holder died) counts as taken: each DACL write is one atomic set,
//!   and the broker's log replays an operation not marked done.
//! - A mutex that cannot be created or opened fails the operation: never unlocked.
//! - **Residual:** `Local\` covers one logon session; a writer in another session (a service,
//!   another user) is guarded only by the read's retry ([`super::acl`]).

use std::io;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, INFINITE, ReleaseMutex, WaitForSingleObject,
};

use super::sid::wide;

/// The mutex's name, in this logon session's namespace.
pub const NAME: &str = r"Local\finisher-acl-dacl";

/// Held while it lives.
pub struct Held(HANDLE);

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: a mutex handle this thread owns, released and closed once.
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}

/// Waits for the session's DACL mutex (no timeout: an inheriting grant on a large tree holds
/// it while Windows propagates).
pub fn take() -> io::Result<Held> {
    let name = wide(NAME);
    // SAFETY: a NUL-terminated name; default security; not initially owned.
    let h = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if h.is_null() {
        let e = io::Error::last_os_error();
        return Err(io::Error::new(
            e.kind(),
            format!("the DACL mutex {NAME}: {e}"),
        ));
    }
    // SAFETY: the handle just opened.
    match unsafe { WaitForSingleObject(h, INFINITE) } {
        WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Held(h)),
        _ => {
            let e = io::Error::last_os_error();
            // SAFETY: the handle just opened, not owned.
            unsafe { CloseHandle(h) };
            Err(io::Error::new(
                e.kind(),
                format!("the DACL mutex {NAME}: {e}"),
            ))
        }
    }
}

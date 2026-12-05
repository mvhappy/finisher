//! The pipes of a [`crate::ProcessTree`] child, made as std's own `Command` makes its piped
//! stdio (`anon_pipe` in std's Windows `pipe.rs`).
//!
//! Our end is the server end of a uniquely named pipe opened with `FILE_FLAG_OVERLAPPED`, because
//! std's `ChildStdin`, `ChildStdout` and `ChildStderr` do their I/O with `ReadFileEx` /
//! `WriteFileEx` and an alertable wait, which needs an asynchronous handle (their
//! `From<OwnedHandle>` requires one). The child's end is the client end, opened synchronously
//! (most programs expect a synchronous stdio handle), with no sharing. Both buffers are 64 KiB.
//! The child's write ends (its stdout and stderr) also get `FILE_READ_ATTRIBUTES`, as std gives
//! them, so a native program can query them (`GetNamedPipeInfo`, `GetFileType` checks).
//! Neither end is inheritable here: the child's end reaches it through the spawn broker.
//!
//! **Name squatting is not defended against, as std does not.** Another local process of the
//! user could create a pipe of the next name first; `FILE_FLAG_FIRST_PIPE_INSTANCE` then fails
//! the creation (we retry a fresh name, then give up) and the client end is opened on our own
//! instance by name, so the worst outcome is a failed spawn. The names carry our pid, a counter
//! and a random nonce; they are not a security boundary, and a process that can run as the user
//! can already interfere with the user's processes.

use std::io;
use std::os::windows::io::OwnedHandle;
use std::sync::atomic::{AtomicU64, Ordering};

use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, GENERIC_READ, GENERIC_WRITE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED,
    FILE_READ_ATTRIBUTES, OPEN_EXISTING, PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND,
    SECURITY_ANONYMOUS, SECURITY_SQOS_PRESENT,
};
use windows_sys::Win32::System::Pipes::{
    CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;

use super::owned;

/// std's capacity: a typical Linux pipe's.
const CAPACITY: u32 = 64 * 1024;

/// A pipe whose server end is ours and asynchronous, and whose client end is the child's:
/// `(ours, theirs)`. `ours_readable`: we read it (the child's stdout or stderr); otherwise we
/// write it (the child's stdin).
pub(crate) fn pipe(ours_readable: bool) -> io::Result<(OwnedHandle, OwnedHandle)> {
    static N: AtomicU64 = AtomicU64::new(0);
    let mut tries = 0;
    let (ours, name) = loop {
        tries += 1;
        let name = format!(
            r"\\.\pipe\fin-tree.{}.{}.{}",
            // SAFETY: no preconditions.
            unsafe { GetCurrentProcessId() },
            N.fetch_add(1, Ordering::Relaxed),
            nonce(),
        );
        let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        let access = if ours_readable {
            PIPE_ACCESS_INBOUND
        } else {
            PIPE_ACCESS_OUTBOUND
        };
        // SAFETY: `wide` is NUL-terminated; no security attributes (not inheritable).
        let h = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                access | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                CAPACITY,
                CAPACITY,
                0,
                std::ptr::null(),
            )
        };
        match owned(h) {
            Ok(h) => break (h, wide),
            // The name is taken (FILE_FLAG_FIRST_PIPE_INSTANCE): try another, as std does.
            Err(e) if e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) && tries < 10 => {}
            Err(e) => return Err(e),
        }
    };
    let access = if ours_readable {
        GENERIC_WRITE | FILE_READ_ATTRIBUTES
    } else {
        GENERIC_READ
    };
    // SAFETY: `name` is NUL-terminated; no sharing and no security attributes.
    let theirs = unsafe {
        CreateFileW(
            name.as_ptr(),
            access,
            0,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL | SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS,
            std::ptr::null_mut(),
        )
    };
    Ok((ours, owned(theirs)?))
}

/// A value that differs between processes and calls, for the pipe's name.
fn nonce() -> u64 {
    use std::hash::{BuildHasher as _, RandomState};
    RandomState::new().hash_one(std::time::SystemTime::now())
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Pipes::GetNamedPipeInfo;

    use super::super::raw;
    use super::*;

    /// The child's write end answers `GetNamedPipeInfo` (it needs `FILE_READ_ATTRIBUTES`).
    #[test]
    fn the_childs_write_end_can_be_queried() {
        let (_ours, theirs) = pipe(true).unwrap();
        // Each `GetNamedPipeInfo` needs `GENERIC_READ` or `FILE_READ_ATTRIBUTES`; this end is write-only.
        let (mut flags, mut out, mut inb, mut max) = (0u32, 0u32, 0u32, 0u32);
        // SAFETY: a pipe handle we own; every out-pointer is valid.
        let ok =
            unsafe { GetNamedPipeInfo(raw(&theirs), &mut flags, &mut out, &mut inb, &mut max) };
        assert_ne!(ok, 0, "{}", io::Error::last_os_error());
    }
}

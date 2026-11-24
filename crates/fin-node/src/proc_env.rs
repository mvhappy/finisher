//! A process's environment, read structurally (issue #527): the marked sweep
//! (`apps/finisherd/src/sandbox/marked-sweep.ts`) matches a sandbox's marker against environment
//! entries only, never against arguments. Linux reads `/proc/<pid>/environ` itself; on macOS
//! `ps -E` prints argv and environment in one column, so this reads `sysctl(KERN_PROCARGS2)`
//! and splits it.
//!
//! - [`parse_procargs2`]: the buffer's layout is `argc` (a native `i32`), the executable's path
//!   and its NUL, NUL padding, `argc` arguments, then the environment, each NUL-terminated; the
//!   environment ends at an empty string or the buffer's end. Pure, on every OS (the tests feed it
//!   synthetic buffers). Every argument is consumed as one (an empty one too) before any entry
//!   counts as the environment, so an argument never reads as an entry. The one ambiguity, a
//!   leading empty argument taken for padding, shifts the other way: the first entry then reads
//!   as an argument (a miss, never a false hit); so does an entry after an empty one, and an
//!   unterminated last string is dropped.
//! - [`process_environment`] (macOS): `None` for a process that is not ours to read: another
//!   user's (`EPERM`, or `EINVAL` as the kernel reports it), one gone (`ESRCH`), a zombie
//!   (`EINVAL`); an error for anything else (the caller scans again).
//!   macOS 27 leaves the environment out for Apple's platform binaries (`/bin/sleep`, even a
//!   child's): their buffer ends after the arguments, an empty environment (a miss, never a hit).
//!   After the environment the kernel pads with NULs, then its own `key=value` strings
//!   (`ptr_munge=`, `executable_file=`…): the empty string ends the environment before them.
//! - [`process_ids`] (macOS): every pid (`proc_listallpids`); a list that fills its buffer is
//!   listed again with more room ([`list_with_room`]), and an error if it keeps filling it.
//!
//! napi-free: `tests/proc_env.rs` includes it by path; `lib.rs` binds it.

// Elsewhere only the parser's tests and the macOS reads use these (the napi stubs answer
// "unsupported"), so they are dead code there.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

/// What `KERN_PROCARGS2` holds for one process (module docs), as bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcArgs {
    pub exec_path: Vec<u8>,
    pub argv: Vec<Vec<u8>>,
    pub env: Vec<Vec<u8>>,
}

/// Splits a `KERN_PROCARGS2` buffer (module docs); `None` when it is too short for its `argc`.
pub fn parse_procargs2(buf: &[u8]) -> Option<ProcArgs> {
    let argc = i32::from_ne_bytes(buf.get(..4)?.try_into().ok()?);
    let argc = usize::try_from(argc).ok()?;
    let mut rest = &buf[4..];
    let (exec_path, after) = terminated(rest)?;
    rest = after;
    // The padding after the path (the next argument starts at the first non-NUL byte).
    while let [0, tail @ ..] = rest {
        rest = tail;
    }
    let mut argv = Vec::with_capacity(argc.min(4096));
    for _ in 0..argc {
        let (arg, after) = terminated(rest)?;
        argv.push(arg.to_vec());
        rest = after;
    }
    let mut env = Vec::new();
    while let Some((entry, after)) = terminated(rest) {
        if entry.is_empty() {
            break;
        }
        env.push(entry.to_vec());
        rest = after;
    }
    Some(ProcArgs {
        exec_path: exec_path.to_vec(),
        argv,
        env,
    })
}

/// The string at the start of `buf` up to its NUL, and what follows the NUL; `None` unterminated.
fn terminated(buf: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = buf.iter().position(|b| *b == 0)?;
    Some((&buf[..end], &buf[end + 1..]))
}

/// The environment of process `pid` (module docs); `Ok(None)` when it is not ours to read.
#[cfg(target_os = "macos")]
pub fn process_environment(pid: u32) -> std::io::Result<Option<Vec<Vec<u8>>>> {
    let Ok(pid) = libc::c_int::try_from(pid) else {
        return Ok(None);
    };
    if pid <= 0 {
        return Ok(None);
    }
    let mut size = argmax()?;
    let mut buf = vec![0u8; size];
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    // SAFETY: `mib` names three levels; the kernel writes at most `size` bytes into `buf` and
    // stores the length it wrote in `size`.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            buf.as_mut_ptr().cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        let e = std::io::Error::last_os_error();
        return match e.raw_os_error() {
            Some(libc::EPERM | libc::ESRCH | libc::EINVAL) => Ok(None),
            _ => Err(e),
        };
    }
    buf.truncate(size);
    parse_procargs2(&buf)
        .map(|a| Some(a.env))
        .ok_or_else(|| std::io::Error::other("the process arguments are truncated"))
}

/// The most bytes `KERN_PROCARGS2` returns (`KERN_ARGMAX`).
#[cfg(target_os = "macos")]
fn argmax() -> std::io::Result<usize> {
    let mut max: libc::c_int = 0;
    let mut size = std::mem::size_of::<libc::c_int>();
    let mut mib = [libc::CTL_KERN, libc::KERN_ARGMAX];
    // SAFETY: `max` is a `c_int` and `size` its size.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            2,
            (&raw mut max).cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return Err(std::io::Error::last_os_error());
    }
    usize::try_from(max)
        .ok()
        .filter(|m| *m > 0)
        .ok_or_else(|| std::io::Error::other("KERN_ARGMAX is not positive"))
}

/// Every process's pid (`proc_listallpids`), in the order the kernel lists them.
#[cfg(target_os = "macos")]
pub fn process_ids() -> std::io::Result<Vec<u32>> {
    // SAFETY: a null buffer asks only for the count.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if count < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // Room for processes started since the count.
    let slots = usize::try_from(count).unwrap_or(0) + 256;
    list_with_room(slots, |pids| {
        let bytes = libc::c_int::try_from(std::mem::size_of_val(pids))
            .map_err(|_| std::io::Error::other("too many processes"))?;
        // SAFETY: the kernel writes at most `bytes` bytes of pids into `pids`.
        let got = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
        usize::try_from(got).map_err(|_| std::io::Error::last_os_error())
    })
}

/// How many times [`list_with_room`] lists before it gives up.
pub const LIST_ATTEMPTS: usize = 4;

/// The positive pids `list` writes into a buffer of `slots` (it returns how many it wrote). A
/// full buffer may have cut the list short (processes started since the count), so it lists
/// again with twice the room; still full after [`LIST_ATTEMPTS`], an error: the caller's scan is
/// incomplete, never a short list.
pub fn list_with_room(
    mut slots: usize,
    mut list: impl FnMut(&mut [i32]) -> std::io::Result<usize>,
) -> std::io::Result<Vec<u32>> {
    for _ in 0..LIST_ATTEMPTS {
        let mut pids = vec![0i32; slots.max(1)];
        let got = list(&mut pids)?;
        if got < pids.len() {
            pids.truncate(got);
            return Ok(pids
                .into_iter()
                .filter_map(|p| u32::try_from(p).ok().filter(|p| *p > 0))
                .collect());
        }
        slots = pids.len().saturating_mul(2);
    }
    Err(std::io::Error::other(
        "the process list kept filling its buffer",
    ))
}

/// Read on macOS only (Linux has `/proc/<pid>/environ`).
#[cfg(not(target_os = "macos"))]
pub fn process_environment(_pid: u32) -> std::io::Result<Option<Vec<Vec<u8>>>> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "a process environment is read here on macOS only",
    ))
}

/// Listed on macOS only (Linux lists `/proc`).
#[cfg(not(target_os = "macos"))]
pub fn process_ids() -> std::io::Result<Vec<u32>> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "processes are listed here on macOS only",
    ))
}

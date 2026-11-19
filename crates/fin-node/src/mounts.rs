//! The host's mount points (review 7D codexo-16 A1), for the CLI-home guard's search check: a
//! search crosses every mount in its tree, so `finisherd` judges each mount point inside a
//! searched folder by identity. macOS: each mount's `f_mntonname` from `getfsstat(MNT_NOWAIT)`
//! (no statfs round trip to a remote file system). `finisherd` reads Linux's table itself
//! (`/proc/self/mountinfo`) and Windows needs none, so elsewhere this is `Unsupported`. napi-free:
//! `tests/mounts.rs` includes it by path.

/// Every mount point of this host (macOS), or why not.
#[cfg(target_os = "macos")]
pub fn mount_points_of_host() -> std::io::Result<Vec<String>> {
    use std::ffi::CStr;
    // SAFETY: a null buffer with size 0 only counts the mounts.
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    if count < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // The table can grow between the two calls: room for a few more, then what came back.
    let mut buf: Vec<libc::statfs> = Vec::with_capacity(usize::try_from(count).unwrap_or(0) + 16);
    let bytes = libc::c_int::try_from(buf.capacity() * std::mem::size_of::<libc::statfs>())
        .map_err(|_| std::io::Error::other("mount table too large"))?;
    // SAFETY: the kernel writes at most `bytes` bytes of `statfs` records into this capacity.
    let got = unsafe { libc::getfsstat(buf.as_mut_ptr(), bytes, libc::MNT_NOWAIT) };
    if got < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: `getfsstat` filled `got` records, never more than the capacity it was given.
    unsafe { buf.set_len(usize::try_from(got).unwrap_or(0).min(buf.capacity())) };
    Ok(buf
        .iter()
        // SAFETY: `f_mntonname` is a NUL-terminated C string the kernel wrote.
        .map(|s| {
            unsafe { CStr::from_ptr(s.f_mntonname.as_ptr()) }
                .to_string_lossy()
                .into_owned()
        })
        .collect())
}

/// Every mount point of this host (macOS only), or why not.
#[cfg(not(target_os = "macos"))]
pub fn mount_points_of_host() -> std::io::Result<Vec<String>> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "only macOS's table is read here",
    ))
}

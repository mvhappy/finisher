//! A path's own extended ACL on macOS (reviews of f8ae69812 and ec8451e37 on #874): the CLI trust
//! check (`apps/finisherd/src/sandbox/acl.ts`) must tell a path with no ACL from one whose ACL
//! cannot be read, which `ls -le` does not (it prints nothing when the read fails), and must know
//! the ACL is the one of the file it checked. So the path is opened once, without following a link
//! and without needing read access (`O_EVTONLY|O_SYMLINK`: a link's own node), and that descriptor
//! gives both its status (device and inode, which the caller compares with its own) and its ACL
//! (`acl_get_fd_np`; `ENOENT` there can only mean none). Each entry is returned as read: its tag
//! (`ACL_EXTENDED_ALLOW` 1, `ACL_EXTENDED_DENY` 2, anything else as it is), its qualifier's UUID
//! (`None` when it has none) and its whole permission mask (`acl_get_permset_mask_np`, so a bit
//! the caller does not know is seen). Any failure, and more entries than macOS allows, is an error.
//!
//! napi-free; `lib.rs` binds it.

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

/// One entry of a path's extended ACL, as read (module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AclRecord {
    pub tag: u32,
    pub qualifier: Option<String>,
    pub perms: u64,
}

/// A path's own node and its extended ACL, from one open descriptor (module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathAcl {
    pub dev: u64,
    pub ino: u64,
    pub entries: Vec<AclRecord>,
}

/// More entries than any ACL holds (macOS's `ACL_MAX_ENTRIES` is 128).
const MAX_ENTRIES: usize = 1024;

/// `bytes` (a `guid_t`) as an upper-case UUID.
pub fn uuid_text(bytes: &[u8; 16]) -> String {
    let h: String = bytes.iter().map(|b| format!("{b:02X}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

#[cfg(target_os = "macos")]
mod sys {
    use std::ffi::{c_int, c_void};

    pub type Acl = *mut c_void;
    pub type AclEntry = *mut c_void;
    pub type AclPermset = *mut c_void;
    pub const ACL_TYPE_EXTENDED: u32 = 0x0000_0100;
    pub const ACL_FIRST_ENTRY: c_int = 0;
    pub const ACL_NEXT_ENTRY: c_int = -1;

    unsafe extern "C" {
        pub fn acl_get_fd_np(fd: c_int, ty: u32) -> Acl;
        pub fn acl_get_entry(acl: Acl, entry_id: c_int, entry: *mut AclEntry) -> c_int;
        pub fn acl_get_tag_type(entry: AclEntry, tag: *mut u32) -> c_int;
        pub fn acl_get_qualifier(entry: AclEntry) -> *mut c_void;
        pub fn acl_get_permset(entry: AclEntry, permset: *mut AclPermset) -> c_int;
        pub fn acl_get_permset_mask_np(entry: AclEntry, mask: *mut u64) -> c_int;
        pub fn acl_free(obj: *mut c_void) -> c_int;
    }

    /// Frees what `acl_get_*` returned when dropped.
    pub struct Freed(pub *mut c_void);
    impl Drop for Freed {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: a non-null object `acl_get_fd_np` or `acl_get_qualifier` returned, freed once.
                unsafe { acl_free(self.0) };
            }
        }
    }

    /// Closes a descriptor when dropped.
    pub struct Fd(pub c_int);
    impl Drop for Fd {
        fn drop(&mut self) {
            // SAFETY: a descriptor this module opened, closed once.
            unsafe { libc::close(self.0) };
        }
    }
}

/// `path`'s own node and extended ACL (module docs).
#[cfg(target_os = "macos")]
pub fn path_acl(path: &str) -> std::io::Result<PathAcl> {
    use std::io::{Error, ErrorKind};
    let c = std::ffi::CString::new(path)
        .map_err(|_| Error::new(ErrorKind::InvalidInput, "the path holds a NUL"))?;
    let flags = libc::O_EVTONLY | libc::O_SYMLINK | libc::O_NONBLOCK | libc::O_CLOEXEC;
    // SAFETY: `c` is a NUL-terminated path; the descriptor is closed by `_fd`.
    let fd = unsafe { libc::open(c.as_ptr(), flags) };
    if fd < 0 {
        return Err(Error::last_os_error());
    }
    let _fd = sys::Fd(fd);
    let mut st = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: `fd` is open and `st` has room for one `stat`.
    if unsafe { libc::fstat(fd, st.as_mut_ptr()) } != 0 {
        return Err(Error::last_os_error());
    }
    // SAFETY: `fstat` succeeded, so `st` is written.
    let st = unsafe { st.assume_init() };
    let node = |entries| PathAcl {
        dev: u64::try_from(st.st_dev).unwrap_or(u64::MAX),
        ino: st.st_ino,
        entries,
    };
    // SAFETY: `fd` is open; the ACL returned is freed by `_acl`.
    let acl = unsafe { sys::acl_get_fd_np(fd, sys::ACL_TYPE_EXTENDED) };
    if acl.is_null() {
        let e = Error::last_os_error();
        // The node is there (its descriptor is open): `ENOENT` is "no extended ACL".
        return if e.raw_os_error() == Some(libc::ENOENT) {
            Ok(node(Vec::new()))
        } else {
            Err(e)
        };
    }
    let _acl = sys::Freed(acl);
    let mut out = Vec::new();
    let mut which = sys::ACL_FIRST_ENTRY;
    loop {
        let mut entry: sys::AclEntry = std::ptr::null_mut();
        // SAFETY: `acl` is live; `entry` receives a pointer into it.
        if unsafe { sys::acl_get_entry(acl, which, &mut entry) } != 0 {
            let e = Error::last_os_error();
            // `EINVAL` past the last entry; anything else is a failed read.
            if e.raw_os_error() == Some(libc::EINVAL) {
                break;
            }
            return Err(e);
        }
        if entry.is_null() {
            return Err(Error::other("the ACL gave an entry that is not there"));
        }
        which = sys::ACL_NEXT_ENTRY;
        if out.len() >= MAX_ENTRIES {
            return Err(Error::other("the ACL has more entries than any ACL holds"));
        }
        let mut tag = 0u32;
        // SAFETY: `entry` is an entry of the live `acl`.
        if unsafe { sys::acl_get_tag_type(entry, &mut tag) } != 0 {
            return Err(Error::last_os_error());
        }
        // SAFETY: as above; the qualifier is a copy (a `guid_t`), freed by `_q`.
        let q = unsafe { sys::acl_get_qualifier(entry) };
        let _q = sys::Freed(q);
        let qualifier = if q.is_null() {
            None
        } else {
            let mut b = [0u8; 16];
            // SAFETY: an extended entry's qualifier is a 16-byte `guid_t`.
            unsafe { std::ptr::copy_nonoverlapping(q.cast::<u8>(), b.as_mut_ptr(), 16) };
            Some(uuid_text(&b))
        };
        let mut set: sys::AclPermset = std::ptr::null_mut();
        // SAFETY: as above.
        if unsafe { sys::acl_get_permset(entry, &mut set) } != 0 || set.is_null() {
            return Err(Error::other("the ACL entry's permissions cannot be read"));
        }
        let mut perms = 0u64;
        // SAFETY: as above; `perms` receives the entry's whole mask.
        if unsafe { sys::acl_get_permset_mask_np(entry, &mut perms) } != 0 {
            return Err(Error::last_os_error());
        }
        out.push(AclRecord {
            tag,
            qualifier,
            perms,
        });
    }
    Ok(node(out))
}

/// macOS only.
#[cfg(not(target_os = "macos"))]
pub fn path_acl(_path: &str) -> std::io::Result<PathAcl> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "a path's ACL is read here on macOS only",
    ))
}

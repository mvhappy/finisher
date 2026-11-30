//! A path's own extended ACL on macOS (`acl_get_link_np`; review of f8ae69812 on #874): the CLI
//! trust check (`apps/finisherd/src/sandbox/acl.ts`) must tell a path with no ACL from one whose
//! ACL cannot be read, which `ls -le` does not (it prints nothing when the read fails). Each entry
//! is returned as read: its tag (`ACL_EXTENDED_ALLOW` 1, `ACL_EXTENDED_DENY` 2, anything else as
//! it is), its qualifier's UUID (`None` when it has none) and its permission bits (`acl_perm_t`).
//! A link's own ACL is read, never its target's. `Ok(empty)` only for a path that is there with no
//! extended ACL (`ENOENT` and the path's own status read); any other failure, a missing path, and
//! more entries than macOS allows, is an error.
//!
//! napi-free; `lib.rs` binds it.

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

/// One entry of a path's extended ACL, as read (module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AclRecord {
    pub tag: u32,
    pub qualifier: Option<String>,
    pub perms: u32,
}

/// The permission bits read (`sys/acl.h`'s `acl_perm_t`, `KAUTH_VNODE_*`): read or list (1),
/// write or add a file (2), execute or search (3), delete (4), append or add a folder (5), delete
/// a child (6), read and write attributes (7, 8) and extended attributes (9, 10), read and write
/// the ACL (11, 12), change the owner (13), synchronize (20).
pub const PERM_BITS: [u32; 14] = [
    1 << 1,
    1 << 2,
    1 << 3,
    1 << 4,
    1 << 5,
    1 << 6,
    1 << 7,
    1 << 8,
    1 << 9,
    1 << 10,
    1 << 11,
    1 << 12,
    1 << 13,
    1 << 20,
];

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
    use std::ffi::{c_char, c_int, c_void};

    pub type Acl = *mut c_void;
    pub type AclEntry = *mut c_void;
    pub type AclPermset = *mut c_void;
    pub const ACL_TYPE_EXTENDED: u32 = 0x0000_0100;
    pub const ACL_FIRST_ENTRY: c_int = 0;
    pub const ACL_NEXT_ENTRY: c_int = -1;

    unsafe extern "C" {
        pub fn acl_get_link_np(path: *const c_char, ty: u32) -> Acl;
        pub fn acl_get_entry(acl: Acl, entry_id: c_int, entry: *mut AclEntry) -> c_int;
        pub fn acl_get_tag_type(entry: AclEntry, tag: *mut u32) -> c_int;
        pub fn acl_get_qualifier(entry: AclEntry) -> *mut c_void;
        pub fn acl_get_permset(entry: AclEntry, permset: *mut AclPermset) -> c_int;
        pub fn acl_get_perm_np(permset: AclPermset, perm: u32) -> c_int;
        pub fn acl_free(obj: *mut c_void) -> c_int;
    }

    /// Frees what `acl_get_*` returned when dropped.
    pub struct Freed(pub *mut c_void);
    impl Drop for Freed {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: a non-null object `acl_get_link_np` or `acl_get_qualifier` returned, freed once.
                unsafe { acl_free(self.0) };
            }
        }
    }
}

/// `path`'s own extended ACL (module docs).
#[cfg(target_os = "macos")]
pub fn path_acl(path: &str) -> std::io::Result<Vec<AclRecord>> {
    use std::io::{Error, ErrorKind};
    let c = std::ffi::CString::new(path)
        .map_err(|_| Error::new(ErrorKind::InvalidInput, "the path holds a NUL"))?;
    // SAFETY: `c` is a NUL-terminated path; the ACL returned is freed by `_acl`.
    let acl = unsafe { sys::acl_get_link_np(c.as_ptr(), sys::ACL_TYPE_EXTENDED) };
    if acl.is_null() {
        let e = Error::last_os_error();
        // `ENOENT` is both "no extended ACL" and "no such file": only a path still there has none.
        if e.raw_os_error() != Some(libc::ENOENT) {
            return Err(e);
        }
        let mut st = std::mem::MaybeUninit::<libc::stat>::uninit();
        // SAFETY: `c` is a NUL-terminated path and `st` has room for one `stat`.
        if unsafe { libc::lstat(c.as_ptr(), st.as_mut_ptr()) } != 0 {
            return Err(Error::last_os_error());
        }
        return Ok(Vec::new());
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
        if unsafe { sys::acl_get_permset(entry, &mut set) } != 0 {
            return Err(Error::last_os_error());
        }
        let mut perms = 0u32;
        for bit in PERM_BITS {
            // SAFETY: `set` is the live entry's permission set.
            match unsafe { sys::acl_get_perm_np(set, bit) } {
                1 => perms |= bit,
                0 => {}
                _ => return Err(Error::last_os_error()),
            }
        }
        out.push(AclRecord {
            tag,
            qualifier,
            perms,
        });
    }
    Ok(out)
}

/// macOS only.
#[cfg(not(target_os = "macos"))]
pub fn path_acl(_path: &str) -> std::io::Result<Vec<AclRecord>> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "a path's ACL is read here on macOS only",
    ))
}

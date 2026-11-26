//! macOS: the system HTTPS proxy from `SCDynamicStoreCopyProxies` (System Settings → Network →
//! Proxies → Secure web proxy, and its bypass list). The automatic proxy configuration (PAC)
//! and credentials kept in the keychain are not used. Plain CoreFoundation FFI, no crate.

use std::ffi::{c_char, c_void};

use super::{OsProxy, macos_proxy};

type CFTypeRef = *const c_void;
type CFIndex = isize;
type CFTypeID = usize;

const UTF8: u32 = 0x0800_0100; // kCFStringEncodingUTF8
const SINT64: CFIndex = 4; // kCFNumberSInt64Type

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: CFTypeRef);
    fn CFGetTypeID(cf: CFTypeRef) -> CFTypeID;
    fn CFStringGetTypeID() -> CFTypeID;
    fn CFNumberGetTypeID() -> CFTypeID;
    fn CFArrayGetTypeID() -> CFTypeID;
    fn CFDictionaryGetTypeID() -> CFTypeID;
    fn CFStringCreateWithBytes(
        alloc: CFTypeRef,
        bytes: *const u8,
        len: CFIndex,
        encoding: u32,
        external: u8,
    ) -> CFTypeRef;
    fn CFStringGetLength(s: CFTypeRef) -> CFIndex;
    fn CFStringGetMaximumSizeForEncoding(len: CFIndex, encoding: u32) -> CFIndex;
    fn CFStringGetCString(s: CFTypeRef, buf: *mut c_char, size: CFIndex, encoding: u32) -> u8;
    fn CFNumberGetValue(n: CFTypeRef, kind: CFIndex, out: *mut c_void) -> u8;
    fn CFArrayGetCount(a: CFTypeRef) -> CFIndex;
    fn CFArrayGetValueAtIndex(a: CFTypeRef, i: CFIndex) -> CFTypeRef;
    fn CFDictionaryGetValue(d: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
}

#[link(name = "SystemConfiguration", kind = "framework")]
unsafe extern "C" {
    fn SCDynamicStoreCopyProxies(store: CFTypeRef) -> CFTypeRef;
}

/// An owned CoreFoundation object, released on drop.
struct Owned(CFTypeRef);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: a non-null object this side created or copied (the Create rule).
        unsafe { CFRelease(self.0) }
    }
}

/// `v` as a string when it is a CFString.
///
/// # Safety
/// `v` is null or a valid CoreFoundation object.
unsafe fn string(v: CFTypeRef) -> Option<String> {
    // SAFETY: a valid object (the caller's contract).
    if v.is_null() || unsafe { CFGetTypeID(v) != CFStringGetTypeID() } {
        return None;
    }
    // SAFETY: `v` is a CFString; the buffer holds the largest UTF-8 form plus the NUL.
    let size = unsafe { CFStringGetMaximumSizeForEncoding(CFStringGetLength(v), UTF8) } + 1;
    let mut buf = vec![0u8; usize::try_from(size).ok()?];
    // SAFETY: `buf` has `size` bytes.
    if unsafe { CFStringGetCString(v, buf.as_mut_ptr().cast(), size, UTF8) } == 0 {
        return None;
    }
    let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    buf.truncate(end);
    String::from_utf8(buf).ok()
}

/// `v` as an integer when it is a CFNumber.
///
/// # Safety
/// `v` is null or a valid CoreFoundation object.
unsafe fn number(v: CFTypeRef) -> Option<i64> {
    // SAFETY: a valid object (the caller's contract).
    if v.is_null() || unsafe { CFGetTypeID(v) != CFNumberGetTypeID() } {
        return None;
    }
    let mut out = 0i64;
    // SAFETY: `v` is a CFNumber and `out` an i64 (kCFNumberSInt64Type).
    (unsafe { CFNumberGetValue(v, SINT64, (&mut out as *mut i64).cast()) } != 0).then_some(out)
}

/// The value for `key` in the dictionary `d` (borrowed: not released).
///
/// # Safety
/// `d` is a valid CFDictionary.
unsafe fn get(d: CFTypeRef, key: &str) -> CFTypeRef {
    // SAFETY: `key`'s bytes are valid for its length; the string is released by `Owned`.
    let k = unsafe {
        CFStringCreateWithBytes(
            std::ptr::null(),
            key.as_ptr(),
            key.len() as CFIndex,
            UTF8,
            0,
        )
    };
    if k.is_null() {
        return std::ptr::null();
    }
    let k = Owned(k);
    // SAFETY: `d` is a dictionary and `k.0` a live CFString.
    unsafe { CFDictionaryGetValue(d, k.0) }
}

pub(super) fn read() -> Result<Option<OsProxy>, String> {
    // SAFETY: a null store asks for the current settings; the result follows the Create rule.
    let d = unsafe { SCDynamicStoreCopyProxies(std::ptr::null()) };
    if d.is_null() {
        return Err("SCDynamicStoreCopyProxies returned no settings".into());
    }
    let d = Owned(d);
    // SAFETY: `d.0` is live for this function; every value read is checked for its type.
    unsafe {
        if CFGetTypeID(d.0) != CFDictionaryGetTypeID() {
            return Err(
                "SCDynamicStoreCopyProxies returned something other than a dictionary".into(),
            );
        }
        let enabled = number(get(d.0, "HTTPSEnable")) == Some(1);
        let host = string(get(d.0, "HTTPSProxy"));
        let port = number(get(d.0, "HTTPSPort"));
        let simple = number(get(d.0, "ExcludeSimpleHostnames")) == Some(1);
        let list = get(d.0, "ExceptionsList");
        let mut exceptions = Vec::new();
        if !list.is_null() && CFGetTypeID(list) == CFArrayGetTypeID() {
            for i in 0..CFArrayGetCount(list) {
                if let Some(s) = string(CFArrayGetValueAtIndex(list, i)) {
                    exceptions.push(s);
                }
            }
        }
        Ok(macos_proxy(enabled, host, port, exceptions, simple))
    }
}

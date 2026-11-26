//! Loading the host's ONNX Runtime library by absolute path and reading the version it reports
//! (plan 8C Decision 12; judge ruling 2026-11-26, option A): `ort` loads with
//! `Library::new` (no Windows search flags) and checks only the minor version, so the SDK maps
//! the library first, `LoadLibraryExW(…, LOAD_WITH_ALTERED_SEARCH_PATH)` on Windows and
//! `dlopen` of the full path elsewhere, asks `OrtGetApiBase()->GetVersionString()`, and only
//! then lets `ort::init_from` open the same path (the loader hands back the module already
//! mapped). The handle is never unloaded: ONNX Runtime's static state outlives any session.

use std::ffi::{CStr, c_char, c_void};
use std::mem::ManuallyDrop;
use std::path::Path;

/// The library's file name under the `runtime:onnxruntime` root for `version`: the name
/// `scripts/fetch-onnxruntime.mjs` places (the basename of the pin's `lib`).
pub fn file_name(version: &str) -> String {
    if cfg!(windows) {
        "onnxruntime.dll".to_owned()
    } else if cfg!(target_os = "macos") {
        format!("libonnxruntime.{version}.dylib")
    } else {
        format!("libonnxruntime.so.{version}")
    }
}

/// `OrtApiBase` of the C API: two function pointers, stable since 1.0.
#[repr(C)]
struct OrtApiBase {
    #[allow(dead_code)] // the layout's first entry; `ort` calls it once `init_from` runs
    get_api: unsafe extern "C" fn(u32) -> *const c_void,
    get_version_string: unsafe extern "C" fn() -> *const c_char,
}

/// Maps the library at the absolute `path`, kept for the process's life, and answers the
/// version it reports.
pub(crate) fn open(path: &Path) -> Result<String, String> {
    if !path.is_absolute() {
        return Err("the library path is not absolute".into());
    }
    #[cfg(windows)]
    let lib = {
        use libloading::os::windows::{LOAD_WITH_ALTERED_SEARCH_PATH, Library};
        // SAFETY: loading runs the library's initialisers; the library is the host's pinned
        // ONNX Runtime, the one the job's context names.
        unsafe { Library::load_with_flags(path, LOAD_WITH_ALTERED_SEARCH_PATH) }
            .map(libloading::Library::from)
    };
    #[cfg(not(windows))]
    let lib = {
        use libloading::os::unix::{Library, RTLD_LOCAL, RTLD_NOW};
        // SAFETY: as above; `dlopen` of the full path, no search.
        unsafe { Library::open(Some(path), RTLD_NOW | RTLD_LOCAL) }.map(libloading::Library::from)
    };
    let lib = lib.map_err(|e| e.to_string())?;
    let version = reported(&lib)?;
    let _ = ManuallyDrop::new(lib);
    Ok(version)
}

fn reported(lib: &libloading::Library) -> Result<String, String> {
    // SAFETY: `OrtGetApiBase` is the C API's entry point, `const OrtApiBase* (void)`.
    let get: libloading::Symbol<'_, unsafe extern "C" fn() -> *const OrtApiBase> =
        unsafe { lib.get(b"OrtGetApiBase\0") }
            .map_err(|_| "the library does not export OrtGetApiBase".to_owned())?;
    // SAFETY: the entry point takes no arguments and returns a static table or null.
    let base = unsafe { get() };
    if base.is_null() {
        return Err("OrtGetApiBase returned null".into());
    }
    // SAFETY: a non-null `OrtApiBase` is a static table whose second entry returns a static,
    // NUL-terminated string.
    let s = unsafe { CStr::from_ptr(((*base).get_version_string)()) };
    s.to_str()
        .map(str::to_owned)
        .map_err(|_| "the library's version string is not UTF-8".to_owned())
}

/// Whether the version the library reports is the one the job's context names: equal, byte
/// for byte (`1.31.0` is not `1.31.1`; the recipe's runtime class is that string).
pub fn version_matches(reported: &str, named: &str) -> bool {
    reported == named
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_version_matches() {
        assert!(version_matches("1.31.0", "1.31.0"));
        for other in ["1.31.1", "1.31", "1.30.0", " 1.31.0", "1.31.0 ", ""] {
            assert!(!version_matches(other, "1.31.0"), "{other:?}");
        }
    }

    #[test]
    fn names_follow_the_pin() {
        let n = file_name("1.31.0");
        assert!(
            [
                "libonnxruntime.so.1.31.0",
                "libonnxruntime.1.31.0.dylib",
                "onnxruntime.dll"
            ]
            .contains(&n.as_str())
        );
    }
}

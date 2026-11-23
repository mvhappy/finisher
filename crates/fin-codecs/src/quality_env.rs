//! The environment a hardware encoder's quality check speaks for (6E Task 30, #285, #391, #392):
//! [`quality_env`] reads, on the worker, the encoder adapter's full driver version and the OS
//! build, and digests them (`fin_media::jobs::env_id`). The capability row carries the digest as
//! `envId`; `finisherd` keys its quality results by it and the export worker recomputes it before
//! it opens a qualified encoder, so a driver or OS update since the check makes it stale. Only
//! the digest leaves this module (owner decision 7: no driver or OS string in a report).
//!
//! - **Windows**: the adapter's user-mode driver version (DXGI's `CheckInterfaceSupport`, all
//!   64 bits: `32.0.32015.7029`, by the binding's LUID) and the OS build with its update build
//!   revision (`HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion` `CurrentBuildNumber` and
//!   `UBR`, #391), else, when the registry cannot be read, `mfplat.dll`'s file version (Media
//!   Foundation's own, which a cumulative update that changes the inbox MFTs moves too).
//! - **macOS**: VideoToolbox ships with the OS: the OS build (`ProductBuildVersion`,
//!   `fin_media::frames::gpu::os_build`) covers the driver.
//! - **Linux**: the kernel's release and version (`/proc/sys/kernel`). VA-API encoders are not
//!   built yet (#18); when they are, their driver's version joins the digest here.
//!
//! A part that cannot be read gives `None`: the row is not qualifiable and exports use software.

use fin_media::jobs::env_id;

use crate::AdapterBinding;

/// The `envId` of an encoder bound to `adapter` (`None` for one bound to none) on this machine:
/// [`env_id`] of its adapter's driver version and the OS build; `None` when either cannot be
/// read.
pub fn quality_env(adapter: Option<AdapterBinding>) -> Option<String> {
    let driver = driver(adapter)?;
    Some(env_id(driver.as_deref(), &os_build()?))
}

/// The adapter's full driver version where the OS build does not cover it (`Some(None)`: no
/// driver part), `None` when it cannot be read.
#[cfg(windows)]
fn driver(adapter: Option<AdapterBinding>) -> Option<Option<String>> {
    let Some(a) = adapter else {
        return Some(None);
    };
    win::umd_version(a.luid?).map(|v| Some(fin_media::jobs::umd_version(v)))
}

#[cfg(not(windows))]
fn driver(_adapter: Option<AdapterBinding>) -> Option<Option<String>> {
    Some(None)
}

#[cfg(windows)]
fn os_build() -> Option<String> {
    win::os_build()
}

#[cfg(target_os = "macos")]
fn os_build() -> Option<String> {
    fin_media::frames::gpu::os_build().map(|b| format!("macos {b}"))
}

#[cfg(target_os = "linux")]
fn os_build() -> Option<String> {
    // OS files, never a library or project path (`scripts/clippy-allow.json`).
    #[allow(clippy::disallowed_methods)]
    let read = |name: &str| std::fs::read_to_string(format!("/proc/sys/kernel/{name}")).ok();
    let (release, version) = (read("osrelease")?, read("version")?);
    let (release, version) = (release.trim(), version.trim());
    (!release.is_empty()).then(|| format!("linux {release} {version}"))
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn os_build() -> Option<String> {
    None
}

/// Windows' facts (`unsafe` FFI, each block with its `SAFETY:` comment).
#[cfg(windows)]
#[allow(unsafe_code)]
mod win {
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    };
    use windows::Win32::System::Registry::{
        HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
    };
    use windows::core::{Interface, PCWSTR, w};

    /// The full user-mode driver version of the adapter `luid` names.
    pub(super) fn umd_version(luid: u64) -> Option<u64> {
        let adapters = crate::mf::sys::adapters().ok()?;
        let (a, _) = adapters.iter().find(|(_, i)| i.luid == luid)?;
        // SAFETY: a live adapter; the IID is a constant. Fails for a driver without D3D10+.
        let v = unsafe { a.CheckInterfaceSupport(&IDXGIDevice::IID) }.ok()?;
        Some(v as u64)
    }

    const CURRENT_VERSION: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");

    /// The OS build and update revision (`22631.4317`), else Media Foundation's file version.
    pub(super) fn os_build() -> Option<String> {
        match (string(w!("CurrentBuildNumber")), dword(w!("UBR"))) {
            (Some(build), Some(ubr)) => Some(format!("windows {build}.{ubr}")),
            _ => mfplat_version().map(|v| format!("mfplat {v}")),
        }
    }

    fn dword(name: PCWSTR) -> Option<u32> {
        let mut value = 0u32;
        let mut size = size_of::<u32>() as u32;
        // SAFETY: a constant key and value name; `value` and `size` are live out-pointers, `size`
        // the bytes `value` holds.
        let r = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                CURRENT_VERSION,
                name,
                RRF_RT_REG_DWORD,
                None,
                Some((&raw mut value).cast()),
                Some(&raw mut size),
            )
        };
        r.is_ok().then_some(value)
    }

    fn string(name: PCWSTR) -> Option<String> {
        let mut buf = [0u16; 64];
        let mut size = size_of_val(&buf) as u32;
        // SAFETY: a constant key and value name; `buf` and `size` are live out-pointers, `size`
        // the bytes `buf` holds (the call fails rather than overrun it, and ends the string with
        // a NUL).
        let r = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                CURRENT_VERSION,
                name,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&raw mut size),
            )
        };
        if r.is_err() {
            return None;
        }
        let units = &buf[..(size as usize / 2).min(buf.len())];
        let text = String::from_utf16(units).ok()?;
        let text = text.trim_end_matches('\0').trim();
        (!text.is_empty() && text.len() <= 32).then(|| text.to_string())
    }

    /// `mfplat.dll`'s file version (`10.0.22621.4317`), from its version resource.
    fn mfplat_version() -> Option<String> {
        let file = w!("mfplat.dll");
        // SAFETY: a constant file name; no handle is asked for.
        let len = unsafe { GetFileVersionInfoSizeW(file, None) };
        if len == 0 {
            return None;
        }
        let mut data = vec![0u8; len as usize];
        // SAFETY: `data` is a live buffer of `len` bytes.
        unsafe { GetFileVersionInfoW(file, None, len, data.as_mut_ptr().cast()) }.ok()?;
        let mut info: *mut core::ffi::c_void = core::ptr::null_mut();
        let mut size = 0u32;
        // SAFETY: `data` holds the version resource just read; `info` and `size` are live
        // out-pointers, and `info` points into `data` after the call.
        let found = unsafe {
            VerQueryValueW(
                data.as_ptr().cast(),
                w!("\\"),
                &raw mut info,
                &raw mut size,
            )
        };
        if !found.as_bool() || info.is_null() || (size as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        // SAFETY: `info` points at a `VS_FIXEDFILEINFO` inside `data` (size checked above), which
        // outlives this read; it is read unaligned.
        let f = unsafe { info.cast::<VS_FIXEDFILEINFO>().read_unaligned() };
        let v = (u64::from(f.dwFileVersionMS) << 32) | u64::from(f.dwFileVersionLS);
        Some(fin_media::jobs::umd_version(v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn the_os_build_alone_is_the_environment_off_windows() {
        let env = quality_env(None).expect("the OS build reads");
        assert_eq!(env.len(), 16, "{env}");
        assert_eq!(Some(env.clone()), quality_env(None), "stable");
        // No driver part off Windows: an adapter binding changes nothing.
        let bound = AdapterBinding {
            id: fin_media::jobs::AdapterId {
                vendor_id: 0x1002,
                device_id: 0x7550,
                driver_major: Some(32),
            },
            luid: None,
        };
        assert_eq!(quality_env(Some(bound)), Some(env));
    }
}

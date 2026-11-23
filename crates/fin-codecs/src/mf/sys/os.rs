//! The Windows edition, as far as codecs care (plan 6B-1 Task 8): an LTSC edition (Enterprise
//! LTSC and its N, evaluation and IoT forms) has no Microsoft Store, so may lack the Store codec
//! extensions (the report says "may lack" until an LTSC host verifies the list, Task 21).
//!
//! The facts a hardware encoder's quality environment digests (#285, `quality_env.rs`): an
//! adapter's full user-mode driver version and the OS build with its update build revision
//! (the registry's `CurrentBuildNumber` and `UBR`, else the system directory's `mfplat.dll`
//! file version).

use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
};
use windows::Win32::System::Registry::{
    HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::Win32::System::SystemInformation::{
    GetProductInfo, GetSystemDirectoryW, OS_PRODUCT_TYPE, PRODUCT_ENTERPRISE_S,
    PRODUCT_ENTERPRISE_S_EVALUATION, PRODUCT_ENTERPRISE_S_N, PRODUCT_ENTERPRISE_S_N_EVALUATION,
};
use windows::core::{Interface, PCWSTR, w};

/// `PRODUCT_IOTENTERPRISES` and `PRODUCT_IOTENTERPRISESK` (IoT Enterprise LTSC).
const IOT_LTSC: [u32; 2] = [0xBF, 0xCD];

/// Whether this is an LTSC edition.
pub(crate) fn ltsc() -> bool {
    let mut t = OS_PRODUCT_TYPE(0);
    // SAFETY: plain version numbers and a valid out-pointer; Windows 11 reports as 10.0.
    if !unsafe { GetProductInfo(10, 0, 0, 0, &mut t) }.as_bool() {
        return false;
    }
    [
        PRODUCT_ENTERPRISE_S,
        PRODUCT_ENTERPRISE_S_N,
        PRODUCT_ENTERPRISE_S_EVALUATION,
        PRODUCT_ENTERPRISE_S_N_EVALUATION,
    ]
    .contains(&t)
        || IOT_LTSC.contains(&t.0)
}

/// The full user-mode driver version of the adapter `luid` names (none for an adapter DXGI does
/// not list, or a driver without D3D10+).
pub(crate) fn umd_version(luid: u64) -> Option<u64> {
    let adapters = super::d3d::adapters().ok()?;
    let (a, _) = adapters.iter().find(|(_, i)| i.luid == luid)?;
    // SAFETY: a live adapter; the IID is a constant. Fails for a driver without D3D10+.
    let v = unsafe { a.CheckInterfaceSupport(&IDXGIDevice::IID) }.ok()?;
    Some(v as u64)
}

const CURRENT_VERSION: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");

/// The OS build and update revision (`windows 22631.4317`), else Media Foundation's file
/// version (`mfplat 10.0.22621.4317`); `None` when neither reads.
pub(crate) fn os_build() -> Option<String> {
    match (reg_string(w!("CurrentBuildNumber")), reg_dword(w!("UBR"))) {
        (Some(build), Some(ubr)) => Some(format!("windows {build}.{ubr}")),
        _ => mfplat_version().map(|v| format!("mfplat {v}")),
    }
}

fn reg_dword(name: PCWSTR) -> Option<u32> {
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

fn reg_string(name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 64];
    let mut size = size_of_val(&buf) as u32;
    // SAFETY: a constant key and value name; `buf` and `size` are live out-pointers, `size` the
    // bytes `buf` holds (the call fails rather than overrun it, and ends the string with a NUL).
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

/// The system directory's `mfplat.dll` (a full path: never the DLL search path's), as a
/// NUL-ended wide string.
fn mfplat_path() -> Option<Vec<u16>> {
    let mut dir = [0u16; 260];
    // SAFETY: `dir` is a live buffer; the call writes at most its length and answers how many
    // units it wrote (0 on failure, more than the length when it did not fit).
    let n = unsafe { GetSystemDirectoryW(Some(&mut dir)) } as usize;
    if n == 0 || n >= dir.len() {
        return None;
    }
    let mut path = dir[..n].to_vec();
    path.extend("\\mfplat.dll".encode_utf16());
    path.push(0);
    Some(path)
}

/// The system directory's `mfplat.dll` file version (`10.0.22621.4317`), from its version
/// resource.
fn mfplat_version() -> Option<String> {
    let path = mfplat_path()?;
    let file = PCWSTR(path.as_ptr());
    // SAFETY: `file` is a NUL-ended path `path` holds for this call; no handle is asked for.
    let len = unsafe { GetFileVersionInfoSizeW(file, None) };
    if len == 0 {
        return None;
    }
    let mut data = vec![0u8; len as usize];
    // SAFETY: `file` as above; `data` is a live buffer of `len` bytes.
    unsafe { GetFileVersionInfoW(file, None, len, data.as_mut_ptr().cast()) }.ok()?;
    let mut info: *mut core::ffi::c_void = core::ptr::null_mut();
    let mut size = 0u32;
    // SAFETY: `data` holds the version resource just read; `info` and `size` are live
    // out-pointers, and `info` points into `data` after the call.
    let found =
        unsafe { VerQueryValueW(data.as_ptr().cast(), w!("\\"), &raw mut info, &raw mut size) };
    if !found.as_bool() || info.is_null() || (size as usize) < size_of::<VS_FIXEDFILEINFO>() {
        return None;
    }
    // SAFETY: `info` points at a `VS_FIXEDFILEINFO` inside `data` (size checked above), which
    // outlives this read; it is read unaligned.
    let f = unsafe { info.cast::<VS_FIXEDFILEINFO>().read_unaligned() };
    let v = (u64::from(f.dwFileVersionMS) << 32) | u64::from(f.dwFileVersionLS);
    Some(fin_media::jobs::umd_version(v))
}

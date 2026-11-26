//! Windows: the user's Internet Options proxy (`WinHttpGetIEProxyConfigForCurrentUser`), else the
//! machine's WinHTTP proxy (`WinHttpGetDefaultProxyConfiguration`, `netsh winhttp set proxy`).
//! Auto-detection (WPAD) and PAC files are not run: only a static proxy is used.

use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_NAMED_PROXY, WINHTTP_CURRENT_USER_IE_PROXY_CONFIG, WINHTTP_PROXY_INFO,
    WinHttpGetDefaultProxyConfiguration, WinHttpGetIEProxyConfigForCurrentUser,
};
use windows_sys::core::PWSTR;

use super::{OsProxy, windows_bypass, windows_https_server};

/// Copies a WinHTTP-allocated string and frees it (`GlobalFree`, as WinHTTP documents).
///
/// # Safety
/// `p` is null or a NUL-terminated wide string WinHTTP allocated, not used afterwards.
unsafe fn take(p: PWSTR) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let mut n = 0usize;
    // SAFETY: `p` is NUL-terminated (the caller's contract).
    while unsafe { *p.add(n) } != 0 {
        n += 1;
    }
    // SAFETY: `n` wide chars before the NUL are readable.
    let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) });
    // SAFETY: WinHTTP allocated it with GlobalAlloc; it is freed once.
    unsafe { GlobalFree(p.cast()) };
    Some(s)
}

fn proxy(list: Option<String>, bypass: Option<String>, source: &'static str) -> Option<OsProxy> {
    let server = windows_https_server(list.as_deref()?)?;
    Some(OsProxy {
        server,
        bypass: bypass.as_deref().map(windows_bypass).unwrap_or_default(),
        simple: false,
        source,
    })
}

pub(super) fn read() -> Option<OsProxy> {
    let mut ie = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    // SAFETY: a valid out pointer; on success the strings are ours to free (`take`).
    if unsafe { WinHttpGetIEProxyConfigForCurrentUser(&mut ie) } != 0 {
        // SAFETY: each string comes from this call and is taken once.
        let (_auto, list, bypass) = unsafe {
            (
                take(ie.lpszAutoConfigUrl),
                take(ie.lpszProxy),
                take(ie.lpszProxyBypass),
            )
        };
        if let Some(p) = proxy(list, bypass, "the Windows Internet Options proxy settings") {
            return Some(p);
        }
    }
    let mut info = WINHTTP_PROXY_INFO::default();
    // SAFETY: a valid out pointer; on success the strings are ours to free (`take`).
    if unsafe { WinHttpGetDefaultProxyConfiguration(&mut info) } == 0 {
        return None;
    }
    // SAFETY: each string comes from this call and is taken once.
    let (list, bypass) = unsafe { (take(info.lpszProxy), take(info.lpszProxyBypass)) };
    if info.dwAccessType != WINHTTP_ACCESS_TYPE_NAMED_PROXY {
        return None;
    }
    proxy(list, bypass, "the Windows WinHTTP proxy settings")
}

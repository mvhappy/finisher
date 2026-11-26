//! Windows: the user's Internet Options proxy (`WinHttpGetIEProxyConfigForCurrentUser`), else the
//! machine's WinHTTP proxy (`WinHttpGetDefaultProxyConfiguration`, `netsh winhttp set proxy`).
//! Auto-detection (WPAD) and PAC files are not run: only a static proxy is used. A user list
//! without an `https=` entry means direct (the machine's proxy is not consulted then). The
//! user's settings may be missing (`ERROR_FILE_NOT_FOUND`: a service account), and then the
//! machine's decide; any other failure, of either call, fails the fetch rather than going
//! direct.

use windows_sys::Win32::Foundation::{GetLastError, GlobalFree};
use windows_sys::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_NAMED_PROXY, WINHTTP_CURRENT_USER_IE_PROXY_CONFIG, WINHTTP_PROXY_INFO,
    WinHttpGetDefaultProxyConfiguration, WinHttpGetIEProxyConfigForCurrentUser,
};
use windows_sys::core::PWSTR;

use super::{OsProxy, WinList, windows_bypass, windows_ie_failure, windows_list};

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

fn proxy(server: String, bypass: Option<String>, source: &'static str) -> OsProxy {
    OsProxy {
        server,
        bypass: bypass.as_deref().map(windows_bypass).unwrap_or_default(),
        simple: false,
        source,
    }
}

pub(super) fn read() -> Result<Option<OsProxy>, String> {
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
        match windows_list(list.as_deref()) {
            WinList::Proxy(server) => {
                return Ok(Some(proxy(
                    server,
                    bypass,
                    "the Windows Internet Options proxy settings",
                )));
            }
            WinList::Direct => return Ok(None),
            WinList::Unset => {}
        }
    } else {
        // SAFETY: no other call in between; reads this thread's last error.
        windows_ie_failure(unsafe { GetLastError() })?;
    }
    let mut info = WINHTTP_PROXY_INFO::default();
    // SAFETY: a valid out pointer; on success the strings are ours to free (`take`).
    if unsafe { WinHttpGetDefaultProxyConfiguration(&mut info) } == 0 {
        let code = std::io::Error::last_os_error();
        return Err(format!(
            "WinHttpGetDefaultProxyConfiguration failed ({code})"
        ));
    }
    // SAFETY: each string comes from this call and is taken once.
    let (list, bypass) = unsafe { (take(info.lpszProxy), take(info.lpszProxyBypass)) };
    if info.dwAccessType != WINHTTP_ACCESS_TYPE_NAMED_PROXY {
        return Ok(None);
    }
    Ok(match windows_list(list.as_deref()) {
        WinList::Proxy(server) => Some(proxy(server, bypass, "the Windows WinHTTP proxy settings")),
        WinList::Direct | WinList::Unset => None,
    })
}

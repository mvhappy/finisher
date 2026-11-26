//! The OS proxy settings (see the parent module): macOS and Windows; none elsewhere. The
//! readers are thin FFI; what they return is read by the pure functions here.

use super::OsProxy;

#[cfg(target_os = "macos")]
#[path = "os_macos.rs"]
mod imp;
#[cfg(windows)]
#[path = "os_windows.rs"]
mod imp;

/// The OS's HTTPS proxy: `Ok(None)` when none is set, `Err` when the settings could not be
/// read (the fetch then fails rather than going direct).
pub(crate) fn system_proxy() -> Result<Option<OsProxy>, String> {
    #[cfg(any(target_os = "macos", windows))]
    return imp::read();
    #[cfg(not(any(target_os = "macos", windows)))]
    Ok(None)
}

/// What a WinHTTP proxy list says for `https` targets.
#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) enum WinList {
    /// This proxy.
    Proxy(String),
    /// A list is set, without an entry for `https`: direct.
    Direct,
    /// No list.
    Unset,
}

/// `WinHttpGetIEProxyConfigForCurrentUser` failed with `code` (`GetLastError`): `Ok` when it
/// means the user has no Internet Options proxy settings (`ERROR_FILE_NOT_FOUND`, 2, as
/// WinHTTP documents it; a service account), so the machine's settings decide; any other code
/// is settings that could not be read.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn windows_ie_failure(code: u32) -> Result<(), String> {
    const ERROR_FILE_NOT_FOUND: u32 = 2;
    if code == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    Err(format!(
        "WinHttpGetIEProxyConfigForCurrentUser failed ({})",
        std::io::Error::from_raw_os_error(code as i32)
    ))
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn windows_list(list: Option<&str>) -> WinList {
    match list.filter(|l| !l.trim().is_empty()) {
        None => WinList::Unset,
        Some(l) => windows_https_server(l).map_or(WinList::Direct, WinList::Proxy),
    }
}

/// The proxy for `https` targets in a WinHTTP proxy list: one `host:port` for every scheme, or
/// `scheme=host:port` entries separated by `;` or whitespace, of which `https=` is used (a
/// list without one sends `https` direct). An entry may carry its own `http://` or `https://`.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn windows_https_server(list: &str) -> Option<String> {
    let items: Vec<&str> = list
        .split(|c: char| c == ';' || c.is_whitespace())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let per_scheme = |s: &str| s.split_once('=').is_some_and(|(k, _)| !k.contains('/'));
    if !items.iter().any(|s| per_scheme(s)) {
        return items.first().map(|s| s.to_string());
    }
    items.iter().filter(|s| per_scheme(s)).find_map(|s| {
        let (k, v) = s.split_once('=')?;
        (k.trim().eq_ignore_ascii_case("https") && !v.trim().is_empty())
            .then(|| v.trim().to_string())
    })
}

/// A WinHTTP bypass list (`;`- or whitespace-separated; `<local>` and wildcards as is).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn windows_bypass(list: &str) -> Vec<String> {
    list.split(|c: char| c == ';' || c.is_whitespace())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// macOS's HTTPS proxy keys (`HTTPSEnable`, `HTTPSProxy`, `HTTPSPort`, `ExceptionsList`,
/// `ExcludeSimpleHostnames`), read from the dictionary.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn macos_proxy(
    enabled: bool,
    host: Option<String>,
    port: Option<i64>,
    exceptions: Vec<String>,
    exclude_simple: bool,
) -> Option<OsProxy> {
    let host = host.filter(|h| enabled && !h.trim().is_empty())?;
    let host = host.trim();
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    let server = match port.filter(|p| (1..=65535).contains(p)) {
        Some(p) => format!("{host}:{p}"),
        None => host,
    };
    Some(OsProxy {
        server,
        bypass: exceptions,
        simple: exclude_simple,
        source: "the macOS system proxy settings",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_lists() {
        assert_eq!(
            windows_https_server("proxy:8080").as_deref(),
            Some("proxy:8080")
        );
        assert_eq!(
            windows_https_server("http=a:80;https=b:443;ftp=c:21").as_deref(),
            Some("b:443")
        );
        assert_eq!(
            windows_https_server("HTTPS=http://b:3128 http=a:80").as_deref(),
            Some("http://b:3128")
        );
        assert_eq!(windows_https_server("http=a:80;socks=s:1080"), None);
        assert_eq!(
            windows_https_server("http://proxy:8080").as_deref(),
            Some("http://proxy:8080")
        );
        assert_eq!(windows_https_server(" ; "), None);
        assert_eq!(windows_ie_failure(2), Ok(()));
        let e = windows_ie_failure(12004).unwrap_err();
        assert!(
            e.starts_with("WinHttpGetIEProxyConfigForCurrentUser failed"),
            "{e}"
        );
        assert!(windows_ie_failure(8).is_err());
        assert_eq!(windows_list(None), WinList::Unset);
        assert_eq!(windows_list(Some(" ")), WinList::Unset);
        assert_eq!(windows_list(Some("http=a:80")), WinList::Direct);
        assert_eq!(windows_list(Some("p:1")), WinList::Proxy("p:1".into()));
        assert_eq!(
            windows_bypass("<local>;*.corp.example; 10.*"),
            ["<local>", "*.corp.example", "10.*"]
        );
    }

    #[test]
    fn macos_keys() {
        let p = macos_proxy(
            true,
            Some("proxy.corp".into()),
            Some(3128),
            vec!["*.local".into(), "169.254/16".into()],
            true,
        )
        .unwrap();
        assert_eq!(p.server, "proxy.corp:3128");
        assert!(p.simple);
        assert_eq!(p.bypass, ["*.local", "169.254/16"]);
        assert_eq!(
            macos_proxy(true, Some("fd00::1".into()), Some(8080), vec![], false)
                .unwrap()
                .server,
            "[fd00::1]:8080"
        );
        assert_eq!(
            macos_proxy(true, Some("p".into()), None, vec![], false)
                .unwrap()
                .server,
            "p"
        );
        assert_eq!(
            macos_proxy(false, Some("p".into()), Some(1), vec![], false),
            None
        );
        assert_eq!(
            macos_proxy(true, Some(" ".into()), Some(1), vec![], false),
            None
        );
        assert_eq!(macos_proxy(true, None, Some(1), vec![], false), None);
    }
}

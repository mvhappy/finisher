//! The proxy a model fetch goes through (#17): an HTTP(S) `CONNECT` tunnel to the model's host
//! by name, after the model policy's local address veto ([`crate::ModelPolicy`]), with TLS to
//! the model's host end to end inside it ([`tunnel`]).
//!
//! **Which proxy** ([`ProxySettings::from_system`]), for an `https` target (every model hop):
//! 1. the environment: the first non-empty of `https_proxy`, `HTTPS_PROXY`, `all_proxy`,
//!    `ALL_PROXY` (`HTTP_PROXY` is for `http` targets and is not read), with `no_proxy` or
//!    `NO_PROXY` as its bypass list;
//! 2. else the OS settings: macOS's system proxies (the HTTPS proxy and its exceptions, from
//!    `SCDynamicStoreCopyProxies`); on Windows the user's Internet Options
//!    (`WinHttpGetIEProxyConfigForCurrentUser`), else the machine's WinHTTP proxy
//!    (`netsh winhttp`, `WinHttpGetDefaultProxyConfiguration`); the `https=` entry of a
//!    per-protocol list. `NO_PROXY` from the environment applies to it too. Linux has no OS
//!    setting read here. PAC files, WPAD and credentials stored by the OS are not used.
//! 3. else direct.
//!
//! A proxy is `http://[user:password@]host[:port]` (default port 80) or `https://…` (TLS to the
//! proxy, default 443); a bare `host:port` is `http`. SOCKS is refused. A proxy setting that
//! cannot be read fails the fetch (`proxyConfig`) rather than going direct. Credentials
//! (percent-decoded) are sent only to the proxy, as `Proxy-Authorization: Basic`, and never
//! appear in a message, a `Debug` or an error.

mod no_proxy;
mod os;
pub(crate) mod tunnel;

use std::fmt;

pub use no_proxy::NoProxy;

use crate::Failure;

/// Where a model policy's proxy comes from.
#[derive(Debug, Clone)]
pub enum Proxies {
    /// The environment, then the OS settings, read when the client is built.
    System,
    /// No proxy.
    Direct,
    /// This proxy.
    Fixed(ProxySettings),
}

/// A proxy to reach model hosts through, and the targets that bypass it.
#[derive(Clone)]
pub struct ProxySettings {
    pub(crate) url: ProxyUrl,
    pub(crate) no_proxy: NoProxy,
    /// Where the setting came from (`HTTPS_PROXY`, `the system proxy settings`, …).
    pub(crate) source: String,
}

impl fmt::Debug for ProxySettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProxySettings")
            .field("url", &self.url)
            .field("no_proxy", &self.no_proxy)
            .field("source", &self.source)
            .finish()
    }
}

impl ProxySettings {
    /// `url` with a `NO_PROXY`-style bypass list. The error never repeats `url`.
    pub fn new(url: &str, no_proxy: &str) -> Result<ProxySettings, String> {
        Ok(ProxySettings {
            url: ProxyUrl::parse(url)?,
            no_proxy: NoProxy::parse(no_proxy),
            source: "the configured proxy".into(),
        })
    }

    /// The proxy from the environment, else the OS settings (see the module documentation).
    pub fn from_system() -> Result<Option<ProxySettings>, Failure> {
        select(&|k| std::env::var(k).ok(), os::system_proxy)
    }

    /// `http://host:port (from HTTPS_PROXY)`: no credentials.
    pub fn describe(&self) -> String {
        format!("{} (from {})", self.url, self.source)
    }

    /// Whether `host:port` goes direct.
    pub fn bypasses(&self, host: &str, port: u16) -> bool {
        self.no_proxy.matches(host, port)
    }
}

/// A proxy an OS setting names (see [`os`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct OsProxy {
    /// `host:port` or a URL.
    pub server: String,
    /// Bypass entries, in the OS's own syntax (wildcards, `<local>`).
    pub bypass: Vec<String>,
    /// Names without a dot bypass it (macOS's "exclude simple hostnames").
    pub simple: bool,
    pub source: &'static str,
}

const PROXY_VARS: [&str; 4] = ["https_proxy", "HTTPS_PROXY", "all_proxy", "ALL_PROXY"];
const NO_PROXY_VARS: [&str; 2] = ["no_proxy", "NO_PROXY"];

/// The settings from `var` (an environment) and `os` (see [`ProxySettings::from_system`]).
pub(crate) fn select(
    var: &dyn Fn(&str) -> Option<String>,
    os: impl FnOnce() -> Result<Option<OsProxy>, String>,
) -> Result<Option<ProxySettings>, Failure> {
    let set = |name: &str| var(name).filter(|v| !v.trim().is_empty());
    let no_proxy = NO_PROXY_VARS
        .iter()
        .find_map(|n| set(n))
        .unwrap_or_default();
    for name in PROXY_VARS {
        if let Some(v) = set(name) {
            let url = ProxyUrl::parse(&v).map_err(|why| {
                Failure::new(
                    "proxyConfig",
                    format!("{name} is not a usable proxy: {why}"),
                    false,
                )
            })?;
            return Ok(Some(ProxySettings {
                url,
                no_proxy: NoProxy::parse(&no_proxy),
                source: name.to_string(),
            }));
        }
    }
    let o = match os() {
        Ok(Some(o)) => o,
        Ok(None) => return Ok(None),
        Err(why) => {
            return Err(Failure::new(
                "proxyConfig",
                format!("the system proxy settings could not be read: {why}"),
                false,
            ));
        }
    };
    let url = ProxyUrl::parse(&o.server).map_err(|why| {
        Failure::new(
            "proxyConfig",
            format!("{} name a proxy that is not usable: {why}", o.source),
            false,
        )
    })?;
    let mut bypass = NoProxy::parse(&no_proxy);
    for b in &o.bypass {
        bypass.extend(b);
    }
    if o.simple {
        bypass.add_simple();
    }
    Ok(Some(ProxySettings {
        url,
        no_proxy: bypass,
        source: o.source.to_string(),
    }))
}

/// A parsed proxy URL. Its `Display` and `Debug` leave the credentials out.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ProxyUrl {
    pub tls: bool,
    /// Lowercase; an IPv6 address without brackets.
    pub host: String,
    pub port: u16,
    pub user: Option<String>,
    pub password: Option<String>,
}

impl fmt::Display for ProxyUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scheme = if self.tls { "https" } else { "http" };
        if self.host.contains(':') {
            write!(f, "{scheme}://[{}]:{}", self.host, self.port)
        } else {
            write!(f, "{scheme}://{}:{}", self.host, self.port)
        }
    }
}

impl fmt::Debug for ProxyUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let creds = if self.user.is_some() || self.password.is_some() {
            " (with credentials)"
        } else {
            ""
        };
        write!(f, "{self}{creds}")
    }
}

impl ProxyUrl {
    /// Reads `[scheme://][user[:password]@]host[:port][/…]`. The error describes what is
    /// wrong without repeating any of `s`.
    pub fn parse(s: &str) -> Result<ProxyUrl, String> {
        let s = s.trim();
        let (scheme, rest) = match s.split_once("://") {
            Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
            None => ("http".to_string(), s),
        };
        let tls = match scheme.as_str() {
            "http" => false,
            "https" => true,
            s if s.starts_with("socks") => {
                return Err("SOCKS proxies are not supported; use an HTTP proxy".into());
            }
            _ => return Err("the scheme must be http or https".into()),
        };
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        let (userinfo, hostport) = match authority.rsplit_once('@') {
            Some((u, h)) => (Some(u), h),
            None => (None, authority),
        };
        let (user, password) = match userinfo {
            None => (None, None),
            Some(u) => {
                let (name, pass) = match u.split_once(':') {
                    Some((n, p)) => (n, Some(p)),
                    None => (u, None),
                };
                let decode = |v: &str| {
                    percent_decode(v)
                        .ok_or_else(|| "the credentials are not valid percent-encoding".to_string())
                };
                (Some(decode(name)?), pass.map(decode).transpose()?)
            }
        };
        let (host, port) = match hostport.strip_prefix('[') {
            Some(v6) => {
                let (addr, after) = v6
                    .split_once(']')
                    .ok_or_else(|| "the IPv6 address has no closing bracket".to_string())?;
                if addr.parse::<std::net::Ipv6Addr>().is_err() {
                    return Err("the host is not a valid IPv6 address".into());
                }
                let port = match after.strip_prefix(':') {
                    Some(p) => Some(p),
                    None if after.is_empty() => None,
                    None => return Err("unexpected text after the host".into()),
                };
                (addr.to_string(), port)
            }
            None => match hostport.split_once(':') {
                Some((h, p)) => (h.to_string(), Some(p)),
                None => (hostport.to_string(), None),
            },
        };
        let host = host.to_ascii_lowercase();
        let host_ok = !host.is_empty()
            && (host.contains(':')
                || host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_')));
        if !host_ok {
            return Err("there is no valid host".into());
        }
        let port = match port {
            None | Some("") => {
                if tls {
                    443
                } else {
                    80
                }
            }
            Some(p) => p
                .parse::<u16>()
                .ok()
                .filter(|p| *p != 0)
                .ok_or_else(|| "the port is not a number from 1 to 65535".to_string())?,
        };
        Ok(ProxyUrl {
            tls,
            host,
            port,
            user,
            password,
        })
    }

    /// The `Proxy-Authorization` value, when the URL has credentials.
    pub fn authorization(&self) -> Option<String> {
        if self.user.is_none() && self.password.is_none() {
            return None;
        }
        let pair = format!(
            "{}:{}",
            self.user.as_deref().unwrap_or(""),
            self.password.as_deref().unwrap_or("")
        );
        Some(format!("Basic {}", base64(pair.as_bytes())))
    }
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = b.get(i + 1..i + 3)?;
            if !hex.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            out.push(u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Standard base64 with padding.
fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= c.len() {
                out.push(A[(n >> shift & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k: &str| m.get(k).cloned()
    }

    fn os_proxy() -> Result<Option<OsProxy>, String> {
        Ok(Some(OsProxy {
            server: "os-proxy.corp:8080".into(),
            bypass: vec!["*.corp".into()],
            simple: true,
            source: "the system proxy settings",
        }))
    }

    #[test]
    fn parses_proxy_urls() {
        let u = ProxyUrl::parse("proxy.corp:3128").unwrap();
        assert_eq!(
            (u.tls, u.host.as_str(), u.port),
            (false, "proxy.corp", 3128)
        );
        let u = ProxyUrl::parse("HTTP://Proxy.Corp/").unwrap();
        assert_eq!((u.host.as_str(), u.port), ("proxy.corp", 80));
        let u = ProxyUrl::parse("https://[fd00::1]").unwrap();
        assert_eq!((u.tls, u.host.as_str(), u.port), (true, "fd00::1", 443));
        assert_eq!(u.to_string(), "https://[fd00::1]:443");
        let u = ProxyUrl::parse("http://us%40er:p%3Ass@10.0.0.1:8080").unwrap();
        assert_eq!(u.user.as_deref(), Some("us@er"));
        assert_eq!(u.password.as_deref(), Some("p:ss"));
        assert_eq!(u.to_string(), "http://10.0.0.1:8080");
        assert_eq!(format!("{u:?}"), "http://10.0.0.1:8080 (with credentials)");
        // `Aladdin:open sesame`, RFC 7617's example.
        let u = ProxyUrl::parse("http://Aladdin:open%20sesame@p").unwrap();
        assert_eq!(
            u.authorization().as_deref(),
            Some("Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==")
        );
        assert_eq!(ProxyUrl::parse("http://p").unwrap().authorization(), None);
        for bad in [
            "",
            "socks5://p:1080",
            "ftp://p",
            "http://u:%+f@p",
            "http://u:%-1@p",
            "http://u:%4@p",
            "http://:80",
            "http://p:0",
            "http://p:x",
        ] {
            assert!(ProxyUrl::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn base64_pads() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foob"), "Zm9vYg==");
    }

    #[test]
    fn environment_wins_over_the_os() {
        let s = select(&env(&[("HTTPS_PROXY", "http://env:1")]), os_proxy)
            .unwrap()
            .unwrap();
        assert_eq!(
            (s.url.host.as_str(), s.source.as_str()),
            ("env", "HTTPS_PROXY")
        );
        // Lowercase first, then ALL_PROXY; HTTP_PROXY is not for https targets.
        let s = select(
            &env(&[
                ("https_proxy", "http://lower:1"),
                ("HTTPS_PROXY", "http://upper:1"),
            ]),
            || Ok(None),
        )
        .unwrap()
        .unwrap();
        assert_eq!(s.url.host, "lower");
        let s = select(&env(&[("ALL_PROXY", "http://all:1")]), || Ok(None))
            .unwrap()
            .unwrap();
        assert_eq!(s.url.host, "all");
        assert!(
            select(&env(&[("HTTP_PROXY", "http://plain:1")]), || Ok(None))
                .unwrap()
                .is_none()
        );
        // Empty is unset.
        let s = select(&env(&[("HTTPS_PROXY", " ")]), os_proxy)
            .unwrap()
            .unwrap();
        assert_eq!(s.url.host, "os-proxy.corp");
    }

    #[test]
    fn os_settings_take_both_bypass_lists() {
        let s = select(&env(&[("NO_PROXY", "models.test")]), os_proxy)
            .unwrap()
            .unwrap();
        assert_eq!(s.url.port, 8080);
        assert!(s.bypasses("models.test", 443));
        assert!(s.bypasses("a.corp", 443));
        assert!(s.bypasses("intranet", 443));
        assert!(!s.bypasses("huggingface.co", 443));
        assert!(
            select(&env(&[("NO_PROXY", "*")]), os_proxy)
                .unwrap()
                .unwrap()
                .bypasses("huggingface.co", 443)
        );
        assert!(select(&env(&[]), || Ok(None)).unwrap().is_none());
    }

    #[test]
    fn an_unusable_setting_fails_closed() {
        let f = select(&env(&[("HTTPS_PROXY", "socks5://u:secret@p:1")]), os_proxy).unwrap_err();
        assert_eq!((f.reason.as_str(), f.retry), ("proxyConfig", false));
        assert!(f.message.starts_with("HTTPS_PROXY "), "{}", f.message);
        assert!(!f.message.contains("secret"));
        let bad_os = || {
            Ok(Some(OsProxy {
                server: "http://[nope".into(),
                ..OsProxy::default()
            }))
        };
        assert_eq!(select(&env(&[]), bad_os).unwrap_err().reason, "proxyConfig");
        // Settings that cannot be read are not "no proxy": the fetch fails, never goes direct.
        let f = select(&env(&[]), || Err("the call failed".into())).unwrap_err();
        assert_eq!((f.reason.as_str(), f.retry), ("proxyConfig", false));
        assert!(f.message.contains("the call failed"), "{}", f.message);
        // The environment is read first, so a broken OS setting does not matter then.
        assert!(
            select(&env(&[("HTTPS_PROXY", "http://env:1")]), || Err("x".into()))
                .unwrap()
                .is_some()
        );
    }
}

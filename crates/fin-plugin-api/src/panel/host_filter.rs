//! The host session's request filter (fc §5.8 item 5; Fable judgement P8, 2026-11-28): what the
//! shell's own pages may reach. Allowed: the app's own scheme ([`HOST_APP_ORIGIN`]) and the
//! connected `finisherd`'s origin, by `http`/`ws` (or `https`/`wss`) on the same host and port.
//! Refused: any other scheme, host or port (the same address on another port included), a
//! public name, `fin-panel:` and `fin-frame:` (panel files load only in panel partitions), and
//! userinfo. The `finisherd` origin is a literal: a loopback literal (`127.0.0.1`, `[::1]`,
//! `localhost`), the IP literal of a remote `finisherd`, or a tunnel's loopback origin; a name is
//! refused when the filter is made (fc §5.11 item 14: a remote `finisherd` is resolved in the main
//! process and reached by IP literal with the pinned key, or tunnelled), so no case admits one.

use std::net::{Ipv4Addr, Ipv6Addr};

use schemars::JsonSchema;
use serde::Serialize;

use super::{plain_path, split};

/// The shell's own pages (sub-project 9 names the scheme; one edit here changes it).
pub const HOST_APP_ORIGIN: &str = "fin-app://shell";

/// Why a `finisherd` origin cannot make a host filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginRefused {
    /// Not `http(s)://<host>[:<port>]` with nothing after it.
    Shape,
    /// A host name other than `localhost`: names are resolved outside Chromium (fc §5.11 item 14).
    Name,
    /// The unspecified address (`0.0.0.0`, `[::]`).
    Unspecified,
}

/// A URL host read by value: two spellings of one address are one host (`[::1]` and
/// `[0:0:0:0:0:0:0:1]`), so the filter compares addresses, not text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostAddr {
    V4(Ipv4Addr),
    V6(Ipv6Addr),
    /// The name `localhost`, the only name the resolver rules let through.
    Localhost,
}

/// A `finisherd` origin the host filter admits: `secure` is `https`/`wss`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinisherdOrigin {
    pub secure: bool,
    pub host: HostAddr,
    pub port: u16,
}

/// A URL's authority read as `host[:port]`: `None` for userinfo or a malformed port.
fn host_port(authority: &str) -> Option<(&str, Option<u16>)> {
    if authority.contains('@') {
        return None;
    }
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let close = rest.find(']')?;
        let after = &rest[close + 1..];
        let host = &authority[..close + 2];
        match after {
            "" => (host, None),
            p => (host, Some(p.strip_prefix(':')?)),
        }
    } else {
        match authority.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        }
    };
    let port = match port {
        None => None,
        Some(p) => {
            let ok = !p.is_empty() && p.len() <= 5 && p.bytes().all(|c| c.is_ascii_digit());
            let n: u32 = if ok { p.parse().ok()? } else { return None };
            Some(u16::try_from(n).ok().filter(|n| *n != 0)?)
        }
    };
    Some((host, port))
}

fn ipv4(s: &str) -> Option<Ipv4Addr> {
    let parts: Vec<&str> = s.split('.').collect();
    let plain = parts.len() == 4
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.len() <= 3
                && p.bytes().all(|c| c.is_ascii_digit())
                && (p.len() == 1 || !p.starts_with('0'))
        });
    if plain { s.parse().ok() } else { None }
}

fn ipv6(bracketed: &str) -> Option<Ipv6Addr> {
    bracketed.strip_prefix('[')?.strip_suffix(']')?.parse().ok()
}

/// A URL host as an address: an IPv4 literal in plain dotted form, a bracketed IPv6 literal, or
/// `localhost` (in lower case, as Chromium writes it); `None` for a name or a malformed literal.
fn host_addr(host: &str) -> Option<HostAddr> {
    if let Some(a) = ipv4(host) {
        Some(HostAddr::V4(a))
    } else if host.starts_with('[') {
        ipv6(host).map(HostAddr::V6)
    } else {
        (host == "localhost").then_some(HostAddr::Localhost)
    }
}

impl FinisherdOrigin {
    /// Reads a `finisherd` origin, refusing a name.
    pub fn parse(origin: &str) -> Result<FinisherdOrigin, OriginRefused> {
        let s = split(origin).ok_or(OriginRefused::Shape)?;
        let secure = match s.scheme {
            "http" => false,
            "https" => true,
            _ => return Err(OriginRefused::Shape),
        };
        if !s.rest.is_empty() {
            return Err(OriginRefused::Shape);
        }
        let (host, port) = host_port(s.authority).ok_or(OriginRefused::Shape)?;
        let addr = match host_addr(host) {
            Some(a) => a,
            None if host.starts_with('[') => return Err(OriginRefused::Shape),
            None => return Err(OriginRefused::Name),
        };
        let unspecified = match addr {
            HostAddr::V4(a) => a.is_unspecified(),
            HostAddr::V6(a) => a.is_unspecified(),
            HostAddr::Localhost => false,
        };
        if unspecified {
            return Err(OriginRefused::Unspecified);
        }
        Ok(FinisherdOrigin {
            secure,
            host: addr,
            port: port.unwrap_or(if secure { 443 } else { 80 }),
        })
    }
}

/// Whether the host session lets the request through, with `finisherd` at `origin`. The
/// resource type does not change the answer; the golden cases carry it as the shell sees it.
pub fn host_request_allowed(origin: &FinisherdOrigin, url: &str, _resource_type: &str) -> bool {
    let Some(s) = split(url) else { return false };
    if !plain_path(s.rest) {
        return false;
    }
    if format!("{}://{}", s.scheme, s.authority) == HOST_APP_ORIGIN {
        return true;
    }
    let (web, socket, default) = if origin.secure {
        ("https", "wss", 443)
    } else {
        ("http", "ws", 80)
    };
    if s.scheme != web && s.scheme != socket {
        return false;
    }
    let Some((host, port)) = host_port(s.authority) else {
        return false;
    };
    host_addr(host) == Some(origin.host) && port.unwrap_or(default) == origin.port
}

/// A golden row of the origin constructor.
pub struct HostOriginRow {
    pub origin: &'static str,
    pub accepted: bool,
}

/// An origin case, as exported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HostOriginCase {
    pub finisherd_origin: String,
    pub accepted: bool,
}

impl From<&HostOriginRow> for HostOriginCase {
    fn from(r: &HostOriginRow) -> Self {
        HostOriginCase {
            finisherd_origin: r.origin.into(),
            accepted: r.accepted,
        }
    }
}

/// A golden row of the host-session filter.
pub struct HostFilterRow {
    pub origin: &'static str,
    pub url: &'static str,
    pub resource_type: &'static str,
    pub allowed: bool,
}

/// A host-session filter case, as exported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HostFilterCase {
    pub finisherd_origin: String,
    pub request_url: String,
    pub resource_type: String,
    pub allowed: bool,
}

impl From<&HostFilterRow> for HostFilterCase {
    fn from(r: &HostFilterRow) -> Self {
        HostFilterCase {
            finisherd_origin: r.origin.into(),
            request_url: r.url.into(),
            resource_type: r.resource_type.into(),
            allowed: r.allowed,
        }
    }
}

const fn origin(origin: &'static str, accepted: bool) -> HostOriginRow {
    HostOriginRow { origin, accepted }
}

/// Which `finisherd` origins make a filter: literals and loopback, never a name.
pub const HOST_ORIGIN_CASES: &[HostOriginRow] = &[
    origin("http://127.0.0.1:7777", true),
    origin("http://[::1]:7777", true),
    origin("http://localhost:7777", true),
    origin("http://127.0.0.1", true),
    origin("https://192.168.1.20:7443", true),
    origin("https://[2001:db8::5]:7443", true),
    // A tunnel's loopback origin, on its own port.
    origin("http://127.0.0.1:53111", true),
    // An IPv6 literal in full: the same address as `[::1]`.
    origin("http://[0:0:0:0:0:0:0:1]:1234", true),
    // An IPv4 tail is only the last 32 bits: never before `::`.
    origin("http://[192.0.2.1::]:1", false),
    origin("http://[::1:7777", false),
    origin("http://finisherd.lan:7777", false),
    origin("https://example.com", false),
    origin("http://my-mac.local:7777", false),
    origin("http://LOCALHOST:7777", false),
    origin("http://0.0.0.0:7777", false),
    origin("http://[::]:7777", false),
    origin("http://127.1:7777", false),
    origin("http://127.0.0.01:7777", false),
    origin("http://127.0.0.1:7777/", false),
    origin("http://127.0.0.1:7777/rpc", false),
    origin("http://u@127.0.0.1:7777", false),
    origin("http://127.0.0.1:0", false),
    origin("http://127.0.0.1:70000", false),
    origin("ws://127.0.0.1:7777", false),
    origin("fin-app://shell", false),
];

const fn case(
    origin: &'static str,
    url: &'static str,
    resource_type: &'static str,
    allowed: bool,
) -> HostFilterRow {
    HostFilterRow {
        origin,
        url,
        resource_type,
        allowed,
    }
}

const LOCAL: &str = "http://127.0.0.1:7777";
const LOCAL6: &str = "http://[::1]:7777";
const LOCALHOST: &str = "http://localhost:7777";
const REMOTE: &str = "https://192.168.1.20:7443";
const REMOTE6: &str = "https://[2001:db8::5]:7443";
const TUNNEL: &str = "http://127.0.0.1:53111";

/// The golden cases of the host session.
pub const HOST_FILTER_CASES: &[HostFilterRow] = &[
    // The app's own pages.
    case(LOCAL, "fin-app://shell/index.html", "mainFrame", true),
    case(LOCAL, "fin-app://shell/assets/app.js", "script", true),
    case(LOCAL, "fin-app://other/index.html", "mainFrame", false),
    case(LOCAL, "fin-app://shell/../x", "mainFrame", false),
    // The connected `finisherd`, by http and by WebSocket, on its host and port.
    case(LOCAL, "http://127.0.0.1:7777/auth/token", "xhr", true),
    case(LOCAL, "ws://127.0.0.1:7777/rpc", "webSocket", true),
    case(LOCAL, "https://127.0.0.1:7777/auth/token", "xhr", false),
    case(LOCAL, "wss://127.0.0.1:7777/rpc", "webSocket", false),
    case(LOCAL, "http://127.0.0.1:7778/auth/token", "xhr", false),
    case(LOCAL, "ws://127.0.0.1:7778/rpc", "webSocket", false),
    case(LOCAL, "http://127.0.0.1/", "xhr", false),
    case(LOCAL, "http://localhost:7777/rpc", "xhr", false),
    case(LOCAL, "http://[::1]:7777/rpc", "xhr", false),
    case(LOCAL, "http://u@127.0.0.1:7777/rpc", "xhr", false),
    case(LOCAL, "http://127.0.0.1:7777/a/../b", "xhr", false),
    // Another host, a public name, another scheme.
    case(LOCAL, "http://192.168.1.5:7777/", "xhr", false),
    case(LOCAL, "https://example.com/", "mainFrame", false),
    case(LOCAL, "https://example.com/x.js", "script", false),
    case(LOCAL, "file:///etc/hosts", "mainFrame", false),
    case(LOCAL, "ftp://127.0.0.1:7777/", "other", false),
    case(LOCAL, "javascript:alert(1)", "mainFrame", false),
    // Panel files load only in panel partitions.
    case(
        LOCAL,
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/panel.html",
        "subFrame",
        false,
    ),
    case(LOCAL, "fin-frame://shell/frame.html", "subFrame", false),
    // IPv6 loopback, `localhost`, a remote literal, a tunnel.
    case(LOCAL6, "http://[::1]:7777/rpc", "xhr", true),
    case(LOCAL6, "ws://[::1]:7777/rpc", "webSocket", true),
    case(LOCAL6, "http://127.0.0.1:7777/rpc", "xhr", false),
    case(LOCALHOST, "http://localhost:7777/rpc", "xhr", true),
    case(LOCALHOST, "ws://localhost:7777/rpc", "webSocket", true),
    case(LOCALHOST, "http://127.0.0.1:7777/rpc", "xhr", false),
    case(REMOTE, "https://192.168.1.20:7443/auth/token", "xhr", true),
    case(REMOTE, "wss://192.168.1.20:7443/rpc", "webSocket", true),
    case(REMOTE, "http://192.168.1.20:7443/auth/token", "xhr", false),
    case(REMOTE, "https://192.168.1.20:7444/auth/token", "xhr", false),
    case(REMOTE, "https://192.168.1.20/auth/token", "xhr", false),
    case(REMOTE, "http://127.0.0.1:7777/rpc", "xhr", false),
    case(REMOTE6, "wss://[2001:db8::5]:7443/rpc", "webSocket", true),
    case(REMOTE6, "wss://[2001:db8::6]:7443/rpc", "webSocket", false),
    case(TUNNEL, "ws://127.0.0.1:53111/rpc", "webSocket", true),
    // Addresses compare by value: the URL parser's `[::1]` is the origin's `[0:…:1]`.
    case(
        "http://[0:0:0:0:0:0:0:1]:1234",
        "http://[::1]:1234/rpc",
        "xhr",
        true,
    ),
    case(LOCAL6, "ws://[0:0:0:0:0:0:0:1]:7777/rpc", "webSocket", true),
    case(LOCALHOST, "http://LOCALHOST:7777/rpc", "xhr", false),
    case(TUNNEL, "ws://127.0.0.1:7777/rpc", "webSocket", false),
];

//! `NO_PROXY` and the OS bypass lists: which targets skip the proxy.
//!
//! Entries are separated by commas, semicolons or whitespace and compared case-insensitively;
//! a trailing dot is ignored on both sides. Each may end in `:port` (`[v6]:port` for IPv6),
//! and then matches that port only.
//! - `*`: every host.
//! - `example.com`, `.example.com`, `*.example.com`: that host and every name under it (curl's
//!   reading; the leading `.` or `*.` changes nothing).
//! - Any other `*` is a wildcard over the whole name (`10.*`, `*.corp.*`: Windows and macOS).
//! - An IP address, or a CIDR block (`10.0.0.0/8`, `fd00::/8`; macOS's short `169.254/16`):
//!   a target written as an address in it (a name is not resolved to be compared).
//! - `<local>` (Windows), and macOS's "exclude simple hostnames": a name without a dot.

use std::net::{IpAddr, Ipv4Addr};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Rule {
    All,
    Domain(String),
    Glob(String),
    Net(IpAddr, u8),
    Simple,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    rule: Rule,
    port: Option<u16>,
}

/// A parsed bypass list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoProxy {
    entries: Vec<Entry>,
}

impl NoProxy {
    /// Parses a list; entries that cannot be read are skipped.
    pub fn parse(list: &str) -> NoProxy {
        let mut n = NoProxy::default();
        n.extend(list);
        n
    }

    /// Adds the entries of another list.
    pub fn extend(&mut self, list: &str) {
        self.entries.extend(
            list.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
                .filter_map(entry),
        );
    }

    /// Adds `<local>`: names without a dot.
    pub fn add_simple(&mut self) {
        self.entries.push(Entry {
            rule: Rule::Simple,
            port: None,
        });
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether a target `host` (a name, or an address with or without brackets) on `port`
    /// bypasses the proxy.
    pub fn matches(&self, host: &str, port: u16) -> bool {
        let host = host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .trim_end_matches('.')
            .to_ascii_lowercase();
        let ip = host.parse::<IpAddr>().ok();
        self.entries.iter().any(|e| {
            e.port.is_none_or(|p| p == port)
                && match &e.rule {
                    Rule::All => true,
                    Rule::Domain(d) => {
                        ip.is_none()
                            && (host == *d
                                || host
                                    .strip_suffix(d.as_str())
                                    .is_some_and(|rest| rest.ends_with('.')))
                    }
                    Rule::Glob(g) => glob(g.as_bytes(), host.as_bytes()),
                    Rule::Net(net, prefix) => ip.is_some_and(|ip| in_net(ip, *net, *prefix)),
                    Rule::Simple => ip.is_none() && !host.contains('.'),
                }
        })
    }
}

fn entry(raw: &str) -> Option<Entry> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    if s == "<local>" {
        return Some(Entry {
            rule: Rule::Simple,
            port: None,
        });
    }
    let (body, port) = split_port(&s)?;
    let body = body.trim_end_matches('.');
    let rule = if body == "*" {
        Rule::All
    } else if let Some((net, bits)) = body.split_once('/') {
        let (net, max) = cidr_base(net)?;
        let prefix: u8 = bits.parse().ok().filter(|p| *p <= max)?;
        Rule::Net(net, prefix)
    } else if let Ok(ip) = body.parse::<IpAddr>() {
        Rule::Net(ip, if ip.is_ipv4() { 32 } else { 128 })
    } else if let Some(rest) = body.strip_prefix("*.").filter(|r| !r.contains('*')) {
        Rule::Domain(rest.to_string())
    } else if body.contains('*') {
        Rule::Glob(body.to_string())
    } else {
        let d = body.trim_start_matches('.');
        if d.is_empty() {
            return None;
        }
        Rule::Domain(d.to_string())
    };
    Some(Entry { rule, port })
}

/// `host:port`, `[v6]:port`, `[v6]`, a bare IPv6 address or CIDR (no port), or a host.
fn split_port(s: &str) -> Option<(String, Option<u16>)> {
    if let Some(rest) = s.strip_prefix('[') {
        let (addr, after) = rest.split_once(']')?;
        return match after.strip_prefix(':') {
            Some(p) => Some((addr.to_string(), Some(p.parse().ok()?))),
            // `[fd00::]/8`: the block, without the brackets.
            None if after.is_empty() || after.starts_with('/') => {
                Some((format!("{addr}{after}"), None))
            }
            None => None,
        };
    }
    if s.matches(':').count() == 1 {
        let (h, p) = s.split_once(':')?;
        return Some((h.to_string(), Some(p.parse().ok()?)));
    }
    Some((s.to_string(), None))
}

/// A CIDR block's base address and its largest prefix; IPv4 may be short (`169.254`).
fn cidr_base(s: &str) -> Option<(IpAddr, u8)> {
    if let Ok(ip) = s.parse::<IpAddr>() {
        return Some((ip, if ip.is_ipv4() { 32 } else { 128 }));
    }
    let parts: Vec<u8> = s
        .split('.')
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    let mut o = [0u8; 4];
    o[..parts.len()].copy_from_slice(&parts);
    Some((IpAddr::V4(Ipv4Addr::from(o)), 32))
}

fn in_net(ip: IpAddr, net: IpAddr, prefix: u8) -> bool {
    let (a, b, bits) = match (ip, net) {
        (IpAddr::V4(a), IpAddr::V4(b)) => (u32::from(a) as u128, u32::from(b) as u128, 32),
        (IpAddr::V6(a), IpAddr::V6(b)) => (u128::from(a), u128::from(b), 128),
        _ => return false,
    };
    let shift = bits - u32::from(prefix);
    if shift >= bits {
        return true;
    }
    (a >> shift) == (b >> shift)
}

/// `*` matches any run of bytes; everything else matches itself.
fn glob(p: &[u8], s: &[u8]) -> bool {
    let (mut pi, mut si) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while si < s.len() {
        if pi < p.len() && p[pi] == b'*' {
            star = Some((pi, si));
            pi += 1;
        } else if pi < p.len() && p[pi] == s[si] {
            pi += 1;
            si += 1;
        } else if let Some((sp, ss)) = star {
            pi = sp + 1;
            si = ss + 1;
            star = Some((sp, ss + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == b'*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(list: &str, host: &str, port: u16) -> bool {
        NoProxy::parse(list).matches(host, port)
    }

    #[test]
    fn names() {
        for list in [
            "example.com",
            ".example.com",
            "*.example.com",
            "EXAMPLE.com.",
        ] {
            assert!(m(list, "example.com", 443), "{list}");
            assert!(m(list, "a.b.Example.COM", 443), "{list}");
            assert!(m(list, "example.com.", 443), "{list}");
            assert!(!m(list, "badexample.com", 443), "{list}");
            assert!(!m(list, "example.com.evil", 443), "{list}");
        }
        assert!(m("a.test,  b.test;c.test", "c.test", 1));
        assert!(m("*", "anything", 1));
        assert!(!m("", "anything", 1));
        assert!(!m(".", "anything", 1));
        assert!(!m("example.com", "1.2.3.4", 443));
    }

    #[test]
    fn ports() {
        assert!(m("example.com:443", "example.com", 443));
        assert!(!m("example.com:443", "example.com", 8443));
        assert!(m("[::1]:443", "[::1]", 443));
        assert!(!m("[::1]:443", "::1", 80));
        assert!(m("*:8443", "x.test", 8443));
        assert!(
            !m("example.com:x", "example.com", 443),
            "unreadable: skipped"
        );
    }

    #[test]
    fn addresses_and_blocks() {
        assert!(m("1.2.3.4", "1.2.3.4", 443));
        assert!(!m("1.2.3.4", "1.2.3.5", 443));
        assert!(m("10.0.0.0/8", "10.200.1.1", 443));
        assert!(!m("10.0.0.0/8", "11.0.0.1", 443));
        assert!(m("169.254/16", "169.254.169.254", 443));
        assert!(m("0.0.0.0/0", "8.8.8.8", 443));
        assert!(m("::1", "[::1]", 443));
        assert!(m("fd00::/8", "fd12::5", 443));
        assert!(m("[fd00::]/8", "fd12::5", 443));
        assert!(!m("fd00::/8", "fe80::1", 443));
        assert!(!m("10.0.0.0/33", "10.0.0.1", 443));
        assert!(!m("10.0.0.0/8", "ten.example", 443));
    }

    #[test]
    fn wildcards_and_simple_names() {
        assert!(m("10.*", "10.1.2.3", 443));
        assert!(!m("10.*", "110.1.2.3", 443));
        assert!(m("*.corp.*", "a.corp.example", 443));
        assert!(m("<local>", "intranet", 443));
        assert!(!m("<local>", "intranet.corp", 443));
        assert!(!m("<local>", "::1", 443));
        let mut n = NoProxy::default();
        n.add_simple();
        assert!(n.matches("printer", 80));
    }
}

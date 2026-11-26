//! The model fetch policy (plan 8C Task 13): opt-in, so fonts keep 4C's behaviour.
//!
//! - **Origins** ([`Origins`]): a bundled manifest's models come only from the hosts its lock
//!   names and their documented CDN hosts (`Listed`, every hop checked); a registry manifest's
//!   from its URL's own origin and any redirect target the rest of the policy admits (`Any`).
//! - **Addresses**: the agent's resolver ([`PolicyResolver`]) resolves each request's host
//!   once, refuses the host if any answer is not public unicast ([`crate::private_reason`]),
//!   and hands `ureq` exactly the addresses it checked, so the connection goes to a checked
//!   address (a second, rebound answer is never asked for). A literal address is checked as is.
//! - **Redirects**: at most [`MAX_REDIRECTS`], each `https`, each origin and address checked
//!   ([`crate::Http::get`]).
//! - **Proxies** ([`Proxies`], #17; owner decision 2026-11-26, option C): a hop that goes
//!   through an HTTPS proxy is not resolved by this resolver (it hands `ureq` no address); the
//!   tunnel asks the proxy for `CONNECT <host>:<port>` by name, so the proxy resolves it. The
//!   local lookup stays as a veto ([`ModelPolicy::veto`]): bounded to [`LOCAL_LOOKUP`] inside
//!   the connection's connect budget, it refuses the host as above when it answers any address
//!   that is not public unicast, and when it fails (no such name, no resolver, timeout) the
//!   fetch goes on by name and the proxy decides. A literal address is checked as is; every
//!   answer is checked, not only the first 16 a connection would use; `localhost` and names
//!   under it are refused without a lookup (RFC 6761). TLS to the target's name runs end to end
//!   inside the tunnel ([`crate::proxy`]).
//! - **Hosts**: a host in brackets must be an IPv6 address without a zone; `[models.test]` or
//!   `[fe80::1%25eth0]` (which a URI admits) is refused as `badUrl`, direct or proxied.
//!
//! In `test-hooks` builds only, [`TestHooks`] replace the system resolver, let named
//! `(host, address)` pairs through the address check (the tests' loopback HTTPS server is
//! reached by name, never by a literal) and trust the test server's per-run certificate; a
//! policy with hooks reads no proxy from the environment or the OS ([`ModelPolicy::with_hooks`]).

use std::fmt;
use std::io;
use std::net::{IpAddr, SocketAddr};
#[cfg(feature = "test-hooks")]
use std::sync::Arc;
use std::time::Duration;

use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::NextTimeout;
use ureq::unversioned::transport::time::Duration as Budget;

use crate::Failure;
use crate::address::private_reason;
use crate::proxy::{Proxies, ProxySettings};

/// Redirect hops a model fetch follows.
pub const MAX_REDIRECTS: usize = 5;

/// The longest the local lookup of a proxied hop's host may take: the veto's share of the
/// connection's connect budget (10 s), so at least 7 s are left for the proxy itself.
pub const LOCAL_LOOKUP: Duration = Duration::from_secs(3);

/// Which hosts a model fetch may reach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origins {
    /// Every hop's host is one of these (lowercase, no port).
    Listed(Vec<String>),
    /// The URL's own host and any redirect target the address and `https` checks admit.
    Any,
}

/// A test resolver: a host's addresses.
#[cfg(feature = "test-hooks")]
pub type Resolve = Arc<dyn Fn(&str) -> io::Result<Vec<IpAddr>> + Send + Sync>;

/// Test-only resolution (see the module documentation).
#[cfg(feature = "test-hooks")]
#[derive(Clone, Default)]
pub struct TestHooks {
    /// Answers in place of the system resolver.
    pub resolve: Option<Resolve>,
    /// `(host, address)` pairs the address check lets through.
    pub admit: Vec<(String, IpAddr)>,
    /// Extra trusted roots (DER); with any, they replace the platform verifier.
    pub roots: Vec<Vec<u8>>,
}

#[cfg(feature = "test-hooks")]
impl fmt::Debug for TestHooks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TestHooks")
            .field("resolve", &self.resolve.is_some())
            .field("admit", &self.admit)
            .field("roots", &self.roots.len())
            .finish()
    }
}

/// The policy a model fetch runs under.
#[derive(Debug, Clone)]
pub struct ModelPolicy {
    pub origins: Origins,
    /// The proxy (default: the environment, then the OS settings).
    pub proxies: Proxies,
    #[cfg(feature = "test-hooks")]
    pub hooks: TestHooks,
}

impl ModelPolicy {
    pub fn new(origins: Origins) -> ModelPolicy {
        ModelPolicy {
            origins,
            proxies: Proxies::System,
            #[cfg(feature = "test-hooks")]
            hooks: TestHooks::default(),
        }
    }

    pub fn with_proxies(mut self, proxies: Proxies) -> ModelPolicy {
        self.proxies = proxies;
        self
    }

    /// The hooks; a policy still reading the system's proxy goes direct instead, so a test
    /// never depends on the machine's settings (name one with [`ModelPolicy::with_proxies`]).
    #[cfg(feature = "test-hooks")]
    pub fn with_hooks(mut self, hooks: TestHooks) -> ModelPolicy {
        self.hooks = hooks;
        if matches!(self.proxies, Proxies::System) {
            self.proxies = Proxies::Direct;
        }
        self
    }

    /// The test roots, when any (always none outside `test-hooks` builds).
    pub(crate) fn roots(&self) -> Vec<Vec<u8>> {
        #[cfg(feature = "test-hooks")]
        return self.hooks.roots.clone();
        #[cfg(not(feature = "test-hooks"))]
        Vec::new()
    }

    /// Refuses a hop whose host is not admitted (`origin`, not retried).
    pub(crate) fn check_origin(&self, url: &str) -> Result<(), Failure> {
        let host = host_of(url)
            .ok_or_else(|| Failure::new("badUrl", format!("{url} has no host"), false))?;
        match &self.origins {
            Origins::Any => Ok(()),
            Origins::Listed(hosts) if hosts.iter().any(|h| h.eq_ignore_ascii_case(&host)) => Ok(()),
            Origins::Listed(_) => Err(Failure::new(
                "origin",
                format!("{host} is not an origin this model may be fetched from"),
                false,
            )),
        }
    }

    fn admits(&self, host: &str, ip: IpAddr) -> Result<(), AddressRefused> {
        #[cfg(feature = "test-hooks")]
        if self
            .hooks
            .admit
            .iter()
            .any(|(h, a)| h.eq_ignore_ascii_case(host) && *a == ip)
        {
            return Ok(());
        }
        match private_reason(ip) {
            None => Ok(()),
            Some(r) => Err(AddressRefused {
                host: host.to_string(),
                ip,
                reason: r.as_str(),
            }),
        }
    }

    #[allow(unused_variables)]
    fn lookup(
        &self,
        uri: &Uri,
        host: &str,
        port: u16,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<Vec<SocketAddr>, ureq::Error> {
        #[cfg(feature = "test-hooks")]
        if let Some(resolve) = &self.hooks.resolve {
            let ips = resolve(host).map_err(ureq::Error::Io)?;
            return Ok(ips
                .into_iter()
                .map(|ip| SocketAddr::new(ip, port))
                .collect());
        }
        let found = DefaultResolver::default().resolve(uri, config, timeout)?;
        Ok(found.iter().copied().collect())
    }

    /// The local check of a hop that goes through a proxy (see the module documentation):
    /// `Err` (an [`AddressRefused`], read as `privateAddress`) when the host is a refused
    /// literal, `localhost` or a name under it (RFC 6761: loopback, never looked up), or local
    /// DNS answers any refused address within `timeout` capped at [`LOCAL_LOOKUP`] (every
    /// answer, not only the first few). `Ok` when every answer is public, or when there is none
    /// in time (no such name, no resolver, a timeout): the proxy then resolves the name and is
    /// the only check of the address it reaches.
    pub(crate) fn veto(&self, uri: &Uri, timeout: NextTimeout) -> Result<(), ureq::Error> {
        let (host, port) = target_of(uri)?;
        let name = host.trim_end_matches('.');
        if name == "localhost" || name.ends_with(".localhost") {
            return Err(refused(AddressRefused {
                host: host.clone(),
                ip: IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
                reason: "loopback",
            }));
        }
        let ips = match host.parse::<IpAddr>() {
            Ok(ip) => vec![ip],
            Err(_) => {
                let within = match timeout.after {
                    Budget::Exact(d) => d.min(LOCAL_LOOKUP),
                    _ => LOCAL_LOOKUP,
                };
                match self.local_answers(&host, port, within)? {
                    Some(ips) => ips,
                    None => return Ok(()),
                }
            }
        };
        for ip in ips {
            self.admits(&host, ip).map_err(refused)?;
        }
        Ok(())
    }

    /// Every address local DNS answers for `host` (the bare name, as the test resolver gets
    /// it), or `None` when it fails or does not answer `within`. The lookup runs on a thread of
    /// its own, left behind on a timeout until the OS resolver gives up.
    fn local_answers(
        &self,
        host: &str,
        port: u16,
        within: Duration,
    ) -> Result<Option<Vec<IpAddr>>, ureq::Error> {
        #[cfg(feature = "test-hooks")]
        let hook = self.hooks.resolve.clone();
        let name = host.to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("fin-fetch-veto".into())
            .spawn(move || {
                #[cfg(feature = "test-hooks")]
                if let Some(resolve) = hook {
                    let _ = tx.send(resolve(&name).ok());
                    return;
                }
                let found = std::net::ToSocketAddrs::to_socket_addrs(&(name.as_str(), port))
                    .ok()
                    .map(|a| a.map(|s| s.ip()).collect());
                let _ = tx.send(found);
            })
            .map_err(ureq::Error::Io)?;
        Ok(rx.recv_timeout(within).ok().flatten())
    }
}

/// A request's host (lowercase, no brackets) and port. A host in brackets that is not an IPv6
/// address (a name, or an address with a zone) is refused: a URI admits `[models.test]`, but
/// nothing would resolve or check it as the name it reads as.
pub(crate) fn target_of(uri: &Uri) -> Result<(String, u16), ureq::Error> {
    let host = uri
        .host()
        .and_then(bare_host)
        .ok_or_else(|| ureq::Error::BadUri(format!("{uri} has no usable host")))?;
    Ok((host, uri.port_u16().unwrap_or(443)))
}

/// `host` lowercase and without brackets; `None` for a bracketed host that is not an IPv6
/// address, and for any other host with a character outside `a-z`, `0-9`, `.`, `-` and `_`
/// (a URI's host may hold sub-delimiters, `a;b` or `a$b`, and by RFC 3986 percent-escapes, which
/// no resolver here reads as the name a proxy would).
fn bare_host(host: &str) -> Option<String> {
    if let Some(inner) = host.strip_prefix('[') {
        let inner = inner.strip_suffix(']')?;
        inner.parse::<std::net::Ipv6Addr>().ok()?;
        return Some(inner.to_ascii_lowercase());
    }
    let host = host.to_ascii_lowercase();
    let plain = host
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_'));
    (plain && !host.is_empty()).then_some(host)
}

fn refused(e: AddressRefused) -> ureq::Error {
    ureq::Error::Io(io::Error::new(io::ErrorKind::PermissionDenied, e))
}

/// A URL's host, lowercase, without brackets or port (`ureq`'s own reading of it); `None` as
/// [`target_of`] refuses it.
pub(crate) fn host_of(url: &str) -> Option<String> {
    let uri: Uri = url.parse().ok()?;
    bare_host(uri.host()?)
}

/// The error a refused address travels in through `ureq` (recognised by `classify`).
#[derive(Debug)]
pub(crate) struct AddressRefused {
    pub host: String,
    pub ip: IpAddr,
    pub reason: &'static str,
}

impl fmt::Display for AddressRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} resolves to {} ({}), which a model fetch may not reach",
            self.host, self.ip, self.reason
        )
    }
}

impl std::error::Error for AddressRefused {}

/// The agent's resolver under a [`ModelPolicy`] (see the module documentation).
#[derive(Debug)]
pub(crate) struct PolicyResolver {
    pub policy: ModelPolicy,
    /// The proxy the tunnel connector uses: a host it does not bypass gets no address here
    /// (the connector checks it with [`ModelPolicy::veto`] and asks the proxy by name).
    pub proxy: Option<ProxySettings>,
}

impl Resolver for PolicyResolver {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let (host, port) = target_of(uri)?;
        if self
            .proxy
            .as_ref()
            .is_some_and(|p| !p.bypasses(&host, port))
        {
            // No address: should the connector not tunnel, the direct connect has nothing to
            // reach and fails.
            return Ok(self.empty());
        }
        let addrs = match host.parse::<IpAddr>() {
            Ok(ip) => vec![SocketAddr::new(ip, port)],
            Err(_) => self.policy.lookup(uri, &host, port, config, timeout)?,
        };
        for a in &addrs {
            self.policy.admits(&host, a.ip()).map_err(refused)?;
        }
        let mut out = self.empty();
        for a in addrs.into_iter().take(16) {
            out.push(a);
        }
        if out.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(out)
    }
}

/// Whether `loc` starts with a scheme and `://` (RFC 3986: a letter, then letters, digits, `+`,
/// `-` or `.`): only such a reference is absolute; a later `://` (in a query) is not.
fn has_scheme(loc: &str) -> bool {
    let Some((scheme, _)) = loc.split_once("://") else {
        return false;
    };
    let mut b = scheme.bytes();
    b.next().is_some_and(|c| c.is_ascii_alphabetic())
        && b.all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.'))
}

/// `location` read against `base` (an absolute URL, `//host/…`, `/path` or a relative path).
pub(crate) fn join(base: &str, location: &str) -> Option<String> {
    let loc = location.trim();
    if has_scheme(loc) {
        return Some(loc.to_string());
    }
    let uri: Uri = base.parse().ok()?;
    let scheme = uri.scheme_str()?;
    if let Some(rest) = loc.strip_prefix("//") {
        return Some(format!("{scheme}://{rest}"));
    }
    let authority = uri.authority()?.as_str();
    if loc.starts_with('/') {
        return Some(format!("{scheme}://{authority}{loc}"));
    }
    let path = uri.path();
    let dir = &path[..path.rfind('/').map_or(0, |i| i + 1)];
    let dir = if dir.is_empty() { "/" } else { dir };
    Some(format!("{scheme}://{authority}{dir}{loc}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_locations() {
        let base = "https://a.test/x/y/z.bin?q=1";
        assert_eq!(
            join(base, "https://b.test/f").as_deref(),
            Some("https://b.test/f")
        );
        assert_eq!(
            join(base, "http://b.test/f").as_deref(),
            Some("http://b.test/f")
        );
        assert_eq!(
            join(base, "//c.test/f").as_deref(),
            Some("https://c.test/f")
        );
        assert_eq!(join(base, "/root").as_deref(), Some("https://a.test/root"));
        assert_eq!(
            join(base, "w.bin").as_deref(),
            Some("https://a.test/x/y/w.bin")
        );
        // A `://` later in the reference does not make it absolute.
        assert_eq!(
            join(base, "/r?to=https://evil.test/f").as_deref(),
            Some("https://a.test/r?to=https://evil.test/f")
        );
        assert_eq!(
            join(base, "w.bin#x://y").as_deref(),
            Some("https://a.test/x/y/w.bin#x://y")
        );
        assert_eq!(
            join(base, "HTTPS://b.test/f").as_deref(),
            Some("HTTPS://b.test/f")
        );
    }

    #[test]
    fn hosts_are_read_as_ureq_reads_them() {
        assert_eq!(
            host_of("https://Models.Test:8443/x").as_deref(),
            Some("models.test")
        );
        assert_eq!(host_of("https://[::1]/x").as_deref(), Some("::1"));
        assert_eq!(
            host_of("https://good.test@evil.test/x").as_deref(),
            Some("evil.test")
        );
        // Brackets hold an IPv6 address without a zone, or the URL has no usable host.
        assert_eq!(
            host_of("https://[2606:4700::1111]:8443/x").as_deref(),
            Some("2606:4700::1111")
        );
        for url in [
            "https://[models.test]/",
            "https://[fe80::1%25eth0]/",
            "https://[1.2.3.4]/",
            "https://internal%2ecorp/",
            "https://a;b.test/",
            "https://a$b.test/",
            "https://a+b.test/",
            "https://a!b.test/",
            "https://a'b.test/",
            "https://a=b.test/",
            "https://a,b.test/",
        ] {
            assert_eq!(host_of(url), None, "{url}");
            if let Ok(uri) = url.parse::<Uri>() {
                assert!(
                    matches!(target_of(&uri), Err(ureq::Error::BadUri(_))),
                    "{url}"
                );
            }
        }
        let uri: Uri = "https://[models.test]/".parse().expect("a URI admits it");
        assert!(target_of(&uri).is_err());
        let uri: Uri = "https://[::1]:9/".parse().unwrap();
        assert_eq!(target_of(&uri).unwrap(), ("::1".to_string(), 9));
        // `http` 1.5 refuses a percent-escape in a host itself; sub-delimiters it admits.
        assert!("https://internal%2ecorp/".parse::<Uri>().is_err());
        let uri: Uri = "https://a;b.test/".parse().expect("a URI admits it");
        assert!(matches!(target_of(&uri), Err(ureq::Error::BadUri(_))));
        assert_eq!(
            host_of("https://Cdn-1.Models_X.test./x").as_deref(),
            Some("cdn-1.models_x.test.")
        );
        assert_eq!(host_of("https://10.0.0.1/x").as_deref(), Some("10.0.0.1"));
    }

    #[test]
    fn the_veto_lookup_without_a_test_resolver_answers() {
        // The production branch of `local_answers` (no test resolver), on a literal, which
        // `to_socket_addrs` reads without DNS: offline and deterministic. It does not show more
        // than 16 answers kept; no portable offline name has that many.
        let policy = ModelPolicy::new(Origins::Any);
        let ips = policy
            .local_answers("127.0.0.1", 443, Duration::from_secs(3))
            .unwrap();
        assert_eq!(ips, Some(vec![IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)]));
    }
}

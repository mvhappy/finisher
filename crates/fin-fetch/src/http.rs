//! The HTTP client (4C Decision 33): `ureq` over `rustls` with the `ring` provider and the
//! platform verifier (the OS trust store, so corporate CAs work); connect timeout 10 s, idle
//! read timeout 30 s. `https` only, except plain `http` to loopback in `test-hooks` builds
//! when asked (fonts only).
//!
//! **Proxies** for fonts are `ureq::Proxy::try_from_env`'s (a [`ModelPolicy`] has its own,
//! [`crate::proxy`]: a `CONNECT` tunnel by the target's name, with a local address veto):
//! - the first of `ALL_PROXY`, `HTTPS_PROXY`, `HTTP_PROXY` (and their lowercase forms) that
//!   parses is used for every request, so `ALL_PROXY` wins over `HTTPS_PROXY`; `NO_PROXY`
//!   (exact hosts, `*.x`, `.x`, `*`) bypasses it. An HTTP proxy is used with `CONNECT`;
//!   SOCKS proxies are not supported (they are skipped);
//! - with none set, on Windows, the user's system proxy (`ProxyEnable` and a single
//!   `host:port` `ProxyServer` in the registry). A per-protocol `ProxyServer`
//!   (`http=…;https=…`) does not parse and the fetch goes direct; PAC files and WPAD are not
//!   read. Behind such a proxy, set `HTTPS_PROXY`.

use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

use ureq::tls::{Certificate, RootCerts, TlsConfig, TlsProvider};
use ureq::unversioned::resolver::DefaultResolver;
use ureq::unversioned::transport::{Connector, DefaultConnector, RustlsConnector, TcpConnector};

use crate::policy::{AddressRefused, MAX_REDIRECTS, ModelPolicy, PolicyResolver, join};
use crate::proxy::tunnel::{ProxyFailed, TunnelConnector};
use crate::proxy::{Proxies, ProxySettings};
use crate::{Failure, is_loopback_http};

pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// A response body to read: from the start (`200`) or from `start` (`206`).
pub struct Body {
    pub start: u64,
    /// The last byte a `206` states (`Content-Range: bytes <start>-<last>/…`).
    pub last: Option<u64>,
    /// The whole representation's size a `206` states (`Content-Range: …/<total>`).
    pub total: Option<u64>,
    /// `Content-Length` when sent.
    pub length: Option<u64>,
    pub reader: Box<dyn Read + Send>,
}

/// How to build an [`Http`].
#[derive(Debug, Clone)]
pub struct HttpOptions {
    pub user_agent: String,
    /// Plain `http` to loopback; honoured only in `test-hooks` builds and without a policy.
    pub allow_loopback_http: bool,
    /// Proxies from the environment (and the Windows system proxy) for fonts; ignored under a
    /// policy, whose `proxies` decide.
    pub proxy_from_env: bool,
    /// The model fetch policy; `None` for fonts.
    pub policy: Option<ModelPolicy>,
}

pub struct Http {
    agent: ureq::Agent,
    allow_loopback_http: bool,
    policy: Option<ModelPolicy>,
    /// A model policy's proxy setting that could not be read: every fetch fails with it.
    proxy_error: Option<Failure>,
}

impl Http {
    pub fn new(opts: HttpOptions) -> Http {
        let strict = opts.policy.is_some();
        let allow_loopback_http =
            opts.allow_loopback_http && !strict && cfg!(feature = "test-hooks");
        let roots = opts
            .policy
            .as_ref()
            .map(ModelPolicy::roots)
            .unwrap_or_default();
        let root_certs = if roots.is_empty() {
            RootCerts::PlatformVerifier
        } else {
            RootCerts::new_with_certs(
                &roots
                    .iter()
                    .map(|d| Certificate::from_der(d).to_owned())
                    .collect::<Vec<_>>(),
            )
        };
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(root_certs)
            .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .build();
        let config = ureq::Agent::config_builder()
            .tls_config(tls)
            .proxy(if opts.proxy_from_env && !strict {
                ureq::Proxy::try_from_env()
            } else {
                None
            })
            .https_only(!allow_loopback_http)
            .http_status_as_error(false)
            // Under a policy every hop is followed (and checked) by `get` itself.
            .max_redirects(if strict { 0 } else { 5 })
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_per_read(Some(READ_TIMEOUT))
            .user_agent(opts.user_agent.as_str())
            .build();
        let (proxy, proxy_error) = match opts.policy.as_ref().map(|p| &p.proxies) {
            Some(Proxies::System) => match ProxySettings::from_system() {
                Ok(p) => (p, None),
                Err(f) => (None, Some(f)),
            },
            Some(Proxies::Fixed(p)) => (Some(p.clone()), None),
            Some(Proxies::Direct) | None => (None, None),
        };
        let agent = match (&opts.policy, proxy) {
            (Some(p), Some(proxy)) => ureq::Agent::with_parts(
                config,
                TunnelConnector {
                    proxy: proxy.clone(),
                    policy: p.clone(),
                    user_agent: opts.user_agent.clone(),
                }
                .chain(TcpConnector::default())
                .chain(RustlsConnector::default()),
                PolicyResolver {
                    policy: p.clone(),
                    proxy: Some(proxy),
                },
            ),
            (Some(p), None) => ureq::Agent::with_parts(
                config,
                DefaultConnector::default(),
                PolicyResolver {
                    policy: p.clone(),
                    proxy: None,
                },
            ),
            (None, _) => ureq::Agent::with_parts(
                config,
                DefaultConnector::default(),
                DefaultResolver::default(),
            ),
        };
        Http {
            agent,
            allow_loopback_http,
            policy: opts.policy,
            proxy_error,
        }
    }

    /// Whether the model policy's rules apply (statuses, ranges and disk errors).
    pub fn strict(&self) -> bool {
        self.policy.is_some()
    }

    /// Refuses anything but `https` (and loopback `http` when allowed).
    pub fn check_url(&self, url: &str) -> Result<(), Failure> {
        if url.starts_with("https://") || (self.allow_loopback_http && is_loopback_http(url)) {
            return Ok(());
        }
        Err(Failure::new(
            "insecureUrl",
            format!("{url} is not https"),
            false,
        ))
    }

    /// `GET url`, asking for the bytes from `from` on when `from > 0`. A `206` that does not
    /// start at `from` is refused (`badRange`); a `200` is a body from the start. Under a
    /// policy, redirects are followed here, each hop checked.
    pub fn get(&self, url: &str, from: u64) -> Result<Body, Failure> {
        let Some(policy) = &self.policy else {
            return self.get_once(url, from).map(|r| match r {
                Hop::Body(b) => b,
                Hop::Redirect(_) => unreachable!("ureq follows redirects without a policy"),
            });
        };
        if let Some(f) = &self.proxy_error {
            return Err(f.clone());
        }
        let mut url = url.to_string();
        for hop in 0..=MAX_REDIRECTS {
            self.check_url(&url)?;
            policy.check_origin(&url)?;
            match self.get_once(&url, from)? {
                Hop::Body(b) => return Ok(b),
                Hop::Redirect(_) if hop == MAX_REDIRECTS => break,
                Hop::Redirect(loc) => {
                    url = join(&url, &loc).ok_or_else(|| {
                        Failure::new("redirect", format!("{url} redirects to {loc:?}"), false)
                    })?;
                }
            }
        }
        Err(Failure::new(
            "redirect",
            format!("more than {MAX_REDIRECTS} redirects"),
            false,
        ))
    }

    fn get_once(&self, url: &str, from: u64) -> Result<Hop, Failure> {
        let strict = self.strict();
        self.check_url(url)?;
        let mut req = self.agent.get(url);
        if from > 0 {
            req = req.header("Range", format!("bytes={from}-"));
        }
        let resp = req.call().map_err(|e| {
            let (reason, retry) = classify(&e);
            Failure::new(reason, e.to_string(), retry)
        })?;
        let status = resp.status().as_u16();
        let header = |name: &str| {
            resp.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        let length = header("content-length").and_then(|v| v.trim().parse::<u64>().ok());
        let range = header("content-range").unwrap_or_default();
        let (start, last, total) = match status {
            200 => (0, None, None),
            206 if from > 0 => {
                let (first, last, total) = content_range(&range);
                if first != Some(from) {
                    return Err(Failure::new(
                        "badRange",
                        format!("asked for bytes from {from}, got {range:?}"),
                        !strict,
                    ));
                }
                (from, last, total)
            }
            301 | 302 | 303 | 307 | 308 if strict => {
                return match header("location") {
                    Some(loc) => Ok(Hop::Redirect(loc)),
                    None => Err(Failure::new(
                        "redirect",
                        format!("{url} redirects nowhere"),
                        false,
                    )),
                };
            }
            s => {
                // 408, 425, 429 and 5xx may pass for fonts; a model fetch fails at once.
                let retry = !strict && (matches!(s, 408 | 425 | 429) || s >= 500);
                return Err(Failure::new(
                    format!("http{s}"),
                    format!("{url} answered {s}"),
                    retry,
                ));
            }
        };
        let reader = Box::new(resp.into_body().into_reader());
        Ok(Hop::Body(Body {
            start,
            last,
            total,
            length,
            reader,
        }))
    }
}

enum Hop {
    Body(Body),
    Redirect(String),
}

/// A failed call's reason and whether the same URL is worth another attempt: TLS and
/// certificate errors, redirect loops, refused redirects, refused addresses and bad URLs fail
/// at once; network trouble is retried; a proxy's failure says itself ([`ProxyFailed`]).
fn classify(e: &ureq::Error) -> (&'static str, bool) {
    use ureq::Error as E;
    if let E::Io(io) = e
        && let Some(p) = io.get_ref().and_then(|i| i.downcast_ref::<ProxyFailed>())
    {
        return (p.reason, p.retry);
    }
    match e {
        E::Rustls(_) | E::Tls(_) | E::Pem(_) | E::TlsRequired => ("tls", false),
        E::Io(io) if io.get_ref().is_some_and(|i| i.is::<rustls::Error>()) => ("tls", false),
        E::Io(io) if io.get_ref().is_some_and(|i| i.is::<AddressRefused>()) => {
            ("privateAddress", false)
        }
        E::TooManyRedirects | E::RedirectFailed => ("redirect", false),
        E::RequireHttpsOnly(_) => ("insecureUrl", false),
        E::BadUri(_) | E::Http(_) | E::InvalidProxyUrl => ("badUrl", false),
        _ => ("network", true),
    }
}

/// The first byte, the last byte and the total of `bytes <first>-<last>/<total>`.
fn content_range(v: &str) -> (Option<u64>, Option<u64>, Option<u64>) {
    let Some(rest) = v.trim().strip_prefix("bytes ") else {
        return (None, None, None);
    };
    let (span, total) = rest.split_once('/').unwrap_or((rest, ""));
    let (first, last) = span.split_once('-').unwrap_or((span, ""));
    (
        first.trim().parse().ok(),
        last.trim().parse().ok(),
        total.trim().parse().ok(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_http_is_recognised() {
        assert!(is_loopback_http("http://127.0.0.1:8080/x"));
        assert!(is_loopback_http("http://localhost/x"));
        assert!(is_loopback_http("http://[::1]:9/x"));
        assert!(!is_loopback_http("http://127.0.0.1.example.com/x"));
        assert!(!is_loopback_http("https://127.0.0.1/x"));
        assert!(!is_loopback_http("http://example.com/x"));
    }

    #[test]
    fn tls_and_redirect_errors_are_not_retried() {
        let cert = ureq::Error::Rustls(rustls::Error::InvalidCertificate(
            rustls::CertificateError::UnknownIssuer,
        ));
        assert_eq!(classify(&cert), ("tls", false));
        let wrapped = ureq::Error::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            rustls::Error::InvalidCertificate(rustls::CertificateError::Expired),
        ));
        assert_eq!(classify(&wrapped), ("tls", false));
        assert_eq!(
            classify(&ureq::Error::TooManyRedirects),
            ("redirect", false)
        );
        assert_eq!(classify(&ureq::Error::ConnectionFailed), ("network", true));
        assert_eq!(classify(&ureq::Error::HostNotFound), ("network", true));
    }

    #[test]
    fn content_range_parses() {
        assert_eq!(
            content_range("bytes 100-199/200"),
            (Some(100), Some(199), Some(200))
        );
        assert_eq!(
            content_range("bytes 100-199/*"),
            (Some(100), Some(199), None)
        );
        assert_eq!(content_range("bytes */200"), (None, None, Some(200)));
    }
}

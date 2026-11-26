//! The `CONNECT` tunnel, first in the model client's connector chain (`ureq` knows no proxy).
//!
//! For a target the bypass list names, it steps aside: the model policy's resolver has resolved,
//! checked and pinned the target's addresses, and the next connectors connect to them directly.
//! For any other target the resolver hands over no address (owner decision 2026-11-26,
//! option C), and this connector, within the connection's connect budget:
//! 1. runs the policy's local veto ([`crate::ModelPolicy::veto`], at most
//!    [`crate::LOCAL_LOOKUP`]): a refused address ends the fetch (`privateAddress`)
//!    before the proxy is contacted; an answer that is all public, or none, goes on;
//! 2. resolves the proxy with the system resolver (unchecked: a proxy may well be private),
//!    connects to it (TLS for an `https` proxy) and asks `CONNECT <host>:<port>` by the
//!    target's name, so the proxy resolves it;
//! 3. hands the tunnel on; `ureq`'s TLS connector then runs TLS to the target's name inside it.

use std::fmt;
use std::io::{self, Write};

use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, Resolver};
use ureq::unversioned::transport::time::{Duration, Instant};
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, NextTimeout, RustlsConnector, TcpConnector, Transport,
    TransportAdapter,
};

use super::ProxySettings;
use crate::policy::{ModelPolicy, target_of};

/// The longest proxy answer head read.
const MAX_HEAD: usize = 16 * 1024;

/// A proxy failure (`classify` reads `reason` and `retry`); the message never holds credentials.
#[derive(Debug)]
pub(crate) struct ProxyFailed {
    pub reason: &'static str,
    pub retry: bool,
    pub message: String,
}

impl fmt::Display for ProxyFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ProxyFailed {}

fn failed(reason: &'static str, retry: bool, message: String) -> ureq::Error {
    ureq::Error::Io(io::Error::other(ProxyFailed {
        reason,
        retry,
        message,
    }))
}

#[derive(Debug)]
pub(crate) struct TunnelConnector {
    pub proxy: ProxySettings,
    pub policy: ModelPolicy,
    pub user_agent: String,
}

/// A transport inside a tunnel: not TLS yet, whatever carries it (so the target's TLS runs).
#[derive(Debug)]
pub(crate) struct Tunnel(Box<dyn Transport>);

impl Transport for Tunnel {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.0.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), ureq::Error> {
        self.0.transmit_output(amount, timeout)
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        self.0.await_input(timeout)
    }

    fn is_open(&mut self) -> bool {
        self.0.is_open()
    }

    fn is_tls(&self) -> bool {
        false
    }
}

impl Connector<()> for TunnelConnector {
    type Out = Tunnel;

    fn connect(
        &self,
        details: &ConnectionDetails,
        _chained: Option<()>,
    ) -> Result<Option<Tunnel>, ureq::Error> {
        let (host, port) = target_of(details.uri)?;
        if self.proxy.bypasses(&host, port) {
            return Ok(None);
        }
        let target = if host.contains(':') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        };
        self.tunnel(details, &target).map(Some)
    }
}

impl TunnelConnector {
    fn tunnel(&self, details: &ConnectionDetails, target: &str) -> Result<Tunnel, ureq::Error> {
        let url = &self.proxy.url;
        let shown = self.proxy.describe();
        let unreachable = |e: &dyn fmt::Display| {
            failed(
                "proxy",
                true,
                format!("could not reach the proxy {shown} to ask for {target}: {e}"),
            )
        };
        // One deadline for the whole proxy leg (the target's local lookup, the proxy's lookup,
        // connect, TLS, CONNECT and its answer): the connection's budget, measured from its
        // start, so a slow resolver or a slow or dripping proxy cannot hold the fetch past it.
        let timed_out = || {
            failed(
                "proxy",
                true,
                format!(
                    "the proxy {shown} did not complete CONNECT to {target} within the connect \
                     timeout"
                ),
            )
        };
        let left = || time_left(details).ok_or_else(timed_out);
        let fail = |e: ureq::Error| match e {
            ureq::Error::Timeout(_) => timed_out(),
            ureq::Error::Io(io) if matches!(io.kind(), io::ErrorKind::TimedOut) => timed_out(),
            e => unreachable(&e),
        };
        // The veto first: a refused target never reaches the proxy.
        self.policy.veto(details.uri, details.config, left()?)?;
        let uri: Uri = url.to_string().parse().map_err(|e| unreachable(&e))?;
        let addrs = DefaultResolver::default()
            .resolve(&uri, details.config, left()?)
            .map_err(fail)?;
        // Connect and TLS measure their budget from `now`: what is left, from this moment.
        let at = ConnectionDetails {
            uri: &uri,
            addrs,
            config: details.config,
            request_level: details.request_level,
            resolver: details.resolver,
            now: (details.current_time)(),
            timeout: left()?,
            current_time: details.current_time.clone(),
            run_connector: details.run_connector.clone(),
            register_shutdown: details.register_shutdown.clone(),
        };
        let tcp = Connector::<()>::connect(&TcpConnector::default(), &at, None)
            .map_err(fail)?
            .ok_or_else(|| unreachable(&"no connection"))?;
        let transport: Box<dyn Transport> = if url.tls {
            let tls = RustlsConnector::default()
                .connect(&at, Some(tcp))
                .map_err(|e| match e {
                    ureq::Error::Timeout(_) => timed_out(),
                    e => failed(
                        "proxy",
                        false,
                        format!("TLS to the proxy {shown} failed, asking for {target}: {e}"),
                    ),
                })?
                .ok_or_else(|| unreachable(&"no TLS connection"))?;
            tls.boxed()
        } else {
            tcp.boxed()
        };

        let mut w = TransportAdapter::new(transport, details.current_time.clone());
        w.set_timeout(left()?);
        let mut head = format!(
            "CONNECT {target} HTTP/1.1\r\nHost: {target}\r\nUser-Agent: {}\r\n",
            self.user_agent
        );
        if let Some(auth) = url.authorization() {
            head.push_str(&format!("Proxy-Authorization: {auth}\r\n"));
        }
        head.push_str("\r\n");
        w.write_all(head.as_bytes())
            .and_then(|()| w.flush())
            .map_err(|e| fail(ureq::Error::Io(e)))?;
        let mut transport = w.into_inner();

        let status = loop {
            let input = transport.buffers().input();
            if let Some(end) = head_end(input) {
                let status = status_of(&input[..end]);
                transport.buffers().input_consume(end);
                break status;
            }
            if input.len() > MAX_HEAD {
                break None;
            }
            match transport.await_input(left()?) {
                Ok(true) => {}
                Ok(false) => {
                    return Err(failed(
                        "proxy",
                        true,
                        format!(
                            "the proxy {shown} closed the connection before answering CONNECT \
                             to {target}"
                        ),
                    ));
                }
                Err(e) => return Err(fail(e)),
            }
        };
        match status {
            Some(200..=299) => Ok(Tunnel(transport)),
            Some(407) => Err(failed(
                "proxyAuth",
                false,
                format!("the proxy {shown} asks for credentials to CONNECT to {target} (407)"),
            )),
            Some(s @ (502..=504)) => Err(failed(
                "proxy",
                true,
                format!("the proxy {shown} could not reach {target} ({s})"),
            )),
            Some(s) => Err(failed(
                "proxy",
                s >= 500,
                format!("the proxy {shown} refused CONNECT to {target} ({s})"),
            )),
            None => Err(failed(
                "proxy",
                false,
                format!("the proxy {shown} did not answer CONNECT to {target} with HTTP"),
            )),
        }
    }
}

/// The connection's budget left (`None` once spent; an unbounded budget stays unbounded).
fn time_left(details: &ConnectionDetails) -> Option<NextTimeout> {
    let mut t = details.timeout;
    if let (Duration::Exact(budget), Instant::Exact(start), Instant::Exact(now)) =
        (t.after, details.now, (details.current_time)())
    {
        let left = budget.saturating_sub(now.saturating_duration_since(start));
        if left.is_zero() {
            return None;
        }
        t.after = Duration::Exact(left);
    }
    Some(t)
}

/// The length of an answer head through its blank line: `CRLF CRLF`, or bare `LF LF` (and
/// mixtures), which some proxies send.
fn head_end(input: &[u8]) -> Option<usize> {
    input.iter().enumerate().find_map(|(i, b)| {
        if *b != b'\n' {
            return None;
        }
        match input.get(i + 1..) {
            Some([b'\n', ..]) => Some(i + 2),
            Some([b'\r', b'\n', ..]) => Some(i + 3),
            _ => None,
        }
    })
}

/// The status code of an HTTP/1.x status line (`HTTP/1.1 200 …`).
fn status_of(head: &[u8]) -> Option<u16> {
    let line = head.split(|b| *b == b'\r' || *b == b'\n').next()?;
    let line = std::str::from_utf8(line).ok()?;
    let mut parts = line.split(' ');
    let version = parts.next()?;
    if !version.starts_with("HTTP/1.") {
        return None;
    }
    let code = parts.next()?;
    (code.len() == 3).then(|| code.parse().ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::{head_end, status_of};

    #[test]
    fn finds_the_end_of_the_head() {
        assert_eq!(head_end(b"HTTP/1.1 200 OK\r\n\r\nTLS"), Some(19));
        assert_eq!(head_end(b"HTTP/1.1 200 OK\n\nTLS"), Some(17));
        assert_eq!(head_end(b"HTTP/1.1 200 OK\r\nX: y\n\r\n"), Some(24));
        assert_eq!(head_end(b"HTTP/1.1 200 OK\r\n"), None);
        assert_eq!(head_end(b"HTTP/1.1 200 OK\r\n\r"), None);
    }

    #[test]
    fn reads_status_lines() {
        assert_eq!(status_of(b"HTTP/1.1 200 OK\nX: y"), Some(200));
        assert_eq!(status_of(b"HTTP/1.1 200 Connection established"), Some(200));
        assert_eq!(status_of(b"HTTP/1.0 407 Proxy Auth\r\nX: y"), Some(407));
        assert_eq!(status_of(b"HTTP/1.1 200"), Some(200));
        assert_eq!(status_of(b"SSH-2.0-x"), None);
        assert_eq!(status_of(b"HTTP/1.1 2000 x"), None);
    }
}

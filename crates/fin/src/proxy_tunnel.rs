//! Reaching the agent listener from inside Claude Code's Bash sandbox (#296).
//!
//! The sandbox gives Bash its own network namespace on Linux (a raw connect to the server's
//! loopback listener gets `Connection refused`) and Seatbelt refuses it on macOS (`Operation
//! not permitted`). What the sandbox does allow is its own HTTP proxy, which it names in
//! `HTTP_PROXY`; when Finisher's settings allow `127.0.0.1:<port>`, a `CONNECT` tunnel through
//! that proxy reaches the listener. The owner's decision (#296, Q2) is that `fin` tunnels
//! through that proxy and otherwise connects directly as before.
//!
//! The direct connect is tried first and the tunnel only when it fails (review O4): inside the
//! sandbox it fails at once (Linux `ECONNREFUSED`, macOS `EPERM`), and outside it a user's own
//! loopback proxy (cntlm, mitmproxy) never sees `fin`'s framing or credential while the server
//! answers directly. The whole attempt is held to one deadline, `wait` (review O5).
//!
//! Two rules are ours, on purpose:
//! - only a loopback proxy is used, and only for a loopback target: the connection to the
//!   server never leaves the machine, whatever `HTTP_PROXY` says;
//! - `NO_PROXY` is ignored: the sandbox lists `127.0.0.1` there, yet the proxy is the only
//!   way out of it.
//!
//! The stream that comes back is used exactly like a direct one: after the `200` the proxy
//! relays bytes both ways, so the framing above it is unchanged.

use std::error::Error;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;

/// The proxy's response headers are read one byte at a time up to here, no further.
const MAX_HEADERS: usize = 8 * 1024;

/// Connects to `addr`, through the sandbox's proxy when `HTTP_PROXY` (else `http_proxy`)
/// names a loopback HTTP proxy and `addr` is loopback; directly otherwise.
pub fn connect(addr: &SocketAddr, wait: Duration) -> io::Result<TcpStream> {
    let proxy = ["HTTP_PROXY", "http_proxy"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty());
    connect_via(addr, wait, proxy.as_deref())
}

/// [`connect`] with the proxy variable's value given: the direct connect first, the tunnel
/// only when it fails, both within `wait`. When both fail, the tunnel's error is returned once
/// the proxy was reached (inside the sandbox it is the one that says what is wrong, its
/// refusal's status); an unreachable proxy returns the direct error.
pub fn connect_via(
    addr: &SocketAddr,
    wait: Duration,
    proxy: Option<&str>,
) -> io::Result<TcpStream> {
    let Some(proxy) = proxy
        .and_then(parse_proxy)
        .filter(|_| addr.ip().is_loopback())
    else {
        return TcpStream::connect_timeout(addr, wait);
    };
    let deadline = Instant::now() + wait;
    let direct_err = match TcpStream::connect_timeout(addr, wait) {
        Ok(stream) => return Ok(stream),
        Err(e) => e,
    };
    match tunnel(&proxy, addr, deadline) {
        Ok(stream) => Ok(stream),
        Err(Tunnel::Unreached) => Err(direct_err),
        Err(Tunnel::Failed(e)) => Err(e),
    }
}

/// Why a tunnel failed: the proxy itself could not be reached, or it was and the tunnel failed.
enum Tunnel {
    Unreached,
    Failed(io::Error),
}

/// What is left of `deadline`, or a `TimedOut` error when nothing is.
fn left(deadline: Instant) -> io::Result<Duration> {
    let d = deadline.saturating_duration_since(Instant::now());
    if d.is_zero() {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "the sandbox's proxy did not answer the tunnel in time",
        ));
    }
    Ok(d)
}

/// Whether `e` is the proxy answering the `CONNECT` with something other than `200`: its
/// message (naming the proxy's status) is then the reason to show.
pub fn is_refusal(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|inner| inner.is::<Refused>())
}

#[derive(Debug)]
struct Refused(String);

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for Refused {}

#[derive(Debug, PartialEq)]
struct Proxy {
    addr: SocketAddr,
    /// `user:password`, percent-decoded; `user:` when only a user is given.
    credentials: Option<Vec<u8>>,
}

/// `http://[userinfo@]host:port[/]` with a loopback host; anything else is not tunnelled.
fn parse_proxy(value: &str) -> Option<Proxy> {
    let scheme_end = value.find("://")?;
    if !value[..scheme_end].eq_ignore_ascii_case("http") {
        return None;
    }
    let rest = &value[scheme_end + 3..];
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    if rest.contains(['/', '?', '#']) {
        return None;
    }
    let (userinfo, hostport) = match rest.rsplit_once('@') {
        Some((u, h)) => (Some(u), h),
        None => (None, rest),
    };
    let (host, port) = if let Some(bracketed) = hostport.strip_prefix('[') {
        let (host, after) = bracketed.split_once(']')?;
        (host, after.strip_prefix(':')?)
    } else {
        let (host, port) = hostport.rsplit_once(':')?;
        if host.contains(':') {
            return None;
        }
        (host, port)
    };
    let port: u16 = port.parse().ok().filter(|p| *p != 0)?;
    let ip = if host.eq_ignore_ascii_case("localhost") {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    } else {
        host.parse::<IpAddr>().ok().filter(IpAddr::is_loopback)?
    };
    let credentials = userinfo.map(|u| {
        let (user, pass) = u.split_once(':').unwrap_or((u, ""));
        let mut c = percent_decode(user);
        c.push(b':');
        c.extend(percent_decode(pass));
        c
    });
    Some(Proxy {
        addr: SocketAddr::new(ip, port),
        credentials,
    })
}

/// `%XX` escapes decoded; a malformed escape is kept as it is.
fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%'
            && let (Some(hi), Some(lo)) = (
                b.get(i + 1).copied().and_then(hex),
                b.get(i + 2).copied().and_then(hex),
            )
        {
            out.push((hi * 16 + lo) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

fn tunnel(proxy: &Proxy, target: &SocketAddr, deadline: Instant) -> Result<TcpStream, Tunnel> {
    let wait = left(deadline).map_err(|_| Tunnel::Unreached)?;
    let mut stream =
        TcpStream::connect_timeout(&proxy.addr, wait).map_err(|_| Tunnel::Unreached)?;
    handshake(&mut stream, proxy, target, deadline).map_err(Tunnel::Failed)?;
    Ok(stream)
}

/// The `CONNECT` and its answer, within `deadline`; the stream comes back with no timeouts set.
fn handshake(
    stream: &mut TcpStream,
    proxy: &Proxy,
    target: &SocketAddr,
    deadline: Instant,
) -> io::Result<()> {
    stream.set_write_timeout(Some(left(deadline)?))?;
    // `SocketAddr`'s display brackets an IPv6 address, as the request target needs.
    let mut request = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n");
    if let Some(c) = &proxy.credentials {
        request.push_str(&format!("Proxy-Authorization: Basic {}\r\n", B64.encode(c)));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes())?;
    stream.flush()?;
    let headers = read_headers(stream, deadline)?;
    let text = String::from_utf8_lossy(&headers);
    let status = text.lines().next().unwrap_or("").trim();
    let mut parts = status.split_whitespace();
    let ok = parts.next().is_some_and(|v| v.starts_with("HTTP/1.")) && parts.next() == Some("200");
    if !ok {
        return Err(io::Error::new(
            io::ErrorKind::ConnectionRefused,
            Refused(format!(
                "the sandbox's proxy refused the tunnel to {target}: {status}"
            )),
        ));
    }
    // `TimedConn` sets its own timeouts.
    stream.set_read_timeout(None)?;
    stream.set_write_timeout(None)?;
    Ok(())
}

/// Reads up to and including the blank line that ends the headers, one byte at a time (the
/// server may speak first, and its bytes right after the headers must stay in the stream), each
/// read bounded by what is left of `deadline` (review O5: a slow drip cannot stretch it).
fn read_headers(stream: &mut TcpStream, deadline: Instant) -> io::Result<Vec<u8>> {
    let mut headers = Vec::new();
    let mut byte = [0u8; 1];
    while !headers.ends_with(b"\r\n\r\n") {
        if headers.len() >= MAX_HEADERS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("the sandbox's proxy sent more than {MAX_HEADERS} bytes of headers"),
            ));
        }
        stream.set_read_timeout(Some(left(deadline)?))?;
        match stream.read(&mut byte) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the sandbox's proxy closed the connection before answering the tunnel",
                ));
            }
            Ok(_) => headers.push(byte[0]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the sandbox's proxy did not answer the tunnel in time",
                ));
            }
            Err(e) => return Err(e),
        }
    }
    Ok(headers)
}

#[cfg(test)]
#[path = "proxy_tunnel_tests.rs"]
mod tests;

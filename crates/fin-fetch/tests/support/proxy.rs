//! A loopback `CONNECT` proxy for `fin-fetch`'s proxy tests: it records each request line, `Host`
//! and `Proxy-Authorization`, then tunnels to the target the request names (its own DNS answers
//! every `*.test` name with loopback), answers a fixed status,
//! or asks for credentials; or misbehaves (a split or bare-`LF` answer, an answer dripped a byte
//! at a time, TLS terminated at the proxy). Plain, or TLS with its own per-run certificate for
//! `127.0.0.1`.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

/// What the proxy does with a `CONNECT`.
#[derive(Debug, Clone)]
pub enum Mode {
    /// Answers `200` and relays bytes both ways.
    Tunnel,
    /// Answers this status and hangs up.
    Status(u16),
    /// Tunnels when `Proxy-Authorization` is exactly this value, else answers `407`.
    Auth(String),
    /// Sends these pieces of an answer, `gap` apart, then tunnels (plain proxy only).
    Answer(Vec<&'static [u8]>, Duration),
    /// Starts a `200` answer and never ends its head: a byte every `gap`, for up to 60 s.
    Drip(Duration),
    /// Answers `200`, then terminates the client's TLS itself with a certificate of its own
    /// for these names (`Proxy::mitm_der`).
    Mitm(Vec<String>),
}

#[derive(Debug, Clone)]
pub struct Request {
    /// The request line, e.g. `CONNECT 127.0.0.1:4433 HTTP/1.1`.
    pub line: String,
    /// The `CONNECT` target (`host:port`).
    pub target: String,
    /// The `Host` header.
    pub host: Option<String>,
    pub authorization: Option<String>,
}

pub struct Proxy {
    pub port: u16,
    pub tls: bool,
    /// The certificate a TLS proxy presents (DER).
    pub cert_der: Vec<u8>,
    /// The certificate a `Mitm` proxy presents inside the tunnel (DER).
    pub mitm_der: Vec<u8>,
    requests: Arc<Mutex<Vec<Request>>>,
}

fn server_config(names: Vec<String>) -> (Arc<rustls::ServerConfig>, Vec<u8>) {
    let ck = rcgen::generate_simple_self_signed(names).unwrap();
    let der = ck.cert.der().to_vec();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(ck.signing_key.serialize_der()));
    let cfg = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![CertificateDer::from(der.clone())], key)
    .unwrap();
    (Arc::new(cfg), der)
}

impl Proxy {
    pub fn plain(mode: Mode) -> Proxy {
        Proxy::start(mode, false)
    }

    pub fn tls(mode: Mode) -> Proxy {
        Proxy::start(mode, true)
    }

    fn start(mode: Mode, tls: bool) -> Proxy {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (cfg, cert_der) = server_config(vec!["127.0.0.1".to_string()]);
        let (mitm, mitm_der) = match &mode {
            Mode::Mitm(names) => server_config(names.clone()),
            _ => (cfg.clone(), Vec::new()),
        };
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let (mode, seen, cfg, mitm) =
                    (mode.clone(), seen.clone(), cfg.clone(), mitm.clone());
                std::thread::spawn(move || {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                    if tls {
                        let Ok(conn) = rustls::ServerConnection::new(cfg) else {
                            return;
                        };
                        let Ok(raw) = stream.try_clone() else { return };
                        serve_tls(rustls::StreamOwned::new(conn, stream), raw, &mode, &seen);
                    } else {
                        serve_plain(stream, &mode, &seen, mitm);
                    }
                });
            }
        });
        Proxy {
            port,
            tls,
            cert_der,
            mitm_der,
            requests,
        }
    }

    /// `http://127.0.0.1:<port>` (or `https://…` for a TLS proxy).
    pub fn url(&self) -> String {
        self.url_with("")
    }

    /// The proxy URL with `userinfo@` before the host (`user:pass`).
    pub fn url_with(&self, userinfo: &str) -> String {
        let scheme = if self.tls { "https" } else { "http" };
        let at = if userinfo.is_empty() { "" } else { "@" };
        format!("{scheme}://{userinfo}{at}127.0.0.1:{}", self.port)
    }

    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }
}

/// Reads one request head; returns it, or `None` when the client hung up.
fn head<R: BufRead>(r: &mut R) -> Option<Request> {
    let mut line = String::new();
    if r.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let line = line.trim_end().to_string();
    let target = line.split_whitespace().nth(1).unwrap_or("").to_string();
    let mut authorization = None;
    let mut host = None;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).ok()? == 0 {
            return None;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((name, value)) = h.split_once(':') {
            if name.eq_ignore_ascii_case("proxy-authorization") {
                authorization = Some(value.trim().to_string());
            } else if name.eq_ignore_ascii_case("host") {
                host = Some(value.trim().to_string());
            }
        }
    }
    Some(Request {
        line,
        target,
        host,
        authorization,
    })
}

/// Connects to a `CONNECT` target as the proxy resolves it: a `*.test` name is loopback (the
/// proxy's DNS, which the client's need not share), anything else as written.
fn dial(target: &str) -> std::io::Result<TcpStream> {
    match target.rsplit_once(':') {
        Some((host, port)) if host.ends_with(".test") => {
            TcpStream::connect(("127.0.0.1", port.parse::<u16>().unwrap_or(0)))
        }
        _ => TcpStream::connect(target),
    }
}

/// The status to answer, `None` to tunnel.
fn answer(req: &Request, mode: &Mode) -> Option<u16> {
    if !req.line.starts_with("CONNECT ") {
        return Some(405);
    }
    match mode {
        Mode::Tunnel => None,
        Mode::Status(s) => Some(*s),
        Mode::Auth(want) if req.authorization.as_deref() == Some(want.as_str()) => None,
        Mode::Auth(_) => Some(407),
        Mode::Answer(..) | Mode::Drip(_) | Mode::Mitm(_) => None,
    }
}

fn reply(out: &mut impl Write, status: u16) {
    let extra = if status == 407 {
        "Proxy-Authenticate: Basic realm=\"test\"\r\n"
    } else {
        ""
    };
    let _ = write!(
        out,
        "HTTP/1.1 {status} Test\r\n{extra}Content-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let _ = out.flush();
}

fn serve_plain(
    stream: TcpStream,
    mode: &Mode,
    seen: &Mutex<Vec<Request>>,
    mitm: Arc<rustls::ServerConfig>,
) {
    let Ok(write_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    let Some(req) = head(&mut reader) else { return };
    seen.lock().unwrap().push(req.clone());
    let mut out = write_half;
    if let Some(status) = answer(&req, mode) {
        reply(&mut out, status);
        return;
    }
    match mode {
        Mode::Drip(gap) => {
            let _ = out.write_all(b"HTTP/1.1 200 OK\r\nX-Pad: ");
            let start = std::time::Instant::now();
            while start.elapsed() < Duration::from_secs(60) {
                std::thread::sleep(*gap);
                if out.write_all(b"a").and_then(|()| out.flush()).is_err() {
                    return;
                }
            }
            return;
        }
        Mode::Mitm(_) => {
            let _ = out.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n");
            let Ok(mut conn) = rustls::ServerConnection::new(mitm) else {
                return;
            };
            let mut client = reader.into_inner();
            while conn.is_handshaking() {
                if conn.complete_io(&mut client).is_err() {
                    return;
                }
            }
            return;
        }
        _ => {}
    }
    let Ok(upstream) = dial(&req.target) else {
        reply(&mut out, 502);
        return;
    };
    match mode {
        Mode::Answer(pieces, gap) => {
            for p in pieces {
                let _ = out.write_all(p);
                let _ = out.flush();
                std::thread::sleep(*gap);
            }
        }
        _ => {
            let _ = out.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n");
        }
    }
    // Anything the client sent past the head is still in the reader's buffer.
    let buffered = reader.buffer().to_vec();
    let client = reader.into_inner();
    let mut up_w = upstream.try_clone().unwrap();
    let _ = up_w.write_all(&buffered);
    let mut up_r = upstream;
    let mut client_w = out;
    let mut client_r = client;
    let t = std::thread::spawn(move || {
        let _ = std::io::copy(&mut up_r, &mut client_w);
        let _ = client_w.shutdown(Shutdown::Write);
    });
    let _ = std::io::copy(&mut client_r, &mut up_w);
    let _ = up_w.shutdown(Shutdown::Write);
    let _ = t.join();
}

/// A TLS proxy relays on one thread: the TLS stream cannot be split, so it polls both sides.
fn serve_tls(
    stream: rustls::StreamOwned<rustls::ServerConnection, TcpStream>,
    raw: TcpStream,
    mode: &Mode,
    seen: &Mutex<Vec<Request>>,
) {
    let mut reader = BufReader::new(stream);
    let Some(req) = head(&mut reader) else { return };
    seen.lock().unwrap().push(req.clone());
    if let Some(status) = answer(&req, mode) {
        reply(reader.get_mut(), status);
        return;
    }
    let Ok(mut upstream) = dial(&req.target) else {
        reply(reader.get_mut(), 502);
        return;
    };
    let _ = reader
        .get_mut()
        .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n");
    let _ = reader.get_mut().flush();
    let buffered = reader.buffer().to_vec();
    let mut client = reader.into_inner();
    let _ = upstream.write_all(&buffered);
    let tick = Some(Duration::from_millis(5));
    let _ = raw.set_read_timeout(tick);
    let _ = upstream.set_read_timeout(tick);
    let mut buf = vec![0u8; 64 * 1024];
    let mut idle = 0;
    while idle < 2000 {
        let mut moved = false;
        match client.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => {
                if upstream.write_all(&buf[..n]).is_err() {
                    return;
                }
                moved = true;
            }
            Err(e) if is_tick(&e) => {}
            Err(_) => return,
        }
        match upstream.read(&mut buf) {
            Ok(0) => {
                let _ = client.flush();
                return;
            }
            Ok(n) => {
                if client.write_all(&buf[..n]).is_err() || client.flush().is_err() {
                    return;
                }
                moved = true;
            }
            Err(e) if is_tick(&e) => {}
            Err(_) => return,
        }
        idle = if moved { 0 } else { idle + 1 };
    }
}

fn is_tick(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    )
}

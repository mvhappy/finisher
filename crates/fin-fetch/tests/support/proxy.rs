//! A loopback `CONNECT` proxy for `fin-fetch`'s proxy tests: it records each request line and
//! `Proxy-Authorization`, then tunnels to the address the request names, answers a fixed status,
//! or asks for credentials. Plain, or TLS with its own per-run certificate for `127.0.0.1`.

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
}

#[derive(Debug, Clone)]
pub struct Request {
    /// The request line, e.g. `CONNECT 127.0.0.1:4433 HTTP/1.1`.
    pub line: String,
    /// The `CONNECT` target (`host:port`).
    pub target: String,
    pub authorization: Option<String>,
}

pub struct Proxy {
    pub port: u16,
    pub tls: bool,
    /// The certificate a TLS proxy presents (DER).
    pub cert_der: Vec<u8>,
    requests: Arc<Mutex<Vec<Request>>>,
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
        let ck = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_string()]).unwrap();
        let cert_der = ck.cert.der().to_vec();
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(ck.signing_key.serialize_der()));
        let cfg = Arc::new(
            rustls::ServerConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![CertificateDer::from(cert_der.clone())], key)
            .unwrap(),
        );
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let (mode, seen, cfg) = (mode.clone(), seen.clone(), cfg.clone());
                std::thread::spawn(move || {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                    if tls {
                        let Ok(conn) = rustls::ServerConnection::new(cfg) else {
                            return;
                        };
                        let Ok(raw) = stream.try_clone() else { return };
                        serve_tls(rustls::StreamOwned::new(conn, stream), raw, &mode, &seen);
                    } else {
                        serve_plain(stream, &mode, &seen);
                    }
                });
            }
        });
        Proxy {
            port,
            tls,
            cert_der,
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
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).ok()? == 0 {
            return None;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((name, value)) = h.split_once(':')
            && name.eq_ignore_ascii_case("proxy-authorization")
        {
            authorization = Some(value.trim().to_string());
        }
    }
    Some(Request {
        line,
        target,
        authorization,
    })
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

fn serve_plain(stream: TcpStream, mode: &Mode, seen: &Mutex<Vec<Request>>) {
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
    let Ok(upstream) = TcpStream::connect(&req.target) else {
        reply(&mut out, 502);
        return;
    };
    let _ = out.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n");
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
    let Ok(mut upstream) = TcpStream::connect(&req.target) else {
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

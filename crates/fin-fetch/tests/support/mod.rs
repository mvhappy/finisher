//! An in-process HTTP/1.1 server on loopback for `fin-fetch`'s tests (no internet in tests),
//! plain or TLS with a per-run certificate for `models.test` and its aliases. Routes serve fixed
//! bytes with injectable faults, or redirect.

#![allow(dead_code)]

pub mod proxy;

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fin_fetch::{Http, HttpOptions, ModelPolicy, Origins, TestHooks};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

/// The names the test certificate covers.
pub const NAMES: [&str; 3] = ["models.test", "cdn.models.test", "other.test"];

#[derive(Clone, Default)]
pub struct Route {
    pub body: Arc<Vec<u8>>,
    /// Answer `Range: bytes=N-` with `206`.
    pub range: bool,
    /// The first `n` requests get `status` and no body.
    pub fail_first: usize,
    pub status: u16,
    /// The first `n` requests send only `truncate_at` bytes of the body, then hang up.
    pub truncate_first: usize,
    pub truncate_at: usize,
    /// A pause after every 16 KiB of body.
    pub chunk_delay: Duration,
    /// `Content-Range` states this `(last, total)` instead of the body's.
    pub range_override: Option<(usize, usize)>,
    /// Answer `302` to this location.
    pub redirect: Option<String>,
}

impl Route {
    pub fn new(body: Vec<u8>) -> Route {
        Route {
            body: Arc::new(body),
            range: true,
            status: 500,
            ..Route::default()
        }
    }

    pub fn redirect(to: &str) -> Route {
        Route {
            redirect: Some(to.to_string()),
            ..Route::default()
        }
    }
}

#[derive(Debug, Clone)]
pub struct Hit {
    pub path: String,
    pub host: String,
    pub range: Option<String>,
    /// A `Proxy-Authorization` header, which must never reach the server.
    pub proxy_authorization: Option<String>,
}

#[derive(Default)]
struct State {
    routes: HashMap<String, Route>,
    hits: Vec<Hit>,
}

pub struct Server {
    pub port: u16,
    pub tls: bool,
    pub cert_der: Vec<u8>,
    state: Arc<Mutex<State>>,
    pub connections: Arc<AtomicUsize>,
    active: Arc<AtomicUsize>,
    pub max_active: Arc<AtomicUsize>,
}

fn tls_config() -> (Arc<rustls::ServerConfig>, Vec<u8>) {
    let ck =
        rcgen::generate_simple_self_signed(NAMES.iter().map(|s| s.to_string()).collect::<Vec<_>>())
            .unwrap();
    let cert = ck.cert.der().to_vec();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(ck.signing_key.serialize_der()));
    let cfg = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![CertificateDer::from(cert.clone())], key)
    .unwrap();
    (Arc::new(cfg), cert)
}

impl Server {
    pub fn plain() -> Server {
        Server::start(false)
    }

    pub fn https() -> Server {
        Server::start(true)
    }

    fn start(tls: bool) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new(State::default()));
        let (cfg, cert_der) = tls_config();
        let connections = Arc::new(AtomicUsize::new(0));
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let (st, conns, act, max) = (
            state.clone(),
            connections.clone(),
            active.clone(),
            max_active.clone(),
        );
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                conns.fetch_add(1, Ordering::SeqCst);
                let (st, cfg, act, max) = (st.clone(), cfg.clone(), act.clone(), max.clone());
                std::thread::spawn(move || {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                    if tls {
                        let Ok(conn) = rustls::ServerConnection::new(cfg) else {
                            return;
                        };
                        serve(rustls::StreamOwned::new(conn, stream), &st, &act, &max);
                    } else {
                        serve(stream, &st, &act, &max);
                    }
                });
            }
        });
        Server {
            port,
            tls,
            cert_der,
            state,
            connections,
            active,
            max_active,
        }
    }

    pub fn route(&self, path: &str, route: Route) {
        self.state
            .lock()
            .unwrap()
            .routes
            .insert(path.to_string(), route);
    }

    /// `https://models.test:<port><path>` (or `http://127.0.0.1:<port><path>` when plain).
    pub fn url(&self, path: &str) -> String {
        self.url_at("models.test", path)
    }

    pub fn url_at(&self, host: &str, path: &str) -> String {
        if self.tls {
            format!("https://{host}:{}{path}", self.port)
        } else {
            format!("http://127.0.0.1:{}{path}", self.port)
        }
    }

    pub fn hits(&self, path: &str) -> Vec<Hit> {
        self.state
            .lock()
            .unwrap()
            .hits
            .iter()
            .filter(|h| h.path == path)
            .cloned()
            .collect()
    }
}

struct Active<'a>(&'a AtomicUsize);
impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn serve<S: Read + Write>(stream: S, st: &Mutex<State>, active: &AtomicUsize, max: &AtomicUsize) {
    let mut reader = BufReader::new(stream);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
        let (mut range, mut host, mut proxy_authorization) = (None, String::new(), None);
        loop {
            let mut h = String::new();
            if reader.read_line(&mut h).unwrap_or(0) == 0 {
                return;
            }
            let h = h.trim_end();
            if h.is_empty() {
                break;
            }
            let lower = h.to_ascii_lowercase();
            if let Some(v) = lower.strip_prefix("range:") {
                range = Some(v.trim().to_string());
            }
            if let Some(v) = lower.strip_prefix("host:") {
                host = v.trim().to_string();
            }
            if lower.starts_with("proxy-authorization:") {
                proxy_authorization = Some(h.to_string());
            }
        }
        let n = active.fetch_add(1, Ordering::SeqCst) + 1;
        max.fetch_max(n, Ordering::SeqCst);
        let _guard = Active(active);
        let (route, nth) = {
            let mut s = st.lock().unwrap();
            s.hits.push(Hit {
                path: path.clone(),
                host,
                range: range.clone(),
                proxy_authorization,
            });
            let nth = s.hits.iter().filter(|h| h.path == path).count();
            (s.routes.get(&path).cloned(), nth)
        };
        let out = reader.get_mut();
        let Some(route) = route else {
            let _ = out.write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n");
            continue;
        };
        if let Some(to) = &route.redirect {
            let _ = write!(
                out,
                "HTTP/1.1 302 Found\r\nlocation: {to}\r\ncontent-length: 0\r\n\r\n"
            );
            continue;
        }
        if nth <= route.fail_first {
            let _ = write!(
                out,
                "HTTP/1.1 {} Failed\r\ncontent-length: 0\r\n\r\n",
                route.status
            );
            continue;
        }
        let body = &route.body[..];
        let from = range
            .as_deref()
            .and_then(|r| r.strip_prefix("bytes="))
            .and_then(|r| r.strip_suffix('-'))
            .and_then(|r| r.parse::<usize>().ok())
            .filter(|_| route.range)
            .unwrap_or(0);
        let slice = &body[from.min(body.len())..];
        let head = if from > 0 {
            let (last, total) = route.range_override.unwrap_or((body.len() - 1, body.len()));
            format!(
                "HTTP/1.1 206 Partial Content\r\ncontent-range: bytes {from}-{last}/{total}\r\ncontent-length: {}\r\n\r\n",
                slice.len()
            )
        } else {
            format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n", slice.len())
        };
        if out.write_all(head.as_bytes()).is_err() {
            return;
        }
        let truncate = nth <= route.truncate_first;
        let send = if truncate {
            &slice[..route.truncate_at.min(slice.len())]
        } else {
            slice
        };
        for (i, chunk) in send.chunks(16 * 1024).enumerate() {
            // A pause between chunks, never after the last (the client holds the whole body).
            if i > 0 && !route.chunk_delay.is_zero() {
                std::thread::sleep(route.chunk_delay);
            }
            if out.write_all(chunk).is_err() {
                return;
            }
            let _ = out.flush();
        }
        let _ = out.flush();
        if truncate {
            return;
        }
    }
}

/// Deterministic bytes.
pub fn bytes(seed: u8, n: usize) -> Vec<u8> {
    (0..n)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}

pub fn sha(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    fin_fetch::hex(&Sha256::digest(b))
}

pub const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// The fonts' client: no policy, loopback `http`.
pub fn font_http() -> Http {
    Http::new(HttpOptions {
        user_agent: "fin-fetch-test".into(),
        allow_loopback_http: true,
        proxy_from_env: false,
        policy: None,
    })
}

/// Hooks that resolve every [`NAMES`] host to loopback, admit those pairs and trust `srv`.
pub fn hooks(srv: &Server) -> TestHooks {
    TestHooks {
        resolve: Some(Arc::new(|_host: &str| Ok(vec![LOOPBACK]))),
        admit: NAMES.iter().map(|n| (n.to_string(), LOOPBACK)).collect(),
        roots: vec![srv.cert_der.clone()],
    }
}

pub fn model_http(origins: Origins, hooks: TestHooks) -> Http {
    Http::new(HttpOptions {
        user_agent: "fin-fetch-test".into(),
        allow_loopback_http: true,
        proxy_from_env: true,
        policy: Some(ModelPolicy::new(origins).with_hooks(hooks)),
    })
}

/// A model client for `srv` admitting any origin.
pub fn model_any(srv: &Server) -> Http {
    model_http(Origins::Any, hooks(srv))
}

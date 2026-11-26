use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use super::*;

const WAIT: Duration = Duration::from_secs(5);

/// What the fake proxy answers after reading the `CONNECT`.
enum Answer {
    /// `200`, then relays both ways to this address whatever was asked: the sandbox's proxy
    /// reaches the host's listener that `fin`'s own namespace cannot.
    RelayTo(SocketAddr),
    /// `200` and the target's first bytes in the same write.
    OkThenGreeting(&'static str),
    /// This status line, then closes.
    Status(&'static str),
}

/// A one-connection fake proxy; the request headers it read come back on the channel.
fn fake_proxy(answer: Answer) -> (SocketAddr, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let (mut client, _) = listener.accept().unwrap();
        let mut head = Vec::new();
        let mut b = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if client.read(&mut b).unwrap() == 0 {
                return;
            }
            head.push(b[0]);
        }
        let head = String::from_utf8(head).unwrap();
        tx.send(head).unwrap();
        match answer {
            Answer::Status(s) => {
                let _ = client.write_all(format!("{s}\r\nContent-Length: 0\r\n\r\n").as_bytes());
            }
            Answer::OkThenGreeting(g) => {
                let msg = format!("HTTP/1.1 200 Connection Established\r\n\r\n{g}");
                client.write_all(msg.as_bytes()).unwrap();
                thread::sleep(Duration::from_millis(200));
            }
            Answer::RelayTo(target) => {
                let upstream = TcpStream::connect(target).unwrap();
                client
                    .write_all(b"HTTP/1.1 200 Connection Established\r\nVia: fake\r\n\r\n")
                    .unwrap();
                let (mut c2, mut u2) = (client.try_clone().unwrap(), upstream.try_clone().unwrap());
                let (mut c, mut u) = (client, upstream);
                thread::spawn(move || {
                    let _ = io::copy(&mut c2, &mut u2);
                });
                let _ = io::copy(&mut u, &mut c);
            }
        }
    });
    (addr, rx)
}

/// A target that echoes one line back.
fn echo_target() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut s) = conn else { return };
            let mut line = String::new();
            BufReader::new(s.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            s.write_all(line.as_bytes()).unwrap();
        }
    });
    addr
}

/// A loopback address nothing listens on.
fn closed_port() -> SocketAddr {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap()
}

/// A listener that must never see a connection; `untouched` checks that.
fn watched() -> TcpListener {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    l
}

fn untouched(l: &TcpListener) -> bool {
    matches!(l.accept(), Err(e) if e.kind() == io::ErrorKind::WouldBlock)
}

fn roundtrip(mut s: TcpStream) -> String {
    s.set_read_timeout(Some(WAIT)).unwrap();
    s.write_all(b"ping\n").unwrap();
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).unwrap();
    line
}

#[test]
fn tunnels_with_connect_host_and_basic_auth() {
    // Refused directly (as in the sandbox's namespace): the tunnel is the way.
    let target = closed_port();
    let (proxy, rx) = fake_proxy(Answer::RelayTo(echo_target()));
    let url = format!("http://srt.x@{proxy}");
    let stream = connect_via(&target, WAIT, Some(&url)).unwrap();
    let head = rx.recv().unwrap();
    assert!(
        head.starts_with(&format!("CONNECT {target} HTTP/1.1\r\n")),
        "{head}"
    );
    assert!(head.contains(&format!("\r\nHost: {target}\r\n")), "{head}");
    let auth = format!("Proxy-Authorization: Basic {}\r\n", B64.encode("srt.x:"));
    assert!(head.contains(&auth), "{head}");
    assert_eq!(stream.read_timeout().unwrap(), None);
    assert_eq!(roundtrip(stream), "ping\n");
}

#[test]
fn credentials_are_percent_decoded_and_absent_without_userinfo() {
    let target = closed_port();
    let echo = echo_target();
    let (proxy, rx) = fake_proxy(Answer::RelayTo(echo));
    let url = format!("HTTP://u%40x:p%3Aw@{proxy}/");
    connect_via(&target, WAIT, Some(&url)).unwrap();
    let head = rx.recv().unwrap();
    assert!(
        head.contains(&format!("Basic {}\r\n", B64.encode("u@x:p:w"))),
        "{head}"
    );

    let (proxy, rx) = fake_proxy(Answer::RelayTo(echo));
    connect_via(&target, WAIT, Some(&format!("http://{proxy}"))).unwrap();
    assert!(!rx.recv().unwrap().contains("Proxy-Authorization"));
}

#[test]
fn server_bytes_right_after_the_200_are_kept() {
    let (proxy, _rx) = fake_proxy(Answer::OkThenGreeting("{\"hello\":1}\n"));
    let target = closed_port();
    let s = connect_via(&target, WAIT, Some(&format!("http://{proxy}"))).unwrap();
    s.set_read_timeout(Some(WAIT)).unwrap();
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).unwrap();
    assert_eq!(line, "{\"hello\":1}\n");
}

#[test]
fn refusal_names_the_status_when_the_direct_fallback_fails_too() {
    let (proxy, rx) = fake_proxy(Answer::Status("HTTP/1.1 403 Forbidden"));
    let target = closed_port();
    let e = connect_via(&target, WAIT, Some(&format!("http://srt.y@{proxy}"))).unwrap_err();
    rx.recv().unwrap();
    assert!(is_refusal(&e));
    assert_eq!(
        e.to_string(),
        format!("the sandbox's proxy refused the tunnel to {target}: HTTP/1.1 403 Forbidden")
    );
}

#[test]
fn direct_first_a_reachable_server_never_meets_the_proxy() {
    // Review O4: outside the sandbox a user's own loopback proxy (cntlm, mitmproxy) never sees
    // fin's framing or credential: the direct connect succeeds and the proxy is not contacted.
    let target = echo_target();
    let proxy = watched();
    let url = format!("http://srt.x@{}", proxy.local_addr().unwrap());
    let s = connect_via(&target, WAIT, Some(&url)).unwrap();
    assert_eq!(roundtrip(s), "ping\n");
    assert!(untouched(&proxy));
}

#[test]
fn unreachable_proxy_reports_the_direct_error() {
    let target = closed_port();
    let proxy = closed_port();
    let e = connect_via(&target, WAIT, Some(&format!("http://{proxy}"))).unwrap_err();
    assert!(!is_refusal(&e));
    assert_eq!(e.kind(), io::ErrorKind::ConnectionRefused);
}

#[test]
fn a_slow_drip_proxy_is_held_to_the_wait() {
    // Review O5: one deadline for the whole tunnel, not a timeout per read.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let proxy = listener.local_addr().unwrap();
    thread::spawn(move || {
        let (mut c, _) = listener.accept().unwrap();
        for _ in 0..100 {
            if c.write_all(b"H").is_err() {
                return;
            }
            thread::sleep(Duration::from_millis(200));
        }
    });
    let start = Instant::now();
    let e = connect_via(
        &closed_port(),
        Duration::from_secs(1),
        Some(&format!("http://{proxy}")),
    )
    .unwrap_err();
    assert!(
        start.elapsed() < Duration::from_millis(2500),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(e.kind(), io::ErrorKind::TimedOut, "{e}");
}

#[test]
fn no_proxy_connects_directly() {
    let target = echo_target();
    assert_eq!(
        roundtrip(connect_via(&target, WAIT, None).unwrap()),
        "ping\n"
    );
}

#[test]
fn non_loopback_proxy_is_never_contacted() {
    let target = echo_target();
    let start = Instant::now();
    // TEST-NET-1: an attempt would hang until the wait, not return at once.
    let s = connect_via(&target, WAIT, Some("http://192.0.2.1:3128")).unwrap();
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(roundtrip(s), "ping\n");
    assert_eq!(parse_proxy("http://192.0.2.1:3128"), None);
    assert_eq!(parse_proxy("http://proxy.example:3128"), None);
}

#[test]
fn non_http_scheme_connects_directly() {
    let target = echo_target();
    let proxy = watched();
    let port = proxy.local_addr().unwrap().port();
    for url in [
        format!("https://127.0.0.1:{port}"),
        format!("socks5://127.0.0.1:{port}"),
    ] {
        let s = connect_via(&target, WAIT, Some(&url)).unwrap();
        assert_eq!(roundtrip(s), "ping\n");
    }
    assert!(untouched(&proxy));
}

#[test]
fn non_loopback_target_connects_directly() {
    let proxy = watched();
    let url = format!("http://{}", proxy.local_addr().unwrap());
    let target: SocketAddr = "192.0.2.1:4100".parse().unwrap();
    assert!(connect_via(&target, Duration::from_millis(200), Some(&url)).is_err());
    assert!(untouched(&proxy));
}

#[test]
fn proxy_urls_parse_as_intended() {
    let p = parse_proxy("http://srt.abc:pw@127.0.0.1:8080").unwrap();
    assert_eq!(p.addr, "127.0.0.1:8080".parse().unwrap());
    assert_eq!(p.credentials.as_deref(), Some(&b"srt.abc:pw"[..]));
    assert_eq!(
        parse_proxy("http://[::1]:8080/").unwrap().addr,
        "[::1]:8080".parse().unwrap()
    );
    assert_eq!(
        parse_proxy("http://localhost:8080").unwrap().addr,
        "127.0.0.1:8080".parse().unwrap()
    );
    assert!(parse_proxy("http://127.0.0.2:1").is_some());
    for bad in [
        "http://127.0.0.1",
        "http://127.0.0.1:",
        "http://127.0.0.1:0",
        "http://127.0.0.1:99999",
        "http://127.0.0.1:8080/path",
        "127.0.0.1:8080",
        "http://::1:8080",
        "",
    ] {
        assert_eq!(parse_proxy(bad), None, "{bad}");
    }
}

#[test]
fn ipv6_target_is_bracketed() {
    let Ok(listener) = TcpListener::bind("[::1]:0") else {
        return; // no IPv6 loopback on this host
    };
    let target = listener.local_addr().unwrap();
    drop(listener);
    let (proxy, rx) = fake_proxy(Answer::OkThenGreeting(""));
    connect_via(&target, WAIT, Some(&format!("http://{proxy}"))).unwrap();
    let head = rx.recv().unwrap();
    assert!(
        head.starts_with(&format!("CONNECT [::1]:{} HTTP/1.1\r\n", target.port())),
        "{head}"
    );
}

#[test]
fn oversized_headers_are_an_error() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let proxy = listener.local_addr().unwrap();
    thread::spawn(move || {
        let (mut c, _) = listener.accept().unwrap();
        let _ = c.write_all(b"HTTP/1.1 200 OK\r\n");
        let _ = c.write_all(&vec![b'x'; MAX_HEADERS + 10]);
        thread::sleep(Duration::from_millis(200));
    });
    let e = connect_via(&closed_port(), WAIT, Some(&format!("http://{proxy}"))).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::InvalidData);
}

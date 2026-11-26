//! Model fetches through an HTTPS proxy (`CONNECT`, #17), against a loopback proxy and server:
//! the target's address is checked and pinned here, the proxy's is not; `NO_PROXY` bypasses it;
//! credentials reach the proxy and nothing else.

mod support;

use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fin_fetch::{Failure, Origins, Proxies, ProxySettings, Target, TestHooks, download};
use support::proxy::{Mode, Proxy};
use support::{LOOPBACK, NAMES, Route, Server, bytes, hooks, sha};

fn http(origins: Origins, hooks: TestHooks, proxies: Proxies) -> fin_fetch::Http {
    fin_fetch::Http::new(fin_fetch::HttpOptions {
        user_agent: "fin-fetch-test".into(),
        allow_loopback_http: false,
        proxy_from_env: false,
        policy: Some(
            fin_fetch::ModelPolicy::new(origins)
                .with_hooks(hooks)
                .with_proxies(proxies),
        ),
    })
}

fn via(url: &str, no_proxy: &str) -> Proxies {
    Proxies::Fixed(ProxySettings::new(url, no_proxy).expect("a proxy URL"))
}

/// Hooks for `srv` that also trust `proxy`'s certificate.
fn hooks_with(srv: &Server, proxy: &Proxy) -> TestHooks {
    let mut h = hooks(srv);
    h.roots.push(proxy.cert_der.clone());
    h
}

fn get(http: &fin_fetch::Http, url: &str, body: &[u8]) -> Result<Vec<u8>, Failure> {
    let dir = tempfile::tempdir().unwrap();
    let h = sha(body);
    let t = Target {
        url,
        sha256: &h,
        size: body.len() as u64,
    };
    download(http, &t, dir.path(), &mut |_, _| {}).map(|p| std::fs::read(p).unwrap())
}

#[test]
fn downloads_through_a_connect_proxy_to_the_checked_address() {
    let srv = Server::https();
    let body = bytes(11, 150_000);
    srv.route("/m.onnx", Route::new(body.clone()));
    let proxy = Proxy::plain(Mode::Tunnel);
    let http = http(Origins::Any, hooks(&srv), via(&proxy.url(), ""));
    assert_eq!(get(&http, &srv.url("/m.onnx"), &body).unwrap(), body);
    let reqs = proxy.requests();
    assert_eq!(reqs.len(), 1, "{reqs:?}");
    // The tunnel goes to the address this side checked, never to a name the proxy resolves.
    assert_eq!(
        reqs[0].line,
        format!("CONNECT 127.0.0.1:{} HTTP/1.1", srv.port)
    );
    assert_eq!(reqs[0].authorization, None);
    // TLS runs end to end: the server saw the model's host, through the tunnel.
    let hits = srv.hits("/m.onnx");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].host, format!("models.test:{}", srv.port));
}

#[test]
fn every_redirect_hop_is_tunnelled_and_checked() {
    let srv = Server::https();
    let body = bytes(12, 9000);
    srv.route("/final", Route::new(body.clone()));
    srv.route(
        "/start",
        Route::redirect(&srv.url_at("cdn.models.test", "/final")),
    );
    srv.route(
        "/away",
        Route::redirect(&srv.url_at("other.test", "/final")),
    );
    let proxy = Proxy::plain(Mode::Tunnel);
    let listed = Origins::Listed(vec!["models.test".into(), "cdn.models.test".into()]);
    let http = http(listed, hooks(&srv), via(&proxy.url(), ""));
    assert_eq!(get(&http, &srv.url("/start"), &body).unwrap(), body);
    assert_eq!(
        srv.hits("/final")[0].host,
        format!("cdn.models.test:{}", srv.port)
    );
    // The origin allow-list still holds behind a proxy: `other.test` is never asked for.
    let before = proxy.requests().len();
    let f = get(&http, &srv.url("/away"), &body).unwrap_err();
    assert_eq!((f.reason.as_str(), f.retry), ("origin", false));
    // The first hop may reuse the pooled tunnel to `models.test`; `other.test` gets none.
    assert!(proxy.requests().len() <= before + 1, "only the first hop");
    assert!(
        srv.hits("/final")
            .iter()
            .all(|h| !h.host.starts_with("other.test")),
        "{:?}",
        srv.hits("/final")
    );
}

#[test]
fn a_tls_proxy_carries_the_tunnel() {
    let srv = Server::https();
    let body = bytes(13, 70_000);
    srv.route("/m", Route::new(body.clone()));
    let proxy = Proxy::tls(Mode::Tunnel);
    let http = http(
        Origins::Any,
        hooks_with(&srv, &proxy),
        via(&proxy.url(), ""),
    );
    assert_eq!(get(&http, &srv.url("/m"), &body).unwrap(), body);
    assert_eq!(proxy.requests().len(), 1);
    assert_eq!(srv.hits("/m")[0].host, format!("models.test:{}", srv.port));
}

#[test]
fn no_proxy_goes_direct() {
    let srv = Server::https();
    let body = bytes(14, 5000);
    srv.route("/m", Route::new(body.clone()));
    let proxy = Proxy::plain(Mode::Status(500));
    for no_proxy in [
        "models.test",
        ".test",
        "*.test",
        "other.test, MODELS.TEST",
        "*",
        &format!("models.test:{}", srv.port),
    ] {
        let http = http(Origins::Any, hooks(&srv), via(&proxy.url(), no_proxy));
        assert_eq!(
            get(&http, &srv.url("/m"), &body).unwrap(),
            body,
            "NO_PROXY={no_proxy}"
        );
    }
    assert!(proxy.requests().is_empty(), "{:?}", proxy.requests());
    // Another port, or another host, still goes through the proxy (which answers 500 here).
    for no_proxy in ["models.test:1", "cdn.models.test", "test.models"] {
        let http = http(Origins::Any, hooks(&srv), via(&proxy.url(), no_proxy));
        let f = get(&http, &srv.url("/m"), &body).unwrap_err();
        assert_eq!(f.reason, "proxy", "NO_PROXY={no_proxy}: {f:?}");
    }
}

#[test]
fn a_private_target_is_refused_before_the_proxy_is_asked() {
    let srv = Server::https();
    let body = bytes(15, 1000);
    srv.route("/m", Route::new(body.clone()));
    let proxy = Proxy::plain(Mode::Tunnel);
    // `private.test` resolves to loopback and is not admitted; a literal private address
    // is refused as is. The proxy itself is on loopback and is used for public targets.
    let hooks = TestHooks {
        resolve: Some(Arc::new(|_: &str| Ok(vec![LOOPBACK]))),
        admit: NAMES
            .iter()
            .filter(|n| **n != "other.test")
            .map(|n| (n.to_string(), LOOPBACK))
            .collect(),
        roots: vec![srv.cert_der.clone()],
    };
    let http = http(Origins::Any, hooks, via(&proxy.url(), ""));
    for url in [
        srv.url_at("other.test", "/m"),
        "https://10.1.2.3/m".to_string(),
        "https://[fd00::1]/m".to_string(),
        "https://169.254.169.254/latest".to_string(),
    ] {
        let f = get(&http, &url, &body).unwrap_err();
        assert_eq!(
            (f.reason.as_str(), f.retry),
            ("privateAddress", false),
            "{url}"
        );
    }
    assert!(proxy.requests().is_empty(), "{:?}", proxy.requests());
    // A redirect to a private target through the proxy is refused the same way.
    srv.route(
        "/to-private",
        Route::redirect(&srv.url_at("other.test", "/m")),
    );
    let f = get(&http, &srv.url("/to-private"), &body).unwrap_err();
    assert_eq!(f.reason, "privateAddress");
    let targets: Vec<_> = proxy.requests().into_iter().map(|r| r.target).collect();
    assert_eq!(
        targets,
        [format!("127.0.0.1:{}", srv.port)],
        "only the first hop"
    );
}

#[test]
fn an_unreachable_proxy_is_a_clear_retryable_failure() {
    let srv = Server::https();
    let body = bytes(16, 1000);
    srv.route("/m", Route::new(body.clone()));
    let dead = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = dead.local_addr().unwrap().port();
    drop(dead);
    let http = http(
        Origins::Any,
        hooks(&srv),
        via(&format!("http://u:hunter2@127.0.0.1:{port}"), ""),
    );
    let f = get(&http, &srv.url("/m"), &body).unwrap_err();
    assert_eq!((f.reason.as_str(), f.retry), ("proxy", true), "{f:?}");
    assert!(
        f.message.contains(&format!("http://127.0.0.1:{port}"))
            && f.message.contains(&format!("127.0.0.1:{}", srv.port)),
        "names the proxy and the address asked for: {}",
        f.message
    );
    assert!(!f.message.contains("hunter2"), "{}", f.message);
    assert!(srv.hits("/m").is_empty(), "never direct");
}

#[test]
fn proxy_refusals_are_classified() {
    let srv = Server::https();
    let body = bytes(17, 1000);
    srv.route("/m", Route::new(body.clone()));
    for (status, retry) in [(403, false), (502, true), (503, true)] {
        let proxy = Proxy::plain(Mode::Status(status));
        let http = http(Origins::Any, hooks(&srv), via(&proxy.url(), ""));
        let f = get(&http, &srv.url("/m"), &body).unwrap_err();
        assert_eq!((f.reason.as_str(), f.retry), ("proxy", retry), "{f:?}");
        assert!(f.message.contains(&status.to_string()), "{}", f.message);
    }
    assert!(srv.hits("/m").is_empty());
}

#[test]
fn credentials_reach_the_proxy_only() {
    let srv = Server::https();
    let body = bytes(18, 20_000);
    srv.route("/m", Route::new(body.clone()));
    // `dXNlcjpzM2NyZXQ6IQ==` is base64 of `user:s3cret:!` (the password is percent-encoded).
    let proxy = Proxy::plain(Mode::Auth("Basic dXNlcjpzM2NyZXQ6IQ==".into()));
    let good = http(
        Origins::Any,
        hooks(&srv),
        via(&proxy.url_with("user:s3cret%3A%21"), ""),
    );
    assert_eq!(get(&good, &srv.url("/m"), &body).unwrap(), body);
    assert_eq!(
        proxy.requests()[0].authorization.as_deref(),
        Some("Basic dXNlcjpzM2NyZXQ6IQ==")
    );
    // The model server never sees them.
    let hits = srv.hits("/m");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].proxy_authorization, None);

    let settings = ProxySettings::new(&proxy.url_with("user:wr0ngpass"), "").unwrap();
    let shown = format!("{settings:?} {}", settings.describe());
    assert!(!shown.contains("wr0ngpass"), "{shown}");
    let bad = http(Origins::Any, hooks(&srv), Proxies::Fixed(settings));
    let f = get(&bad, &srv.url("/m"), &body).unwrap_err();
    assert_eq!((f.reason.as_str(), f.retry), ("proxyAuth", false), "{f:?}");
    let e = f.model_error("silero-vad");
    let all = serde_json::to_string(&e).unwrap();
    assert!(!all.contains("wr0ngpass"), "{all}");
    assert!(!format!("{f:?}").contains("wr0ngpass"));
    assert!(e.fix.as_deref().unwrap_or_default().contains("HTTPS_PROXY"));
}

#[test]
fn a_bad_proxy_setting_fails_without_echoing_it() {
    for url in [
        "socks5://user:pw-secret@127.0.0.1:1080",
        "ftp://pw-secret@proxy",
        "http://user:pw-secret@",
        "http://user:pw-secret@host:notaport",
        "http://user:%zzpw-secret@host:3128",
    ] {
        let e = ProxySettings::new(url, "").unwrap_err();
        assert!(!e.contains("pw-secret"), "{url}: {e}");
    }
}

#[test]
fn model_error_fix_names_the_proxy_settings() {
    for reason in ["network", "proxy", "proxyAuth", "proxyConfig", "tls"] {
        let e = Failure::new(reason, "x", true).model_error("silero-vad");
        let fix = e.fix.as_deref().unwrap_or_default();
        assert!(!fix.contains("proxies are not used"), "{reason}: {fix}");
        assert!(fix.contains("HTTPS_PROXY"), "{reason}: {fix}");
        assert!(
            fix.contains("finisherd models fetch silero-vad"),
            "{reason}: {fix}"
        );
        assert_eq!(e.details["reason"], reason);
    }
}

#[test]
fn a_proxy_terminating_tls_itself_is_refused() {
    let srv = Server::https();
    let body = bytes(19, 1000);
    srv.route("/m", Route::new(body.clone()));
    // Its own certificate for the model's name, from no trusted root.
    let proxy = Proxy::plain(Mode::Mitm(vec!["models.test".into()]));
    let untrusted = http(Origins::Any, hooks(&srv), via(&proxy.url(), ""));
    let f = get(&untrusted, &srv.url("/m"), &body).unwrap_err();
    assert_eq!((f.reason.as_str(), f.retry), ("tls", false), "{f:?}");
    // A trusted certificate that does not name the model's host.
    let proxy = Proxy::plain(Mode::Mitm(vec!["127.0.0.1".into()]));
    let mut h = hooks(&srv);
    h.roots.push(proxy.mitm_der.clone());
    let misnamed = http(Origins::Any, h, via(&proxy.url(), ""));
    let f = get(&misnamed, &srv.url("/m"), &body).unwrap_err();
    assert_eq!((f.reason.as_str(), f.retry), ("tls", false), "{f:?}");
    assert!(
        f.message.contains("not valid for name") && f.message.contains("models.test"),
        "a name mismatch: {}",
        f.message
    );
    assert!(srv.hits("/m").is_empty());
}

#[test]
fn split_and_bare_lf_answers_are_read() {
    let srv = Server::https();
    let body = bytes(20, 30_000);
    srv.route("/m", Route::new(body.clone()));
    let gap = Duration::from_millis(50);
    for pieces in [
        vec![
            &b"HTTP/1.1 200 Conn"[..],
            b"ection established\r",
            b"\nVia: test\r\n\r",
            b"\n",
        ],
        vec![&b"HTTP/1.0 200 OK\n\n"[..]],
        vec![&b"HTTP/1.1 200 OK\nVia: test\n"[..], b"\n"],
    ] {
        let proxy = Proxy::plain(Mode::Answer(pieces.clone(), gap));
        let http = http(Origins::Any, hooks(&srv), via(&proxy.url(), ""));
        assert_eq!(
            get(&http, &srv.url("/m"), &body).unwrap(),
            body,
            "{pieces:?}"
        );
    }
}

#[test]
fn a_dripping_proxy_is_cut_off_at_the_connect_deadline() {
    let srv = Server::https();
    let body = bytes(21, 1000);
    srv.route("/m", Route::new(body.clone()));
    // A byte every second: each read alone is well inside the 10 s connect timeout.
    let proxy = Proxy::plain(Mode::Drip(Duration::from_secs(1)));
    let http = http(Origins::Any, hooks(&srv), via(&proxy.url(), ""));
    let start = Instant::now();
    let f = get(&http, &srv.url("/m"), &body).unwrap_err();
    let took = start.elapsed();
    assert_eq!((f.reason.as_str(), f.retry), ("proxy", true), "{f:?}");
    assert!(
        f.message.contains("within the connect timeout")
            && f.message.contains(&format!("127.0.0.1:{}", srv.port)),
        "{}",
        f.message
    );
    assert!(
        took < Duration::from_secs(15),
        "one 10 s budget for the whole answer, took {took:?}"
    );
    assert!(srv.hits("/m").is_empty());
}

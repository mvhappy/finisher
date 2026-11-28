//! `fin-fetch`'s download (4C's, moved from `fin-fonts`) and the model policy (plan 8C Task 13),
//! against a local server only.

mod support;

use std::fs;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fin_fetch::{
    Failure, Origins, Target, TestHooks, download, download_with_retry, json_path, part_path,
};
use support::{
    LOOPBACK, NAMES, Route, Server, bytes, font_http, hooks, model_any, model_http, sha,
};

const BACKOFF: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(4),
    Duration::from_secs(16),
];

fn target<'a>(url: &'a str, sha256: &'a str, body: &[u8]) -> Target<'a> {
    Target {
        url,
        sha256,
        size: body.len() as u64,
        cancel: None,
    }
}

fn fail(r: Result<std::path::PathBuf, Failure>) -> Failure {
    r.expect_err("the download should fail")
}

#[test]
fn resumes_with_range() {
    let srv = Server::https();
    let body = bytes(1, 300_000);
    let h = sha(&body);
    srv.route(
        "/m.onnx",
        Route {
            truncate_first: 1,
            truncate_at: 100_000,
            ..Route::new(body.clone())
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let http = model_any(&srv);
    let url = srv.url("/m.onnx");
    let t = target(&url, &h, &body);
    let first = fail(download(&http, &t, dir.path(), &mut |_, _| {}));
    // A hang-up without TLS close_notify reads as a transport error: retryable either way.
    assert!(
        matches!(first.reason.as_str(), "truncated" | "network"),
        "{first:?}"
    );
    assert!(first.retry);
    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(json_path(dir.path(), &h)).unwrap()).unwrap();
    assert_eq!(json["received"], 100_000);
    let part = download(&http, &t, dir.path(), &mut |_, _| {}).unwrap();
    assert_eq!(fs::read(&part).unwrap(), body);
    let hits = srv.hits("/m.onnx");
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].range, None);
    assert_eq!(hits[1].range.as_deref(), Some("bytes=100000-"));
}

#[test]
fn a_cancel_stops_the_body_and_keeps_the_part_for_resume() {
    // 8C Task 29 review optional 6: unchoosing a model stops its download; the next attempt
    // resumes from `part.json` with a Range request.
    let srv = Server::https();
    let body = bytes(7, 600_000);
    let h = sha(&body);
    srv.route("/m.onnx", Route::new(body.clone()));
    let dir = tempfile::tempdir().unwrap();
    let http = model_any(&srv);
    let url = srv.url("/m.onnx");
    let stop = AtomicBool::new(false);
    let t = Target {
        cancel: Some(&stop),
        ..target(&url, &h, &body)
    };
    let f = fail(download_with_retry(
        &http,
        &t,
        dir.path(),
        &BACKOFF,
        &mut |_| panic!("a cancel is never retried"),
        &mut |r, _| {
            if r >= 100_000 {
                stop.store(true, Ordering::Relaxed);
            }
        },
    ));
    assert_eq!(f.reason, "cancelled", "{f:?}");
    assert!(!f.retry);
    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(json_path(dir.path(), &h)).unwrap()).unwrap();
    let kept = json["received"].as_u64().unwrap();
    assert!((100_000..600_000).contains(&kept), "{json}");
    assert!(part_path(dir.path(), &h).exists());
    // Not cancelled: it resumes where it stopped and completes.
    let part = download(&http, &target(&url, &h, &body), dir.path(), &mut |_, _| {}).unwrap();
    assert_eq!(fs::read(&part).unwrap(), body);
    let hits = srv.hits("/m.onnx");
    assert_eq!(hits.len(), 2);
    assert_eq!(
        hits[1].range.as_deref(),
        Some(format!("bytes={kept}-").as_str())
    );
}

#[test]
fn restarts_on_200() {
    let srv = Server::https();
    let body = bytes(2, 200_000);
    let h = sha(&body);
    srv.route(
        "/m.onnx",
        Route {
            range: false,
            ..Route::new(body.clone())
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let url = srv.url("/m.onnx");
    // An earlier attempt left 50,000 wrong bytes: a `200` answer replaces them.
    fs::write(part_path(dir.path(), &h), vec![0xee; 50_000]).unwrap();
    fs::write(
        json_path(dir.path(), &h),
        format!(r#"{{"url":"{url}","received":50000}}"#),
    )
    .unwrap();
    let part = download(
        &model_any(&srv),
        &target(&url, &h, &body),
        dir.path(),
        &mut |_, _| {},
    )
    .unwrap();
    assert_eq!(fs::read(part).unwrap(), body);
    assert_eq!(
        srv.hits("/m.onnx")[0].range.as_deref(),
        Some("bytes=50000-")
    );
}

#[test]
fn refuses_oversize_body() {
    let srv = Server::https();
    let body = bytes(3, 50_000);
    srv.route("/big", Route::new(body.clone()));
    let dir = tempfile::tempdir().unwrap();
    let url = srv.url("/big");
    let declared = &body[..40_000];
    let f = fail(download(
        &model_any(&srv),
        &target(&url, &sha(declared), declared),
        dir.path(),
        &mut |_, _| {},
    ));
    assert_eq!((f.reason.as_str(), f.retry), ("tooLarge", false));
    assert!(
        fs::read_dir(dir.path()).unwrap().next().is_none(),
        "nothing is left behind"
    );
}

#[test]
fn refuses_mismatched_content_range() {
    let srv = Server::https();
    let body = bytes(4, 100_000);
    let h = sha(&body);
    let dir = tempfile::tempdir().unwrap();
    let http = model_any(&srv);
    // The end is not `bytes − 1`, then the total is not `bytes`: a model fetch fails at once.
    for (i, wrong) in [(99_998, 100_000), (99_999, 100_001)]
        .into_iter()
        .enumerate()
    {
        let path = format!("/r{i}");
        srv.route(
            &path,
            Route {
                range_override: Some(wrong),
                ..Route::new(body.clone())
            },
        );
        let url = srv.url(&path);
        fs::write(part_path(dir.path(), &h), &body[..10]).unwrap();
        fs::write(
            json_path(dir.path(), &h),
            format!(r#"{{"url":"{url}","received":10}}"#),
        )
        .unwrap();
        let f = fail(download(
            &http,
            &target(&url, &h, &body),
            dir.path(),
            &mut |_, _| {},
        ));
        assert_eq!(
            (f.reason.as_str(), f.retry),
            ("badRange", false),
            "{wrong:?}"
        );
    }
    // Fonts keep 4C's rule: a wrong total restarts (retryable), the end is not looked at.
    let font = font_http();
    let plain = Server::plain();
    plain.route(
        "/f",
        Route {
            range_override: Some((99_998, 100_000)),
            ..Route::new(body.clone())
        },
    );
    let url = plain.url("/f");
    fs::write(part_path(dir.path(), &h), &body[..10]).unwrap();
    fs::write(
        json_path(dir.path(), &h),
        format!(r#"{{"url":"{url}","received":10}}"#),
    )
    .unwrap();
    assert!(download(&font, &target(&url, &h, &body), dir.path(), &mut |_, _| {}).is_ok());
}

#[test]
fn model_retries_transport_errors_with_backoff_only() {
    let srv = Server::https();
    let body = bytes(5, 200_000);
    let h = sha(&body);
    srv.route(
        "/flaky",
        Route {
            truncate_first: 2,
            truncate_at: 60_000,
            ..Route::new(body.clone())
        },
    );
    srv.route(
        "/down",
        Route {
            fail_first: 9,
            status: 503,
            ..Route::new(body.clone())
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let http = model_any(&srv);
    let mut waits = Vec::new();
    let url = srv.url("/flaky");
    let part = download_with_retry(
        &http,
        &target(&url, &h, &body),
        dir.path(),
        &BACKOFF,
        &mut |d| waits.push(d),
        &mut |_, _| {},
    )
    .unwrap();
    assert_eq!(fs::read(part).unwrap(), body);
    assert_eq!(waits, BACKOFF[..2], "two transport failures, two waits");
    let ranges: Vec<_> = srv.hits("/flaky").into_iter().map(|h| h.range).collect();
    assert_eq!(
        ranges,
        [
            None,
            Some("bytes=60000-".into()),
            Some("bytes=120000-".into())
        ],
        "each retry resumes"
    );

    // A status other than 200/206 fails at once, even a 503.
    let mut waits = Vec::new();
    let url = srv.url("/down");
    let f = fail(download_with_retry(
        &http,
        &target(&url, &h, &body),
        dir.path(),
        &BACKOFF,
        &mut |d| waits.push(d),
        &mut |_, _| {},
    ));
    assert_eq!((f.reason.as_str(), f.retry), ("http503", false));
    assert!(waits.is_empty());
    assert_eq!(srv.hits("/down").len(), 1);

    // Three retries at most: the fourth failure is the answer.
    srv.route(
        "/dead",
        Route {
            truncate_first: 99,
            truncate_at: 10,
            ..Route::new(body.clone())
        },
    );
    let mut waits = Vec::new();
    let url = srv.url("/dead");
    let f = fail(download_with_retry(
        &http,
        &target(&url, &h, &body),
        dir.path(),
        &BACKOFF,
        &mut |d| waits.push(d),
        &mut |_, _| {},
    ));
    assert!(
        matches!(f.reason.as_str(), "truncated" | "network"),
        "{f:?}"
    );
    assert_eq!(waits, BACKOFF);
    assert_eq!(srv.hits("/dead").len(), 4);
}

#[test]
fn refuses_hash_mismatch() {
    let srv = Server::https();
    let body = bytes(6, 70_000);
    let mut other = body.clone();
    other[7] ^= 1;
    srv.route("/m", Route::new(other));
    let dir = tempfile::tempdir().unwrap();
    let url = srv.url("/m");
    let h = sha(&body);
    let mut waits = Vec::new();
    let f = fail(download_with_retry(
        &model_any(&srv),
        &target(&url, &h, &body),
        dir.path(),
        &BACKOFF,
        &mut |d| waits.push(d),
        &mut |_, _| {},
    ));
    assert_eq!((f.reason.as_str(), f.retry), ("hashMismatch", false));
    assert!(waits.is_empty(), "another digest is not retried");
    assert!(!part_path(dir.path(), &h).exists());
    let e = f.model_error("silero-vad");
    assert_eq!(e.code, "MODEL_HASH_MISMATCH");
    assert_eq!(e.details["model"], "silero-vad");
    let e = Failure::new("http404", "gone", false).model_error("silero-vad");
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("MODEL_DOWNLOAD_FAILED", &serde_json::json!("http404"))
    );
    let fix = e.fix.as_deref().unwrap_or_default();
    assert!(fix.contains("HTTPS_PROXY"), "{fix}");
    assert!(fix.contains("finisherd models fetch silero-vad"), "{fix}");
}

/// A client whose resolver answers `ips` for every name and admits nothing extra.
fn resolving(srv: &Server, origins: Origins, ips: Vec<IpAddr>) -> fin_fetch::Http {
    model_http(
        origins,
        TestHooks {
            resolve: Some(Arc::new(move |_: &str| Ok(ips.clone()))),
            admit: Vec::new(),
            roots: vec![srv.cert_der.clone()],
        },
    )
}

#[test]
fn model_fetch_refuses_private_address() {
    let srv = Server::https();
    let body = bytes(7, 1000);
    srv.route("/m", Route::new(body.clone()));
    let h = sha(&body);
    let dir = tempfile::tempdir().unwrap();
    let url = srv.url("/m");
    for ip in [
        "127.0.0.1",
        "10.0.0.7",
        "172.20.0.1",
        "192.168.0.2",
        "169.254.169.254",
        "100.100.100.100",
        "::1",
        "::ffff:127.0.0.1",
        "fd00::1",
        "fe80::1",
        "192.0.2.1",
        "0.0.0.0",
    ] {
        let http = resolving(&srv, Origins::Any, vec![ip.parse().unwrap()]);
        let f = fail(download(
            &http,
            &target(&url, &h, &body),
            dir.path(),
            &mut |_, _| {},
        ));
        assert_eq!(
            (f.reason.as_str(), f.retry),
            ("privateAddress", false),
            "{ip}: {}",
            f.message
        );
    }
    // One private answer among public ones refuses the host.
    let http = resolving(
        &srv,
        Origins::Any,
        vec!["1.1.1.1".parse().unwrap(), LOOPBACK],
    );
    assert_eq!(
        fail(download(
            &http,
            &target(&url, &h, &body),
            dir.path(),
            &mut |_, _| {}
        ))
        .reason,
        "privateAddress"
    );
    // A literal address is checked as well.
    let lit = format!("https://127.0.0.1:{}/m", srv.port);
    let f = fail(download(
        &model_any(&srv),
        &target(&lit, &h, &body),
        dir.path(),
        &mut |_, _| {},
    ));
    assert_eq!(f.reason, "privateAddress");
    // Plain http is refused under the policy, even to loopback in a test-hooks build.
    let plain = format!("http://models.test:{}/m", srv.port);
    assert_eq!(
        fail(download(
            &model_any(&srv),
            &target(&plain, &h, &body),
            dir.path(),
            &mut |_, _| {}
        ))
        .reason,
        "insecureUrl"
    );
    assert!(srv.hits("/m").is_empty(), "nothing reached the server");
}

#[test]
fn model_fetch_rechecks_each_redirect_hop() {
    let srv = Server::https();
    let body = bytes(8, 5000);
    let h = sha(&body);
    let dir = tempfile::tempdir().unwrap();
    srv.route("/final", Route::new(body.clone()));
    // Five hops arrive; a sixth is refused.
    for i in 0..6 {
        srv.route(
            &format!("/h{i}"),
            Route::redirect(&srv.url(&format!("/h{}", i + 1))),
        );
    }
    srv.route("/h6", Route::redirect(&srv.url("/final")));
    srv.route(
        "/ok",
        Route::redirect(&srv.url_at("cdn.models.test", "/h3")),
    );
    let http = model_any(&srv);
    let url = srv.url("/ok");
    assert!(
        download(&http, &target(&url, &h, &body), dir.path(), &mut |_, _| {}).is_ok(),
        "hops 1..=5"
    );
    let url = srv.url("/h0");
    let f = fail(download(
        &http,
        &target(&url, &h, &body),
        dir.path(),
        &mut |_, _| {},
    ));
    assert_eq!((f.reason.as_str(), f.retry), ("redirect", false));
    // A hop to plain http is refused.
    srv.route(
        "/to-http",
        Route::redirect(&format!("http://models.test:{}/final", srv.port)),
    );
    let url = srv.url("/to-http");
    assert_eq!(
        fail(download(
            &http,
            &target(&url, &h, &body),
            dir.path(),
            &mut |_, _| {}
        ))
        .reason,
        "insecureUrl"
    );
    // A hop whose host resolves to a private address is refused: only `models.test` is admitted.
    let picky = model_http(
        Origins::Any,
        TestHooks {
            admit: vec![("models.test".into(), LOOPBACK)],
            ..hooks(&srv)
        },
    );
    srv.route(
        "/to-cdn",
        Route::redirect(&srv.url_at("cdn.models.test", "/final")),
    );
    let url = srv.url("/to-cdn");
    let before = srv.hits("/final").len();
    assert_eq!(
        fail(download(
            &picky,
            &target(&url, &h, &body),
            dir.path(),
            &mut |_, _| {}
        ))
        .reason,
        "privateAddress"
    );
    assert_eq!(
        srv.hits("/final").len(),
        before,
        "the refused hop was never requested"
    );
}

#[test]
fn model_fetch_dns_rebinding_connects_to_checked_address() {
    let srv = Server::https();
    let body = bytes(9, 4000);
    let h = sha(&body);
    srv.route("/m", Route::new(body.clone()));
    let dir = tempfile::tempdir().unwrap();
    // The first answer is the checked (admitted) one; any later answer would be a rebinding to
    // an address the policy refuses.
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (c, s) = (calls.clone(), seen.clone());
    let resolve = Arc::new(move |host: &str| {
        s.lock().unwrap().push(host.to_string());
        Ok(if c.fetch_add(1, Ordering::SeqCst) == 0 {
            vec![LOOPBACK]
        } else {
            vec!["10.6.6.6".parse().unwrap()]
        })
    });
    let http = model_http(
        Origins::Any,
        TestHooks {
            resolve: Some(resolve),
            admit: vec![("models.test".into(), LOOPBACK)],
            roots: vec![srv.cert_der.clone()],
        },
    );
    let url = srv.url("/m");
    let part = download(&http, &target(&url, &h, &body), dir.path(), &mut |_, _| {}).unwrap();
    assert_eq!(fs::read(part).unwrap(), body);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "resolved once: the connection used the checked answer"
    );
    assert_eq!(*seen.lock().unwrap(), ["models.test"]);
    assert_eq!(srv.hits("/m").len(), 1);
    // A second request resolves again and gets the rebound answer: refused, never connected.
    let conns = srv.connections.load(Ordering::SeqCst);
    fs::remove_file(json_path(dir.path(), &h)).ok();
    fs::remove_file(part_path(dir.path(), &h)).ok();
    let f = fail(download(
        &http,
        &target(&url, &h, &body),
        dir.path(),
        &mut |_, _| {},
    ));
    assert_eq!(f.reason, "privateAddress");
    assert_eq!(srv.connections.load(Ordering::SeqCst), conns);
}

#[test]
fn model_fetch_origin_allow_list() {
    let srv = Server::https();
    let body = bytes(10, 3000);
    let h = sha(&body);
    let dir = tempfile::tempdir().unwrap();
    srv.route("/final", Route::new(body.clone()));
    srv.route(
        "/to-cdn",
        Route::redirect(&srv.url_at("cdn.models.test", "/final")),
    );
    srv.route(
        "/to-other",
        Route::redirect(&srv.url_at("other.test", "/final")),
    );
    // Bundled: the lock's hosts and their CDN hosts only, at every hop.
    let listed = model_http(
        Origins::Listed(vec!["models.test".into(), "cdn.models.test".into()]),
        hooks(&srv),
    );
    let url = srv.url("/to-cdn");
    assert!(
        download(
            &listed,
            &target(&url, &h, &body),
            dir.path(),
            &mut |_, _| {}
        )
        .is_ok()
    );
    let url = srv.url("/to-other");
    let f = fail(download(
        &listed,
        &target(&url, &h, &body),
        dir.path(),
        &mut |_, _| {},
    ));
    assert_eq!((f.reason.as_str(), f.retry), ("origin", false));
    let url = srv.url_at("other.test", "/final");
    assert_eq!(
        fail(download(
            &listed,
            &target(&url, &h, &body),
            dir.path(),
            &mut |_, _| {}
        ))
        .reason,
        "origin"
    );
    // Registry: the URL's own origin and any redirect target the policy admits.
    let any = model_any(&srv);
    let url = srv.url("/to-other");
    assert!(download(&any, &target(&url, &h, &body), dir.path(), &mut |_, _| {}).is_ok());
    let other_hits: Vec<_> = srv
        .hits("/final")
        .into_iter()
        .filter(|h| h.host.starts_with("other.test"))
        .collect();
    assert_eq!(
        other_hits.len(),
        1,
        "only the registry client reached other.test"
    );
    assert_eq!(NAMES.len(), 3);
}

#[test]
fn fonts_keep_their_behaviour() {
    // No policy: plain loopback http is allowed in test-hooks builds, ureq follows redirects
    // itself and a 503 is retryable.
    let srv = Server::plain();
    let body = bytes(11, 2000);
    let h = sha(&body);
    srv.route("/f", Route::new(body.clone()));
    srv.route("/r", Route::redirect(&srv.url("/f")));
    srv.route(
        "/down",
        Route {
            fail_first: 9,
            status: 503,
            ..Route::new(body.clone())
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let http = font_http();
    let url = srv.url("/r");
    assert!(download(&http, &target(&url, &h, &body), dir.path(), &mut |_, _| {}).is_ok());
    let url = srv.url("/down");
    let f = fail(download(
        &http,
        &target(&url, &h, &body),
        dir.path(),
        &mut |_, _| {},
    ));
    assert_eq!((f.reason.as_str(), f.retry), ("http503", true));
}

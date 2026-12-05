//! `calls`' unit tests.

use super::*;

#[test]
fn echoed_text_is_clipped_and_headers_refused() {
    let long = "m".repeat(5000);
    let mut calls = Calls::new(Vec::new(), Snapshot::builtin(), None);
    let a = calls.answer(&long, &json!({}));
    let e = a.reply.unwrap_err();
    assert!(e.message.len() < 400 && e.details["method"].as_str().unwrap().ends_with('…'));
    for (name, value) in [
        ("Host", "x"),
        ("bad name", "x"),
        ("proxy-x", "x"),
        ("x-ok", "a\r\nb"),
    ] {
        assert_eq!(
            header_problem(name, value).unwrap().details["reason"],
            "header",
            "{name}"
        );
    }
    assert!(header_problem("Accept", "text/html").is_none());
}

#[test]
fn urls_and_origins() {
    let t = parse_https("https://API.example.org/about?x=1#f").unwrap();
    assert_eq!(t.origin, "https://api.example.org");
    assert_eq!(t.path, "/about?x=1");
    assert_eq!(parse_https("https://h:443").unwrap().origin, "https://h");
    assert_eq!(
        parse_https("https://h:8443/").unwrap().origin,
        "https://h:8443"
    );
    assert_eq!(
        parse_https("http://h/").unwrap_err().code,
        "EGRESS_NOT_HTTPS"
    );
    assert_eq!(
        parse_https("https://u@h/").unwrap_err().code,
        "INVALID_REQUEST"
    );
    // As the broker reads a URL (`new URL`, WHATWG; #942 review round 3): a URL of another scheme
    // with no `//` is still that scheme, and a port that is no number is no URL at all.
    let e = parse_https("mailto:user@example.org").unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details),
        ("EGRESS_NOT_HTTPS", &json!({ "scheme": "mailto" }))
    );
    let e = parse_https("https://example.org:bad/").unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details),
        (
            "INVALID_REQUEST",
            &json!({ "method": "net.fetch", "reason": "url" })
        )
    );
    // The broker's origin: a host lower-cased and its default port left out; a path normalised.
    let t = parse_https("HTTPS://Example.ORG:443/a/../b?q#f").unwrap();
    assert_eq!(
        (t.origin.as_str(), t.host.as_str(), t.path.as_str()),
        ("https://example.org", "example.org", "/b?q")
    );
}

#[test]
fn a_file_command_has_no_egress_as_the_broker_answers() {
    let net = Permission::Net {
        origins: vec![fin_plugin_api::Origin("https://api.example.org".into())],
    };
    let mut calls = Calls::new(vec![net], Snapshot::builtin(), None);
    calls.no_egress = true;
    // `net.fetch`: the broker's `EGRESS_DENIED {origin}` (the job's grants hold no origin),
    // its origin read from `request.url`.
    let fetch = json!({ "request": { "method": "GET", "url": "https://API.example.org/x", "headers": [] } });
    let a = calls.answer("net.fetch", &fetch);
    let e = a.reply.unwrap_err();
    assert_eq!(e.code, "EGRESS_DENIED");
    assert_eq!(e.details, json!({ "origin": "https://api.example.org" }));
    let v = a.violation.unwrap();
    assert_eq!(v.check, "permission");
    assert_eq!(
        v.finding,
        Some((
            "EGRESS_DENIED".into(),
            json!({ "method": "net.fetch", "origin": "https://api.example.org", "reason": "fileCommand" })
        ))
    );
    // In the broker's order (`egress.ts` `fetchAll`): a grant is `SECRET_MISSING` before the
    // URL is read, then a scheme other than HTTPS is `EGRESS_NOT_HTTPS`. Each is still the
    // attempt's permission finding, with the broker's code as `answered`.
    for (params, code, details) in [
        (
            json!({ "request": { "method": "GET", "url": "mailto:user@example.org", "headers": [] } }),
            "EGRESS_NOT_HTTPS",
            json!({ "scheme": "mailto" }),
        ),
        (
            json!({ "request": { "method": "GET", "url": "https://example.org:bad/", "headers": [] } }),
            "INVALID_REQUEST",
            json!({ "method": "net.fetch", "reason": "url" }),
        ),
        (
            json!({ "request": { "method": "GET", "url": "http://api.example.org/x", "headers": [] } }),
            "EGRESS_NOT_HTTPS",
            json!({ "scheme": "http" }),
        ),
        (
            json!({ "request": { "method": "GET", "url": "https://api.example.org/x", "headers": [] }, "grant": "token" }),
            "SECRET_MISSING",
            json!({ "name": "token" }),
        ),
        (
            json!({ "request": { "method": "GET", "url": "http://api.example.org/x", "headers": [] }, "grant": "token" }),
            "SECRET_MISSING",
            json!({ "name": "token" }),
        ),
    ] {
        let a = calls.answer("net.fetch", &params);
        let e = a.reply.unwrap_err();
        assert_eq!((e.code.as_str(), &e.details), (code, &details), "{params}");
        let v = a.violation.unwrap();
        assert_eq!(v.check, "permission");
        assert_eq!(
            v.finding,
            Some((
                "EGRESS_DENIED".into(),
                json!({ "method": "net.fetch", "answered": code, "reason": "fileCommand" })
            ))
        );
    }
    // `net.read`: the broker holds no body for such a job, `INVALID_REQUEST {reason:
    // unknownHandle}`; the profile's finding names its own rule, not the broker's code.
    let read = json!({ "handle": "b1", "offset": 0, "length": 16 });
    let a = calls.answer("net.read", &read);
    let e = a.reply.unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST");
    assert_eq!(e.details["reason"], "unknownHandle");
    let v = a.violation.unwrap();
    assert_eq!(
        v.finding,
        Some((
            "EGRESS_DENIED".into(),
            json!({ "method": "net.read", "answered": "INVALID_REQUEST", "reason": "fileCommand" })
        ))
    );
    // Outside a file command a `net.read` of no body is the broker's answer and no finding.
    calls.end_job();
    let a = calls.answer("net.read", &read);
    assert_eq!(a.reply.unwrap_err().details["reason"], "unknownHandle");
    assert!(a.violation.is_none());
}

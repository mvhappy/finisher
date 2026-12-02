//! Plan 8K Task 16: the panel tables (fc §5.8 revision 16): the headers, the partition and
//! host-session request filters with their golden cases, the resolver rules, and the export the
//! TypeScript twins read.

use fin_plugin_api::PluginId;
use fin_plugin_api::panel::filter::{
    FILTER_CASES, HASH_A, HASH_B, HASH_C, LONGEST_ID, request_allowed,
};
use fin_plugin_api::panel::headers::{
    FRAME_CSP, PANEL_CSP, PERMISSIONS_POLICY, frame_headers, media_type, panel_headers,
};
use fin_plugin_api::panel::host_filter::{
    FinisherdOrigin, HOST_APP_ORIGIN, HOST_FILTER_CASES, HOST_ORIGIN_CASES, OriginRefused,
    host_request_allowed,
};
use fin_plugin_api::panel::resolver::{APP_RESOLVER_RULES, RESOLVER_EXCLUDES, Rule, parse};
use fin_plugin_api::panel::{FRAME_ORIGIN, base32_lower, export, panel_host, panel_origin};

fn id(s: &str) -> PluginId {
    PluginId::parse(s).expect("a legal id")
}

fn header<'a>(rows: &'a [fin_plugin_api::panel::headers::HeaderRow], name: &str) -> &'a str {
    rows.iter()
        .find(|r| r.name == name)
        .map(|r| r.value.as_str())
        .unwrap_or_else(|| panic!("no {name}"))
}

fn directives(csp: &str) -> Vec<(String, Vec<String>)> {
    csp.split(';')
        .map(|d| {
            let mut w = d.split_whitespace().map(str::to_string);
            (w.next().expect("a directive"), w.collect())
        })
        .collect()
}

fn sources<'a>(d: &'a [(String, Vec<String>)], name: &str) -> &'a [String] {
    &d.iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no {name}"))
        .1
}

#[test]
fn golden_tables_exported() {
    // The committed schema export carries exactly these tables (stage 2 writes it; `pnpm regen`).
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packages/core-types/schema/fin-core.schema.json"
    );
    let schema: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("the schema export")).unwrap();
    assert_eq!(
        schema["x-panel"],
        serde_json::to_value(export()).unwrap(),
        "the export is stale: run `pnpm regen`"
    );
}

#[test]
fn filter_matches_golden_cases() {
    for c in FILTER_CASES {
        let got = PluginId::parse(c.id)
            .map(|i| request_allowed(&i, c.tree_hash, c.url, c.resource_type))
            .unwrap_or(false);
        assert_eq!(got, c.allowed, "{} as {}", c.url, c.resource_type);
    }
}

#[test]
fn filter_refuses_other_package_and_scheme_wide_match() {
    let a = id("@acme/storyboard");
    let other = panel_origin(&id("@other/tool"), HASH_B).unwrap();
    let other_version = panel_origin(&a, HASH_B).unwrap();
    for origin in [other, other_version] {
        assert!(!request_allowed(
            &a,
            HASH_A,
            &format!("{origin}/ui/panel.html"),
            "subFrame"
        ));
    }
    let own = panel_origin(&a, HASH_A).unwrap();
    assert!(request_allowed(
        &a,
        HASH_A,
        &format!("{own}/ui/panel.html"),
        "subFrame"
    ));
    for wide in ["fin-panel:///ui/panel.html", "fin-panel://x/ui/panel.html"] {
        assert!(!request_allowed(&a, HASH_A, wide, "subFrame"), "{wide}");
    }
}

#[test]
fn frame_document_allowed_only_as_main_frame() {
    let a = id("@acme/storyboard");
    let url = format!("{FRAME_ORIGIN}/frame.html");
    assert!(request_allowed(&a, HASH_A, &url, "mainFrame"));
    for t in fin_plugin_api::panel::filter::RESOURCE_TYPES {
        assert_eq!(
            request_allowed(&a, HASH_A, &url, t),
            *t == "mainFrame",
            "{t}"
        );
    }
}

#[test]
fn origin_host_label_safe_for_scoped_id() {
    let host = panel_host(&id("@acme/storyboard"), HASH_A).unwrap();
    assert_eq!(
        host,
        "h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme"
    );
    let hash = host.split('.').next().unwrap();
    assert_eq!(hash.len(), 52);
    assert!(
        hash.bytes()
            .all(|c| c.is_ascii_lowercase() || (b'2'..=b'7').contains(&c))
    );
    assert!(!host.contains('@') && !host.contains('/') && !host.contains(':'));
    // The longest legal id round-trips: its labels are the id's parts, unchanged.
    let longest = id(LONGEST_ID);
    assert_eq!((longest.publisher().len(), longest.name().len()), (39, 64));
    let host = panel_host(&longest, HASH_C).unwrap();
    let labels: Vec<&str> = host.split('.').collect();
    assert_eq!(labels.len(), 3);
    assert_eq!(
        format!("@{}/{}", labels[2], labels[1]),
        LONGEST_ID,
        "the id reads back from the host"
    );
    // RFC 4648 vectors.
    assert_eq!(base32_lower(b"foobar"), "mzxw6ytboi");
    assert_eq!(base32_lower(b"f"), "my");
    // A malformed hash has no origin.
    assert!(panel_host(&longest, "ABC").is_err());
    assert!(panel_host(&longest, &HASH_A.to_uppercase()).is_err());
}

#[test]
fn userinfo_and_raw_scoped_id_refused() {
    let a = id("@acme/storyboard");
    let host = panel_host(&a, HASH_A).unwrap();
    for url in [
        format!("fin-panel://x@{host}/ui/panel.html"),
        format!("fin-panel://{host}@evil/ui/panel.html"),
        "fin-panel://@acme/storyboard/ui/panel.html".to_string(),
        "fin-panel://acme/storyboard/ui/panel.html".to_string(),
    ] {
        assert!(!request_allowed(&a, HASH_A, &url, "subFrame"), "{url}");
    }
}

#[test]
fn data_and_blob_marked_unseen_by_filter() {
    let unseen: Vec<_> = FILTER_CASES.iter().filter(|c| !c.filter_sees).collect();
    assert!(unseen.iter().any(|c| c.url.starts_with("data:")));
    assert!(unseen.iter().any(|c| c.url.starts_with("blob:")));
    for c in &unseen {
        assert!(
            c.url.starts_with("data:") || c.url.starts_with("blob:"),
            "{}",
            c.url
        );
        assert!(!c.allowed, "{}", c.url);
    }
    for c in FILTER_CASES.iter().filter(|c| c.filter_sees) {
        assert!(!c.url.starts_with("data:") && !c.url.starts_with("blob:"));
    }
}

#[test]
fn host_filter_matches_golden_cases() {
    for c in HOST_ORIGIN_CASES {
        assert_eq!(
            FinisherdOrigin::parse(c.origin).is_ok(),
            c.accepted,
            "{}",
            c.origin
        );
    }
    for c in HOST_FILTER_CASES {
        let o = FinisherdOrigin::parse(c.origin).expect("a case's origin is accepted");
        assert_eq!(
            host_request_allowed(&o, c.url, c.resource_type),
            c.allowed,
            "{} from {}",
            c.url,
            c.origin
        );
    }
}

#[test]
fn host_filter_allows_app_scheme_and_finisherd_only() {
    let o = FinisherdOrigin::parse("http://127.0.0.1:7777").unwrap();
    let ok = |u: &str| host_request_allowed(&o, u, "xhr");
    assert!(ok(&format!("{HOST_APP_ORIGIN}/index.html")));
    assert!(ok("http://127.0.0.1:7777/auth/token"));
    assert!(ok("ws://127.0.0.1:7777/rpc"));
    for refused in [
        "http://127.0.0.1:7778/rpc",
        "http://10.0.0.2:7777/rpc",
        "https://example.com/",
        "fin-panel://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/panel.html",
        "fin-frame://shell/frame.html",
    ] {
        assert!(!ok(refused), "{refused}");
    }
    let s = FinisherdOrigin::parse("https://192.168.1.20:7443").unwrap();
    assert!(host_request_allowed(
        &s,
        "wss://192.168.1.20:7443/rpc",
        "webSocket"
    ));
    assert!(!host_request_allowed(
        &s,
        "ws://192.168.1.20:7443/rpc",
        "webSocket"
    ));
}

#[test]
fn host_filter_refuses_name_origin() {
    for name in [
        "http://finisherd.lan:7777",
        "https://example.com",
        "http://box:7777",
    ] {
        assert_eq!(
            FinisherdOrigin::parse(name),
            Err(OriginRefused::Name),
            "{name}"
        );
    }
    for literal in [
        "http://127.0.0.1:7777",
        "http://[::1]:7777",
        "http://localhost:7777",
        "https://192.168.1.20:7443",
        "https://[2001:db8::5]:7443",
    ] {
        assert!(FinisherdOrigin::parse(literal).is_ok(), "{literal}");
    }
    assert_eq!(
        FinisherdOrigin::parse("http://0.0.0.0:7777"),
        Err(OriginRefused::Unspecified)
    );
}

#[test]
fn resolver_rules_loopback_only() {
    assert_eq!(
        APP_RESOLVER_RULES,
        "MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE ::1, EXCLUDE localhost"
    );
    let rules = parse(APP_RESOLVER_RULES).expect("the rules parse");
    let maps: Vec<_> = rules
        .iter()
        .filter(|r| matches!(r, Rule::Map { .. }))
        .collect();
    assert_eq!(
        maps,
        [&Rule::Map {
            pattern: "*",
            target: "~NOTFOUND"
        }]
    );
    let excludes: Vec<&str> = rules
        .iter()
        .filter_map(|r| match r {
            Rule::Exclude(p) => Some(*p),
            _ => None,
        })
        .collect();
    assert_eq!(excludes, ["127.0.0.1", "::1", "localhost"]);
    assert_eq!(excludes, RESOLVER_EXCLUDES);
    assert_eq!(export().resolver_rules, APP_RESOLVER_RULES);
}

#[test]
fn csp_exact() {
    assert_eq!(
        header(&panel_headers(), "Content-Security-Policy"),
        PANEL_CSP
    );
    let d = directives(PANEL_CSP);
    let names: Vec<&str> = d.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "default-src",
            "script-src",
            "style-src",
            "img-src",
            "font-src",
            "connect-src",
            "frame-src",
            "form-action",
            "base-uri",
            "sandbox",
            "frame-ancestors"
        ]
    );
    let none = ["'none'".to_string()];
    for n in [
        "default-src",
        "connect-src",
        "frame-src",
        "form-action",
        "base-uri",
    ] {
        assert_eq!(sources(&d, n), none, "{n}");
    }
    for n in ["script-src", "style-src", "font-src"] {
        assert_eq!(sources(&d, n), ["'self'"], "{n}: package files only");
    }
    assert_eq!(sources(&d, "img-src"), ["'self'", "data:", "blob:"]);
    assert_eq!(sources(&d, "sandbox"), ["allow-scripts", "allow-forms"]);
    assert_eq!(sources(&d, "frame-ancestors"), [FRAME_ORIGIN]);
    for forbidden in [
        "unsafe-inline",
        "unsafe-eval",
        "wasm-unsafe-eval",
        "allow-same-origin",
        "*",
    ] {
        assert!(!PANEL_CSP.contains(forbidden), "{forbidden}");
    }
}

#[test]
fn frame_document_csp_frame_src_package_origin_only() {
    let origin = panel_origin(&id("@acme/storyboard"), HASH_A).unwrap();
    let rows = frame_headers(&origin);
    let csp = header(&rows, "Content-Security-Policy");
    assert_eq!(csp, FRAME_CSP.replace("{panelOrigin}", &origin));
    let d = directives(csp);
    assert_eq!(sources(&d, "frame-src"), [origin.as_str()]);
    assert_eq!(sources(&d, "default-src"), ["'none'"]);
    assert_eq!(sources(&d, "frame-ancestors"), ["'none'"]);
    assert!(
        !d.iter().any(|(n, _)| n == "script-src"),
        "the frame document runs no script"
    );
    assert!(!rows.iter().any(|r| r.value.contains("{panelOrigin}")));
}

#[test]
fn nosniff_and_dns_prefetch_off() {
    let origin = panel_origin(&id("@acme/storyboard"), HASH_A).unwrap();
    for rows in [panel_headers(), frame_headers(&origin)] {
        assert_eq!(header(&rows, "X-Content-Type-Options"), "nosniff");
        assert_eq!(header(&rows, "X-DNS-Prefetch-Control"), "off");
        assert_eq!(header(&rows, "Referrer-Policy"), "no-referrer");
    }
}

#[test]
fn permissions_policy_denies_all() {
    assert_eq!(
        header(&panel_headers(), "Permissions-Policy"),
        PERMISSIONS_POLICY
    );
    let features: Vec<(&str, &str)> = PERMISSIONS_POLICY
        .split(',')
        .map(|f| f.trim().split_once('=').expect("feature=allowlist"))
        .collect();
    for (f, allow) in &features {
        assert_eq!(*allow, "()", "{f} is denied");
    }
    for powerful in [
        "camera",
        "microphone",
        "geolocation",
        "clipboard-read",
        "clipboard-write",
        "payment",
        "usb",
        "serial",
        "hid",
        "bluetooth",
        "display-capture",
        "fullscreen",
        "midi",
    ] {
        assert!(features.iter().any(|(f, _)| *f == powerful), "{powerful}");
    }
}

#[test]
fn no_cross_version_cache() {
    // The origin carries the hash, so two versions never share one; nothing is stored either way.
    let a = id("@acme/storyboard");
    assert_ne!(
        panel_origin(&a, HASH_A).unwrap(),
        panel_origin(&a, HASH_B).unwrap()
    );
    assert_eq!(header(&panel_headers(), "Cache-Control"), "no-store");
    assert!(!panel_headers().iter().any(
        |r| r.name.eq_ignore_ascii_case("ETag") || r.name.eq_ignore_ascii_case("Last-Modified")
    ));
}

#[test]
fn media_types_closed() {
    assert_eq!(
        media_type("ui/panel.html"),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(
        media_type("ui/app.MJS"),
        Some("text/javascript; charset=utf-8")
    );
    assert_eq!(media_type("ui/font.woff2"), Some("font/woff2"));
    for none in [
        "ui/run.sh",
        "ui/clip.mp4",
        "ui/Makefile",
        "ui/.html.bak",
        "ui/x.wasm",
    ] {
        assert_eq!(media_type(none), None, "{none}");
    }
}

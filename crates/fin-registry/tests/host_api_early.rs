//! A version whose signed `hostApi` or `requires` this host does not meet is refused before the
//! download (#742, plugins §5.3): `PLUGIN_HOST_API` with exactly the details search marks it
//! `incompatible` with, so a field an older host lacks never reaches the strict manifest parse.

use crate::support;

use std::collections::BTreeSet;

use fin_plugin_api::{FeatureId, PluginId};
use fin_registry::search::{HostCaps, SearchQuery};
use serde_json::{Value, json};
use support::search::{added, by_id, forge, this_host, with_legacy};

#[test]
fn a_signed_host_api_or_requires_this_host_lacks_is_refused_before_the_download() {
    let (mut r, acme) = with_legacy();
    forge(
        &mut r,
        &acme,
        "absent",
        "1.0.0",
        json!({ "requires": ["field:screenshots", "kind:captionStyles"] }),
    );
    forge(
        &mut r,
        &acme,
        "future",
        "1.0.0",
        json!({ "hostApi": "^9.0" }),
    );
    forge(
        &mut r,
        &acme,
        "present",
        "1.0.0",
        json!({ "requires": ["call:log", "kind:captionStyles"] }),
    );
    // A key this host does not understand as well as a range it misses.
    forge(
        &mut r,
        &acme,
        "both",
        "1.0.0",
        json!({ "hostApi": "^9.0", "zone": "x", "critical": ["zone"] }),
    );
    let reg = added(&r);
    let out = r.tmp.path().join("fetched.finpkg");
    let fetch = |id: &str, host: &HostCaps| {
        reg.verified_target(
            &PluginId::parse(id).unwrap(),
            None,
            &out,
            r.clock.as_ref(),
            host,
        )
    };
    let listed = reg.search(&SearchQuery::default(), &this_host());
    for (id, missing) in [
        ("@acme/absent", Some(json!(["field:screenshots"]))),
        ("@acme/future", None),
    ] {
        let e = fetch(id, &this_host()).expect_err(id);
        assert_eq!(e.code, "PLUGIN_HOST_API", "{id}: {e:?}");
        // The details are search's mark, one check for both.
        let marked = serde_json::to_value(by_id(&listed, id).incompatible.as_ref().unwrap());
        assert_eq!(Value::Object(e.details.clone()), marked.unwrap(), "{id}");
        assert_eq!(e.details.get("missing").cloned(), missing, "{id}");
        assert!(!out.exists(), "{id}: nothing is downloaded");
    }
    // A forged target has no file: what passes the check goes on to the download, which is
    // what tells the refusals above came before it.
    let e = fetch("@acme/present", &this_host()).unwrap_err();
    assert_eq!(e.code, "REGISTRY_UNREACHABLE", "{e:?}");
    let _ = std::fs::remove_file(&out);
    fetch("@acme/legacy", &this_host()).unwrap();
    std::fs::remove_file(&out).unwrap();
    // An older host, announcing less, refuses it before the download too.
    let older = HostCaps {
        features: BTreeSet::from([FeatureId::parse("kind:captionStyles").unwrap()]),
        ..this_host()
    };
    let e = fetch("@acme/present", &older).unwrap_err();
    assert_eq!(e.code, "PLUGIN_HOST_API");
    assert_eq!(e.details["missing"], json!(["call:log"]));
    assert!(!out.exists());
    // A key this host does not understand still answers first (#652).
    let e = fetch("@acme/both", &this_host()).unwrap_err();
    assert_eq!(e.code, "PLUGIN_HOST_TOO_OLD", "{e:?}");
}

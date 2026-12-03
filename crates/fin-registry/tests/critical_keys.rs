//! The reader policy for signed `custom` keys (#652, owner 2026-11-25): a key this host does not
//! know is ignored unless the signed `critical` list names it; a named one leaves the version
//! listed, marked `needsNewerHost`, and install refuses it `PLUGIN_HOST_TOO_OLD` before the
//! download. An unknown platform matches no host and, like an unknown kind, needs a newer host. The
//! writer lists no first-release key, so today's targets are unchanged.

use crate::support;

use std::collections::BTreeSet;

use fin_plugin_api::{Manifest, PluginId};
use fin_registry::search::SearchQuery;
use fin_registry::target::{
    BASELINE_KEYS, LATER_KEYS, TargetCustom, custom_for, permissions_digest,
};
use fin_registry::tuf::sha256_hex;
use semver::Version;
use serde_json::{Map, Value, json};
use support::plans::{code, content};
use support::search::{added, by_id, forge, this_host, with_legacy};

fn manifest(v: &Value) -> Manifest {
    serde_json::from_value(v.clone()).unwrap()
}

fn map(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

/// The legacy pack's signed custom with `over` set over it.
fn pack_with(over: Value) -> Map<String, Value> {
    let mut m = custom_for(&manifest(&content("@acme/pack", "1.0.0")), b"{}", 10).to_map();
    m.extend(map(over));
    m
}

#[test]
fn the_reader_ignores_unlisted_keys_and_marks_listed_ones() {
    let raw = pack_with(json!({ "theme": "dark" }));
    let c = TargetCustom::from_map(&raw).expect("an unknown unlisted key is ignored");
    assert!(c.needs_newer_host(&raw).is_empty());

    let raw = pack_with(json!({ "embargo": "2027-01-01", "critical": ["embargo"] }));
    let c = TargetCustom::from_map(&raw).expect("a listed key does not hide the version");
    assert_eq!(c.needs_newer_host(&raw), ["embargo"]);

    // Listed but absent from the map, or listed and known: nothing to understand.
    for critical in [json!(["embargo"]), json!(["requires", "node"])] {
        let raw = pack_with(json!({ "critical": critical }));
        let c = TargetCustom::from_map(&raw).unwrap();
        assert!(c.needs_newer_host(&raw).is_empty(), "{critical}");
    }
}

#[test]
fn a_malformed_critical_is_not_valid_metadata() {
    for bad in [
        json!("embargo"),
        Value::Null,
        json!([1]),
        json!({ "embargo": true }),
    ] {
        let raw = pack_with(json!({ "critical": bad, "embargo": 1 }));
        assert_eq!(TargetCustom::from_map(&raw), None, "{bad}");
        // Resolution reads it as absent, so the fetch says why.
        let p = TargetCustom::parse_map(&raw).expect("parses");
        assert!(p.critical.is_empty(), "{bad}");
    }
}

#[test]
fn search_info_and_status_mark_what_install_refuses_before_download() {
    let (mut r, acme) = with_legacy();
    forge(&mut r, &acme, "glue", "1.0.0", json!({}));
    forge(
        &mut r,
        &acme,
        "glue",
        "2.0.0",
        json!({ "embargo": "2027-01-01", "critical": ["embargo", "zone"], "zone": "eu" }),
    );
    forge(&mut r, &acme, "theme", "1.0.0", json!({ "kind": "theme" }));
    forge(&mut r, &acme, "hint", "1.0.0", json!({ "colour": "red" }));
    forge(
        &mut r,
        &acme,
        "bad",
        "1.0.0",
        json!({ "critical": "embargo" }),
    );
    let reg = added(&r);

    let all = reg.search(&SearchQuery::default(), &this_host());
    let listed: Vec<&str> = all.iter().map(|l| l.id.as_str()).collect();
    assert_eq!(
        listed,
        ["@acme/glue", "@acme/hint", "@acme/legacy", "@acme/theme"]
    );
    let glue = serde_json::to_value(by_id(&all, "@acme/glue")).unwrap();
    assert_eq!(glue["latest"], "2.0.0");
    assert_eq!(
        glue["needsNewerHost"],
        json!({ "keys": ["embargo", "zone"] })
    );
    let theme = serde_json::to_value(by_id(&all, "@acme/theme")).unwrap();
    assert_eq!(theme["kind"], "theme");
    assert_eq!(theme["needsNewerHost"], json!({ "keys": ["kind"] }));
    assert!(by_id(&all, "@acme/hint").needs_newer_host.is_none());
    // An unknown kind matches no `--kind` filter.
    let code_only = SearchQuery {
        kind: Some(fin_plugin_api::PluginKind::Content),
        ..Default::default()
    };
    let ids: Vec<String> = reg
        .search(&code_only, &this_host())
        .into_iter()
        .map(|l| l.id)
        .collect();
    assert!(!ids.contains(&"@acme/theme".to_string()));

    let info = reg.info(&PluginId::parse("@acme/glue").unwrap()).unwrap();
    assert!(info.versions[0].needs_newer_host.is_none());
    assert_eq!(
        serde_json::to_value(&info.versions[1]).unwrap()["needsNewerHost"],
        json!({ "keys": ["embargo", "zone"] })
    );
    // The registry's count drops none of them (the malformed one is not a package).
    assert_eq!(reg.status(r.clock.as_ref()).plugins_total, 4);

    let out = r.tmp.path().join("fetched.finpkg");
    let fetch = |id: &str, version: Option<&str>| {
        let v = version.map(|v| Version::parse(v).unwrap());
        reg.verified_target(
            &PluginId::parse(id).unwrap(),
            v.as_ref(),
            &out,
            r.clock.as_ref(),
            &this_host(),
        )
    };
    for (id, version, keys) in [
        ("@acme/glue", None, json!(["embargo", "zone"])),
        ("@acme/theme", Some("1.0.0"), json!(["kind"])),
    ] {
        let e = fetch(id, version).expect_err("refused");
        assert_eq!(e.code, "PLUGIN_HOST_TOO_OLD", "{id}: {e:?}");
        let want = version.unwrap_or("2.0.0");
        assert_eq!(
            Value::Object(e.details.clone()),
            json!({ "id": id, "version": want, "keys": keys })
        );
        assert!(e.fix.as_deref().unwrap().contains("update Finisher"));
        assert!(!out.exists(), "refused before the download");
    }
    let e = fetch("@acme/bad", None).expect_err("malformed");
    assert_eq!(e.code, "REGISTRY_INVALID");
    assert_eq!(e.details["reason"], "custom");
}

#[test]
fn an_unknown_platform_matches_no_host_and_needs_a_newer_one() {
    let (mut r, acme) = with_legacy();
    let native = |platforms: Value| json!({ "kind": "code", "platforms": platforms });
    forge(
        &mut r,
        &acme,
        "far",
        "1.0.0",
        native(json!(["freebsd-riscv64"])),
    );
    forge(
        &mut r,
        &acme,
        "both",
        "1.0.0",
        native(json!(["linux-x64", "freebsd-riscv64"])),
    );
    let reg = added(&r);
    let all = reg.search(&SearchQuery::default(), &this_host());
    let far = serde_json::to_value(by_id(&all, "@acme/far")).unwrap();
    assert_eq!(
        far["platformExcluded"],
        json!({ "platforms": ["freebsd-riscv64"], "platform": "linux-x64" })
    );
    // The strict manifest would refuse it at plan, after a download: needs a newer host.
    assert_eq!(far["needsNewerHost"], json!({ "keys": ["platforms"] }));
    let both = serde_json::to_value(by_id(&all, "@acme/both")).unwrap();
    assert!(both.get("platformExcluded").is_none());
    assert_eq!(both["needsNewerHost"], json!({ "keys": ["platforms"] }));
    let info = reg.info(&PluginId::parse("@acme/far").unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(&info.versions[0]).unwrap()["platforms"],
        json!(["freebsd-riscv64"])
    );
    // Install is refused before the download, never a schema error after it.
    let out = r.tmp.path().join("fetched.finpkg");
    for id in ["@acme/far", "@acme/both"] {
        let e = reg
            .verified_target(
                &PluginId::parse(id).unwrap(),
                None,
                &out,
                r.clock.as_ref(),
                &this_host(),
            )
            .expect_err("refused");
        assert_eq!(e.code, "PLUGIN_HOST_TOO_OLD", "{id}: {e:?}");
        assert_eq!(e.details["keys"], json!(["platforms"]), "{id}");
        assert!(!out.exists(), "{id}: refused before the download");
    }
}

/// Every key the first release writes, for a pack, a native plugin with `requires` and a node
/// plugin: exactly what was signed before #652 (no `critical`).
#[test]
fn baseline_targets_are_unchanged() {
    let digest = permissions_digest(&[]);
    let sha = sha256_hex(b"{}");
    let base = |kind: &str| {
        json!({
            "id": "@acme/xy", "version": "1.0.0", "kind": kind, "hostApi": "^1.0",
            "license": "MIT", "permissionsDigest": digest, "manifestSha256": sha,
            "bytesUnpacked": 10,
        })
    };
    let pack = content("@acme/xy", "1.0.0");
    let mut native = code("@acme/xy", "1.0.0", json!([]));
    native["requires"] = json!(["call:log"]);
    let mut node = code("@acme/xy", "1.0.0", json!([]));
    node["runtime"] = json!({ "type": "node", "main": "dist/plugin.mjs", "node": ">=24.22" });
    let mut want_native = base("code");
    want_native["platforms"] = json!(["linux-x64"]);
    want_native["requires"] = json!(["call:log"]);
    let mut want_node = base("code");
    want_node["platforms"] = json!(["linux-x64"]);
    want_node["node"] = json!(">=24.22");
    for (m, want) in [
        (pack, base("content")),
        (native, want_native),
        (node, want_node),
    ] {
        let c = custom_for(&manifest(&m), b"{}", 10);
        let got = Value::Object(c.to_map());
        assert_eq!(got, want);
        assert_eq!(
            serde_json::to_string(&got).unwrap(),
            serde_json::to_string(&want).unwrap()
        );
        assert_eq!(TargetCustom::from_map(&c.to_map()), Some(c));
    }
}

/// Every key `custom_for` can write (`TargetCustom`'s fields) is baseline or classed in the one
/// table, so a new key cannot ship unclassed, and none is both.
#[test]
fn every_writable_key_is_baseline_or_classed() {
    let schema = serde_json::to_value(schemars::schema_for!(TargetCustom)).unwrap();
    let fields: BTreeSet<&str> = schema["properties"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let later: BTreeSet<&str> = LATER_KEYS.iter().map(|(k, _)| *k).collect();
    let baseline: BTreeSet<&str> = BASELINE_KEYS.into_iter().collect();
    assert!(baseline.is_disjoint(&later));
    assert_eq!(fields, &baseline | &later);
}

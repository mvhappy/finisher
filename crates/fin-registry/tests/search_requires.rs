//! A package's `requires` in its signed custom metadata, and search marking what this host would
//! refuse (#428, arch D39): `custom_for` signs the manifest's set sorted, a custom whose set is
//! malformed is not a package, and a listing carries `incompatible` exactly as the plan's
//! `PLUGIN_HOST_API` details.

mod support;

use std::collections::BTreeSet;
use std::path::PathBuf;

use fin_plugin_api::{FeatureId, Manifest, Platform, PluginId, host_api, host_features};
use fin_registry::editor::SigningKey;
use fin_registry::registry::{Registry, RegistryConfig, RootSource};
use fin_registry::search::{HostCaps, Listing, SearchQuery};
use fin_registry::target::{TargetCustom, custom_for};
use fin_registry::tuf::sha256_hex;
use serde_json::{Map, Value, json};
use support::plans::{Fx, code, content, default_files};
use support::tuf::Reg;

fn ids(list: &[&str]) -> Vec<FeatureId> {
    list.iter().map(|s| FeatureId::parse(s).unwrap()).collect()
}

fn this_host() -> HostCaps {
    HostCaps {
        features: host_features(),
        host_api: host_api(),
        // As the plan's validation context (`support::plans::ctx`).
        platform: Some(Platform::LinuxX64),
    }
}

/// Adds the registry of `r` as `team` and refreshes it.
fn added(r: &Reg) -> Registry {
    let sha = sha256_hex(&r.b.first_root_bytes().unwrap());
    let base: PathBuf = r.tmp.path().join("server/plugins");
    let cfg = RegistryConfig {
        id: "team".into(),
        path: r.repo.clone(),
        root_sha256: sha.clone(),
    };
    let mut reg = Registry::add(&base, cfg, RootSource::Sha256(sha)).unwrap();
    reg.refresh(r.clock.as_ref()).unwrap();
    reg
}

/// Signs, beside `@acme/legacy` 1.0.0 (published first), a target `acme/<name>/<version>.finpkg`
/// whose custom metadata is the legacy one's with `custom` set over it: search reads nothing else.
fn forge(r: &mut Reg, key: &SigningKey, name: &str, version: &str, custom: Value) {
    let mut role = r.b.role("acme").unwrap().clone();
    let real = role
        .targets
        .iter()
        .find(|(n, _)| n.raw() == "acme/legacy/1.0.0.finpkg")
        .map(|(_, t)| t.clone())
        .unwrap();
    let mut t = real;
    t.custom.insert("id".into(), json!(format!("@acme/{name}")));
    t.custom.insert("version".into(), json!(version));
    for (k, v) in custom.as_object().unwrap() {
        t.custom.insert(k.clone(), v.clone());
    }
    let target = format!("acme/{name}/{version}.finpkg");
    role.targets
        .insert(tough::TargetName::new(target).unwrap(), t);
    r.b.commit_unchecked_role("acme", role, std::slice::from_ref(key))
        .unwrap();
}

/// A registry with `@acme/legacy` 1.0.0 published and the key of `acme`.
fn with_legacy() -> (Reg, SigningKey) {
    let mut r = Reg::new(None);
    let acme = r.publisher("acme");
    r.b.publish(&r.pkg("@acme/legacy", "1.0.0"), &acme).unwrap();
    (r, acme)
}

fn manifest(v: Value) -> Manifest {
    serde_json::from_value(v).unwrap()
}

fn by_id<'a>(all: &'a [Listing], id: &str) -> &'a Listing {
    all.iter()
        .find(|l| l.id == id)
        .unwrap_or_else(|| panic!("{id} is not listed"))
}

#[test]
fn custom_for_signs_requires_sorted_and_omits_it_for_a_legacy_manifest() {
    let mut v = content("@acme/pack", "1.0.0");
    let legacy = custom_for(&manifest(v.clone()), b"{}", 10);
    assert_eq!(legacy.requires, None);
    assert!(!legacy.to_map().contains_key("requires"));
    assert_eq!(TargetCustom::from_map(&legacy.to_map()), Some(legacy));

    v["requires"] = json!(["kind:captionStyles", "call:log"]);
    let c = custom_for(&manifest(v.clone()), b"{}", 10);
    assert_eq!(c.requires, Some(ids(&["call:log", "kind:captionStyles"])));
    assert_eq!(
        c.to_map()["requires"],
        json!(["call:log", "kind:captionStyles"])
    );
    assert_eq!(TargetCustom::from_map(&c.to_map()), Some(c));

    // Present even when empty: `requires: []` is not a legacy manifest.
    v["requires"] = json!([]);
    let empty = custom_for(&manifest(v), b"{}", 10);
    assert_eq!(empty.requires, Some(vec![]));
    assert_eq!(empty.to_map()["requires"], json!([]));
    assert_eq!(TargetCustom::from_map(&empty.to_map()), Some(empty));
}

#[test]
fn a_custom_with_a_malformed_requires_or_range_is_not_a_package() {
    let good = custom_for(&manifest(content("@acme/pack", "1.0.0")), b"{}", 10).to_map();
    let with = |k: &str, v: Value| -> Map<String, Value> {
        let mut m = good.clone();
        m.insert(k.into(), v);
        m
    };
    for (what, m) in [
        (
            "unsorted",
            with("requires", json!(["kind:captionStyles", "call:log"])),
        ),
        (
            "repeated",
            with("requires", json!(["call:log", "call:log"])),
        ),
        ("grammar", with("requires", json!(["Call:Log"]))),
        ("not a list", with("requires", json!("call:log"))),
        // Present means a list: a signed `null` is not a legacy custom (review of #428).
        ("null", with("requires", Value::Null)),
        ("range", with("hostApi", json!("not a range"))),
    ] {
        assert_eq!(TargetCustom::from_map(&m), None, "{what}");
    }
    assert!(TargetCustom::from_map(&with("requires", json!(["call:log"]))).is_some());
}

#[test]
fn search_marks_what_this_host_would_refuse() {
    let (mut r, acme) = with_legacy();
    forge(
        &mut r,
        &acme,
        "present",
        "1.0.0",
        json!({ "requires": ["call:log", "kind:captionStyles"] }),
    );
    forge(
        &mut r,
        &acme,
        "absent",
        "1.0.0",
        json!({ "requires": ["call:media.pcm", "kind:captionStyles"] }),
    );
    forge(
        &mut r,
        &acme,
        "future",
        "1.0.0",
        json!({ "hostApi": "^2.0" }),
    );
    // Malformed: not packages, not listed.
    forge(
        &mut r,
        &acme,
        "unsorted",
        "1.0.0",
        json!({ "requires": ["kind:captionStyles", "call:log"] }),
    );
    forge(
        &mut r,
        &acme,
        "repeated",
        "1.0.0",
        json!({ "requires": ["call:log", "call:log"] }),
    );
    forge(
        &mut r,
        &acme,
        "badid",
        "1.0.0",
        json!({ "requires": ["Call:Log"] }),
    );
    forge(
        &mut r,
        &acme,
        "badrange",
        "1.0.0",
        json!({ "hostApi": "one point oh" }),
    );
    let reg = added(&r);
    let all = reg.search(&SearchQuery::default(), &this_host());
    let listed: Vec<&str> = all.iter().map(|l| l.id.as_str()).collect();
    assert_eq!(
        listed,
        [
            "@acme/absent",
            "@acme/future",
            "@acme/legacy",
            "@acme/present"
        ]
    );
    let host = host_api().to_string();
    let json_of = |id: &str| serde_json::to_value(by_id(&all, id)).unwrap();
    for id in ["@acme/legacy", "@acme/present"] {
        assert_eq!(by_id(&all, id).incompatible, None, "{id}");
        assert!(json_of(id).get("incompatible").is_none(), "{id}");
    }
    assert_eq!(
        json_of("@acme/absent")["incompatible"],
        json!({ "range": "^1.0", "host": host, "missing": ["call:media.pcm"] })
    );
    assert_eq!(
        json_of("@acme/future")["incompatible"],
        json!({ "range": "^2.0", "host": host })
    );
    // An older host, announcing less: `call:log` is missing there.
    let old = HostCaps {
        features: ids(&["kind:captionStyles"])
            .into_iter()
            .collect::<BTreeSet<_>>(),
        host_api: semver::Version::new(1, 2, 0),
        platform: None,
    };
    let older = reg.search(&SearchQuery::default(), &old);
    assert_eq!(
        serde_json::to_value(by_id(&older, "@acme/present")).unwrap()["incompatible"],
        json!({ "range": "^1.0", "host": "1.2.0", "missing": ["call:log"] })
    );
    // `latest`, `versions` and `--kind` are unchanged by the mark.
    let absent = by_id(&all, "@acme/absent");
    assert_eq!(
        (absent.latest.as_str(), absent.versions.len()),
        ("1.0.0", 1)
    );

    // `info` lists the signed `requires` (no marks); a legacy version has none.
    let info = reg
        .info(&PluginId::parse("@acme/present").unwrap())
        .unwrap();
    let v = serde_json::to_value(&info.versions[0]).unwrap();
    assert_eq!(v["requires"], json!(["call:log", "kind:captionStyles"]));
    assert!(v.get("incompatible").is_none());
    let legacy = reg.info(&PluginId::parse("@acme/legacy").unwrap()).unwrap();
    assert!(
        serde_json::to_value(&legacy.versions[0])
            .unwrap()
            .get("requires")
            .is_none()
    );
}

#[test]
fn a_yank_keeps_the_signed_requires() {
    let (mut r, acme) = with_legacy();
    forge(
        &mut r,
        &acme,
        "present",
        "1.0.0",
        json!({ "requires": ["call:log", "kind:captionStyles"] }),
    );
    r.b.yank("@acme/present", &"1.0.0".parse().unwrap(), &acme)
        .unwrap();
    let reg = added(&r);
    let info = reg
        .info(&PluginId::parse("@acme/present").unwrap())
        .unwrap();
    assert!(info.versions[0].yanked);
    assert_eq!(
        info.versions[0].requires,
        Some(ids(&["call:log", "kind:captionStyles"]))
    );
}

#[test]
fn search_marks_exactly_what_the_plan_refuses() {
    // Parity: for the same package, the listing's `incompatible` is the plan's
    // `PLUGIN_HOST_API` details.
    let cases = [
        (
            "^1.0",
            Some(json!(["call:media.pcm", "kind:captionStyles"])),
        ),
        ("^2.0", None),
        (
            "^2.0",
            Some(json!(["call:media.pcm", "kind:captionStyles"])),
        ),
        ("^2.0", Some(json!(["kind:captionStyles"]))),
    ];
    for (range, requires) in cases {
        let fx = Fx::new();
        let mut m = content("@acme/pack", "1.0.0");
        m["hostApi"] = json!(range);
        if let Some(list) = &requires {
            m["requires"] = list.clone();
        }
        let t = fx.target(&m, &default_files());
        let custom = Value::Object(t.custom.to_map());
        let e = fx.plan_target(t).unwrap_err();
        assert_eq!(e.code, "PLUGIN_HOST_API", "{range} {requires:?}");
        let (mut r, acme) = with_legacy();
        forge(&mut r, &acme, "pack", "1.0.0", custom);
        let reg = added(&r);
        let all = reg.search(&SearchQuery::default(), &this_host());
        assert_eq!(
            serde_json::to_value(by_id(&all, "@acme/pack").incompatible.as_ref().unwrap()).unwrap(),
            Value::Object(e.details.clone()),
            "{range} {requires:?}"
        );
    }
}

/// A malformed signed custom is not listed, but an install that names its version, or that
/// would pick it as the newest, is told the registry is invalid, not that nothing is there
/// (review of #428): install selection is what it was before #428.
#[test]
fn a_malformed_custom_is_invalid_at_fetch_not_absent() {
    let (mut r, acme) = with_legacy();
    forge(
        &mut r,
        &acme,
        "pack",
        "1.0.0",
        json!({ "requires": ["kind:captionStyles", "call:log"] }),
    );
    forge(
        &mut r,
        &acme,
        "legacy",
        "2.0.0",
        json!({ "hostApi": "not a range" }),
    );
    // A `requires` that is not a list of strings does not parse strictly; it is still eligible
    // for resolution, so the fetch says why (review of #428).
    forge(&mut r, &acme, "nulls", "1.0.0", json!({}));
    forge(&mut r, &acme, "nulls", "2.0.0", json!({ "requires": null }));
    forge(
        &mut r,
        &acme,
        "nonlist",
        "1.0.0",
        json!({ "requires": [1, 2] }),
    );
    let reg = added(&r);
    let all = reg.search(&SearchQuery::default(), &this_host());
    assert!(
        all.iter().all(|l| l.id != "@acme/pack"),
        "a malformed custom is not listed"
    );
    assert_eq!(by_id(&all, "@acme/legacy").latest, "1.0.0");

    let out = r.tmp.path().join("fetched.finpkg");
    let invalid = |id: &str, version: Option<&str>| {
        let v = version.map(|v| semver::Version::parse(v).unwrap());
        let e = reg
            .verified_target(
                &PluginId::parse(id).unwrap(),
                v.as_ref(),
                &out,
                r.clock.as_ref(),
            )
            .expect_err("a malformed custom is refused");
        assert_eq!(e.code, "REGISTRY_INVALID", "{id} {version:?}: {e:?}");
        assert_eq!(e.details["reason"], "custom");
    };
    invalid("@acme/pack", Some("1.0.0"));
    // The newest is still the one an unversioned install picks, as before #428.
    invalid("@acme/legacy", None);
    invalid("@acme/legacy", Some("2.0.0"));
    invalid("@acme/nulls", None);
    invalid("@acme/nulls", Some("2.0.0"));
    invalid("@acme/nonlist", Some("1.0.0"));
    assert!(all.iter().all(|l| l.id != "@acme/nonlist"));
    assert_eq!(by_id(&all, "@acme/nulls").latest, "1.0.0");
    assert!(
        reg.verified_target(
            &PluginId::parse("@acme/legacy").unwrap(),
            Some(&semver::Version::new(1, 0, 0)),
            &out,
            r.clock.as_ref()
        )
        .is_ok()
    );
}

/// A code plugin for `platforms` (each with an exec), as the plan's fixture builds it.
fn native(platforms: &[&str]) -> Value {
    let mut m = code("@acme/tool", "1.0.0", json!([]));
    m["platforms"] = json!(platforms);
    let exec: Map<String, Value> = platforms
        .iter()
        .map(|p| ((*p).to_string(), json!("bin/tool")))
        .collect();
    m["runtime"] = json!({ "type": "native", "exec": exec });
    m
}

#[test]
fn search_marks_a_platform_the_plan_refuses_with_its_details() {
    // Parity (#481): the listing's `platformExcluded` is the plan's `PLUGIN_PLATFORM` details,
    // though the signed list is in another order than the manifest's.
    let fx = Fx::new();
    let t = fx.target(&native(&["win32-x64", "darwin-arm64"]), &default_files());
    let mut custom = t.custom.to_map();
    // `forge` names each target; the fixture's id would rename it.
    custom.remove("id");
    let e = fx.plan_target(t).unwrap_err();
    assert_eq!(e.code, "PLUGIN_PLATFORM");
    assert_eq!(
        Value::Object(e.details.clone()),
        json!({ "platforms": ["darwin-arm64", "win32-x64"], "platform": "linux-x64" })
    );
    custom.insert("platforms".into(), json!(["win32-x64", "darwin-arm64"]));
    let (mut r, acme) = with_legacy();
    forge(
        &mut r,
        &acme,
        "tool",
        "1.0.0",
        Value::Object(custom.clone()),
    );
    // A platform it lists, and a content pack whatever it lists: no mark.
    let mut fits = custom.clone();
    fits.insert("platforms".into(), json!(["linux-x64", "win32-x64"]));
    forge(&mut r, &acme, "fits", "1.0.0", Value::Object(fits));
    let mut pack = custom;
    pack.insert("kind".into(), json!("content"));
    forge(&mut r, &acme, "pack", "1.0.0", Value::Object(pack));
    let reg = added(&r);
    let all = reg.search(&SearchQuery::default(), &this_host());
    let tool = by_id(&all, "@acme/tool");
    assert_eq!(
        serde_json::to_value(tool.platform_excluded.as_ref().unwrap()).unwrap(),
        Value::Object(e.details.clone())
    );
    assert!(tool.incompatible.is_none());
    assert!(by_id(&all, "@acme/fits").platform_excluded.is_none());
    assert!(by_id(&all, "@acme/pack").platform_excluded.is_none());
    // The JSON a client reads.
    assert_eq!(
        serde_json::to_value(tool).unwrap()["platformExcluded"],
        Value::Object(e.details)
    );
    // A host whose platform is unknown marks nothing.
    let unknown = HostCaps {
        platform: None,
        ..this_host()
    };
    assert!(
        by_id(&reg.search(&SearchQuery::default(), &unknown), "@acme/tool")
            .platform_excluded
            .is_none()
    );
}

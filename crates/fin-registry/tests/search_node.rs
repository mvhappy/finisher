//! A node plugin's Node range in its signed custom metadata, and search marking a range this
//! host's Node misses (#535): `custom_for` signs `node` exactly for a node runtime, a custom
//! whose `node` is malformed is not a package (but is fetched and refused, not skipped), the
//! plan checks the signed range against the manifest's strictly, and a listing carries
//! `nodeExcluded` exactly as the plan's `PLUGIN_NODE_VERSION` details.

use crate::support;

use fin_plugin_api::{Manifest, PluginId, SourceClass};
use fin_registry::plan::{InstallPlan, PlanInput, PlanRequest, make_plan};
use fin_registry::search::{HostCaps, SearchQuery};
use fin_registry::target::{TargetCustom, VerifiedTarget, custom_for};
use fin_registry::{FixedClock, RegistryError};
use semver::Version;
use serde_json::{Map, Value, json};
use support::plans::{Fx, NOW, code, content, ctx, default_files};
use support::search::{added, by_id, forge, this_host, with_legacy};

/// The Node the plan and search run with in these tests.
fn host_node() -> Version {
    Version::new(24, 22, 2)
}

/// A node code plugin needing Node `range`.
fn node_plugin(range: &str) -> Value {
    let mut m = code("@acme/glue", "1.0.0", json!([]));
    m["runtime"] = json!({ "type": "node", "main": "dist/plugin.mjs", "node": range });
    m
}

fn node_files() -> Vec<(&'static str, Vec<u8>)> {
    let mut files = default_files();
    files.push(("dist/plugin.mjs", b"export {}".to_vec()));
    files
}

fn manifest(v: &Value) -> Manifest {
    serde_json::from_value(v.clone()).unwrap()
}

/// The custom metadata a publisher signs for `m`, without the id and version (`forge` names
/// each target).
fn signed(m: &Value) -> Value {
    let mut c = custom_for(&manifest(m), b"{}", 10).to_map();
    c.remove("id");
    c.remove("version");
    Value::Object(c)
}

/// Plans `t` as the registry plan does, on a host whose Node is `node`.
fn plan_on(
    fx: &Fx,
    t: VerifiedTarget,
    node: Option<Version>,
) -> Result<InstallPlan, RegistryError> {
    let req = PlanRequest {
        id: t.custom.id.clone(),
        ..Default::default()
    };
    let mut c = ctx(SourceClass::Registry);
    c.node = node;
    make_plan(
        PlanInput::Registry(Box::new(t)),
        &fx.store,
        &req,
        &c,
        &fx.host,
        &FixedClock::at_ms(NOW),
    )
}

fn node_host() -> HostCaps {
    HostCaps {
        node: Some(host_node()),
        ..this_host()
    }
}

#[test]
fn custom_for_signs_node_exactly_for_a_node_runtime() {
    // Signed as `VersionReq` prints it, as `hostApi` is.
    let c = custom_for(&manifest(&node_plugin(">= 24.22")), b"{}", 10);
    assert_eq!(c.node.as_deref(), Some(">=24.22"));
    assert_eq!(c.to_map()["node"], json!(">=24.22"));
    assert_eq!(TargetCustom::from_map(&c.to_map()), Some(c));
    for (what, m) in [
        ("native", code("@acme/tool", "1.0.0", json!([]))),
        ("content", content("@acme/pack", "1.0.0")),
    ] {
        let c = custom_for(&manifest(&m), b"{}", 10);
        assert_eq!(c.node, None, "{what}");
        assert!(!c.to_map().contains_key("node"), "{what}");
    }
}

#[test]
fn a_custom_with_a_malformed_node_is_not_a_package() {
    let good = custom_for(&manifest(&node_plugin(">=24.22")), b"{}", 10).to_map();
    let with = |base: &Map<String, Value>, v: Value| -> Map<String, Value> {
        let mut m = base.clone();
        m.insert("node".into(), v);
        m
    };
    for (what, v) in [
        ("number", json!(24)),
        ("null", Value::Null),
        ("range", json!("not a range")),
    ] {
        assert_eq!(TargetCustom::from_map(&with(&good, v)), None, "{what}");
    }
    // A content pack has no runtime, so no Node range.
    let pack = custom_for(&manifest(&content("@acme/pack", "1.0.0")), b"{}", 10).to_map();
    assert_eq!(TargetCustom::from_map(&with(&pack, json!(">=24"))), None);
    // Parsing alone (what picks the version an install fetches): a non-string `node` reads as
    // absent, a string stays, so the version is still eligible and its fetch says why.
    for v in [json!(24), Value::Null] {
        let p = TargetCustom::parse_map(&with(&good, v.clone())).expect("parses");
        assert_eq!(p.node, None, "{v}");
    }
    let p = TargetCustom::parse_map(&with(&good, json!("not a range"))).expect("parses");
    assert_eq!(p.node.as_deref(), Some("not a range"));
}

/// A malformed signed `node` is not listed, but an install that names its version, or that would
/// pick it as the newest, is told the registry is invalid, not that nothing is there (as #428).
#[test]
fn a_malformed_node_is_invalid_at_fetch_not_absent() {
    let (mut r, acme) = with_legacy();
    let good = signed(&node_plugin(">=24.22"));
    let with = |v: Value| {
        let mut m = good.clone();
        m["node"] = v;
        m
    };
    forge(&mut r, &acme, "glue", "1.0.0", good.clone());
    forge(&mut r, &acme, "glue", "2.0.0", with(json!(24)));
    forge(&mut r, &acme, "nulls", "1.0.0", with(Value::Null));
    forge(
        &mut r,
        &acme,
        "badrange",
        "1.0.0",
        with(json!("not a range")),
    );
    // The legacy content pack's custom, with a Node range it cannot have.
    forge(&mut r, &acme, "pack", "1.0.0", json!({ "node": ">=24" }));
    let reg = added(&r);
    let all = reg.search(&SearchQuery::default(), &this_host());
    let listed: Vec<&str> = all.iter().map(|l| l.id.as_str()).collect();
    assert_eq!(listed, ["@acme/glue", "@acme/legacy"]);
    assert_eq!(by_id(&all, "@acme/glue").latest, "1.0.0");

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
    for (id, version) in [
        ("@acme/glue", None),
        ("@acme/glue", Some("2.0.0")),
        ("@acme/nulls", None),
        ("@acme/badrange", None),
        ("@acme/pack", Some("1.0.0")),
    ] {
        let e = fetch(id, version).expect_err("a malformed custom is refused");
        assert_eq!(e.code, "REGISTRY_INVALID", "{id} {version:?}: {e:?}");
        assert_eq!(e.details["reason"], "custom", "{id} {version:?}");
    }
    // The valid version is still the one a named install resolves (forged, so not fetched).
    let v1 = reg
        .resolve(
            &PluginId::parse("@acme/glue").unwrap(),
            Some(&Version::new(1, 0, 0)),
        )
        .unwrap();
    assert_eq!(v1.node.as_deref(), Some(">=24.22"));
}

#[test]
fn the_plan_refuses_a_signed_node_that_is_not_the_manifests() {
    let fx = Fx::new();
    let mismatch = |t: VerifiedTarget, what: &str| {
        let e = plan_on(&fx, t, None).expect_err(what);
        assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID", "{what}: {e:?}");
        assert_eq!(e.details["reason"], "metadataMismatch", "{what}");
        assert_eq!(e.details["field"], "node", "{what}");
    };
    let m = node_plugin(">=24.22");
    let mut t = fx.target(&m, &node_files());
    t.custom.node = None;
    mismatch(t, "a node manifest without the key");
    let mut t = fx.target(&m, &node_files());
    t.custom.node = Some(">=25".into());
    mismatch(t, "another range");
    let mut t = fx.target(&code("@acme/tool", "1.0.0", json!([])), &default_files());
    t.custom.node = Some(">=24".into());
    mismatch(t, "a native manifest with the key");
    // Compared parsed: another spelling of the same range is the same range.
    let mut t = fx.target(&m, &node_files());
    t.custom.node = Some(">= 24.22".into());
    assert!(plan_on(&fx, t, None).is_ok());
    assert!(plan_on(&fx, fx.target(&m, &node_files()), None).is_ok());
}

#[test]
fn a_yank_keeps_the_signed_node() {
    let (mut r, acme) = with_legacy();
    forge(
        &mut r,
        &acme,
        "glue",
        "1.0.0",
        signed(&node_plugin(">=24.22")),
    );
    r.b.yank("@acme/glue", &"1.0.0".parse().unwrap(), &acme)
        .unwrap();
    let reg = added(&r);
    let info = reg.info(&PluginId::parse("@acme/glue").unwrap()).unwrap();
    assert!(info.versions[0].yanked);
    assert_eq!(info.versions[0].node.as_deref(), Some(">=24.22"));
}

#[test]
fn search_marks_a_node_range_the_plan_refuses_with_its_details() {
    // Parity: the listing's `nodeExcluded` is the plan's `PLUGIN_NODE_VERSION` details.
    let fx = Fx::new();
    let m = node_plugin(">=99.0");
    let e = plan_on(&fx, fx.target(&m, &node_files()), Some(host_node())).unwrap_err();
    assert_eq!(e.code, "PLUGIN_NODE_VERSION");
    assert_eq!(
        Value::Object(e.details.clone()),
        json!({ "wanted": ">=99.0", "node": "24.22.2" })
    );
    let (mut r, acme) = with_legacy();
    forge(&mut r, &acme, "glue", "1.0.0", signed(&m));
    forge(&mut r, &acme, "fits", "1.0.0", signed(&node_plugin(">=24")));
    forge(
        &mut r,
        &acme,
        "tool",
        "1.0.0",
        signed(&code("@acme/tool", "1.0.0", json!([]))),
    );
    let mut spaced = signed(&m);
    spaced["node"] = json!(">= 99.0");
    forge(&mut r, &acme, "spaced", "1.0.0", spaced);
    let reg = added(&r);
    let all = reg.search(&SearchQuery::default(), &node_host());
    let glue = by_id(&all, "@acme/glue");
    assert_eq!(
        serde_json::to_value(glue.node_excluded.as_ref().unwrap()).unwrap(),
        Value::Object(e.details.clone())
    );
    assert!(glue.incompatible.is_none() && glue.platform_excluded.is_none());
    // The JSON a client reads.
    assert_eq!(
        serde_json::to_value(glue).unwrap()["nodeExcluded"],
        Value::Object(e.details)
    );
    for id in ["@acme/fits", "@acme/tool", "@acme/legacy"] {
        assert!(by_id(&all, id).node_excluded.is_none(), "{id}");
        assert!(
            serde_json::to_value(by_id(&all, id))
                .unwrap()
                .get("nodeExcluded")
                .is_none(),
            "{id}"
        );
    }
    // A registry may sign another spelling of the range (the plan compares parsed ranges): search
    // still gives the plan's details, the range spelled as the parsed range prints it.
    assert_eq!(
        serde_json::to_value(by_id(&all, "@acme/spaced").node_excluded.as_ref().unwrap()).unwrap(),
        json!({ "wanted": ">=99.0", "node": "24.22.2" })
    );
    // A host whose Node is unknown marks nothing.
    let unknown = reg.search(&SearchQuery::default(), &this_host());
    assert!(by_id(&unknown, "@acme/glue").node_excluded.is_none());

    // `info` lists the signed range; a version that is not a node plugin has none.
    let info = reg.info(&PluginId::parse("@acme/glue").unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(&info.versions[0]).unwrap()["node"],
        json!(">=99.0")
    );
    let tool = reg.info(&PluginId::parse("@acme/tool").unwrap()).unwrap();
    assert!(
        serde_json::to_value(&tool.versions[0])
            .unwrap()
            .get("node")
            .is_none()
    );
}

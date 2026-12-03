//! #535: whether a node plugin's runtime range excludes this host's Node, the one check behind
//! the validator's `PLUGIN_NODE_VERSION {range, node}` and registry search's
//! `Listing.nodeExcluded`.

use crate::support;

use fin_plugin_api::{SourceClass, ValidateCtx, node_excluded};
use semver::{Version, VersionReq};
use serde_json::json;
use support::{MemFiles, check_with, ctx, fixture, set};

#[test]
fn only_a_range_that_misses_a_known_node_is_excluded() {
    let range = VersionReq::parse(">=24.22").unwrap();
    let old = Version::new(22, 11, 0);
    let got = node_excluded(Some(&range), Some(&old)).unwrap();
    assert_eq!(
        serde_json::to_value(&got).unwrap(),
        json!({ "wanted": ">=24.22", "node": "22.11.0" })
    );
    assert_eq!(
        got.message(),
        "the plugin needs Node >=24.22; this host runs 22.11.0"
    );
    // In range, no range (not a node plugin), an unknown Node: never excluded.
    assert!(node_excluded(Some(&range), Some(&Version::new(24, 22, 1))).is_none());
    assert!(node_excluded(None, Some(&old)).is_none());
    assert!(node_excluded(Some(&range), None).is_none());
}

#[test]
fn the_validator_gives_the_same_details() {
    let mut c: ValidateCtx = ctx(SourceClass::Registry);
    c.node = Some(Version::new(24, 1, 0));
    let v = set(fixture("code-node"), "/runtime/node", json!(">=24.22, <25"));
    let errs = check_with(&v, &MemFiles::full(), &c).unwrap_err();
    let e = errs
        .iter()
        .find(|e| e.code == "PLUGIN_NODE_VERSION")
        .unwrap();
    let range = VersionReq::parse(">=24.22, <25").unwrap();
    let want = node_excluded(Some(&range), c.node.as_ref()).unwrap();
    assert_eq!(
        serde_json::Value::from(e.details.clone()),
        serde_json::to_value(&want).unwrap()
    );
    assert_eq!(e.message, want.message());
}

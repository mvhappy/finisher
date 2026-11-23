//! The consumable kinds (spec §3.14 Decision P3; 8C Task 15a; arch D39, #300): a host consumes
//! the kinds whose `kind:` id it has. The legacy baseline of every 1.x minor is pinned, so the
//! frozen table never changes one.

use fin_plugin_api::features::{Feature, LEGACY_MINORS, host_features, legacy_features};
use fin_plugin_api::{ContributionKind as K, HOST_API, consumable, host_api};
use semver::Version;

fn at(minor: u64) -> Vec<K> {
    consumable(&legacy_features(minor))
}

/// The minor that made `kind` consumable, from [`LEGACY_MINORS`].
fn added_in(kind: K) -> u64 {
    LEGACY_MINORS
        .iter()
        .find(|(_, f)| *f == Feature::Kind(kind))
        .map(|(m, _)| *m)
        .expect("a legacy row")
}

#[test]
fn consumable_table_matches_history() {
    assert_eq!(at(0), [K::FontCatalogs, K::CaptionStyles]);
    assert_eq!(at(1), [K::FontCatalogs, K::CaptionStyles, K::Commands]);
    assert_eq!(
        at(2),
        [K::FontCatalogs, K::CaptionStyles, K::Commands, K::Hooks]
    );
    assert_eq!(
        at(3),
        [
            K::FontCatalogs,
            K::CaptionStyles,
            K::Commands,
            K::Hooks,
            K::FormatTemplates
        ]
    );
    // The host API stays 1.6.0 for the rest of 1.x (D39), and each kind of the legacy table is
    // consumed from its row on.
    assert_eq!(HOST_API, (1, 6, 0));
    assert_eq!(host_api(), Version::new(1, 6, 0));
    for (minor, f) in LEGACY_MINORS {
        assert!(*minor <= HOST_API.1, "{f:?}");
        if let Feature::Kind(k) = f {
            assert!(consumable(&host_features()).contains(k), "{k:?}");
            assert!(at(*minor).contains(k), "{k:?}");
            assert!(*minor == 0 || !at(*minor - 1).contains(k), "{k:?}");
        }
    }
}

#[test]
fn analyzers_consumable_from_this_minor() {
    let m = added_in(K::Analyzers);
    assert_eq!(m, 4, "the next free minor after format templates (1.3)");
    assert!(at(m).contains(&K::Analyzers));
    assert!(at(m + 5).contains(&K::Analyzers));
    // 1.4 is 1.3 plus analyzers, nothing else.
    let mut want = at(3);
    want.push(K::Analyzers);
    want.sort();
    let mut got = at(m);
    got.sort();
    assert_eq!(got, want);
    assert!(consumable(&host_features()).contains(&K::Analyzers));
    // An empty set consumes nothing.
    assert!(consumable(&Default::default()).is_empty());
}

#[test]
fn earlier_minor_refuses_analyzers() {
    for minor in 0..added_in(K::Analyzers) {
        assert!(!at(minor).contains(&K::Analyzers), "1.{minor}");
    }
}

/// The Rust and TypeScript constants name the same host API (the daemon's context and its
/// enable errors carry the TypeScript one).
#[test]
fn host_api_constants_equal() {
    let ts = include_str!("../../../apps/finisherd/src/plugins/host/processes.ts");
    let line = ts
        .lines()
        .find(|l| l.starts_with("export const PLUGIN_HOST_API"))
        .expect("PLUGIN_HOST_API");
    let v = line.split('"').nth(1).expect("a quoted version");
    assert_eq!(v, format!("{}.{}.{}", HOST_API.0, HOST_API.1, HOST_API.2));
    assert_eq!(v.parse::<Version>().unwrap(), host_api());
}

//! The consumable table (spec §3.14 Decision P3; 8C Task 15a): which kinds each host-API minor
//! consumes. Every earlier minor's set is pinned, so a later batch's row never changes one.

use fin_plugin_api::contribution::{FEATURES, Feature};
use fin_plugin_api::{ContributionKind as K, HOST_API, consumable, host_api};
use semver::Version;

fn at(minor: u64) -> &'static [K] {
    consumable(&Version::new(1, minor, 0))
}

/// The minor that made `kind` consumable, from [`FEATURES`] (1.0's kinds have no row).
fn added_in(kind: K) -> u64 {
    FEATURES
        .iter()
        .find(|(_, f)| *f == Feature::Kind(kind))
        .map_or(0, |(m, _)| *m)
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
    // The host API is the newest minor, and each kind of `FEATURES` is consumed from its row on.
    assert_eq!(HOST_API.0, 1);
    assert_eq!(host_api(), Version::new(1, HOST_API.1, 0));
    for (minor, f) in FEATURES {
        assert!(*minor <= HOST_API.1, "{f:?}");
        if let Feature::Kind(k) = f {
            assert!(consumable(&host_api()).contains(k), "{k:?}");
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
    let mut want = at(3).to_vec();
    want.push(K::Analyzers);
    assert_eq!(at(m), want);
    assert!(consumable(&host_api()).contains(&K::Analyzers));
    // A different major consumes nothing.
    assert!(consumable(&Version::new(2, 0, 0)).is_empty());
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

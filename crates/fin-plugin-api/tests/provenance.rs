//! Every §2.3 row's answer per source (P0 Task 2): `fin_plugin_api::provenance` is the only place
//! Rust host code asks where a plugin came from, so each answer is pinned here.

use fin_plugin_api::provenance::{self, ModelOrigins, ScopeRefusal};
use fin_plugin_api::{PluginId, SourceClass};

const ALL: [SourceClass; 3] = [
    SourceClass::Bundled,
    SourceClass::Registry,
    SourceClass::Dev,
];

fn id(s: &str) -> PluginId {
    PluginId::parse(s).expect("an id")
}

#[test]
fn reserved_scopes_are_a_bundled_plugins_and_dev_is_developer_modes() {
    let reserved = ALL.map(|c| provenance::scope_refusal(&id("@finisher/pack"), c));
    assert_eq!(
        reserved,
        [
            None,
            Some(ScopeRefusal::Reserved),
            Some(ScopeRefusal::Reserved)
        ]
    );
    let dev = ALL.map(|c| provenance::scope_refusal(&id("@dev/pack"), c));
    assert_eq!(
        dev,
        [Some(ScopeRefusal::Dev), Some(ScopeRefusal::Dev), None]
    );
    let other = ALL.map(|c| provenance::scope_refusal(&id("@acme/pack"), c));
    assert_eq!(other, [None, None, None]);
}

#[test]
fn the_publishing_tools_validate_a_package_any_registry_may_carry() {
    assert_eq!(provenance::publishable(), SourceClass::Registry);
    assert_eq!(
        provenance::scope_refusal(&id("@finisher/pack"), provenance::publishable()),
        Some(ScopeRefusal::Reserved)
    );
}

#[test]
fn only_bundled_licences_are_strict() {
    assert_eq!(ALL.map(provenance::strict_licences), [true, false, false]);
}

#[test]
fn only_registry_code_warns_and_updates_from_a_registry() {
    assert_eq!(ALL.map(provenance::third_party_code), [false, true, false]);
    assert_eq!(ALL.map(provenance::registry_update), [false, true, false]);
}

#[test]
fn bundled_models_come_from_their_listed_origins_only() {
    let origins = ALL.map(provenance::model_origins);
    assert_eq!(
        origins,
        [ModelOrigins::Listed, ModelOrigins::Any, ModelOrigins::Any]
    );
}

#[test]
fn names_round_trip_and_nothing_else_parses() {
    for c in ALL {
        assert_eq!(provenance::parse(provenance::name(c)), Some(c));
    }
    assert_eq!(provenance::parse("local"), None);
    assert_eq!(provenance::parse("Bundled"), None);
}

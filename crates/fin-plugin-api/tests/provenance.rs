//! Every §2.3 row's answer per source (P0 Task 2): `fin_plugin_api::provenance` is the only place
//! Rust host code asks where a plugin came from, so each answer is pinned here.

use fin_plugin_api::provenance::{self, ModelOrigins, ScopeRefusal};
use fin_plugin_api::{PluginId, SourceClass};

const ALL: [SourceClass; 4] = [
    SourceClass::Bundled,
    SourceClass::Registry,
    SourceClass::Dev,
    SourceClass::Local,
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
            Some(ScopeRefusal::Reserved),
            Some(ScopeRefusal::LocalPackId)
        ]
    );
    let dev = ALL.map(|c| provenance::scope_refusal(&id("@dev/pack"), c));
    assert_eq!(
        dev,
        [
            Some(ScopeRefusal::Dev),
            Some(ScopeRefusal::Dev),
            None,
            Some(ScopeRefusal::LocalPackId)
        ]
    );
    let other = ALL.map(|c| provenance::scope_refusal(&id("@acme/pack"), c));
    assert_eq!(other, [None, None, None, Some(ScopeRefusal::LocalPackId)]);
}

#[test]
fn local_is_the_two_person_packs_only_and_bundled_may_not_use_it() {
    for pack in ["@local/user", "@local/server"] {
        let refusals = ALL.map(|c| provenance::scope_refusal(&id(pack), c));
        assert_eq!(
            refusals,
            [
                Some(ScopeRefusal::LocalReserved),
                Some(ScopeRefusal::LocalScope),
                Some(ScopeRefusal::LocalScope),
                None
            ],
            "{pack}"
        );
    }
    assert_eq!(
        provenance::scope_refusal(&id("@local/workspace"), SourceClass::Local),
        Some(ScopeRefusal::LocalScope)
    );
    assert_eq!(
        ALL.map(provenance::content_only),
        [false, false, false, true]
    );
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
    assert_eq!(
        ALL.map(provenance::strict_licences),
        [true, false, false, false]
    );
}

#[test]
fn only_registry_code_warns_and_updates_from_a_registry() {
    assert_eq!(
        ALL.map(provenance::third_party_code),
        [false, true, false, false]
    );
    assert_eq!(
        ALL.map(provenance::registry_update),
        [false, true, false, false]
    );
}

#[test]
fn bundled_models_come_from_their_listed_origins_only() {
    let origins = ALL.map(provenance::model_origins);
    assert_eq!(
        origins,
        [
            ModelOrigins::Listed,
            ModelOrigins::Any,
            ModelOrigins::Any,
            ModelOrigins::Listed
        ]
    );
}

#[test]
fn names_round_trip_and_nothing_else_parses() {
    for c in ALL {
        assert_eq!(provenance::parse(provenance::name(c)), Some(c));
    }
    assert_eq!(provenance::parse("workspace"), None);
    assert_eq!(provenance::parse("Bundled"), None);
}

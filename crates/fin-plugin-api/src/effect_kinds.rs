//! Which bare effect and transition kinds a pack may not declare (spec 8 §10.4 as amended by
//! audit PLUG-7 and arch D39, #300; transitions arch D47, D48, #315).
//!
//! Built-in kinds are reserved by the feature that added them, not as "every kind `fin-core`
//! has": a row without a feature binds every pack; a row keyed to a feature id binds only a
//! manifest whose `requires` lists that id, so a built-in added later never invalidates a pack
//! that was valid when it was signed or pinned (its kinds are qualified, `@pub/name:kind`, so
//! they cannot collide). Effect packs (`effects`, batch 8H) are not consumed yet; 8H's
//! validation calls [`reserved_by`]. A batch that adds a built-in kind to `fin-core` lists it
//! here under the feature id that adds it (the tests `every_built_in_effect_kind_is_reserved`
//! and `transition_kinds_are_reserved` fail until it does).

use crate::features::FeatureId;

/// `(feature, kind)`: the built-in `kind` is reserved for every pack (`None`, the kinds before
/// feature ids) or for a pack that requires `feature`.
pub const RESERVED_EFFECT_KINDS: &[(Option<&str>, &str)] = &[
    (None, "colorAdjust"),
    (None, "lut"),
    (None, "blur"),
    (None, "eq"),
    (None, "compressor"),
    (None, "gate"),
    (None, "deEsser"),
];

/// `(feature, kind)` for the built-in transition kinds (arch D47, D48, #315), read as
/// [`RESERVED_EFFECT_KINDS`]: a pack `transitions` entry (8H) may not declare a bare kind
/// reserved here. No generator table exists: there is no built-in generator.
pub const RESERVED_TRANSITION_KINDS: &[(Option<&str>, &str)] =
    &[(None, "crossfade"), (None, "dissolve")];

fn reserved_in(table: &[(Option<&str>, &str)], required: &[FeatureId], kind: &str) -> bool {
    table
        .iter()
        .any(|(f, k)| *k == kind && f.is_none_or(|f| required.iter().any(|r| r.as_str() == f)))
}

/// Whether a pack requiring `required` (its manifest's `requires`; none for a legacy manifest)
/// may not declare the bare effect `kind` (`PLUGIN_MANIFEST_INVALID {reason:
/// reservedEffectKind}` in 8H's validation).
pub fn reserved_by(required: &[FeatureId], kind: &str) -> bool {
    reserved_in(RESERVED_EFFECT_KINDS, required, kind)
}

/// Whether a pack requiring `required` may not declare the bare transition `kind`.
pub fn transition_reserved_by(required: &[FeatureId], kind: &str) -> bool {
    reserved_in(RESERVED_TRANSITION_KINDS, required, kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<FeatureId> {
        list.iter().map(|s| FeatureId::parse(s).unwrap()).collect()
    }

    #[test]
    fn a_kind_reserved_later_binds_only_a_pack_requiring_its_feature() {
        // As if a later step had added a built-in `glow` under `kind:effects`.
        let table = &[(None, "blur"), (Some("kind:effects"), "glow")];
        assert!(reserved_in(table, &[], "blur"));
        assert!(reserved_in(table, &ids(&["kind:commands"]), "blur"));
        for older in [&[][..], &["kind:commands"][..]] {
            assert!(!reserved_in(table, &ids(older), "glow"), "{older:?}");
        }
        assert!(reserved_in(table, &ids(&["kind:effects"]), "glow"));
        assert!(reserved_in(
            table,
            &ids(&["call:log", "kind:effects"]),
            "glow"
        ));
        assert!(!reserved_in(table, &[], "sparkle"));
    }
}

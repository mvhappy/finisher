//! Where a kind's specs come from (plan 8H Task 1, Decision 6): the built-in registry
//! ([`BuiltinSpecs`]), a project's pinned packs ([`PinnedSpecs`]), or both, built-ins first
//! ([`Lookup`]). [`super::find_in`] resolves a path through any [`SpecSource`];
//! [`super::find`] is the built-ins alone.
//!
//! A pinned kind is publisher-qualified (`@acme/looks:glow`) and is found only by that exact
//! name: a bare name (`glow`) never reaches a pin, and a pinned entry under a bare name is
//! never served, so a pack cannot shadow or impersonate a built-in kind. Its specs are scoped
//! `effect` to the qualified kind, at the paths `<kind>.<param>`, as a built-in effect's.
//!
//! A pack spec is one of the pack subset's types ([`check_pack_spec`], Decision 2): `number`,
//! `bool`, `enum`, `color`, `vec2` and `assetRef`; `time`, `rational`, `size` and `text` stay
//! the kernel's own until a pack needs them.

use serde_json::json;

use crate::error::CoreError;
use crate::model::{KindNameParts, parse_kind_name};
use crate::params::effects::{is_kind, of};
use crate::params::{ParamSpec, ParamType, Scope};

/// A source of kind-scoped specs.
pub trait SpecSource {
    /// The specs of kind `kind` (an effect's, a pack transition's or generator's), in
    /// declaration order; `None` for a kind this source does not have.
    fn kind_specs(&self, kind: &str) -> Option<Vec<&ParamSpec>>;
}

/// The built-in registry's effect kinds ([`super::specs`]).
#[derive(Debug, Clone, Copy, Default)]
pub struct BuiltinSpecs;

impl SpecSource for BuiltinSpecs {
    fn kind_specs(&self, kind: &str) -> Option<Vec<&ParamSpec>> {
        is_kind(kind).then(|| of(kind).collect())
    }
}

/// The specs of pinned pack kinds, each a qualified kind and its owned specs.
#[derive(Debug, Clone, Default)]
pub struct PinnedSpecs<'a> {
    kinds: Vec<(&'a str, &'a [ParamSpec])>,
}

impl<'a> PinnedSpecs<'a> {
    /// The pinned kinds `kinds`, each `(qualified kind, its specs)`. An entry whose kind is not
    /// qualified is never served (module docs).
    pub fn new(kinds: impl IntoIterator<Item = (&'a str, &'a [ParamSpec])>) -> Self {
        PinnedSpecs {
            kinds: kinds.into_iter().collect(),
        }
    }
}

impl SpecSource for PinnedSpecs<'_> {
    fn kind_specs(&self, kind: &str) -> Option<Vec<&ParamSpec>> {
        if !matches!(parse_kind_name(kind), Ok(KindNameParts::Qualified { .. })) {
            return None;
        }
        let (_, specs) = self.kinds.iter().find(|(k, _)| *k == kind)?;
        Some(specs.iter().collect())
    }
}

/// Built-ins ∪ pinned: a kind the registry has is the registry's, any other the pins'.
#[derive(Debug, Clone, Default)]
pub struct Lookup<'a> {
    pinned: PinnedSpecs<'a>,
}

impl<'a> Lookup<'a> {
    /// The built-ins and `pinned`.
    pub fn new(pinned: PinnedSpecs<'a>) -> Self {
        Lookup { pinned }
    }
}

impl SpecSource for Lookup<'_> {
    fn kind_specs(&self, kind: &str) -> Option<Vec<&ParamSpec>> {
        BuiltinSpecs
            .kind_specs(kind)
            .or_else(|| self.pinned.kind_specs(kind))
    }
}

/// Whether `ty` is in the pack subset (Decision 2).
pub fn pack_param_type_ok(ty: &ParamType) -> bool {
    matches!(
        ty,
        ParamType::Number { .. }
            | ParamType::Bool
            | ParamType::Enum { .. }
            | ParamType::Color
            | ParamType::Vec2 { .. }
            | ParamType::AssetRef { .. }
    )
}

/// `INVALID_OP {reason: paramType, kind, path}` when `spec`, declared by pack kind `kind`,
/// has a type outside the pack subset (Decision 2); `INVALID_OP {reason: paramScope, kind,
/// path}` when it is not scoped to `kind` at a path `<kind>.<param>`.
pub fn check_pack_spec(kind: &str, spec: &ParamSpec) -> Result<(), CoreError> {
    let path = spec.path.as_ref();
    let scoped = matches!(&spec.scope, Scope::Effect { kind: k } if k == kind)
        && path
            .strip_prefix(kind)
            .and_then(|p| p.strip_prefix('.'))
            .is_some_and(|p| !p.is_empty() && !p.contains('.'));
    if !scoped {
        return Err(
            CoreError::new("INVALID_OP", format!("{path} is not a parameter of {kind}"))
                .with_details(json!({ "reason": "paramScope", "kind": kind, "path": path }))
                .with_fix(format!(
                    "scope the parameter to effect {kind} at the path {kind}.<param>"
                )),
        );
    }
    if !pack_param_type_ok(&spec.ty) {
        return Err(CoreError::new(
            "INVALID_OP",
            format!("{path}: a pack parameter cannot have this type"),
        )
        .with_details(json!({ "reason": "paramType", "kind": kind, "path": path }))
        .with_fix("use a number, bool, enum, color, vec2 or assetRef parameter"));
    }
    Ok(())
}

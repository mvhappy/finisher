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

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::CoreError;
use crate::model::{KindNameParts, parse_kind_name};
use crate::ops::util::kind_params::param_name_ok;
use crate::params::effects::{is_kind, of, param_of};
use crate::params::{ParamSpec, ParamType, Scope};

/// Every effect's switch: a param name no pack declares.
const ENABLED: &str = "enabled";

/// A source of kind-scoped specs. `enabled` is never a pinned kind's: it is every effect's
/// own switch, the kernel's ([`super::find_in`] answers it), so a pinned source neither finds
/// nor lists one.
pub trait SpecSource {
    /// Whether this source has kind `kind`.
    fn has_kind(&self, kind: &str) -> bool;

    /// The spec of `param` (a bare name, `radius`) of kind `kind`, without listing the kind's.
    fn find_spec(&self, kind: &str, param: &str) -> Option<&ParamSpec>;

    /// The specs of kind `kind` (an effect's, a pack transition's or generator's), in
    /// declaration order; `None` for a kind this source does not have.
    fn kind_specs(&self, kind: &str) -> Option<Vec<&ParamSpec>>;
}

/// The built-in registry's effect kinds ([`super::specs`]).
#[derive(Debug, Clone, Copy, Default)]
pub struct BuiltinSpecs;

impl SpecSource for BuiltinSpecs {
    fn has_kind(&self, kind: &str) -> bool {
        is_kind(kind)
    }

    fn find_spec(&self, kind: &str, param: &str) -> Option<&ParamSpec> {
        of(kind).find(|s| param_of(s) == param)
    }

    fn kind_specs(&self, kind: &str) -> Option<Vec<&ParamSpec>> {
        is_kind(kind).then(|| of(kind).collect())
    }
}

/// The specs of pinned pack kinds, each a qualified kind and its owned specs.
#[derive(Debug, Clone, Default)]
pub struct PinnedSpecs<'a> {
    kinds: Vec<(&'a str, PinnedRole, &'a [ParamSpec])>,
}

/// What a pinned kind is used as (a pin's `kinds[].role`). Only an effect has the kernel's
/// `enabled` switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PinnedRole {
    Effect,
    Transition,
    Generator,
}

impl<'a> PinnedSpecs<'a> {
    /// The pinned kinds `kinds`, each `(qualified kind, its role, its specs)`. An entry whose
    /// kind is not qualified is never served (module docs).
    pub fn new(kinds: impl IntoIterator<Item = (&'a str, PinnedRole, &'a [ParamSpec])>) -> Self {
        PinnedSpecs {
            kinds: kinds.into_iter().collect(),
        }
    }

    /// The specs of qualified kind `kind`; an effect's but its (refused) `enabled`, which is
    /// the kernel's switch.
    fn of(&self, kind: &str) -> Option<impl Iterator<Item = &ParamSpec>> {
        if !matches!(parse_kind_name(kind), Ok(KindNameParts::Qualified { .. })) {
            return None;
        }
        let (_, role, specs) = self.kinds.iter().find(|(k, _, _)| *k == kind)?;
        let effect = *role == PinnedRole::Effect;
        Some(
            specs
                .iter()
                .filter(move |s| !(effect && param_of(s) == ENABLED)),
        )
    }
}

impl SpecSource for PinnedSpecs<'_> {
    fn has_kind(&self, kind: &str) -> bool {
        self.of(kind).is_some()
    }

    fn find_spec(&self, kind: &str, param: &str) -> Option<&ParamSpec> {
        self.of(kind)?.find(|s| param_of(s) == param)
    }

    fn kind_specs(&self, kind: &str) -> Option<Vec<&ParamSpec>> {
        Some(self.of(kind)?.collect())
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
    fn has_kind(&self, kind: &str) -> bool {
        BuiltinSpecs.has_kind(kind) || self.pinned.has_kind(kind)
    }

    fn find_spec(&self, kind: &str, param: &str) -> Option<&ParamSpec> {
        if BuiltinSpecs.has_kind(kind) {
            BuiltinSpecs.find_spec(kind, param)
        } else {
            self.pinned.find_spec(kind, param)
        }
    }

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

/// `INVALID_OP {kind, path}` for a spec pack kind `kind` may not declare: `reason:
/// paramScope` when it is not scoped to `kind` at a path `<kind>.<param>` whose `<param>` is a
/// kind-param name (1 to 64 bytes, no `.`, `#` or control character:
/// `ops::util::kind_params`); `reason: paramReserved` for an effect's `enabled`, every
/// effect's own switch (a transition or generator may declare one); `reason: paramType` for a
/// type outside the pack subset (Decision 2).
pub fn check_pack_spec(kind: &str, role: PinnedRole, spec: &ParamSpec) -> Result<(), CoreError> {
    let path = spec.path.as_ref();
    let param = path.strip_prefix(kind).and_then(|p| p.strip_prefix('.'));
    let scoped = matches!(&spec.scope, Scope::Effect { kind: k } if k == kind)
        && param.is_some_and(param_name_ok);
    if !scoped {
        return Err(
            CoreError::new("INVALID_OP", format!("{path} is not a parameter of {kind}"))
                .with_details(json!({ "reason": "paramScope", "kind": kind, "path": path }))
                .with_fix(format!(
                    "scope the parameter to effect {kind} at the path {kind}.<param>"
                )),
        );
    }
    if role == PinnedRole::Effect && param == Some(ENABLED) {
        return Err(CoreError::new(
            "INVALID_OP",
            format!("{path}: enabled is every effect's own switch"),
        )
        .with_details(json!({ "reason": "paramReserved", "kind": kind, "path": path }))
        .with_fix("drop the enabled parameter: every effect has its switch"));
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

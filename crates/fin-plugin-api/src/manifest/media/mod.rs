//! A content pack's shader and LUT contributions (pl §10.4, fc §3.3; plan 8H Task 2):
//! `effects`, `transitions` and `generators` entries written against stage ABI 1
//! ([`crate::stage_abi`]), and `luts` (`.cube` files).
//!
//! Each key is `Some` whenever present, even empty, as `hooks`: a host that does not consume the
//! kind refuses it by presence (`PLUGIN_CONTRIBUTION_UNSUPPORTED`), and each kind's `kind:` id
//! enters `HOST_FEATURES` with the task that draws it (8H Tasks 22–25). Until then the types are
//! exported on their own (`crate::schema`), not in the manifest schema.
//!
//! An entry declares a **bare** kind (`[a-z][A-Za-z0-9]{0,63}`); the project stores the
//! qualified `@publisher/name:kind` ([`qualified_kind`]).
//!
//! `codecBackends` (pl §10.1, plan 8H Task 27) is a top-level [`Contributes`] key of its own,
//! typed here ([`CodecBackendContribution`]).
//!
//! [`Contributes`]: crate::manifest::Contributes

mod codecs;
mod effects;
mod generators;
mod luts;
mod params;
mod transitions;

use fin_core::params::lookup::PinnedRole as CorePinnedRole;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use codecs::{
    CodecBackendCaps, CodecBackendContribution, CodecChroma, MAX_BIT_DEPTH, SeekCost,
};
pub use effects::{EffectBounds, EffectContribution};
pub use generators::GeneratorContribution;
pub use luts::LutContribution;
pub use params::{PackParam, PackParamBound, PackParamError, PackParamValue};
pub use transitions::TransitionContribution;

use crate::contribution::ContributionKind;
use crate::manifest::PluginId;

/// What a pinned pack kind is used as (a pin's `kinds[].role`); only an effect has the kernel's
/// `enabled` switch. A mirror of `fin-core`'s `PinnedRole` (the SDK makes no `fin_core` type
/// reachable): the same variants and wire form, kept equal by the exhaustive crate-private
/// conversions below (a new variant on either side does not compile) and `pinned_role_*`. They
/// are methods, not `From` impls: a trait impl is public and would name `fin_core` in the API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PinnedRole {
    Effect,
    Transition,
    Generator,
}

impl PinnedRole {
    /// `fin-core`'s role.
    pub(crate) fn to_core(self) -> CorePinnedRole {
        match self {
            PinnedRole::Effect => CorePinnedRole::Effect,
            PinnedRole::Transition => CorePinnedRole::Transition,
            PinnedRole::Generator => CorePinnedRole::Generator,
        }
    }

    /// The mirror of `fin-core`'s role; only the tests call it, but it is compiled everywhere so a
    /// new `fin-core` variant fails the build.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn from_core(r: CorePinnedRole) -> Self {
        match r {
            CorePinnedRole::Effect => PinnedRole::Effect,
            CorePinnedRole::Transition => PinnedRole::Transition,
            CorePinnedRole::Generator => PinnedRole::Generator,
        }
    }
}

/// The most entries a shader entry's `passes` may list (pl §10.4; checked by stage validation).
pub const MAX_STAGE_PASSES: usize = 8;

/// The entry point a shader entry without `passes` runs: one [`PassSize::Same`] pass.
pub const DEFAULT_ENTRY: &str = "main";

/// The size a pass writes, relative to the stage's input (an effect), the frame (a transition
/// or generator): `same`, or `{"level": k}`, `k` box levels below it. A pass is never finer
/// than any picture it reads (stage validation, `stagePasses`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum PassSize {
    #[default]
    Same,
    Level(u32),
}

impl PassSize {
    /// The level below the stage's input it writes (`Same` is 0).
    pub fn level(self) -> u32 {
        match self {
            PassSize::Same => 0,
            PassSize::Level(k) => k,
        }
    }
}

/// One pass of a shader entry: a fragment entry point of its WGSL module and the size it
/// writes. Passes run in declaration order; the last writes the stage's result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StagePassContribution {
    /// The `@fragment` function's name.
    pub entry: String,
    /// `same` when absent.
    #[serde(default, skip_serializing_if = "is_same")]
    pub size: PassSize,
}

fn is_same(s: &PassSize) -> bool {
    *s == PassSize::Same
}

/// A static texture in the package: a PNG (8 or 16 bit), read as raw values with no colour
/// conversion (pl §10.4), bound after the host's inputs and the passes, in declaration order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StaticTexture {
    /// A label for diagnostics; the WGSL binding is `texture_<i>`, by declaration order.
    pub name: String,
    /// The package path of the PNG.
    pub file: String,
}

/// An asset input (pl §10.4 point 3): names one of the entry's `assetRef` parameters, whose
/// asset is bound as `texture_2d<f32>` after the static textures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetInput {
    /// The `assetRef` parameter's name; the WGSL binding is `asset_<i>`, by declaration order.
    pub name: String,
}

/// The parts every shader entry has, whatever its kind.
pub trait ShaderEntry {
    fn kind(&self) -> &str;
    /// Its role among pinned pack kinds (`enabled` is reserved for effects only).
    fn role(&self) -> PinnedRole;
    fn wgsl(&self) -> &str;
    fn stage_abi(&self) -> u32;
    fn params(&self) -> &[PackParam];
    fn passes(&self) -> Option<&[StagePassContribution]>;
    fn textures(&self) -> &[StaticTexture];
    fn inputs(&self) -> &[AssetInput];

    /// The passes it runs: `passes`, or one `Same` pass at [`DEFAULT_ENTRY`].
    fn effective_passes(&self) -> Vec<StagePassContribution> {
        self.passes().map_or_else(
            || {
                vec![StagePassContribution {
                    entry: DEFAULT_ENTRY.to_string(),
                    size: PassSize::Same,
                }]
            },
            <[_]>::to_vec,
        )
    }
}

/// `@publisher/name:kind`: what a project stores for pack `id`'s bare `kind`.
pub fn qualified_kind(id: &PluginId, kind: &str) -> String {
    format!("{id}:{kind}")
}

/// The media keys of `contributes`, each `Some` whenever present.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MediaContributions {
    pub effects: Option<Vec<EffectContribution>>,
    pub transitions: Option<Vec<TransitionContribution>>,
    pub generators: Option<Vec<GeneratorContribution>>,
    pub luts: Option<Vec<LutContribution>>,
}

impl MediaContributions {
    /// The present kinds, in [`ContributionKind::ALL`]'s order.
    pub fn kinds(&self) -> Vec<ContributionKind> {
        [
            (self.luts.is_some(), ContributionKind::Luts),
            (self.effects.is_some(), ContributionKind::Effects),
            (self.transitions.is_some(), ContributionKind::Transitions),
            (self.generators.is_some(), ContributionKind::Generators),
        ]
        .into_iter()
        .filter_map(|(present, k)| present.then_some(k))
        .collect()
    }

    /// `(key, value)` of each present key, for serialising.
    pub fn entries(&self) -> Vec<(&'static str, Value)> {
        fn json<T: Serialize>(x: &T) -> Value {
            serde_json::to_value(x).expect("a contribution serialises")
        }
        [
            (ContributionKind::Luts, self.luts.as_ref().map(json)),
            (ContributionKind::Effects, self.effects.as_ref().map(json)),
            (
                ContributionKind::Transitions,
                self.transitions.as_ref().map(json),
            ),
            (
                ContributionKind::Generators,
                self.generators.as_ref().map(json),
            ),
        ]
        .into_iter()
        .filter_map(|(k, v)| Some((k.key(), v?)))
        .collect()
    }

    /// Reads `key` when it is a media key: `None` for another key, else the parse's outcome.
    pub fn take(&mut self, key: &str, value: Value) -> Option<Result<(), serde_json::Error>> {
        fn parse<T: for<'de> Deserialize<'de>>(
            slot: &mut Option<T>,
            value: Value,
        ) -> Result<(), serde_json::Error> {
            *slot = Some(serde_json::from_value(value)?);
            Ok(())
        }
        Some(match ContributionKind::from_key(key)? {
            ContributionKind::Effects => parse(&mut self.effects, value),
            ContributionKind::Transitions => parse(&mut self.transitions, value),
            ContributionKind::Generators => parse(&mut self.generators, value),
            ContributionKind::Luts => parse(&mut self.luts, value),
            _ => return None,
        })
    }

    /// Every shader entry with its key: `effects`, then `transitions`, then `generators`.
    pub fn shaders(&self) -> Vec<(ContributionKind, usize, &dyn ShaderEntry)> {
        let mut v: Vec<(ContributionKind, usize, &dyn ShaderEntry)> = Vec::new();
        for (i, e) in self.effects.iter().flatten().enumerate() {
            v.push((ContributionKind::Effects, i, e));
        }
        for (i, e) in self.transitions.iter().flatten().enumerate() {
            v.push((ContributionKind::Transitions, i, e));
        }
        for (i, e) in self.generators.iter().flatten().enumerate() {
            v.push((ContributionKind::Generators, i, e));
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_role_has_the_wire_form_of_fin_cores_pinned_role() {
        for r in [
            CorePinnedRole::Effect,
            CorePinnedRole::Transition,
            CorePinnedRole::Generator,
        ] {
            let mirror = PinnedRole::from_core(r);
            assert_eq!(
                serde_json::to_value(mirror).unwrap(),
                serde_json::to_value(r).unwrap()
            );
            let back: PinnedRole =
                serde_json::from_value(serde_json::to_value(r).unwrap()).unwrap();
            assert_eq!(back, mirror);
            assert_eq!(mirror.to_core(), r);
        }
    }
}

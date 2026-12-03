//! The built-in effects: the visual `colorAdjust`, `lut` and `blur` (plan 4C Decision 27) and
//! the audio `eq`, `compressor`, `gate` and `deEsser` (plan 6C Decision 13,
//! [`super::audio_effects`]). Each also has `enabled`. Params are sparse: an absent one is its
//! default. Plugins may declare more kinds later (sub-project 8); everything here is looked up
//! by kind name.
//!
//! Each kind has a domain ([`EffectDomain`]): the spec's `scope: audio` is not a [`Scope`]
//! (whose one `Effect {kind}` variant covers both), so the domain is per kind, and `effect.add`
//! matches it against the item's track (`TRACK_KIND_MISMATCH`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::CoreError;
use crate::params::check::{spec_only, unknown};
use crate::params::lookup::SpecSource;
use crate::params::{
    DefaultValue, ParamSpec, ParamType, Scope, audio_effects, borrowed, borrowed_opt, names,
};

const VISUAL: &[&str] = &["colorAdjust", "lut", "blur"];
const KINDS: &[&str] = &[
    "colorAdjust",
    "lut",
    "blur",
    "eq",
    "compressor",
    "gate",
    "deEsser",
];

/// The effect kinds the registry knows, in a fixed order: the visual ones, then the audio ones.
pub fn effect_kinds() -> &'static [&'static str] {
    KINDS
}

/// What an effect kind processes: pictures (on items of video tracks) or sound (on clips of
/// audio tracks).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum EffectDomain {
    Visual,
    Audio,
}

/// The domain of registry effect kind `kind`; `None` for a kind the registry does not know.
pub fn effect_domain(kind: &str) -> Option<EffectDomain> {
    if VISUAL.contains(&kind) {
        Some(EffectDomain::Visual)
    } else if audio_effects::KINDS.contains(&kind) {
        Some(EffectDomain::Audio)
    } else {
        None
    }
}

pub(super) const fn spec(
    path: &'static str,
    kind: &'static str,
    ty: ParamType,
    animatable: bool,
    default: DefaultValue,
    unit: Option<&'static str>,
    fix: &'static str,
) -> ParamSpec {
    ParamSpec {
        path: borrowed(path),
        scope: Scope::Effect {
            kind: borrowed(kind),
        },
        ty,
        animatable,
        default,
        unit: borrowed_opt(unit),
        fix: borrowed(fix),
    }
}

pub(super) const fn number(
    path: &'static str,
    kind: &'static str,
    min: f64,
    max: f64,
    default: f64,
    unit: Option<&'static str>,
    fix: &'static str,
) -> ParamSpec {
    spec(
        path,
        kind,
        ParamType::Number { min, max },
        true,
        DefaultValue::Number(default),
        unit,
        fix,
    )
}

pub(super) const fn enabled(path: &'static str, kind: &'static str) -> ParamSpec {
    spec(
        path,
        kind,
        ParamType::Bool,
        false,
        DefaultValue::Bool(true),
        None,
        "use true or false",
    )
}

/// The `enabled` switch of an effect of a kind this build has no spec for (a pack's, until 8H).
static PACK_ENABLED: ParamSpec = enabled("enabled", "");

pub(super) const SPECS: &[ParamSpec] = &[
    enabled("colorAdjust.enabled", "colorAdjust"),
    number(
        "colorAdjust.exposure",
        "colorAdjust",
        -4.0,
        4.0,
        0.0,
        Some("EV"),
        "use an exposure from {min} to {max} {unit}",
    ),
    number(
        "colorAdjust.contrast",
        "colorAdjust",
        -1.0,
        1.0,
        0.0,
        None,
        "use a contrast from {min} to {max}",
    ),
    number(
        "colorAdjust.saturation",
        "colorAdjust",
        0.0,
        2.0,
        1.0,
        None,
        "use a saturation from {min} to {max} (1 leaves it unchanged)",
    ),
    number(
        "colorAdjust.temperature",
        "colorAdjust",
        -1.0,
        1.0,
        0.0,
        None,
        "use a temperature from {min} (cool) to {max} (warm)",
    ),
    number(
        "colorAdjust.tint",
        "colorAdjust",
        -1.0,
        1.0,
        0.0,
        None,
        "use a tint from {min} (green) to {max} (magenta)",
    ),
    enabled("lut.enabled", "lut"),
    spec(
        "lut.asset",
        "lut",
        ParamType::AssetRef {
            kinds: names!["lut"],
        },
        false,
        DefaultValue::None,
        None,
        "use a lut asset (a .cube file)",
    ),
    number(
        "lut.intensity",
        "lut",
        0.0,
        1.0,
        1.0,
        None,
        "use an intensity from {min} to {max}",
    ),
    enabled("blur.enabled", "blur"),
    number(
        "blur.radius",
        "blur",
        0.0,
        200.0,
        0.0,
        Some("px"),
        "use a blur radius from {min} to {max} {unit}",
    ),
];

/// The specs of effect kind `kind` (`enabled` included), in registry order, visual or audio.
pub(crate) fn of(kind: &str) -> impl Iterator<Item = &'static ParamSpec> + '_ {
    super::specs()
        .iter()
        .filter(move |s| matches!(&s.scope, Scope::Effect { kind: k } if k == kind))
}

/// Whether `kind` is a registry effect.
pub(crate) fn is_kind(kind: &str) -> bool {
    KINDS.contains(&kind)
}

/// The spec of `param` (`radius` or `blur.radius`) of effect kind `kind`, from `src` (the
/// built-ins, or built-ins ∪ pinned). `show` turns a param name into the path the caller
/// addresses it by (for alternatives). A kind `src` lacks has only its `enabled` switch.
pub(super) fn find<'s>(
    src: &'s dyn SpecSource,
    kind: &str,
    param: &str,
    show: impl Fn(&str) -> String,
) -> Result<&'s ParamSpec, CoreError> {
    if !src.has_kind(kind) {
        // Every effect has its switch; an unpinned pack kind's other params have no spec
        // (`reason: notYet`, which a copy of a newer record maps to `NEWER_FORMAT`).
        if param == "enabled" {
            return Ok(&PACK_ENABLED);
        }
        return Err(spec_only(
            CoreError::new("PARAM_UNKNOWN", format!("no effect kind {kind}"))
                .with_details(json!({ "reason": "notYet", "path": param, "kind": kind,
                                      "alternatives": KINDS }))
                .with_fix(format!("use an effect kind: {}", KINDS.join(", "))),
        ));
    }
    let name = param
        .strip_prefix(kind)
        .and_then(|p| p.strip_prefix('.'))
        .unwrap_or(param);
    if let Some(s) = src.find_spec(kind, name) {
        return Ok(s);
    }
    if name == "enabled" {
        // A pinned effect's switch is the kernel's, never a spec its pack declares (the
        // lookup serves none); a transition or generator without its own has this one.
        return Ok(&PACK_ENABLED);
    }
    let specs = src.kind_specs(kind).unwrap_or_default();
    let candidates: Vec<String> = specs.iter().map(|s| show(param_of(s))).collect();
    Err(spec_only(unknown(
        format!("a {kind} effect has no parameter {name}"),
        &show(name),
        json!({ "kind": kind }),
        &candidates,
    )))
}

/// The param name of an effect spec: its path after `<kind>.`.
pub(super) fn param_of(spec: &ParamSpec) -> &str {
    spec.path
        .split_once('.')
        .map_or(spec.path.as_ref(), |(_, p)| p)
}

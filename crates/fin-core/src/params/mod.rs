//! The settings registry (plan 4C Task 11, spec §5.2): every parameter of every item kind,
//! built-in effect (visual and audio, plan 6C Decision 13), track, timeline and marker, as a
//! [`ParamSpec`] with its type, range, unit, default and fix text. `param.set`, `keyframe.*` and
//! `effect.*` validate through it, and `fin schema param` lists it.
//!
//! - [`find`] resolves a path in a scope (`PARAM_UNKNOWN` with the closest paths, or
//!   `SLOT_UNKNOWN` for a graphic's template); [`find_in`] does so with effect kinds' specs
//!   from a [`lookup::SpecSource`] (built-ins ∪ a project's pinned packs, plan 8H);
//! - [`check_shape`] is the value's shape (structural: `PARAM_TYPE`), [`check_range`] its range
//!   (policy: `INVALID_RANGE` with `{path, value, min, max, unit}`), [`validate`] both;
//! - [`get`]/[`set`] read and write an item's value by path (and [`get_track`],
//!   [`get_timeline`], [`get_marker`], [`get_style`] and their setters the other scopes'). `None` is "nothing
//!   stored": a sparse effect param or slot, or audio params an item does not have; setting
//!   `None` resets to the default, so every set has an exact inverse.
//!
//! Item paths: `transform.position|scale|rotation|anchor`, `crop.left|right|top|bottom`,
//! `opacity`, `blend`, `audio.gain|pan|fadeIn|fadeOut|fadeInOffset|fadeOutOffset`,
//! `mask.feather|choke|invert` (only on an item with a mask), `masks.<mk>.<param>` (an entry of
//! its mask list: `feather|choke|invert|enabled|mode`, and a shape's
//! `center|size|rotation|radius`), `speed` (clips), `slots.<id>`
//! (graphics, typed by the template's slot kind) and `effects.<fx>.<param>` (an effect's
//! `enabled`, or a param of its kind).
//!
//! Evaluation-pure (Global Constraints, Determinism): comparisons only, no float functions.

use std::borrow::Cow;
use std::sync::LazyLock;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::model::{Item, LottieInfo};

mod access;
mod audio_effects;
mod check;
mod effects;
mod item;
pub mod lookup;
mod masks;
mod scopes;
mod style;

pub use access::{get, set};
pub(crate) use check::fill as fill_fix;
pub use check::{SPEC_ONLY, check_range, check_shape, validate};
pub(crate) use check::{not_spec_only, spec_only};
pub(crate) use effects::of as effect_specs;
pub use effects::{EffectDomain, effect_domain, effect_kinds};
pub use item::slot_spec;
pub(crate) use item::{MASK_CHOKE, generator_not_yet};
use lookup::SpecSource;
pub(crate) use masks::mask_spec;
pub use scopes::{get_marker, get_timeline, get_track, set_marker, set_timeline, set_track};
pub use style::{get_style, set_style};

/// A list of names (an enum's values, item or asset kinds): borrowed in the built-in
/// tables, owned in a pinned pack's spec (plan 8H Decision 1).
pub type Names = Cow<'static, [Cow<'static, str>]>;

/// A borrowed [`Names`] of string literals, for the built-in tables (`const`).
macro_rules! names {
    ($($s:expr),* $(,)?) => {
        ::std::borrow::Cow::Borrowed(&[$(::std::borrow::Cow::Borrowed($s)),*])
    };
}
pub(crate) use names;

/// `s`, borrowed (`const`).
pub const fn borrowed(s: &'static str) -> Cow<'static, str> {
    Cow::Borrowed(s)
}

/// `s`, borrowed when there is one (`const`).
pub const fn borrowed_opt(s: Option<&'static str>) -> Option<Cow<'static, str>> {
    match s {
        Some(s) => Some(Cow::Borrowed(s)),
        None => None,
    }
}

/// Every name of `names`, borrowed (`const`; for a table read from another, held in a
/// `static`).
pub const fn borrowed_all<const N: usize>(names: [&'static str; N]) -> [Cow<'static, str>; N] {
    let mut out = [const { Cow::Borrowed("") }; N];
    let mut i = 0;
    while i < N {
        // Replacing a borrowed name drops nothing; `forget` keeps the destructor out of `const`.
        std::mem::forget(std::mem::replace(&mut out[i], Cow::Borrowed(names[i])));
        i += 1;
    }
    out
}

// Owned or borrowed (plan 8H Decision 1): the built-in tables borrow `'static` text through
// `const` constructors; a pinned pack's spec owns its text, read back with `Deserialize`. Both
// serialise the same way (`tests/data/builtin-specs.json`). A plain comment, so the generated
// TypeScript is unchanged.
/// One parameter: its path in its scope, type, whether keyframes may animate it, default, unit
/// and fix text (`{min}`, `{max}`, `{unit}` and `{path}` are filled in errors).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ParamSpec {
    pub path: Cow<'static, str>,
    pub scope: Scope,
    #[serde(rename = "type")]
    pub ty: ParamType,
    pub animatable: bool,
    pub default: DefaultValue,
    pub unit: Option<Cow<'static, str>>,
    pub fix: Cow<'static, str>,
}

/// Where a parameter lives. An effect's paths are `<kind>.<param>`; on an item they are
/// addressed as `effects.<fx>.<param>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Scope {
    Item { kinds: Names },
    Effect { kind: Cow<'static, str> },
    Track,
    Timeline,
    Marker,
    Style,
}

/// A parameter's value type. Times and rationals are canonical rational text (`"1/2"`),
/// colours `#rrggbb` or `#rrggbbaa` (lowercase), enums their names; a size is whole pixels as
/// a `vec2`; an asset reference is `{"asset": id}` of one of `kinds`. Ranges are inclusive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ParamType {
    Number {
        min: f64,
        max: f64,
    },
    Bool,
    Enum {
        values: Names,
    },
    Color,
    Vec2 {
        min: [f64; 2],
        max: [f64; 2],
    },
    Time {
        min: Option<Cow<'static, str>>,
    },
    Rational {
        min: Cow<'static, str>,
        max: Cow<'static, str>,
    },
    Size {
        min: u32,
        max: u32,
    },
    Text {
        max_len: u32,
    },
    AssetRef {
        kinds: Names,
    },
}

impl ParamType {
    /// A time of at least `min` (`const`).
    pub const fn time(min: Option<&'static str>) -> Self {
        ParamType::Time {
            min: match min {
                Some(m) => Some(Cow::Borrowed(m)),
                None => None,
            },
        }
    }

    /// A rational from `min` to `max` (`const`).
    pub const fn rational(min: &'static str, max: &'static str) -> Self {
        ParamType::Rational {
            min: Cow::Borrowed(min),
            max: Cow::Borrowed(max),
        }
    }
}

/// A spec's default, as its value would be written (`null`: none, the value is per entity or
/// the parameter is optional).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum DefaultValue {
    None,
    Bool(bool),
    Number(f64),
    Vec2([f64; 2]),
    Text(Cow<'static, str>),
}

impl DefaultValue {
    /// A text default (`const`).
    pub const fn text(s: &'static str) -> Self {
        DefaultValue::Text(Cow::Borrowed(s))
    }
}

/// What a path is looked up on: an item (with its graphic template, for slots), an effect kind,
/// or another scope.
#[derive(Debug, Clone, Copy)]
pub enum ScopeOf<'a> {
    Item {
        item: &'a Item,
        template: Option<&'a LottieInfo>,
    },
    Effect {
        kind: &'a str,
    },
    Track,
    Timeline,
    Marker,
    Style,
}

static ALL: LazyLock<Vec<ParamSpec>> = LazyLock::new(|| {
    [
        item::SPECS,
        item::SLOTS,
        masks::MASKS,
        effects::SPECS,
        audio_effects::EQ,
        audio_effects::DYNAMICS,
        scopes::TRACK,
        scopes::TIMELINE,
        scopes::MARKER,
        style::STYLE,
    ]
    .concat()
});

/// Every spec, in a fixed order: item paths, slot kinds, mask list entries, visual effects, audio effects, tracks,
/// timelines, markers, styles.
pub fn specs() -> &'static [ParamSpec] {
    &ALL
}

/// The effect and param an item path `effects.<fx>.<param>` names.
pub fn effect_path(path: &str) -> Option<(&str, &str)> {
    path.strip_prefix("effects.")?.split_once('.')
}

/// The spec `path` names in `scope`: `PARAM_UNKNOWN` (with `details.alternatives`, the closest
/// paths) when there is none, `SLOT_UNKNOWN` for a slot the template lacks.
pub fn find(scope: &ScopeOf<'_>, path: &str) -> Result<&'static ParamSpec, CoreError> {
    find_in(&lookup::BuiltinSpecs, scope, path)
}

/// [`find`], with effect kinds' specs from `src` (the built-ins, or built-ins ∪ pinned:
/// [`lookup::Lookup`]).
pub fn find_in<'s>(
    src: &'s dyn SpecSource,
    scope: &ScopeOf<'_>,
    path: &str,
) -> Result<&'s ParamSpec, CoreError> {
    match scope {
        ScopeOf::Item { item, template } => item::find(src, item, *template, path),
        ScopeOf::Effect { kind } => effects::find(src, kind, path, |p| p.to_string()),
        ScopeOf::Track => scopes::find(scopes::TRACK, "track", path),
        ScopeOf::Timeline => scopes::find(scopes::TIMELINE, "timeline", path),
        ScopeOf::Marker => scopes::find(scopes::MARKER, "marker", path),
        ScopeOf::Style => scopes::find(style::STYLE, "style", path),
    }
}

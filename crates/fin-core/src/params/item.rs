//! Item parameters, and the specs of a graphic's slots by the kind its template declares.

use serde_json::json;

use crate::error::CoreError;
use crate::model::{Item, ItemBody, LottieInfo};
use crate::params::check::{spec_only, unknown};
use crate::params::lookup::SpecSource;
use crate::params::{
    DefaultValue, Names, ParamSpec, ParamType, Scope, borrowed, borrowed_opt, effect_path, effects,
    names,
};

pub(super) const ALL: Names = names![
    "clip",
    "caption",
    "graphic",
    "image",
    "adjustment",
    "nested",
    "generator",
];
const SOURCED: Names = names!["clip", "nested"];
/// The kinds with a picture of their own to fit into the frame (plan 6D Decision 21).
const PICTURED: Names = names!["clip", "graphic", "image", "nested"];
const GRAPHIC: Names = names!["graphic"];

const fn spec(
    path: &'static str,
    kinds: Names,
    ty: ParamType,
    animatable: bool,
    default: DefaultValue,
    unit: Option<&'static str>,
    fix: &'static str,
) -> ParamSpec {
    ParamSpec {
        path: borrowed(path),
        scope: Scope::Item { kinds },
        ty,
        animatable,
        default,
        unit: borrowed_opt(unit),
        fix: borrowed(fix),
    }
}

const POSITION: f64 = 100_000.0;
/// `mask.choke`'s domain, `−MASK_CHOKE…MASK_CHOKE` timeline px: positive shrinks the mask's
/// edge, negative grows it (owner, 2026-11-15); eval clamps a keyframed value into it.
pub(crate) const MASK_CHOKE: f64 = 1000.0;
const CROP: ParamType = ParamType::Number { min: 0.0, max: 1.0 };
const CROP_FIX: &str = "use a crop from {min} to {max} (a fraction of the item's size)";
const FADE: ParamType = ParamType::time(Some("0"));

pub(super) const SPECS: &[ParamSpec] = &[
    spec(
        "transform.position",
        ALL,
        ParamType::Vec2 {
            min: [-POSITION, -POSITION],
            max: [POSITION, POSITION],
        },
        true,
        DefaultValue::Vec2([0.0, 0.0]),
        Some("px"),
        "use a position from {min} to {max} {unit} (x,y from the frame centre)",
    ),
    spec(
        "transform.scale",
        ALL,
        ParamType::Vec2 {
            min: [-100.0, -100.0],
            max: [100.0, 100.0],
        },
        true,
        DefaultValue::Vec2([1.0, 1.0]),
        None,
        "use a scale from {min} to {max} (x,y; 1 is the original size)",
    ),
    spec(
        "transform.rotation",
        ALL,
        ParamType::Number {
            min: -3600.0,
            max: 3600.0,
        },
        true,
        DefaultValue::Number(0.0),
        Some("deg"),
        "use a rotation from {min} to {max} {unit}",
    ),
    spec(
        "transform.anchor",
        ALL,
        ParamType::Vec2 {
            min: [-10.0, -10.0],
            max: [10.0, 10.0],
        },
        true,
        DefaultValue::Vec2([0.5, 0.5]),
        None,
        "use an anchor from {min} to {max} (x,y; 0.5,0.5 is the item's centre)",
    ),
    spec(
        "crop.left",
        ALL,
        CROP,
        true,
        DefaultValue::Number(0.0),
        None,
        CROP_FIX,
    ),
    spec(
        "crop.right",
        ALL,
        CROP,
        true,
        DefaultValue::Number(0.0),
        None,
        CROP_FIX,
    ),
    spec(
        "crop.top",
        ALL,
        CROP,
        true,
        DefaultValue::Number(0.0),
        None,
        CROP_FIX,
    ),
    spec(
        "crop.bottom",
        ALL,
        CROP,
        true,
        DefaultValue::Number(0.0),
        None,
        CROP_FIX,
    ),
    spec(
        "opacity",
        ALL,
        ParamType::Number { min: 0.0, max: 1.0 },
        true,
        DefaultValue::Number(1.0),
        None,
        "use an opacity from {min} to {max}",
    ),
    spec(
        "blend",
        ALL,
        ParamType::Enum {
            values: names![
                "normal", "multiply", "screen", "overlay", "add", "darken", "lighten",
            ],
        },
        false,
        DefaultValue::text("normal"),
        None,
        "use a blend mode: normal, multiply, screen, overlay, add, darken or lighten",
    ),
    spec(
        "fit",
        PICTURED,
        ParamType::Enum {
            values: names!["contain", "cover", "none"],
        },
        false,
        DefaultValue::text("contain"),
        None,
        "use contain (fit whole), cover (fill the frame) or none (one source pixel per frame pixel)",
    ),
    spec(
        "frameBlend",
        names!["clip"],
        ParamType::Enum {
            values: names!["none", "blend"],
        },
        false,
        DefaultValue::text("none"),
        None,
        "use none (the nearest source frame) or blend (mix the two frames around the source time)",
    ),
    spec(
        "audio.gain",
        SOURCED,
        ParamType::Number {
            min: -96.0,
            max: 24.0,
        },
        true,
        DefaultValue::Number(0.0),
        Some("dB"),
        "use a gain from {min} to {max} {unit}",
    ),
    spec(
        "audio.pan",
        SOURCED,
        ParamType::Number {
            min: -1.0,
            max: 1.0,
        },
        true,
        DefaultValue::Number(0.0),
        None,
        "use a pan from {min} (left) to {max} (right)",
    ),
    spec(
        "audio.fadeIn",
        SOURCED,
        FADE,
        false,
        DefaultValue::text("0"),
        Some("s"),
        "use a fade-in of at least {min} {unit}",
    ),
    spec(
        "audio.fadeOut",
        SOURCED,
        FADE,
        false,
        DefaultValue::text("0"),
        Some("s"),
        "use a fade-out of at least {min} {unit}",
    ),
    spec(
        "audio.fadeInOffset",
        SOURCED,
        FADE,
        false,
        DefaultValue::text("0"),
        Some("s"),
        "use a fade-in offset of at least {min} {unit}",
    ),
    spec(
        "audio.fadeOutOffset",
        SOURCED,
        FADE,
        false,
        DefaultValue::text("0"),
        Some("s"),
        "use a fade-out offset of at least {min} {unit}",
    ),
    spec(
        "mask.feather",
        ALL,
        ParamType::Number {
            min: 0.0,
            max: 1000.0,
        },
        true,
        DefaultValue::Number(0.0),
        Some("px"),
        "use a feather from {min} to {max} {unit}",
    ),
    spec(
        "mask.choke",
        ALL,
        ParamType::Number {
            min: -MASK_CHOKE,
            max: MASK_CHOKE,
        },
        true,
        DefaultValue::Number(0.0),
        Some("px"),
        "use a choke from {min} to {max} {unit}",
    ),
    spec(
        "mask.invert",
        ALL,
        ParamType::Bool,
        false,
        DefaultValue::Bool(false),
        None,
        "use true or false",
    ),
    spec(
        "speed",
        names!["clip"],
        ParamType::rational("1/100", "100"),
        false,
        DefaultValue::text("1"),
        None,
        "use a speed from {min} to {max} (n or n/d; the source must cover duration × speed)",
    ),
];

/// A graphic's slots, one spec per slot kind a template declares (`text`, `color`, `image`,
/// `number`), in that order; each is listed at the path `slots.<id>`.
pub(super) const SLOTS: &[ParamSpec] = &[
    spec(
        "slots.<id>",
        GRAPHIC,
        ParamType::Text { max_len: 1000 },
        false,
        DefaultValue::None,
        None,
        "use text of at most {max} characters",
    ),
    spec(
        "slots.<id>",
        GRAPHIC,
        ParamType::Color,
        true,
        DefaultValue::None,
        None,
        "use a colour #rrggbb or #rrggbbaa (lowercase hex)",
    ),
    spec(
        "slots.<id>",
        GRAPHIC,
        ParamType::AssetRef {
            kinds: names!["image", "svg"],
        },
        false,
        DefaultValue::None,
        None,
        "use an image or svg asset",
    ),
    spec(
        "slots.<id>",
        GRAPHIC,
        ParamType::Number {
            min: -1_000_000.0,
            max: 1_000_000.0,
        },
        true,
        DefaultValue::None,
        None,
        "use a number from {min} to {max}",
    ),
];

/// The spec of slot `slot` of `template` (asset `asset`): `SLOT_UNKNOWN` when the template has
/// no such slot, or declares a kind with no parameter type.
pub fn slot_spec(
    template: &LottieInfo,
    asset: &str,
    slot: &str,
) -> Result<&'static ParamSpec, CoreError> {
    let ids: Vec<&str> = template.slots.iter().map(|s| s.id.as_str()).collect();
    let Some(s) = template.slots.iter().find(|s| s.id == slot) else {
        return Err(CoreError::new(
            "SLOT_UNKNOWN",
            format!("template {asset} has no slot {slot}"),
        )
        .with_details(json!({ "asset": asset, "slot": slot, "slots": ids }))
        .with_fix(if ids.is_empty() {
            "this template has no slots".to_string()
        } else {
            format!("use one of the template's slots: {}", ids.join(", "))
        }));
    };
    let i = match s.kind.as_str() {
        "text" => 0,
        "color" => 1,
        "image" => 2,
        "number" => 3,
        other => {
            return Err(CoreError::new(
                "SLOT_UNKNOWN",
                format!("slot {slot} of template {asset} has kind {other}, which cannot be set"),
            )
            .with_details(json!({ "asset": asset, "slot": slot, "kind": other, "slots": ids }))
            .with_fix("set a text, color, image or number slot"));
        }
    };
    Ok(&SLOTS[i])
}

/// `INVALID_OP {reason: notYet}`: `path` (`params.<name>`) of generator `item` has no spec
/// until 8H pins its pack, so a client may not edit it.
pub(crate) fn generator_not_yet(item: &Item, path: &str) -> CoreError {
    let generator = match &item.body {
        ItemBody::Generator { generator, .. } => generator.as_str(),
        _ => "",
    };
    CoreError::new(
        "INVALID_OP",
        format!("generator parameters cannot be edited yet ({generator})"),
    )
    .with_details(json!({ "reason": "notYet", "item": item.id, "path": path,
                          "generator": generator }))
    .with_fix("generator parameters become editable with plugin packs")
}

/// The spec `path` names on `item` (see the module docs of [`crate::params`]).
pub(super) fn find<'s>(
    src: &'s dyn SpecSource,
    item: &Item,
    template: Option<&LottieInfo>,
    path: &str,
) -> Result<&'s ParamSpec, CoreError> {
    let kind = item.kind_name();
    if let Some((fx, param)) = effect_path(path) {
        let Some(e) = item.common.effects.iter().find(|e| e.id == fx) else {
            let ids: Vec<&str> = item.common.effects.iter().map(|e| e.id.as_str()).collect();
            let candidates: Vec<String> =
                ids.iter().map(|f| format!("effects.{f}.{param}")).collect();
            return Err(unknown(
                format!("item {} has no effect {fx}", item.id),
                path,
                json!({ "item": item.id, "effects": ids }),
                &candidates,
            ));
        };
        return effects::find(src, &e.kind, param, |p| format!("effects.{fx}.{p}"));
    }
    if let Some(slot) = path.strip_prefix("slots.")
        && let ItemBody::Graphic { asset, .. } = &item.body
    {
        let empty = LottieInfo {
            width: 0,
            height: 0,
            rate: crate::time::Rational::from_int(1),
            duration: crate::time::Rational::zero(),
            slots: Vec::new(),
            fonts: Vec::new(),
        };
        return slot_spec(template.unwrap_or(&empty), asset, slot);
    }
    // A generator's params have no spec until 8H pins its pack (arch D47, #314): a lookup of
    // one is refused here (`reason: notYet`), path by path, so a describer of the item's other
    // paths is not (no CLI or host command lists an item's paths; `fin schema param` lists the
    // registry). The writing ops store them without a spec (`ops::util::kind_params`).
    if path.starts_with("params.") && matches!(item.body, ItemBody::Generator { .. }) {
        return Err(generator_not_yet(item, path));
    }
    if path.starts_with("masks.") {
        return super::masks::find(item, path);
    }
    if path.starts_with("mask.") && item.common.mask.is_none() {
        return Err(
            CoreError::new("PARAM_UNKNOWN", format!("item {} has no mask", item.id))
                .with_details(json!({ "path": path, "item": item.id, "alternatives": [] }))
                .with_fix("give it a mask first (mask.set)"),
        );
    }
    let applies = |s: &&ParamSpec| matches!(&s.scope, Scope::Item { kinds } if kinds.iter().any(|k| k == kind));
    if let Some(s) = SPECS.iter().filter(applies).find(|s| s.path == path) {
        return Ok(s);
    }
    let mut candidates: Vec<String> = SPECS
        .iter()
        .filter(applies)
        .filter(|s| item.common.mask.is_some() || !s.path.starts_with("mask."))
        .map(|s| s.path.to_string())
        .collect();
    if let ItemBody::Graphic { .. } = item.body
        && let Some(t) = template
    {
        candidates.extend(t.slots.iter().map(|s| format!("slots.{}", s.id)));
    }
    for e in &item.common.effects {
        let specs = src.kind_specs(&e.kind).unwrap_or_default();
        candidates.extend(
            specs
                .iter()
                .map(|s| format!("effects.{}.{}", e.id, effects::param_of(s))),
        );
    }
    for m in &item.common.masks {
        let params = crate::model::MASK_ENTRY_PARAMS
            .iter()
            .chain(m.source.params());
        candidates.extend(params.map(|p| format!("masks.{}.{p}", m.id)));
    }
    Err(spec_only(unknown(
        format!("a {kind} item has no parameter {path}"),
        path,
        json!({ "item": item.id, "kind": kind }),
        &candidates,
    )))
}

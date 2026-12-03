//! Caption style parameters (plan 4C Task 18): the `style` scope of the registry, and reading
//! and writing a [`CaptionStyle`] by path (`style.add`'s `set`, `style.set`, a caption's
//! `overrides`). None is animatable.
//!
//! `None` means nothing is stored: no stroke, background, highlight or maximum duration (or,
//! inside an absent stroke or box, its field). Setting `None` resets a field to the default
//! style's ([`CaptionStyle::default`], the frozen v1 default: the registry's defaults are part
//! of the frozen set); a stroke or box equal to its default is dropped, so it
//! exists exactly while it differs from it and every set has an exact inverse.

use serde_json::json;

use crate::captions::frozen_v1;
use crate::error::CoreError;
use std::borrow::Cow;

use crate::layout::Align;
use crate::model::{Anchor, CaptionAnimation, CaptionStyle, ParamValue};
use crate::params::access::{boolean, number, rational, text, time, wrong};
use crate::params::{
    DefaultValue, Names, ParamSpec, ParamType, Scope, borrowed, borrowed_all, borrowed_opt, names,
};
use crate::time::Rational;

const fn spec(
    path: &'static str,
    ty: ParamType,
    default: DefaultValue,
    unit: Option<&'static str>,
    fix: &'static str,
) -> ParamSpec {
    ParamSpec {
        path: borrowed(path),
        scope: Scope::Style,
        ty,
        animatable: false,
        default,
        unit: borrowed_opt(unit),
        fix: borrowed(fix),
    }
}

const fn num(min: f64, max: f64) -> ParamType {
    ParamType::Number { min, max }
}

const COLOUR: &str = "use a colour #rrggbb or #rrggbbaa (lowercase hex)";
const RANGE: &str = "use a value from {min} to {max} {unit}";

/// The names of the frozen v1 safe zones (`captions::frozen_v1::zones`, in that order, read
/// from that table; arch D48). Fixed: a zone the catalogue adds later reaches a style by
/// copying its values (plan `2026-11-23-arch-vocabularies.md` Task 4), not as a new name here.
static SAFE_ZONES: [Cow<'static, str>; frozen_v1::ZONE_NAMES.len()] =
    borrowed_all(frozen_v1::ZONE_NAMES);

pub(super) const STYLE: &[ParamSpec] = &[
    spec(
        "name",
        ParamType::Text { max_len: 64 },
        DefaultValue::None,
        None,
        "use a name of 1 to {max} characters",
    ),
    spec(
        "text.family",
        ParamType::Text { max_len: 128 },
        DefaultValue::text(frozen_v1::DEFAULTS.family),
        None,
        "use a font family name (fin fonts ls --catalog)",
    ),
    spec(
        "text.weight",
        num(100.0, 900.0),
        DefaultValue::Number(frozen_v1::DEFAULTS.weight as f64),
        None,
        "use a whole weight from {min} to {max}",
    ),
    spec(
        "text.italic",
        ParamType::Bool,
        DefaultValue::Bool(frozen_v1::DEFAULTS.italic),
        None,
        "use true or false",
    ),
    spec(
        "text.size",
        num(1.0, 1000.0),
        DefaultValue::Number(frozen_v1::DEFAULTS.size),
        Some("px"),
        RANGE,
    ),
    spec(
        "text.lineHeight",
        num(0.5, 4.0),
        DefaultValue::Number(frozen_v1::DEFAULTS.line_height),
        None,
        "use a line height from {min} to {max} times the size",
    ),
    spec(
        "text.letterSpacing",
        num(-0.5, 2.0),
        DefaultValue::Number(frozen_v1::DEFAULTS.letter_spacing),
        Some("em"),
        RANGE,
    ),
    spec(
        "text.align",
        ParamType::Enum {
            values: names!["left", "center", "right"],
        },
        DefaultValue::text(align_name(frozen_v1::DEFAULTS.align)),
        None,
        "use left, center or right",
    ),
    spec(
        "color",
        ParamType::Color,
        DefaultValue::text(frozen_v1::DEFAULTS.color),
        None,
        COLOUR,
    ),
    spec(
        "stroke.color",
        ParamType::Color,
        DefaultValue::None,
        None,
        COLOUR,
    ),
    spec(
        "stroke.width",
        num(0.0, 100.0),
        DefaultValue::None,
        Some("px"),
        RANGE,
    ),
    spec(
        "background.color",
        ParamType::Color,
        DefaultValue::None,
        None,
        COLOUR,
    ),
    spec(
        "background.padding",
        num(0.0, 500.0),
        DefaultValue::None,
        Some("px"),
        RANGE,
    ),
    spec(
        "background.radius",
        num(0.0, 500.0),
        DefaultValue::None,
        Some("px"),
        RANGE,
    ),
    spec(
        "highlight",
        ParamType::Color,
        DefaultValue::None,
        None,
        COLOUR,
    ),
    spec(
        "position.anchor",
        ParamType::Enum {
            values: names!["top", "middle", "bottom"],
        },
        DefaultValue::text(anchor_name(frozen_v1::DEFAULTS.anchor)),
        None,
        "use top, middle or bottom",
    ),
    spec(
        "position.offset",
        num(0.0, 1.0),
        DefaultValue::Number(frozen_v1::DEFAULTS.offset),
        None,
        "use a fraction of the safe zone's height from {min} to {max}",
    ),
    spec(
        "safeZone",
        ParamType::Enum {
            values: Cow::Borrowed(&SAFE_ZONES),
        },
        DefaultValue::text(frozen_v1::DEFAULTS.safe_zone),
        None,
        "use tiktok, reels, shorts, generic-9x16 or generic-16x9",
    ),
    spec(
        "maxChars",
        num(1.0, 200.0),
        DefaultValue::Number(frozen_v1::DEFAULTS.max_chars as f64),
        None,
        "use a whole number of characters per line from {min} to {max}",
    ),
    spec(
        "maxLines",
        num(1.0, 10.0),
        DefaultValue::Number(frozen_v1::DEFAULTS.max_lines as f64),
        None,
        "use a whole number of lines from {min} to {max}",
    ),
    spec(
        "gap",
        ParamType::time(Some("0")),
        DefaultValue::text(frozen_v1::DEFAULTS.gap),
        Some("s"),
        "use a pause of at least {min} {unit} (0: never split on pauses)",
    ),
    spec(
        "maxDuration",
        ParamType::time(Some("1/1000")),
        DefaultValue::None,
        Some("s"),
        "use a duration of at least {min} {unit}",
    ),
    spec(
        "animation",
        ParamType::Enum { values: ANIMATIONS },
        DefaultValue::text(animation_name(frozen_v1::DEFAULTS.animation)),
        None,
        "use none, pop, karaoke, fade or slideUp",
    ),
];

/// The caption animation presets (schema 7, plan 6D Decision 19), by wire name.
// An enum an op accepts: the model's contract, not a frozen table (`frozen_v1`, the boundary).
const ANIMATIONS: Names = names!["none", "pop", "karaoke", "fade", "slideUp"];

const fn animation_name(a: CaptionAnimation) -> &'static str {
    match a {
        CaptionAnimation::None => "none",
        CaptionAnimation::Pop => "pop",
        CaptionAnimation::Karaoke => "karaoke",
        CaptionAnimation::Fade => "fade",
        CaptionAnimation::SlideUp => "slideUp",
    }
}

fn unknown(path: &str) -> CoreError {
    crate::params::spec_only(
        CoreError::new("PARAM_UNKNOWN", format!("a style has no parameter {path}"))
            .with_details(json!({ "path": path, "scope": "style", "alternatives": [] }))
            .with_fix("fin schema param --scope style lists every path"),
    )
}

const fn align_name(a: Align) -> &'static str {
    match a {
        Align::Left => "left",
        Align::Center => "center",
        Align::Right => "right",
    }
}

const fn anchor_name(a: Anchor) -> &'static str {
    match a {
        Anchor::Top => "top",
        Anchor::Middle => "middle",
        Anchor::Bottom => "bottom",
    }
}

fn text_value(s: &str) -> ParamValue {
    ParamValue::Text(s.to_string())
}

/// A whole number of `path` in `[0, max]` (`PARAM_TYPE` otherwise). The ceilings callers pass
/// are structural bounds: the model's contract, not a frozen table (`frozen_v1`, the boundary).
fn whole(path: &str, v: Option<&ParamValue>, default: f64, max: f64) -> Result<f64, CoreError> {
    let x = number(path, v, default)?;
    if x < 0.0 || x > max || x != x.floor() {
        return Err(wrong(path, "whole number", &ParamValue::Number(x)));
    }
    Ok(x)
}

/// The value stored at `path` of `style` (see the module docs).
pub fn get_style(style: &CaptionStyle, path: &str) -> Result<Option<ParamValue>, CoreError> {
    let t = &style.text;
    let n = |x: f64| Some(ParamValue::Number(x));
    Ok(match path {
        "name" => Some(text_value(&style.name)),
        "text.family" => Some(text_value(&t.family)),
        "text.weight" => n(f64::from(t.weight)),
        "text.italic" => Some(ParamValue::Bool(t.italic)),
        "text.size" => n(t.size),
        "text.lineHeight" => n(t.line_height),
        "text.letterSpacing" => n(t.letter_spacing),
        "text.align" => Some(text_value(align_name(t.align))),
        "color" => Some(text_value(&style.color)),
        "stroke.color" => style.stroke.as_ref().map(|s| text_value(&s.color)),
        "stroke.width" => style.stroke.as_ref().and_then(|s| n(s.width)),
        "background.color" => style.background.as_ref().map(|b| text_value(&b.color)),
        "background.padding" => style.background.as_ref().and_then(|b| n(b.padding)),
        "background.radius" => style.background.as_ref().and_then(|b| n(b.radius)),
        "highlight" => style.highlight.as_deref().map(text_value),
        "position.anchor" => Some(text_value(anchor_name(style.position.anchor))),
        "position.offset" => n(style.position.offset),
        "safeZone" => Some(text_value(&style.safe_zone)),
        "maxChars" => n(f64::from(style.max_chars)),
        "maxLines" => n(f64::from(style.max_lines)),
        "gap" => Some(time(style.gap)),
        "maxDuration" => style.max_duration.map(time),
        "animation" => Some(text_value(animation_name(
            style.animation.unwrap_or_else(frozen_v1::animation_default),
        ))),
        _ => return Err(unknown(path)),
    })
}

/// Sets `path` of `style` to `value` (`None` resets), returning what was stored before.
/// Shapes are checked here only as far as the model needs (`PARAM_TYPE`); ranges are the
/// registry's ([`crate::params::validate`]).
pub fn set_style(
    style: &mut CaptionStyle,
    path: &str,
    value: Option<ParamValue>,
) -> Result<Option<ParamValue>, CoreError> {
    let old = get_style(style, path)?;
    let base = frozen_v1::default_style();
    let v = value.as_ref();
    let t = &mut style.text;
    let required =
        |path: &str| -> Result<String, CoreError> { Ok(text(path, v)?.unwrap_or_default()) };
    match path {
        "name" => style.name = required(path)?,
        "text.family" => t.family = text(path, v)?.unwrap_or(base.text.family),
        "text.weight" => {
            // Whole and at most 1000: the conversion is exact.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let w = whole(path, v, f64::from(base.text.weight), 1000.0)? as u16;
            t.weight = w;
        }
        "text.italic" => t.italic = boolean(path, v, base.text.italic)?,
        "text.size" => t.size = number(path, v, base.text.size)?,
        "text.lineHeight" => t.line_height = number(path, v, base.text.line_height)?,
        "text.letterSpacing" => t.letter_spacing = number(path, v, base.text.letter_spacing)?,
        "text.align" => {
            t.align = match text(path, v)?.as_deref() {
                None => base.text.align,
                Some("left") => Align::Left,
                Some("center") => Align::Center,
                Some("right") => Align::Right,
                Some(other) => return Err(wrong(path, "alignment", &text_value(other))),
            }
        }
        "color" => style.color = text(path, v)?.unwrap_or(base.color),
        "stroke.color" | "stroke.width" => {
            let d = frozen_v1::stroke_default();
            let mut s = style.stroke.take().unwrap_or_else(|| d.clone());
            match path {
                "stroke.color" => s.color = text(path, v)?.unwrap_or_else(|| d.color.clone()),
                _ => s.width = number(path, v, d.width)?,
            }
            style.stroke = (s != d).then_some(s);
        }
        "background.color" | "background.padding" | "background.radius" => {
            let d = frozen_v1::box_default();
            let mut b = style.background.take().unwrap_or_else(|| d.clone());
            match path {
                "background.color" => b.color = text(path, v)?.unwrap_or_else(|| d.color.clone()),
                "background.padding" => b.padding = number(path, v, d.padding)?,
                _ => b.radius = number(path, v, d.radius)?,
            }
            style.background = (b != d).then_some(b);
        }
        "highlight" => style.highlight = text(path, v)?,
        "position.anchor" => {
            style.position.anchor = match text(path, v)?.as_deref() {
                None => base.position.anchor,
                Some("top") => Anchor::Top,
                Some("middle") => Anchor::Middle,
                Some("bottom") => Anchor::Bottom,
                Some(other) => return Err(wrong(path, "anchor", &text_value(other))),
            }
        }
        "position.offset" => style.position.offset = number(path, v, base.position.offset)?,
        // A set or a reset of the name drops a copied area (#316, arch D48), so the named zone
        // is what renders: the one place every path goes through (`style.set`, `style.add`'s
        // `set`, a caption's override). `style.setSafeArea` sets the area alone.
        "safeZone" => {
            style.safe_zone = text(path, v)?.unwrap_or(base.safe_zone);
            style.safe_area = None;
        }
        "maxChars" | "maxLines" => {
            let d = if path == "maxChars" {
                base.max_chars
            } else {
                base.max_lines
            };
            // Whole and at most 1000: the conversion is exact.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let n = whole(path, v, f64::from(d), 1000.0)? as u32;
            if path == "maxChars" {
                style.max_chars = n;
            } else {
                style.max_lines = n;
            }
        }
        "gap" => style.gap = rational(path, v, base.gap)?,
        "maxDuration" => {
            style.max_duration = match v {
                None => None,
                Some(_) => Some(rational(path, v, Rational::zero())?),
            }
        }
        // `none` is stored as absent, so a set of it is the exact inverse of a reset.
        "animation" => {
            style.animation = match text(path, v)?.as_deref() {
                None | Some("none") => None,
                Some("pop") => Some(CaptionAnimation::Pop),
                Some("karaoke") => Some(CaptionAnimation::Karaoke),
                Some("fade") => Some(CaptionAnimation::Fade),
                Some("slideUp") => Some(CaptionAnimation::SlideUp),
                Some(other) => return Err(wrong(path, "animation", &text_value(other))),
            }
        }
        _ => return Err(unknown(path)),
    }
    Ok(old)
}

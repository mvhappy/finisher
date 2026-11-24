//! Source times (plan 4C Decision 14): a clip reads `sourceIn + local × speed`, a nested item
//! evaluates its timeline at `sourceIn + local`, a graphic shows its template at
//! `sourceIn + local` clamped at 0 (schema 4). Exact rationals; the source extent is policy,
//! so a time past the asset (a transition's handle, a slip) is reported as is.

use crate::error::CoreError;
use crate::eval::plan::SourceRef;
use crate::model::{Item, ItemBody};
use crate::time::Rational;

/// `sourceIn + local × speed`.
pub(crate) fn clip_time(
    source_in: Rational,
    speed: Rational,
    local: Rational,
) -> Result<Rational, CoreError> {
    source_in.checked_add(local.checked_mul(speed)?)
}

/// A graphic's template time: `sourceIn + local`, held at 0 before the template's start (a
/// start edge extended past it leaves `sourceIn` negative).
pub(crate) fn template_time(source_in: Rational, local: Rational) -> Result<Rational, CoreError> {
    Ok(source_in.checked_add(local)?.max(Rational::zero()))
}

/// A clip's source range, `sourceIn` to its out-point `sourceIn + duration × speed` (plan 6D
/// Decision 26, owner amendment 2026-11-15 and Owner question 14): the source it uses (speed
/// is always positive, so the range runs forward from `sourceIn`). `None` for other kinds.
pub(crate) fn clip_range(item: &Item) -> Result<Option<(Rational, Rational)>, CoreError> {
    match &item.body {
        ItemBody::Clip {
            source_in, speed, ..
        } => Ok(Some((
            *source_in,
            clip_time(*source_in, *speed, item.duration)?,
        ))),
        _ => Ok(None),
    }
}

/// The asset an item shows and the time to read from it: a clip's source time, an image's 0,
/// a graphic's template time ([`template_time`]). Other kinds (a generator too) have none.
pub(crate) fn source_of(item: &Item, local: Rational) -> Result<Option<SourceRef>, CoreError> {
    let r = |asset: &String, time| {
        Some(SourceRef {
            asset: asset.clone(),
            time,
            r#in: None,
            out: None,
        })
    };
    Ok(match &item.body {
        ItemBody::Clip {
            asset,
            source_in,
            speed,
        } => r(asset, clip_time(*source_in, *speed, local)?),
        ItemBody::Image { asset } => r(asset, Rational::zero()),
        ItemBody::Graphic {
            asset, source_in, ..
        } => r(asset, template_time(*source_in, local)?),
        ItemBody::Caption { .. }
        | ItemBody::Adjustment {}
        | ItemBody::Nested { .. }
        | ItemBody::Generator { .. } => None,
    })
}

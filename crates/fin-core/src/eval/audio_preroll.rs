//! An audio item's pre-roll (readiness audit RENDER-3, owner decision D6; sub-project 6 spec
//! §8.2): the mix of a range is the same slice of the full mix, wherever the range starts.
//!
//! When the range clips an item's start, the plan says where the item really starts (its
//! **origin**: the first instant the full evaluation would sound it, its extent start or where
//! an enclosing nested item clips it), the source time at that origin, and where the mixer is
//! to start running its effects and time-stretch: the latest point on the item's grid of
//! [`PRE_ROLL_GRID_SAMPLES`] samples (from the origin) at least [`PRE_ROLL_SAMPLES`] before
//! the range, or the origin itself when that is closer. The mixer anchors every grid at the origin (the
//! source anchor, WSOLA's grains, effect blocks, the detectors' windows), runs the pre-roll and
//! drops it, so the range plays what the full mix plays there once the state the pre-roll
//! restarted has converged (spec §8.2 states the bound).
//!
//! An item the range does not clip has no pre-roll (`preRoll` absent), so its plan hashes as
//! before. The item's effects are planned over `[preRoll.from, to)`, its gain and pan over
//! `[from, to)` as before.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::eval::AudioItem;
use crate::eval::source::clip_time;
use crate::time::Rational;

/// How far before a range effects and WSOLA start, in 48 kHz samples: 500 ms (D6).
pub const PRE_ROLL_SAMPLES: i64 = 24_000;

/// The pre-roll's grid, in 48 kHz samples from the item's origin: WSOLA's synthesis hop (512),
/// a multiple of the effects' 64-sample block, so a pre-roll starts on a grain and a block.
pub const PRE_ROLL_GRID_SAMPLES: i64 = 512;

/// Where an item the range clips really starts, and where its pre-roll does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PreRoll {
    /// The item's first instant in the full evaluation, on this timeline.
    pub origin: Rational,
    /// The source time playing at `origin`.
    pub source_origin: Rational,
    /// Where the mixer starts the item's effects and stretch: `origin + k × 512/48000` for the
    /// largest `k ≥ 0` that is at least 500 ms before the item's `from`, else `origin`.
    pub from: Rational,
}

impl PreRoll {
    /// Moves every time by `offset` (a nested timeline's item onto the outer timeline).
    pub(crate) fn shift(&mut self, offset: Rational) -> Result<(), CoreError> {
        self.origin = self.origin.checked_add(offset)?;
        self.from = self.from.checked_add(offset)?;
        Ok(())
    }

    /// The pre-roll of `item` (an item of an [`eval_audio`](crate::eval::eval_audio) plan)
    /// sounded from `from` instead of its own `from`, as a seek clips it: the same origin
    /// (`preRoll.origin`, else its `from`) and source origin, and the start [`pre_roll_from`]
    /// gives. `None` when `from` is at or before the origin. For `from ≥ item.from` the start
    /// is never before the item's own pre-roll start, so its effects (planned from there)
    /// cover it; the item's other fields are the caller's to clip.
    pub fn at_seek(item: &AudioItem, from: Rational) -> Result<Option<PreRoll>, CoreError> {
        let (origin, source_origin) = match &item.pre_roll {
            Some(p) => (p.origin, p.source_origin),
            None => (item.from, item.source_from),
        };
        if from <= origin {
            return Ok(None);
        }
        Ok(Some(PreRoll {
            origin,
            source_origin,
            from: pre_roll_from(origin, from)?,
        }))
    }
}

/// Where the pre-roll of an item whose origin is `origin`, sounded from `from`, starts:
/// `origin + k × 512/48000` for the largest `k ≥ 0` with that at least 500 ms before `from`,
/// else `origin`. The one definition both the plan and a seek use.
pub fn pre_roll_from(origin: Rational, from: Rational) -> Result<Rational, CoreError> {
    let pre = Rational::new(PRE_ROLL_SAMPLES, 48_000)?;
    let reach = from.checked_sub(origin)?.checked_sub(pre)?;
    if !reach.is_positive() {
        return Ok(origin);
    }
    // k = floor(reach / grid), grid = 512/48000 = 4/375 s.
    let grid = Rational::new(PRE_ROLL_GRID_SAMPLES, 48_000)?;
    let q = reach.checked_div(grid)?;
    let k = q.num().div_euclid(q.den());
    origin.checked_add(Rational::from_int(k).checked_mul(grid)?)
}

/// The pre-roll of a clip whose sounding part starts at `from` and whose first instant in the
/// full evaluation is `origin` (`None` when they are the same: nothing is clipped).
/// `source_in`, `speed` and `item_start` are the clip's.
pub(crate) fn pre_roll(
    origin: Rational,
    from: Rational,
    source_in: Rational,
    speed: Rational,
    item_start: Rational,
) -> Result<Option<PreRoll>, CoreError> {
    if from <= origin {
        return Ok(None);
    }
    Ok(Some(PreRoll {
        origin,
        source_origin: clip_time(source_in, speed, origin.checked_sub(item_start)?)?,
        from: pre_roll_from(origin, from)?,
    }))
}

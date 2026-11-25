//! `Engine.sweepMattes(minAgeS)` (#363 phase 1): the orphan matte sweep
//! (`matte_sweep_core.rs`) as one engine call on the worker thread that holds the store in
//! place (`worker::in_place`): every other call waits for it, none fails with `ENGINE_BUSY`, so
//! a call right after the open it follows just waits its turn. Resolves to the
//! `MatteSweepReport` JSON (`packages/fin-node/media-matte.d.ts`).

#[path = "matte_sweep_core.rs"]
pub mod sweep;

use napi::bindgen_prelude::*;
use napi_derive::napi;

use crate::engine::Engine;
use crate::{encode, reject};

#[napi]
impl Engine {
    /// Removes the project's `assets/matte-<blake3>.mp4` files at least `min_age_s` seconds old
    /// (by the folder's own clock) that no record of the log names, keeping every file on any
    /// doubt; resolves to the `MatteSweepReport` JSON (other calls wait for it, module docs).
    /// `min_age_s` below `MIN_AGE_FLOOR_S` (60) is `INVALID_REQUEST {field, value, min}`.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn sweep_mattes<'e>(&self, env: &'e Env, min_age_s: u32) -> Result<Object<'e>> {
        // Refused before the call queues: a matte a hook is still placing is never old enough.
        let min_age_s = checked_min_age(min_age_s).map_err(reject)?;
        self.in_place(env, move |s| {
            encode(&sweep::sweep(s, min_age_s).map_err(reject)?)
        })
    }
}

/// The floor `sweepMattes` checks `minAgeS` against: [`sweep::MIN_AGE_FLOOR_S`], or the test
/// hook's ([`matte_sweep_floor_for_test`]).
fn checked_min_age(min_age_s: u32) -> std::result::Result<u64, fin_core::CoreError> {
    #[cfg(feature = "test-hooks")]
    if let Some(floor) = test_floor::get()
        && min_age_s >= floor
    {
        return Ok(u64::from(min_age_s));
    }
    sweep::checked_min_age(min_age_s)
}

#[cfg(feature = "test-hooks")]
mod test_floor {
    use std::sync::atomic::{AtomicI64, Ordering};

    /// Below zero: none (the production floor).
    static FLOOR: AtomicI64 = AtomicI64::new(-1);

    pub(super) fn get() -> Option<u32> {
        u32::try_from(FLOOR.load(Ordering::Relaxed)).ok()
    }

    pub(super) fn set(floor: Option<u32>) {
        FLOOR.store(floor.map_or(-1, i64::from), Ordering::Relaxed);
    }
}

/// `sweepMattes`' floor on `minAgeS` (test hooks), process wide: `seconds`, or the production
/// floor again when negative, so a test can sweep a file a second old.
#[cfg(feature = "test-hooks")]
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn matte_sweep_floor_for_test(seconds: i64) {
    test_floor::set(u32::try_from(seconds).ok());
}

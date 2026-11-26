//! `Engine.sweepMattes(minAgeS)` (#363 phase 1): the orphan matte sweep
//! (`matte_sweep_core.rs`) as one long engine call. Resolves to the `MatteSweepReport` JSON
//! (`packages/fin-node/media-matte.d.ts`). `Engine.placeMatte(from, assets)`: the matte hook's
//! placement, recorded in this server's database first (owner decision 2026-11-26).

#[path = "matte_sweep_core.rs"]
pub mod sweep;

use napi::bindgen_prelude::*;
use napi_derive::napi;

use std::path::Path;

use serde_json::json;

use crate::engine::{Engine, closed, with_store};
use crate::{encode, reject};

#[napi]
impl Engine {
    /// Removes the project's `assets/matte-<blake3>.mp4` files at least `min_age_s` seconds old
    /// (by the folder's own clock) that no record of the log names, keeping every file on any
    /// doubt; resolves to the `MatteSweepReport` JSON (long call: ticks skip meanwhile).
    /// `min_age_s` below `MIN_AGE_FLOOR_S` (60) is `INVALID_REQUEST {field, value, min}`.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn sweep_mattes<'e>(&self, env: &'e Env, min_age_s: u32) -> Result<Object<'e>> {
        // Refused before the call queues: a matte a hook is still placing is never old enough.
        let min_age_s = checked_min_age(min_age_s).map_err(reject)?;
        self.long(env, "sweepMattes", move |s| {
            encode(&sweep::sweep(s, min_age_s).map_err(reject)?)
        })
    }

    /// Moves the host's own finished, synced file `from` into the project's `assets/` folder
    /// `assets` (absolute, on one volume) as `matte-<BLAKE3 of its bytes>.mp4`, as
    /// `placeContentOnce` does, after recording the digest, durably, in this server's database
    /// of the project (`placedMattes`): the files the sweep on storage that is not local may
    /// reclaim. Off the JS thread, queued behind long calls. Resolves `{name, created}` JSON;
    /// rejects as `placeContentOnce`, and with the record's error (nothing placed then).
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn place_matte<'e>(
        &self,
        env: &'e Env,
        from: String,
        assets: String,
    ) -> Result<Object<'e>> {
        let store = self.inner.clone();
        self.offload(env, move || {
            let on_store = |f: &mut dyn FnMut(&mut fin_store::Store)| {
                with_store(&store, |s| {
                    f(s);
                    Ok(())
                })
                .map_err(|_| closed("closed"))
            };
            let placed = sweep::place_own_matte(
                Path::new(&from),
                Path::new(&assets),
                |d| {
                    let mut noted = Ok(false);
                    on_store(&mut |s| noted = s.note_placed_matte(d).map_err(Into::into))?;
                    noted
                },
                |d| {
                    let mut forgot = Ok(());
                    let one = std::iter::once(d.to_owned()).collect();
                    on_store(&mut |s| forgot = s.forget_placed_mattes(&one).map_err(Into::into))?;
                    forgot
                },
            )
            .map_err(reject)?;
            encode(&json!({ "name": placed.name, "created": placed.created }))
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

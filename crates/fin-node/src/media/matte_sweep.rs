//! `Engine.sweepMattes(minAgeS)` (#363 phase 1): the orphan matte sweep
//! (`matte_sweep_core.rs`) as one long engine call. Resolves to the `MatteSweepReport` JSON
//! (`packages/fin-node/media-matte.d.ts`).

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
    /// doubt; resolves to the `MatteSweepReport` JSON (long call: ticks skip meanwhile).
    /// `min_age_s` below `MIN_AGE_FLOOR_S` (60) is `INVALID_REQUEST {field, value, min}`.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn sweep_mattes<'e>(&self, env: &'e Env, min_age_s: u32) -> Result<Object<'e>> {
        // Refused before the call queues: a matte a hook is still placing is never old enough.
        let min_age_s = sweep::checked_min_age(min_age_s).map_err(reject)?;
        self.long(env, "sweepMattes", move |s| {
            encode(&sweep::sweep(s, min_age_s).map_err(reject)?)
        })
    }
}

//! `Engine.prepareRenderJob` (plan 6E Task 7b, Decisions 8 and 9): the `media.render` kind's
//! `prepare` on the libuv pool. The store is held only while the project is read **at the rev
//! preflight checked** (`REV_UNAVAILABLE` when it cannot be reconstructed); the facts, the
//! checks against `params.factsDigest`, the plan samples and the writes into the job's `in/`
//! ([`super::render_inputs::prepare`]) run after it is released, with the server's shared
//! measurer. The manifest lists originals only, never a proxy (owner answer 4).

use std::path::PathBuf;

use fin_core::{CoreError, Rational};
use fin_media::jobs::RenderParams;
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde_json::json;

use super::{facts, render_inputs};
use crate::engine::{Engine, Shared, State, lock, with_store};
use crate::{encode, guarded, reject};

/// The inputs of `prepareRenderJob` beside its arguments.
#[napi(object)]
pub struct PrepareRenderOptions {
    /// The server's font cache root, recorded in the manifest.
    pub font_cache: Option<String>,
    /// The job's `RenderParams` as JSON (with the `factsDigest` preflight answered):
    /// `params.json` is these with `planSamples` and `audioPlan` filled in.
    pub params_json: String,
}

pub struct PrepareRenderTask {
    store: Shared,
    branch: String,
    rev: f64,
    timeline: String,
    from: String,
    to: String,
    input_dir: PathBuf,
    font_cache: Option<PathBuf>,
    params_json: String,
}

fn time(field: &str, s: &str) -> std::result::Result<Rational, CoreError> {
    s.parse::<Rational>().map_err(|e: CoreError| {
        CoreError::new(
            "INVALID_TIME",
            format!("{field} is not a time: {}", e.message),
        )
        .with_details(json!({ "field": field, "value": s }))
        .with_fix("send a rational number of seconds such as \"12\" or \"1001/30000\"")
    })
}

fn rev(r: f64) -> std::result::Result<u64, CoreError> {
    if r.is_finite() && r >= 0.0 && r.fract() == 0.0 && r <= 2f64.powi(53) {
        Ok(r as u64)
    } else {
        Err(
            CoreError::new("INVALID_REQUEST", "rev is not a revision number")
                .with_details(json!({ "field": "rev", "value": r })),
        )
    }
}

fn params(json: &str) -> std::result::Result<RenderParams, CoreError> {
    let p: RenderParams = serde_json::from_str(json).map_err(|e| {
        CoreError::new("JOB_PARAMS_INVALID", format!("params: {e}"))
            .with_details(json!({ "reason": e.to_string() }))
    })?;
    p.check()?;
    Ok(p)
}

impl PrepareRenderTask {
    fn run(&self) -> Result<String> {
        // The request first: a bad one fails before anything is read or written.
        let (from, to) = (
            time("from", &self.from).map_err(reject)?,
            time("to", &self.to).map_err(reject)?,
        );
        let at = rev(self.rev).map_err(reject)?;
        let p = params(&self.params_json).map_err(reject)?;
        render_inputs::agrees(&p, &self.timeline, from, to).map_err(reject)?;
        let read = guarded(
            || {
                with_store(&self.store, |s| {
                    facts::read(s, &self.branch, Some(at)).map_err(reject)
                })
            },
            || {
                // A panic while the store was held gives it up, as a store call's does.
                let mut g = lock(&self.store.state);
                if matches!(*g, State::Open(_)) {
                    *g = State::Panicked;
                }
            },
        )?;
        let measurer = self.store.fonts.manager().measurer();
        let out = render_inputs::prepare(
            &read,
            &p,
            &self.input_dir,
            self.font_cache.as_deref(),
            Some(&*measurer),
        )
        .map_err(reject)?;
        encode(&out)
    }
}

impl Task for PrepareRenderTask {
    type Output = String;
    type JsValue = String;

    fn compute(&mut self) -> Result<String> {
        guarded(|| self.run(), || {})
    }

    fn resolve(&mut self, _env: Env, out: String) -> Result<String> {
        Ok(out)
    }
}

#[napi]
impl Engine {
    /// Writes `snapshot.json` (the branch at `rev`, the rev preflight checked), `manifest.json`
    /// (every asset `[from, to)` of `timeline` reaches, originals only, no proxy) and
    /// `params.json` (`options.paramsJson`, the job's `RenderParams`, with `planSamples` and
    /// `audioPlan` filled) into `inputDir` (the job's `in/`, which must exist), after reading the
    /// facts again at `rev` and checking them against `params.factsDigest`. Resolves to `{rev,
    /// planSamples, audioPlan, sources}` JSON. Rejects `REV_UNAVAILABLE`, the facts' own codes
    /// (`ORIGINALS_MISSING`, `ASSET_CHANGED`, `CAPTIONS_UNMEASURED`), `PLAN_MISMATCH {reason:
    /// hash}` when they moved otherwise, `JOB_PARAMS_INVALID`, `INVALID_RANGE`, `INVALID_TIME`,
    /// `NOT_FOUND`, `BRANCH_NOT_FOUND`; a refused prepare writes nothing.
    #[napi(catch_unwind)]
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_render_job(
        &self,
        branch: String,
        rev: f64,
        timeline: String,
        from: String,
        to: String,
        input_dir: String,
        options: PrepareRenderOptions,
    ) -> AsyncTask<PrepareRenderTask> {
        AsyncTask::new(PrepareRenderTask {
            store: self.inner.clone(),
            branch,
            rev,
            timeline,
            from,
            to,
            input_dir: input_dir.into(),
            font_cache: options.font_cache.map(PathBuf::from),
            params_json: options.params_json,
        })
    }
}

//! `Engine.prepareRenderJob` (plan 6E Task 7b, Decisions 8 and 9): the `media.render` kind's
//! `prepare` on the libuv pool. The store is held only while the project is read **at the rev
//! preflight checked** (`REV_UNAVAILABLE` when it cannot be reconstructed); the facts, the
//! checks against `params.factsDigest`, the plan samples and the writes into the job's `in/`
//! ([`super::render_inputs::prepare`]) run after it is released, with the server's shared
//! measurer. The manifest lists originals only, never a proxy (owner answer 4).

use std::path::PathBuf;

use fin_core::{CoreError, Rational};
use fin_media::jobs::{MediaCapabilities, RenderParams};
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde_json::json;

use super::{facts, render_inputs, roots};
use crate::engine::{Engine, Shared, State, lock, with_store};
use crate::{encode, guarded, reject};

/// The inputs of `prepareRenderJob` beside its arguments.
#[napi(object)]
pub struct PrepareRenderOptions {
    /// The server's font cache root, recorded in the manifest.
    pub font_cache: Option<String>,
    /// The job's `RenderParams` as JSON (with the `factsDigest` preflight answered):
    /// `params.json` is these with `planSamples` and `audioPlan` filled in. Required; its
    /// `branch`, `rev`, `timeline`, `from` and `to` must equal the call's arguments.
    pub params_json: String,
    /// The cached `media.capabilities` answer (v2) the preflight checked against; the
    /// static tables when absent.
    pub caps_json: Option<String>,
    /// Whether the job holds an `hwenc` slot (`renderResources`); absent: it does. Without
    /// one the plan keeps no hardware encoder (6E Task 31).
    pub hardware: Option<bool>,
}

pub struct PrepareRenderTask {
    store: Shared,
    roots: String,
    branch: String,
    rev: f64,
    timeline: String,
    from: String,
    to: String,
    input_dir: PathBuf,
    font_cache: Option<PathBuf>,
    params_json: String,
    caps_json: Option<String>,
    hardware: bool,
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
        let roots = roots::parse(&self.roots).map_err(reject)?;
        // The arguments against the params before the store is read: a wrong rev is
        // `JOB_PARAMS_INVALID {field: rev}`, never a read of another state.
        render_inputs::agrees(&p, &self.branch, at, &self.timeline, from, to).map_err(reject)?;
        let caps = self
            .caps_json
            .as_deref()
            .map(|j| {
                serde_json::from_str::<MediaCapabilities>(j).map_err(|e| {
                    CoreError::new("INVALID_REQUEST", format!("caps: {e}"))
                        .with_details(json!({ "field": "caps", "reason": e.to_string() }))
                })
            })
            .transpose()
            .map_err(reject)?;
        let read = guarded(
            || {
                with_store(&self.store, |s| {
                    facts::read(s, &self.branch, Some(at), roots).map_err(reject)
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
            self.font_cache.is_some(),
            caps.as_ref(),
            Some(&*measurer),
            self.hardware,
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
    /// `audioPlan` filled) into `inputDir` (the job's `in/`, which must exist), the originals found
    /// under `roots` (the `Roots` JSON, `media/roots.ts` `rootsOf`), after reading the
    /// facts again at `rev`, running the preflight over them and checking them against
    /// `params.factsDigest`. Resolves to `{rev, planSamples, audioPlan, legacy, sizeCap, qualified}` JSON. Rejects
    /// `JOB_PARAMS_INVALID {field}` (an argument that is not the params': the `media.render` kind's
    /// own params check, which derives the arguments from the job's params; the `fin render` RPC
    /// builds those params from the preflight's facts, `apps/finisherd/src/media/render.ts`, so no
    /// request field reaches here, #595), `REV_UNAVAILABLE`, the
    /// preflight's first refusal (`EXPORT_TEMPLATE_UNSUPPORTED`, `ORIGINALS_MISSING`,
    /// `ASSET_CHANGED`, `CODEC_UNAVAILABLE`, `CAPTIONS_UNMEASURED`, …), `PLAN_MISMATCH {reason:
    /// hash}` when the facts moved otherwise, `INVALID_RANGE`, `INVALID_TIME`, `INVALID_REQUEST`,
    /// `NOT_FOUND`, `BRANCH_NOT_FOUND`; a refused prepare writes nothing.
    #[napi(catch_unwind)]
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_render_job(
        &self,
        roots: String,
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
            roots,
            branch,
            rev,
            timeline,
            from,
            to,
            input_dir: input_dir.into(),
            font_cache: options.font_cache.map(PathBuf::from),
            params_json: options.params_json,
            caps_json: options.caps_json,
            hardware: options.hardware.unwrap_or(true),
        })
    }
}

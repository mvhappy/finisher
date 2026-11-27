//! `Engine.renderFacts` (plan 6E Task 7a, Decision 9): the pre-submit facts of an export
//! ([`fin_media::export::facts::RenderFacts`], gathered by [`super::facts`]) on the libuv pool.
//! The store is held only while the project is read at the head (or the given rev); the
//! references, caption measurement (the server's shared font-cache measurer, the one eval and
//! the edit path use) and the originals' stats and fast fingerprints run after it is released.
//! Writes nothing and creates no job.
//!
//! Beside it, the pure export calls (plan 6E Task 8a): `exportPreflight` (the facts with the
//! template, capability answer, destination and layer verdicts `finisherd` adds →
//! `PreflightReport`), and `templateList`/`templateFind` over the first-party templates. A
//! content pack's template (`@<pub>/<pack>:<name>`) is resolved by `finisherd` through the
//! registry (`content.templateByRef`, Task 2b), never here.

use fin_core::{CoreError, Rational};
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde_json::json;

use fin_media::export::facts::RenderFacts;
use fin_media::export::preflight::{self, PreflightFacts};
use fin_media::export::template::{self, FormatTemplate};
use fin_media::export::template_sides::template_sides;

use super::{facts, roots};
use crate::engine::{Engine, Shared, State, lock, with_store};
use crate::{encode, guarded, reject};

/// The optional inputs of `renderFacts`.
#[napi(object)]
pub struct RenderFactsOptions {
    /// The rev to read the branch at (the head when absent): the kind's `prepare` passes the
    /// rev preflight checked. `REV_UNAVAILABLE` when the store cannot reconstruct it.
    pub rev: Option<f64>,
}

pub struct FactsTask {
    store: Shared,
    roots: String,
    branch: String,
    timeline: String,
    from: Option<String>,
    to: Option<String>,
    rev: Option<f64>,
}

fn time(field: &str, s: Option<&str>) -> std::result::Result<Option<Rational>, CoreError> {
    s.map(|s| {
        s.parse::<Rational>().map_err(|e: CoreError| {
            CoreError::new(
                "INVALID_TIME",
                format!("{field} is not a time: {}", e.message),
            )
            .with_details(json!({ "field": field, "value": s }))
            .with_fix("send a rational number of seconds such as \"12\" or \"1001/30000\"")
        })
    })
    .transpose()
}

fn rev(r: Option<f64>) -> std::result::Result<Option<u64>, CoreError> {
    r.map(|r| {
        if r.is_finite() && r >= 0.0 && r.fract() == 0.0 && r <= 2f64.powi(53) {
            Ok(r as u64)
        } else {
            Err(
                CoreError::new("INVALID_REQUEST", "rev is not a revision number")
                    .with_details(json!({ "field": "rev", "value": r })),
            )
        }
    })
    .transpose()
}

impl FactsTask {
    fn run(&self) -> Result<String> {
        let from = time("from", self.from.as_deref()).map_err(reject)?;
        let to = time("to", self.to.as_deref()).map_err(reject)?;
        let at = rev(self.rev).map_err(reject)?;
        let roots = roots::parse(&self.roots).map_err(reject)?;
        let read = guarded(
            || {
                with_store(&self.store, |s| {
                    facts::read(s, &self.branch, at, roots).map_err(reject)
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
        let f = facts::facts(&read, &self.timeline, from, to, Some(&*measurer)).map_err(reject)?;
        encode(&f)
    }
}

impl Task for FactsTask {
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
    /// Resolves to the `RenderFacts` JSON of `[from, to)` (rational seconds; `[0, end)` by
    /// default) of `timeline` on `branch`: the rev read, the range's frames and samples, what it
    /// reaches (`references`, captions measured with the server's measurer), each original's
    /// state (`ok|missing|link|cloudOnly|escapes|changed|io|unmapped`), fast fingerprint and
    /// whether it is the model's, and each opened media original's codecs. `roots`: the `Roots`
    /// JSON the assets' locations resolve under (`media/roots.ts` `rootsOf`). Reads the head, or
    /// `options.rev`. Writes nothing and creates no job. Rejects `NOT_FOUND`, `INVALID_RANGE`,
    /// `INVALID_TIME`, `INVALID_REQUEST {field: roots}`, `REV_UNAVAILABLE`, `BRANCH_NOT_FOUND`.
    #[napi(catch_unwind)]
    pub fn render_facts(
        &self,
        roots: String,
        branch: String,
        timeline: String,
        from: Option<String>,
        to: Option<String>,
        options: Option<RenderFactsOptions>,
    ) -> AsyncTask<FactsTask> {
        AsyncTask::new(FactsTask {
            store: self.inner.clone(),
            roots,
            branch,
            timeline,
            from,
            to,
            rev: options.and_then(|o| o.rev),
        })
    }
}

/// The `PreflightReport` JSON (`{refusals, warnings}`) of a `PreflightFacts` JSON: every
/// refusal in the order template, range, destination, originals, changed, codecs, captions,
/// layers, each listing all its assets or items. Pure and synchronous. Throws
/// `INVALID_REQUEST` for facts that do not parse.
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn export_preflight(facts_json: String) -> Result<String> {
    let facts: PreflightFacts = serde_json::from_str(&facts_json).map_err(|e| {
        reject(
            CoreError::new("INVALID_REQUEST", format!("exportPreflight: {e}"))
                .with_details(json!({ "field": "facts" })),
        )
    })?;
    encode(&preflight::check(&facts))
}

/// The `TemplateSide[]` JSON of a `RenderFacts` JSON for an export to a `FormatTemplate` JSON
/// (6E Task 19, `export::template_sides`): the size class each Lottie template is checked at
/// before the job is submitted. Pure and synchronous. Throws `INVALID_REQUEST` for input that
/// does not parse.
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn export_template_sides(facts_json: String, template_json: String) -> Result<String> {
    let bad = |field: &str, e: serde_json::Error| {
        reject(
            CoreError::new("INVALID_REQUEST", format!("exportTemplateSides: {e}"))
                .with_details(json!({ "field": field })),
        )
    };
    let facts: RenderFacts = serde_json::from_str(&facts_json).map_err(|e| bad("facts", e))?;
    let t: FormatTemplate = serde_json::from_str(&template_json).map_err(|e| bad("template", e))?;
    encode(&template_sides(&facts, &t))
}

/// The first-party format templates (`FormatTemplate[]` JSON), in the order `fin render
/// --list-templates` shows them.
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn template_list() -> Result<String> {
    encode(&template::first_party())
}

/// The first-party template `name` (`FormatTemplate` JSON), or `null`. Bare names only: a
/// pack template (`@<pub>/<pack>:<name>`) is the registry's, so it is never found here.
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn template_find(name: String) -> Result<Option<String>> {
    template::find(&name).map(encode).transpose()
}

//! `media.templateCheck` v2 (6D Decisions 17, 27 and 29, spec §11.1): a Lottie template loaded by
//! thorvg and drawn **in a cold, single-use worker** under a time and a memory limit, so a
//! template that crashes thorvg, hangs it or exhausts memory takes down only that worker. It
//! draws the first, middle and last frames and one frame with every slot at a value other than
//! its default, at [`TEMPLATE_CHECK_SIDE`] px on the longer side.
//!
//! `finisherd` submits it from `asset.probe` and from the commit gate (an `asset.add` of kind
//! `lottieTemplate` from a client commits only with a passing verdict), and keeps the verdict by
//! ([`TemplateCheckParams::blake3`], `RENDER_VERSION`, [`TEMPLATE_STACK`], the kind's version,
//! the host's memory policy), so a re-add is instant. The key is the whole file's BLAKE3, never the
//! probe's sampled fingerprint (6D Decision 29, owner 2026-11-17), and the worker refuses an
//! input of another BLAKE3, so a verdict is always of the bytes its key names.
//!
//! The input is the dotLottie's bytes, copied by the host into the job's `in/template.lottie`
//! (the bytes the probe read); the worker reads nothing else.
//!
//! `media.look` lists the passing checks of the manifest's template assets in
//! `in/template-checks.json` ([`TemplateChecks`]; landing review of b8cbee63, S1): a look loads a
//! template into thorvg only when its fingerprint is listed **and** the bytes it reads have the
//! listed BLAKE3, so it never loads bytes no check passed (a fingerprint twin, a file changed in
//! place after its check).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The Lottie stack a verdict holds for: the thorvg `fin-graphics` links (`fin-workers`'
/// `tests/media_template_check.rs` checks it against `fin_graphics::lottie::THORVG_VERSION`;
/// fin-node, which reads it for the verdict's key, links no thorvg). Part of the verdict's key.
pub const TEMPLATE_STACK: &str = "thorvg 1.1.3";

/// The job's one input file (in `in/`).
pub const TEMPLATE_CHECK_INPUT: &str = "in/template.lottie";

/// The longer side of the check's raster (spec §11.1).
pub const TEMPLATE_CHECK_SIDE: u32 = 256;

/// The frames a passing check draws: first, middle, last, and the middle one with every slot set.
pub const TEMPLATE_CHECK_FRAMES: u32 = 4;

/// `media.templateCheck` v2: check the dotLottie in `in/template.lottie`, whose BLAKE3 is
/// `blake3` (the identity the host keeps the verdict and dedupes the job under; v1 had none) and
/// whose probe fingerprint is `fingerprint` (for errors). `asset`: the asset id the commit gate
/// checks it for (absent for `asset.probe`: no id yet), for its errors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TemplateCheckParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    pub fingerprint: String,
    /// The BLAKE3 (hex) of the whole input, as the host staged it: the worker refuses other bytes.
    pub blake3: String,
}

/// What a passing check answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TemplateCheckResult {
    /// BLAKE3 of the bytes checked (hex): the params' (the worker refuses other bytes), answered so
    /// the host keeps a pass only under the key it names.
    pub blake3: String,
    /// The frames drawn ([`TEMPLATE_CHECK_FRAMES`]).
    pub frames: u32,
    /// Wall time of the check inside the worker (read, load, frames).
    pub millis: u64,
    /// The worker's own resident high-water mark when it answered (`ru_maxrss`), as
    /// `media.svgCheck`'s: where memory is only sampled (macOS), finisherd keeps a pass only when
    /// this is at most half the sampler's limit. None on Windows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_rss_bytes: Option<u64>,
}

/// The look's list of passing template checks (in `in/`).
pub const TEMPLATE_CHECKS_FILE: &str = "in/template-checks.json";
/// [`TemplateChecks::version`].
pub const TEMPLATE_CHECKS_VERSION: u32 = 1;

/// `in/template-checks.json` of a `media.look`: the passing checks of the manifest's template
/// assets. A template asset whose fingerprint is not listed (or whose bytes' BLAKE3 differs) is
/// skipped `TEMPLATE_UNCHECKED {reason: noVerdict|otherBytes}` (only `noVerdict` retryable), never
/// loaded. A missing file lists nothing.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TemplateChecks {
    pub version: u32,
    pub checks: Vec<TemplateChecked>,
}

/// One passing template check, as the look needs it: the BLAKE3 a check last passed for the
/// fingerprint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TemplateChecked {
    pub fingerprint: String,
    pub blake3: String,
}

impl TemplateChecks {
    /// The check of `fingerprint`, if listed.
    pub fn of(&self, fingerprint: &str) -> Option<&TemplateChecked> {
        self.checks.iter().find(|c| c.fingerprint == fingerprint)
    }
}

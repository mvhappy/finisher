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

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

use crate::Size;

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
/// loaded. A raster above the classes a listed check covers (#238) is drawn once the host's
/// check of its class passes (asked and waited for within the look's budget); else it is skipped
/// `TEMPLATE_UNCHECKED {reason: sizeUnchecked, side}` (retryable), or past a kept refusal
/// `TEMPLATE_INVALID {reason, side}`. A missing file lists nothing.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TemplateChecks {
    pub version: u32,
    pub checks: Vec<TemplateChecked>,
}

/// One passing template check, as the look needs it: the BLAKE3 a check last passed for the
/// fingerprint, and the size classes its bytes' kept verdicts cover (#238).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TemplateChecked {
    pub fingerprint: String,
    pub blake3: String,
    /// The largest class with a kept pass ([`TEMPLATE_CHECK_SIDE`]: only the base check's; a file
    /// written before #238 lists none other).
    #[serde(default = "base_side")]
    pub side: u32,
    /// The smallest class with a kept refusal, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<TemplateSizeRefusal>,
}

/// A kept refusal of a sized check: its class and its `TEMPLATE_INVALID` reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TemplateSizeRefusal {
    pub side: u32,
    pub reason: String,
}

fn base_side() -> u32 {
    TEMPLATE_CHECK_SIDE
}

/// What a listed check says of a raster of one class ([`TemplateChecked::covers`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeCover<'a> {
    /// A kept pass at this class or a larger one: draw.
    Checked,
    /// A kept refusal at this class or a smaller one.
    Refused(&'a TemplateSizeRefusal),
    /// Neither: the host checks this class first.
    Unchecked,
}

impl TemplateChecked {
    /// What the kept verdicts say of a raster of `class` ([`template_size_class`]): a pass at C
    /// covers every class up to C, a refusal at C every class from C.
    pub fn covers(&self, class: u32) -> SizeCover<'_> {
        if class <= self.side {
            return SizeCover::Checked;
        }
        match &self.refused {
            Some(r) if class >= r.side => SizeCover::Refused(r),
            _ => SizeCover::Unchecked,
        }
    }
}

impl TemplateChecks {
    /// The check of `fingerprint`, if listed.
    pub fn of(&self, fingerprint: &str) -> Option<&TemplateChecked> {
        self.checks.iter().find(|c| c.fingerprint == fingerprint)
    }
}

/// The size classes a look's raster above [`TEMPLATE_CHECK_SIDE`] is checked at (#238, spec
/// §11.1), by its longer side; the last is the largest raster a look draws, square (the ladder
/// clamps each axis on its own).
pub const TEMPLATE_SIZE_CLASSES: [u32; 4] = [1024, 2048, 4096, 8192];

/// The frames a passing sized check draws: the middle one, and again with every slot set.
pub const TEMPLATE_SIZE_CHECK_FRAMES: u32 = 2;

/// The class of a raster: [`TEMPLATE_CHECK_SIDE`] when its longer side fits it, else the
/// smallest of [`TEMPLATE_SIZE_CLASSES`] that holds its longer side (the last for any larger).
pub fn template_size_class(raster: Size) -> u32 {
    let side = raster.width.max(raster.height);
    if side <= TEMPLATE_CHECK_SIDE {
        return TEMPLATE_CHECK_SIDE;
    }
    let last = TEMPLATE_SIZE_CLASSES[TEMPLATE_SIZE_CLASSES.len() - 1];
    TEMPLATE_SIZE_CLASSES
        .into_iter()
        .find(|c| side <= *c)
        .unwrap_or(last)
}

/// The raster a check at `class` draws a template of `intrinsic` size at: the longer side
/// `class` and the shorter `⌈shorter × class / longer⌉` (at least 1), so it holds every ladder
/// size of that class; the last class is drawn `class × class`.
pub fn template_class_raster(intrinsic: Size, class: u32) -> Size {
    if class >= TEMPLATE_SIZE_CLASSES[TEMPLATE_SIZE_CLASSES.len() - 1] {
        return Size::new(class, class);
    }
    let (w, h) = (
        u64::from(intrinsic.width.max(1)),
        u64::from(intrinsic.height.max(1)),
    );
    let long = w.max(h);
    let short = |v: u64| {
        (v * u64::from(class))
            .div_ceil(long)
            .clamp(1, u64::from(class)) as u32
    };
    if w >= h {
        Size::new(class, short(h))
    } else {
        Size::new(short(w), class)
    }
}

/// A sized check's memory, by class (bytes): what the kernel enforces, the sampler's backstop
/// where memory is only sampled, and the worker's own address space (`RLIMIT_AS`, Linux).
/// finisherd's `media.templateSizeCheck` kind holds the same table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemplateSizeLimits {
    pub enforced: u64,
    pub sampled: u64,
    pub address_space: u64,
}

/// [`TemplateSizeLimits`] of `side`, one of [`TEMPLATE_SIZE_CLASSES`] (else `None`).
pub fn template_size_limits(side: u32) -> Option<TemplateSizeLimits> {
    const MIB: u64 = 1 << 20;
    let (enforced, sampled, address_space) = match side {
        1024 | 2048 => (512, 1024, 1024),
        4096 => (1024, 1536, 2048),
        8192 => (2048, 3072, 4096),
        _ => return None,
    };
    Some(TemplateSizeLimits {
        enforced: enforced * MIB,
        sampled: sampled * MIB,
        address_space: address_space * MIB,
    })
}

/// `media.templateSizeCheck` v1 (#238): the base check's input, drawn at the class `side` (one
/// of [`TEMPLATE_SIZE_CLASSES`]) at [`template_class_raster`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TemplateSizeCheckParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    pub fingerprint: String,
    pub blake3: String,
    pub side: u32,
}

impl TemplateSizeCheckParams {
    /// `side` is a class.
    pub fn check(&self) -> Result<(), String> {
        if TEMPLATE_SIZE_CLASSES.contains(&self.side) {
            Ok(())
        } else {
            Err(format!(
                "params.side: {} is not one of {TEMPLATE_SIZE_CLASSES:?}",
                self.side
            ))
        }
    }
}

/// What a passing sized check answers ([`TemplateCheckResult`]'s fields and its class).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TemplateSizeCheckResult {
    pub blake3: String,
    pub side: u32,
    pub frames: u32,
    pub millis: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_rss_bytes: Option<u64>,
}

#[cfg(test)]
#[path = "template_check_tests.rs"]
mod tests;

//! `media.svgCheck` v1 (6D Decision 13, owner decision 2026-11-15): an SVG converted, its font
//! families scanned and its largest raster drawn **in a cold, single-use worker** under a time
//! and a memory limit, so a conversion that crashes, hangs or exhausts memory takes down only
//! that worker. `finisherd` submits it from `asset.probe` (and for a look that meets an SVG with
//! no verdict), caches the verdict by ([`SvgCheckParams::fingerprint`], `RENDER_VERSION`,
//! [`SVG_STACK`]) and lists the passing ones for `media.look` in `in/svg-checks.json`
//! ([`SvgChecks`]): a look draws an SVG only with a passing check of the same bytes.
//!
//! The input is the file's bytes, copied by the host into the job's `in/svg.svg` (the bytes the
//! probe read), and the font file of each face the text is converted with
//! ([`SvgCheckParams::faces`], [`svg_check_font`]); the worker reads nothing else.
//!
//! **Faces** (#275): a check converts with exactly the faces its params name (the project's pins
//! of the families the SVG's text asks for), bounds the text by them before shaping (#130) and
//! answers them; a look draws with the faces its listed check converted with ([`SvgChecked::faces`])
//! that the project still pins, so it never converts text its check did not bound. A check
//! without faces (none named: text lays out nothing) answers none, and its result is as before.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Size;

/// The SVG stack a verdict holds for: what converts and draws an SVG (`fin-graphics`' pinned
/// `usvg` and `resvg`; `fin-graphics/tests/svg_convert.rs` checks it against the lock). Part of
/// the verdict's key with the fingerprint and `RENDER_VERSION`.
pub const SVG_STACK: &str = "usvg 0.49.0, resvg 0.49.0";

/// The version of the pre-pass a verdict holds for (`fin_graphics::svg::sanitise`: its rules and
/// limits). Part of the verdict's key: **bump it whenever a rule or a limit changes**, so verdicts
/// of the old rules are not reused. 1: Task 14 as of 34c18953; 2: the streaming bounds, the edge
/// and copy budgets, weighted selector steps, 500,000 nodes, 250,000 expanded elements, 200,000
/// weighted text characters (owner decision 2026-11-15); 3 (Task 14 re-review of fd583fd4):
/// simplecss's value terms counted, character references decoded by the scan, internal DTD
/// subsets refused, `<` and `=` capped, the check's raster at 4096 on its longer side with the
/// aspect kept, and the memory policy (`RLIMIT_AS` the bound; a sampler's kill not kept); 4
/// (follow-up review of 6b3cffbb): bare `@`s counted, a prefixed `style` and `id` read as usvg
/// reads them, CSS comments and strings unable to hide a block's declarations, simplecss's cost
/// as rows / 6 + columns, function bodies skipped, `MAX_EQUALS` 4,000,000; 5 (follow-up review
/// of 455bb558): attribute values normalised as roxmltree normalises them (a raw line break or
/// tab is a space), so a `style` split by raw newlines costs simplecss's one-line column walks,
/// and a function body skipped only when nothing in it opens a comment or a string (second review
/// of 455bb558: `/*a(*/` hid the terms after it). The text bound of a check's faces (#130) is no
/// bump: it applies only with faces, which a verdict's key names. 6 (#130 review): a marker's
/// text counted once per placement (start and end once a shape, mid at each inner segment; a
/// text-bearing mid marker on a `rect`, `circle` or `ellipse` refused), and
/// `font-variation-settings` lists of more than 16 entries refused. 7 (#130 re-review, R1): mid
/// placements counted only on the shapes a `marker-mid` can be drawn on, as usvg draws them (a
/// close no placement, a move after a move one), arcs' cubics counted within a budget, never
/// built. 8 (#584): never on what usvg does not draw in place (a `<defs>`, a `<symbol>`, an
/// unused mask and the like) unless it is referenced.
pub const SVG_PREPASS_VERSION: u32 = 8;

/// The job's one input file (in `in/`).
pub const SVG_CHECK_INPUT: &str = "in/svg.svg";
/// The look's list of passing checks (in `in/`), written by `finisherd`'s `prepare`.
pub const SVG_CHECKS_FILE: &str = "in/svg-checks.json";
/// [`SvgChecks::version`].
pub const SVG_CHECKS_VERSION: u32 = 1;
/// Where a check's face files are (in `in/`): `in/fonts/<sha256>`.
pub const SVG_CHECK_FONTS: &str = "in/fonts/";

/// The job file of the font whose SHA-256 is `sha256`.
pub fn svg_check_font(sha256: &str) -> String {
    format!("{SVG_CHECK_FONTS}{sha256}")
}

/// A face an SVG's text is converted with: a pinned font file, by its SHA-256 (64 lowercase hex
/// digits), and the face's index in it. Lists of faces are sorted and without duplicates.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SvgFace {
    pub sha256: String,
    pub face: u32,
}

/// `media.svgCheck` v2: check the SVG in `in/svg.svg`, whose BLAKE3 is `blake3` (the identity
/// the host keeps the verdict and dedupes the job under, 6D Decision 29; v1 had none; the worker
/// refuses other bytes and answers it again) and whose probe fingerprint is `fingerprint`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SvgCheckParams {
    pub fingerprint: String,
    /// The BLAKE3 (hex) of the whole input, as the host staged it.
    pub blake3: String,
    /// The faces the text is converted with, each font file in [`svg_check_font`] (the job's
    /// grant): the check refuses (`JOB_INPUT_INVALID`) a file missing or not of its SHA-256,
    /// never converting with fewer. None: text lays out nothing. Part of the verdict's key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<SvgFace>,
}

/// What a passing check answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SvgCheckResult {
    pub fingerprint: String,
    /// BLAKE3 of the bytes checked (hex): a look draws only these bytes.
    pub blake3: String,
    /// The root's size in px.
    pub size: Size,
    /// The font families usvg asked for (`svgFonts`), sorted.
    pub fonts: Vec<String>,
    /// The raster drawn: the largest any look can ask for (`fin_graphics::svg::largest_raster`).
    pub raster: Size,
    /// The faces the text was converted with (the params', sorted): what a look's listing of
    /// this pass names ([`SvgChecked::faces`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<SvgFace>,
    /// Wall time of the check inside the worker (read, pre-pass, conversion, raster).
    pub millis: u64,
    /// The worker's own resident high-water mark when it answered (`getrusage`'s `ru_maxrss`:
    /// every peak, also one the job host's 1 s sampler misses); none on Windows. Where memory is
    /// only sampled (macOS), finisherd keeps a pass only when this is at most half the sampler's
    /// limit (second review of 455bb558, B; `apps/finisherd/src/media/svg-check.ts`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_rss_bytes: Option<u64>,
}

/// `in/svg-checks.json` of a `media.look`: the passing checks of the manifest's SVG assets.
/// An SVG asset whose fingerprint is not listed (or whose bytes' BLAKE3 differs) is skipped
/// `LAYER_UNAVAILABLE {reason: svgUnchecked}`. A missing file lists nothing.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SvgChecks {
    pub version: u32,
    pub checks: Vec<SvgChecked>,
}

/// One passing check, as the look needs it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SvgChecked {
    pub fingerprint: String,
    pub blake3: String,
    /// The raster the check drew: a look's raster is at most this on each axis.
    pub raster: Size,
    /// The faces the check converted with ([`SvgCheckResult::faces`]): the look converts with
    /// those of them the project pins, never another (a pinned family whose faces are not here
    /// draws nothing, a part skip `LAYER_UNAVAILABLE {reason: svgUnchecked, why: otherFaces}`, or
    /// `facesRefused` / `faceMissing`, not retryable: `fin-workers`' `media/svgs.rs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<SvgFace>,
    /// The faces whose check of these bytes was refused and kept (`SVG_UNSAFE`, `SVG_INVALID`):
    /// a pinned family of one of them draws nothing, a part skip `LAYER_UNAVAILABLE {reason:
    /// svgUnchecked, why: facesRefused}` that a retry meets again (no check of them starts).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faces_refused: Option<SvgFacesRefused>,
}

/// A kept refusal of a faced check ([`SvgChecked::faces_refused`]): the faces it named, and the
/// refusal's code and `details.reason`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SvgFacesRefused {
    pub faces: Vec<SvgFace>,
    /// `SVG_UNSAFE` or `SVG_INVALID`.
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl SvgChecks {
    /// The check of `fingerprint`, if listed.
    pub fn of(&self, fingerprint: &str) -> Option<&SvgChecked> {
        self.checks.iter().find(|c| c.fingerprint == fingerprint)
    }
}

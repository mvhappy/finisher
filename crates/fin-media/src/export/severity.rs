//! Every skip refuses or warns an export, by one table (6E plan Decision 11; spec principle 7:
//! preview and `fin look` draw the rest, export refuses).
//!
//! The worker applies it to every frame's skips (the first refusing skip fails the job with
//! that code), and preflight to what it sees without rendering. The class is the code's alone:
//! a look that drew the layer anyway (6D's `LookSkipped.drawn`, a missing matte drawn unmasked)
//! still refuses an export, so [`of`] takes no `drawn`.

/// What a skip does to an export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// The export is refused (preflight) or fails (worker) with the skip's code.
    Refuse,
    /// The export goes on; the skip is a warning in the report.
    Warn,
}

/// The codes that only warn: a source time past its asset (the last frame holds), a colour
/// profile drawn as BT.709, an audio item stretched beyond what WSOLA does well (below 1/4
/// or above 4: it plays, at a lower quality), and NaN or ±inf source samples the mix played as
/// silence (RENDER-8).
pub const WARN: &[&str] = &[
    "SOURCE_OUT_OF_RANGE",
    "COLOUR_PROFILE_UNSUPPORTED",
    "AUDIO_STRETCH_EXTREME",
    "AUDIO_NON_FINITE",
];

/// The skip codes known to refuse (any code not in [`WARN`] refuses, these and unknown ones
/// alike; the list is what the tests and 6D's code list are checked against).
pub const REFUSE: &[&str] = &[
    "LAYER_UNAVAILABLE",
    "CODEC_UNAVAILABLE",
    "ORIGINALS_MISSING",
    "CAPTIONS_UNMEASURED",
    "MATTE_MISSING",
    "LUT_INVALID",
    "TEMPLATE_INVALID",
    "FONT_UNPINNED",
    "UNSUPPORTED_PIXEL_FORMAT",
    // 6D's other layer skips (Task 19, `tests/export_severity_6d.rs` collects them from 6D's
    // sources): a template or SVG without a passing check of its bytes, or that the check
    // refused; a picture past a limit (pixels, nodes, bytes, group memory, a caption raster);
    // a group nested too deep; an image or matte original that does not parse.
    "TEMPLATE_UNCHECKED",
    "SVG_INVALID",
    "SVG_UNSAFE",
    "MEDIA_LIMIT",
    "NESTED_CYCLE",
    "MEDIA_CORRUPT",
    "UNSUPPORTED_CONTAINER",
    // An audio effect of a kind this engine does not know (a newer model's): the mix would
    // play the item without it.
    "AUDIO_EFFECT_UNAVAILABLE",
];

/// The class of skip code `code`; an unknown code refuses.
pub fn of(code: &str) -> Severity {
    if WARN.contains(&code) {
        Severity::Warn
    } else {
        Severity::Refuse
    }
}

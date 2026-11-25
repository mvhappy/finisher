//! Captions (plan 4C Task 18, spec §5.5): splitting words into blocks by a style's rule
//! ([`blocks`]), SubRip import ([`parse_srt`]), re-timing edited text ([`align_text`]), the
//! built-in styles and safe zones builders offer (the catalogue, [`presets`]; named only as
//! `presets::…`, never re-exported here, so no render or replay path reads it by a bare name),
//! the frozen tables stored names mean ([`frozen_v1`], arch D48), a caption's effective style
//! ([`resolve_style`]), which of its words are shown ([`shown_words`]), and which captions a
//! transaction's overflow check measures ([`to_check`]).
//!
//! Evaluation-pure (Global Constraints, Determinism): exact rationals, and `f64` arithmetic
//! only.

use crate::error::CoreError;
use crate::model::{CaptionBlock, CaptionStyle, Project};
use crate::ops::util::not_found;
use crate::params::set_style;

pub(crate) mod align;
mod blocks;
mod check;
mod file;
pub mod frozen_v1;
mod lcs;
mod overflow;
pub mod presets;
mod shown;
mod srt;

pub use align::{GRID, align_text};
pub use blocks::{BlockDraft, blocks};
pub use check::{LayoutInputs, is_layout_path, is_restore, to_check, to_check_at};
pub use file::parse_style_file;
pub use overflow::{caption_request, check_overflow, measure_caption};
pub use presets::{SafeZone, area_box, safe_box};
pub use shown::{hidden_after_end, hidden_before_start, is_shown, shown_words};
pub use srt::{Srt, SrtWarning, parse_srt};

/// The most words one caption item may hold (policy, review finding #14): more is
/// `CAPTION_TOO_LONG {item, words, max, opIndex}`, on every edit that makes a caption's words
/// (`item.insert`, `caption.setText` before its text is aligned, `caption.setWords`, the
/// result of `caption.merge`).
pub const MAX_CAPTION_WORDS: usize = 5_000;

/// The prefix of the built-in styles' ids.
pub const PRESET_PREFIX: &str = "preset:";

/// The style `reference` names: a preset (`preset:<name>`, its frozen v1 values: [`frozen_v1`],
/// never the catalogue's) or a project style (`st<n>`).
pub fn style_of<'a>(project: &'a Project, reference: &str) -> Option<&'a CaptionStyle> {
    if reference.starts_with(PRESET_PREFIX) {
        frozen_v1::preset(reference)
    } else {
        project.styles.get(reference)
    }
}

/// [`style_of`], or `NOT_FOUND` (kind `style`).
pub fn find_style<'a>(
    project: &'a Project,
    reference: &str,
) -> Result<&'a CaptionStyle, CoreError> {
    style_of(project, reference).ok_or_else(|| not_found("style", reference))
}

/// The style a caption is laid out with: its style with its `overrides` applied, in path
/// order (an override of `safeZone` drops the style's copied area in the result, as a
/// `style.set` of it does: `params::set_style`). `NOT_FOUND` for a missing style; `PARAM_UNKNOWN`/`PARAM_TYPE` for an override the
/// style scope does not take (the ops refuse those before they are stored).
pub fn resolve_style(project: &Project, block: &CaptionBlock) -> Result<CaptionStyle, CoreError> {
    let mut style = find_style(project, &block.style)?.clone();
    for (path, value) in &block.overrides {
        set_style(&mut style, path, Some(value.clone()))?;
    }
    Ok(style)
}

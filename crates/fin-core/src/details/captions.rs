//! The details of the caption, style and font refusals (sub-project 4C Tasks 18–20) and of the
//! SRT import's repairs. Each takes the op and job relays (module docs of [`super`]).

use crate::details_type;

details_type! {
    /// `CAPTION_OVERFLOW` (`captions::overflow`, at the end of a transaction): a caption laid out
    /// from its pinned fonts in more lines than `maxLines` or wider than `maxWidth` px (null when
    /// the style sets no width); `missing` the code points no face maps; `opIndex` the last op
    /// that made the caption need a check.
    "CAPTION_OVERFLOW" CaptionOverflow {
        item: String,
        lines: u64,
        max_lines: u64,
        width: f64,
        missing: Vec<u32>,
        op_index: u64, base_rev: u64, tx_id: String,
    } ? { max_width: f64, line: u64, seq: u64, segment: String, job: String, asset: String, fix: String }
}

details_type! {
    /// `CAPTION_TOO_LONG` (`ops::util::caption`): a caption of more than `max` words.
    "CAPTION_TOO_LONG" CaptionTooLong {
        item: String,
        words: u64,
        max: u64,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `STYLE_IN_USE` (`style.remove`): the captions that use the style.
    "STYLE_IN_USE" StyleInUse {
        style: String,
        items: Vec<String>,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `FONT_PINNED` (`font.pin`): face `key` is pinned to file `sha256`, not `wanted`.
    "FONT_PINNED" FontPinned {
        key: String,
        sha256: String,
        wanted: String,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `FONT_IN_USE` (`font.unpin`): the styles and captions that use face `key`.
    "FONT_IN_USE" FontInUse {
        key: String,
        styles: Vec<String>,
        items: Vec<String>,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `FONT_NOT_IN_CATALOG`: what the font catalog lacks: a face `key` (with the catalog's
    /// `families` and the family's `weights`, or its `family`, `weight` and `italic`), a style
    /// of an `entry`, a `catalogVersion` other than the `requested` one, a file by `sha256`, a
    /// `script` no catalog font covers.
    "FONT_NOT_IN_CATALOG" FontNotInCatalog {} ? {
        key: String,
        families: Vec<String>,
        weights: Vec<u64>,
        family: String,
        weight: u64,
        italic: bool,
        entry: String,
        style: String,
        catalog_version: String,
        requested: String,
        sha256: String,
        script: String,
        line: u64, job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `FONT_CATALOG_INVALID` (`fin-fonts`): a catalog breaking gate `rule` at JSON pointer
    /// `path` (empty for the whole catalog); a pack's entry `id` or `family` the catalog has.
    "FONT_CATALOG_INVALID" FontCatalogInvalid {
        rule: String,
        path: String,
    } ? { id: String, family: String, job: String, asset: String, fix: String }
}

details_type! {
    /// `SRT_INVALID`: an SRT file breaking the format at `line` (1-based), or one `fin caption`
    /// cannot read as UTF-8 (`path`).
    "SRT_INVALID" SrtInvalid {} ? {
        line: u64,
        path: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `SRT_EMPTY_CUE`, a warning of the SRT import: the cue at timing `line` holds only tags
    /// and was dropped.
    "SRT_EMPTY_CUE" SrtEmptyCue {
        line: u64,
    } ? { job: String, asset: String, fix: String }
}

details_type! {
    /// `SRT_OVERLAP_TRIMMED`, a warning of the SRT import: the cue at timing `line` ended after
    /// the next started and now ends there.
    "SRT_OVERLAP_TRIMMED" SrtOverlapTrimmed {
        line: u64,
    } ? { job: String, asset: String, fix: String }
}

details_type! {
    /// `SRT_SHORT_CUE`, a warning of the SRT import: the cue at timing `line` is shorter than a
    /// frame and was dropped.
    "SRT_SHORT_CUE" SrtShortCue {
        line: u64,
    } ? { job: String, asset: String, fix: String }
}

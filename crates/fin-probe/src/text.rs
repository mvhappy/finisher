//! Text files: SVG or `.cube`, judged from the text (`Sniffed::Text`).

use std::io::{Read, Seek};
use std::path::Path;

use fin_core::CoreError;

use crate::{Probe, READ_LIMIT, lut, read_all, svg, unsupported};

/// SVG when the text's first markup is `<` and its first 64 KiB hold `<svg` (a sniff:
/// `svg.rs`), else `.cube` when its first keyword is one; anything else is not a kind (other
/// markup is refused unread: a `.cube` never starts with `<`).
pub(crate) fn probe<R: Read + Seek>(
    file: &mut R,
    size: u64,
    path: &Path,
    stage: svg::Stage<'_>,
) -> Result<Probe, CoreError> {
    // Before the sniff: a text file of white space past the limit is never read to its end.
    if size > READ_LIMIT {
        return Err(unsupported(path, "file too large"));
    }
    match svg::markup(file, path)? {
        svg::Markup::Svg => return svg::probe(file, size, path, stage),
        svg::Markup::Other => return Err(unsupported(path, "unknown file type")),
        svg::Markup::None => {}
    }
    let bytes = read_all(file, size, path)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| unsupported(path, "text is not UTF-8"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if lut::is_cube(text) {
        lut::probe(text, path)
    } else {
        Err(unsupported(path, "unknown file type"))
    }
}

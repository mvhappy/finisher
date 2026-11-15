//! SVG: a **sniff**, nothing more (6D Decision 13; owner decision 2026-11-15, Task 14 review of
//! 34c18953 B1). A text file whose first byte after white space (and a byte-order mark) is `<`,
//! and whose first 64 KiB hold `<svg` (re-review of fd583fd4, S4), is kind `svg`. fin-probe never parses XML or CSS: the pre-pass (`fin_graphics::svg::sanitise`)
//! and usvg's conversion run only inside `media.svgCheck`'s throwaway worker, whose answer gives
//! the size (`image`) and the font families. What is not an SVG after all (another root, no
//! size in px, an `<!ENTITY`) is that check's `SVG_INVALID`/`SVG_UNSAFE`.
//!
//! With a stage (`probe_svg`, `probe_with_svg`) the exact bytes are copied there from the same
//! handle the fingerprint read, in chunks (nothing is held whole): the check's input.

use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use fin_core::{AssetKind, CoreError};

use crate::{Probe, READ_LIMIT, io_error, unsupported};

/// Where an accepted SVG's bytes go.
pub type Stage<'a> = Option<&'a mut dyn Write>;

/// How far into the file `<svg` is looked for.
pub(crate) const SNIFF_BYTES: usize = 64 * 1024;

/// What a text file's first markup says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Markup {
    /// The first byte after white space (and a byte-order mark) is `<`, and `<svg` is in the
    /// first [`SNIFF_BYTES`]: kind `svg`.
    Svg,
    /// Markup that names no `<svg` there (XML, HTML, XMP): no kind.
    Other,
    /// Not markup first (a `.cube` may be).
    None,
}

/// What the text file's first [`SNIFF_BYTES`] are (read once, then the file is seeked back to
/// the start). A bounded search, no parse (6D Task 14 re-review of fd583fd4, S4: a lone `<`
/// catalogued every XML, HTML and XMP file of a `kinds: "all"` library as an SVG).
pub(crate) fn markup<R: Read + Seek>(file: &mut R, path: &Path) -> Result<Markup, CoreError> {
    let mut head = Vec::with_capacity(SNIFF_BYTES);
    file.by_ref()
        .take(SNIFF_BYTES as u64)
        .read_to_end(&mut head)
        .map_err(|e| io_error(path, &e))?;
    file.seek(SeekFrom::Start(0))
        .map_err(|e| io_error(path, &e))?;
    let body = head.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&head);
    let first = body.iter().find(|b| !b" \t\r\n\x0c".contains(b));
    Ok(match first {
        Some(b'<') if head.windows(4).any(|w| w == b"<svg") => Markup::Svg,
        Some(b'<') => Markup::Other,
        _ => Markup::None,
    })
}

/// An SVG probe: kind `svg` and nothing else (no size: the check answers it). With `stage`, the
/// file's `size` bytes are copied there; a file over [`READ_LIMIT`] is refused unread.
pub(crate) fn probe<R: Read + Seek>(
    file: &mut R,
    size: u64,
    path: &Path,
    stage: Stage<'_>,
) -> Result<Probe, CoreError> {
    if size > READ_LIMIT {
        return Err(unsupported(path, "file too large"));
    }
    if let Some(stage) = stage {
        file.seek(SeekFrom::Start(0))
            .map_err(|e| io_error(path, &e))?;
        let copied = io::copy(&mut file.take(size), stage).map_err(|e| io_error(path, &e))?;
        if copied != size {
            let e = io::Error::new(io::ErrorKind::UnexpectedEof, "the file changed while read");
            return Err(io_error(path, &e));
        }
    }
    Ok(Probe::of(AssetKind::Svg))
}

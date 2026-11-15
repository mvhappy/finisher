//! SVG: a **sniff**, nothing more (6D Decision 13; owner decision 2026-11-15, Task 14 review of
//! 34c18953 B1). A text file whose first byte after white space (and a byte-order mark) is `<`
//! is kind `svg`. fin-probe never parses XML or CSS: the pre-pass (`fin_graphics::svg::sanitise`)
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

/// Whether `head` starts, after a byte-order mark (`at_start` only) and white space, with `<`;
/// `None` when it is all white space (read on).
fn sniff(head: &[u8], at_start: bool) -> Option<bool> {
    let head = if at_start {
        head.strip_prefix(b"\xef\xbb\xbf").unwrap_or(head)
    } else {
        head
    };
    head.iter()
        .find(|b| !b" \t\r\n\x0c".contains(b))
        .map(|&b| b == b'<')
}

/// Whether the text file is an SVG by its first markup: reads up to the first byte that is not
/// white space (in 64 KiB chunks), then seeks back to the start.
pub(crate) fn is_svg<R: Read + Seek>(file: &mut R, path: &Path) -> Result<bool, CoreError> {
    let mut buf = vec![0u8; 64 * 1024];
    let mut first = true;
    let found = loop {
        let n = file.read(&mut buf).map_err(|e| io_error(path, &e))?;
        if n == 0 {
            break false;
        }
        if let Some(svg) = sniff(&buf[..n], first) {
            break svg;
        }
        first = false;
    };
    file.seek(SeekFrom::Start(0))
        .map_err(|e| io_error(path, &e))?;
    Ok(found)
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

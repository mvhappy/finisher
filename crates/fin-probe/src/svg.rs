//! SVG: a **sniff**, nothing more (6D Decision 13; owner decision 2026-11-15, Task 14 review of
//! 34c18953 B1). A text file whose first element, past white space, a byte-order mark and the
//! prolog (comments, processing instructions, a DOCTYPE), is `<svg` or `<PREFIX:svg` within its
//! first 64 KiB (re-review of fd583fd4 S4, follow-up review of 6b3cffbb) is kind `svg`.
//! fin-probe never parses XML or CSS: the pre-pass (`fin_graphics::svg::sanitise`) and usvg's
//! conversion run only inside `media.svgCheck`'s throwaway worker, whose answer gives the size
//! (`image`) and the font families. What is not an SVG after all (another root, no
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
    /// Markup whose first element, after the prolog (white space, comments, processing
    /// instructions and a DOCTYPE), is `<svg` or `<PREFIX:svg`, within the first
    /// [`SNIFF_BYTES`]: kind `svg`.
    Svg,
    /// Other markup (XML, HTML, XMP; an HTML page with an inline `<svg>`): no kind.
    Other,
    /// Not markup first (a `.cube` may be).
    None,
}

/// What the text file's first [`SNIFF_BYTES`] are (read once, then the file is seeked back to
/// the start). A bounded walk over the prolog, no parse (6D Task 14 re-review of fd583fd4, S4: a
/// lone `<` catalogued every XML, HTML and XMP file of a `kinds: "all"` library as an SVG;
/// follow-up review of 6b3cffbb: a `<svg` anywhere still took an HTML page with an icon, and
/// missed `<s:svg>`).
pub(crate) fn markup<R: Read + Seek>(file: &mut R, path: &Path) -> Result<Markup, CoreError> {
    let mut head = Vec::with_capacity(SNIFF_BYTES);
    file.by_ref()
        .take(SNIFF_BYTES as u64)
        .read_to_end(&mut head)
        .map_err(|e| io_error(path, &e))?;
    file.seek(SeekFrom::Start(0))
        .map_err(|e| io_error(path, &e))?;
    let body = head.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&head);
    Ok(first_element(body))
}

fn space(b: u8) -> bool {
    b" \t\r\n\x0c".contains(&b)
}

/// Past `pat` from `at`, or `None` when it is not in `t`.
fn past(t: &[u8], at: usize, pat: &[u8]) -> Option<usize> {
    t.get(at..)?
        .windows(pat.len())
        .position(|w| w == pat)
        .map(|i| at + i + pat.len())
}

/// Past a `<!DOCTYPE …>` from `at` (after its `<!`): quoted identifiers and an internal subset.
fn doctype(t: &[u8], mut at: usize) -> Option<usize> {
    let (mut quote, mut depth) = (None, 0u32);
    while let Some(&b) = t.get(at) {
        at += 1;
        match (quote, b) {
            (Some(q), b) if b == q => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(b),
            (None, b'[') => depth += 1,
            (None, b']') => depth = depth.saturating_sub(1),
            (None, b'>') if depth == 0 => return Some(at),
            _ => {}
        }
    }
    None
}

/// What the first element of `t` is, past its prolog.
fn first_element(t: &[u8]) -> Markup {
    let mut at = 0;
    let mut markup = false;
    loop {
        while t.get(at).copied().is_some_and(space) {
            at += 1;
        }
        let rest = &t[at.min(t.len())..];
        let next = if rest.starts_with(b"<?") {
            past(t, at + 2, b"?>")
        } else if rest.starts_with(b"<!--") {
            past(t, at + 4, b"-->")
        } else if rest.starts_with(b"<!") {
            doctype(t, at + 2)
        } else if rest.first() == Some(&b'<') {
            let name: &[u8] = &rest[1..];
            let end = name
                .iter()
                .position(|&b| space(b) || b == b'>' || b == b'/')
                .unwrap_or(name.len());
            let svg = end < name.len()
                && (&name[..end] == b"svg"
                    || name[..end]
                        .strip_suffix(b":svg")
                        .is_some_and(|p| !p.is_empty()));
            return if svg { Markup::Svg } else { Markup::Other };
        } else if markup {
            return Markup::Other;
        } else {
            return Markup::None;
        };
        markup = true;
        match next {
            Some(n) => at = n,
            None => return Markup::Other,
        }
    }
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

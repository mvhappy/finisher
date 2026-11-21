//! iTunes gapless metadata: the `iTunSMPB` freeform item (`----` with `mean`
//! `com.apple.iTunes`) of `moov/udta/meta/ilst`. Apple's tools (afconvert, Music/iTunes) write
//! no edit list; the encoder delay and padding of their AAC files are only here, as hex words:
//! a reserved one, the priming, the padding, the original length (then reserved words).
//!
//! The metadata is optional: a malformed box anywhere on the way is no `iTunSMPB`, never a
//! refused file. Only the boxes on the way are visited and only small bodies are read (cover
//! art and other items are skipped by their headers).

use std::io::{Read, Seek};

use super::child;
use super::reader::{BoxHeader, Reader};

/// The largest `mean`, `name` or `data` body read (Apple's `iTunSMPB` data is 124 bytes).
const MAX_ITEM: u64 = 1024;

/// What an `iTunSMPB` states, in samples at the track's rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Smpb {
    pub priming: u64,
    pub padding: u64,
    pub length: u64,
}

/// The `iTunSMPB` of a `moov` whose children are `moov_parts`, if one parses.
pub(super) fn smpb<R: Read + Seek>(rd: &mut Reader<R>, moov_parts: &[BoxHeader]) -> Option<Smpb> {
    let text = find(rd, moov_parts)?;
    parse(&text)
}

/// A small body (`None` past [`MAX_ITEM`] or on a read error).
fn small<R: Read + Seek>(rd: &mut Reader<R>, h: &BoxHeader) -> Option<Vec<u8>> {
    (h.body_len() <= MAX_ITEM)
        .then(|| rd.body(h).ok())
        .flatten()
}

/// The `iTunSMPB` item's `data` payload (after its type and locale).
fn find<R: Read + Seek>(rd: &mut Reader<R>, moov_parts: &[BoxHeader]) -> Option<Vec<u8>> {
    let udta = *child(moov_parts, b"udta")?;
    let parts = rd.children(udta.body, udta.end, 2).ok()?;
    let meta = *child(&parts, b"meta")?;
    // ISO's `meta` is a full box (version and flags, Apple's files); QuickTime's is not: its
    // first child (the `hdlr`) starts at once. A body too short for either holds nothing.
    if meta.body_len() < 8 {
        return None;
    }
    let mut head = [0u8; 8];
    rd.read_at(meta.body, &mut head).ok()?;
    let skip = if &head[4..8] == b"hdlr" { 0 } else { 4 };
    let parts = rd.children(meta.body + skip, meta.end, 3).ok()?;
    let ilst = *child(&parts, b"ilst")?;
    let items = rd.children(ilst.body, ilst.end, 4).ok()?;
    for item in items.iter().filter(|h| &h.kind == b"----") {
        let Ok(parts) = rd.children(item.body, item.end, 5) else {
            continue;
        };
        // `mean` and `name` are full boxes: version and flags, then the string.
        let mut string = |kind: &[u8; 4]| {
            let body = small(rd, child(&parts, kind)?)?;
            body.get(4..).map(<[u8]>::to_vec)
        };
        if string(b"mean").as_deref() != Some(b"com.apple.iTunes")
            || string(b"name").as_deref() != Some(b"iTunSMPB")
        {
            continue;
        }
        let data = small(rd, child(&parts, b"data")?)?;
        return data.get(8..).map(<[u8]>::to_vec);
    }
    None
}

/// The words of an `iTunSMPB` text: at least four hex words separated by whitespace (NULs
/// included), the priming and padding of at most 8 digits, the length of at most 16.
fn parse(text: &[u8]) -> Option<Smpb> {
    let text = std::str::from_utf8(text).ok()?;
    let mut words = text
        .split(|c: char| c.is_ascii_whitespace() || c == '\0')
        .filter(|w| !w.is_empty());
    let mut word = |max: usize| {
        let w = words.next()?;
        (w.len() <= max && w.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| u64::from_str_radix(w, 16).ok())
            .flatten()
    };
    word(8)?; // reserved
    let (priming, padding, length) = (word(8)?, word(8)?, word(16)?);
    Some(Smpb {
        priming,
        padding,
        length,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_afconverts_text() {
        let t = b" 00000000 00000840 00000040 000000000000BB80 00000000 00000000";
        assert_eq!(
            parse(t),
            Some(Smpb {
                priming: 2112,
                padding: 64,
                length: 48_000
            })
        );
        assert_eq!(parse(b"0 840 40 bb80\0").map(|s| s.length), Some(48_000));
    }

    #[test]
    fn refuses_other_text() {
        for t in [
            &b""[..],
            b" 00000000 00000840 00000040",
            b" 00000000 00000840 +0000040 000000000000BB80",
            b" 00000000 00000840 00000040 00000000000000BB80",
            b" 00000000 0x000840 00000040 000000000000BB80",
            b"\xff 00000000 00000840 00000040 000000000000BB80",
        ] {
            assert_eq!(parse(t), None, "{t:?}");
        }
    }
}

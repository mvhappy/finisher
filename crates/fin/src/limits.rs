//! The asset file limits (plan 7G Decision 10): `packages/contracts/limits.json`, compiled in,
//! the one table fin-probe (the server's check) and finisherd read too. `fin asset add|update`
//! pre-checks a file's size with it so an agent gets `ASSET_TOO_LARGE {path, size, max, kind}`
//! without a round trip; the server stays the authority (it checks again before probing or
//! copying, and decides every type this pre-check does not recognise).

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;

use fin_core::CoreError;
use serde::Deserialize;
use serde_json::json;

/// The table's JSON, as committed.
pub const JSON: &str = include_str!("../../../packages/contracts/limits.json");

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Limits {
    asset_max_bytes: BTreeMap<String, u64>,
}

static MAX: LazyLock<BTreeMap<String, u64>> = LazyLock::new(|| {
    serde_json::from_str::<Limits>(JSON)
        .expect("packages/contracts/limits.json")
        .asset_max_bytes
});

/// The smallest limit: a file no larger is within every kind's.
fn smallest() -> u64 {
    MAX.values().copied().min().unwrap_or(u64::MAX)
}

/// The kind `head` shows, for the kinds the table limits, as fin-probe's sniff names them; `None`
/// for anything else (the server decides).
fn kind_of(head: &[u8]) -> Option<&'static str> {
    let at = |i: usize, m: &[u8]| head.get(i..i + m.len()) == Some(m);
    let mp4_box = head
        .get(4..8)
        .is_some_and(|b| matches!(b, b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip"));
    let media = mp4_box
        || at(0, &[0x1A, 0x45, 0xDF, 0xA3])
        || at(0, b"RIFF") && at(8, b"WAVE")
        || at(0, b"FORM") && (at(8, b"AIFF") || at(8, b"AIFC"))
        || [&b"caff"[..], b"fLaC", b"OggS", b"ID3"]
            .iter()
            .any(|m| at(0, m));
    if media {
        return Some("media");
    }
    if at(0, b"\x89PNG\r\n\x1a\n") || at(0, &[0xFF, 0xD8, 0xFF]) || at(0, b"RIFF") && at(8, b"WEBP")
    {
        return Some("image");
    }
    if at(0, b"PK\x03\x04") {
        return Some("lottieTemplate");
    }
    let sniffed = &head[..head.len().min(16)];
    let text = !sniffed.is_empty()
        && !sniffed
            .iter()
            .any(|&b| b == 0 || (b < 0x20 && !b" \t\r\n\x0c".contains(&b)));
    let body = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
    (text && body.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'<')).then_some("svg")
}

/// `ASSET_TOO_LARGE` for `path` (resolved) when its kind's limit is below its size, as the server
/// would answer; `Ok` for anything within it or not recognised here. A file that cannot be read
/// is left to the server to report.
pub fn precheck(path: &Path) -> Result<(), CoreError> {
    let Ok(meta) = std::fs::metadata(path) else {
        return Ok(());
    };
    let size = meta.len();
    if !meta.is_file() || size <= smallest() {
        return Ok(());
    }
    let mut head = Vec::with_capacity(512);
    let read = std::fs::File::open(path).and_then(|f| f.take(512).read_to_end(&mut head));
    let Some(kind) = read.ok().and_then(|_| kind_of(&head)) else {
        return Ok(());
    };
    let max = MAX[kind];
    if size <= max {
        return Ok(());
    }
    let shown = std::fs::canonicalize(path)
        .map_or_else(|_| path.to_path_buf(), crate::paths::strip_verbatim);
    Err(CoreError::new(
        "ASSET_TOO_LARGE",
        format!("the file is {size} bytes; a {kind} asset is at most {max} bytes"),
    )
    .with_details(
        json!({ "path": shown.to_string_lossy(), "size": size, "max": max, "kind": kind }),
    )
    .with_fix(format!(
        "use a smaller file: a {kind} asset is at most {} MiB",
        max >> 20
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// fin's sniff agrees with fin-probe's for every kind it recognises, and refuses alike.
    #[test]
    fn precheck_agrees_with_the_server_check() {
        let heads: &[&[u8]] = &[
            b"\0\0\0\x18ftypisom",
            b"\x1A\x45\xDF\xA3rest",
            b"RIFF\0\0\0\0WAVEfmt ",
            b"fLaC\0\0\0\x22",
            b"OggS\0\x02",
            b"ID3\x04\0",
            b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR",
            b"\xFF\xD8\xFF\xE0",
            b"RIFF\0\0\0\0WEBPVP8 ",
            b"PK\x03\x04\x14\0",
            b"<svg xmlns='http://www.w3.org/2000/svg'>",
            b"\xEF\xBB\xBF \n<?xml version='1.0'?><svg>",
        ];
        let dir = tempfile::tempdir().unwrap();
        for (i, head) in heads.iter().enumerate() {
            let kind = kind_of(head).unwrap_or_else(|| panic!("{i}: not recognised"));
            assert_eq!(fin_probe::place::kind_of(head), Ok(kind), "{i}");
            let max = fin_probe::place::max_bytes(kind);
            let path = dir.path().join(format!("f{i}"));
            let f = std::fs::File::create(&path).unwrap();
            std::io::Write::write_all(&mut &f, head).unwrap();
            f.set_len(max + 1).unwrap();
            let ours = precheck(&path).unwrap_err();
            let theirs = fin_probe::place::check(None, &path).unwrap_err();
            assert_eq!(
                (ours.code, ours.message, ours.details, ours.fix),
                (theirs.code, theirs.message, theirs.details, theirs.fix),
                "{i}"
            );
            f.set_len(max).unwrap();
            assert!(precheck(&path).is_ok(), "{i}");
        }
        // Not recognised here: left to the server.
        assert_eq!(kind_of(b"OTTO\0\0"), None);
        assert_eq!(kind_of(b"LUT_3D_SIZE 2\n"), None);
        assert_eq!(kind_of(b"\x7fELF"), None);
    }
}

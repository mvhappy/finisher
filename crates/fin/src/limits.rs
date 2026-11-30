//! The asset file limits (plan 7G Decision 10, split by #869): `packages/contracts/limits.json`,
//! compiled in, the one table fin-probe (the server's check) and finisherd read too. `fin asset
//! add|update` pre-checks a file's size with it so an agent gets `ASSET_TOO_LARGE {path, size,
//! max, kind}` without a round trip: a placed copy's limits for a file under the `--project`
//! folder's `workspace/` (the server copies it into `assets/`), a linked file's for any other
//! (none for a media file or image). The server stays the authority: it checks again before
//! probing or copying and decides every type this pre-check does not recognise, and this table
//! is only as new as this build (spec 7 §11.1: an older `fin` may refuse what a newer server
//! accepts, never the reverse), so where `fin` cannot tell it applies the more lenient limits.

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
    placed_max_bytes: BTreeMap<String, u64>,
    /// `None`: no limit.
    linked_max_bytes: BTreeMap<String, Option<u64>>,
}

static LIMITS: LazyLock<Limits> =
    LazyLock::new(|| serde_json::from_str(JSON).expect("packages/contracts/limits.json"));

/// The limit of `kind` for a placed copy (`placed`) or a linked file; `None` for none.
fn max_of(placed: bool, kind: &str) -> Option<u64> {
    if placed {
        LIMITS.placed_max_bytes.get(kind).copied()
    } else {
        LIMITS.linked_max_bytes.get(kind).copied().flatten()
    }
}

/// The smallest limit: a file no larger is within every kind's.
fn smallest() -> u64 {
    LIMITS
        .placed_max_bytes
        .values()
        .copied()
        .min()
        .unwrap_or(u64::MAX)
}

/// Whether the server places `path` (resolved) rather than linking it: it lies under
/// `project`'s `workspace/` (both canonical). Unknown without a project: linked.
fn placed(path: &Path, project: Option<&Path>) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).map(crate::paths::strip_verbatim);
    match (project, canon(path)) {
        (Some(project), Ok(file)) => {
            canon(&project.join("workspace")).is_ok_and(|ws| file.starts_with(&ws) && file != ws)
        }
        _ => false,
    }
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

/// The project folder the pre-check reads `workspace/` under: `--project` when given, else the
/// agent session's own folder (`FIN_PROJECT_DIR`, as `agent_paths::roots` reads it), so an agent
/// session without the flag still gets the placed copy's limit before the round trip.
pub fn project_of(
    explicit: Option<&Path>,
    session: Option<std::path::PathBuf>,
) -> Option<std::path::PathBuf> {
    explicit.map(Path::to_path_buf).or(session)
}

/// `ASSET_TOO_LARGE` for `path` (resolved) when its kind's limit is below its size, as the server
/// would answer (a placed copy's limit under `project`'s `workspace/`, a linked file's
/// elsewhere); `Ok` for anything within it or not recognised here. A file that cannot be read
/// is left to the server to report.
pub fn precheck(path: &Path, project: Option<&Path>) -> Result<(), CoreError> {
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
    let Some(max) = max_of(placed(path, project), kind) else {
        return Ok(());
    };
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
    #[test]
    fn precheck_project_falls_back_to_the_session_folder() {
        let s = std::path::PathBuf::from("/s");
        assert_eq!(super::project_of(None, Some(s.clone())), Some(s.clone()));
        assert_eq!(
            super::project_of(Some(std::path::Path::new("/p")), Some(s)),
            Some("/p".into())
        );
        assert_eq!(super::project_of(None, None), None);
    }

    use super::*;

    /// fin's sniff agrees with fin-probe's for every kind it recognises, and refuses alike: a
    /// workspace file with the placed limits, any other with the linked ones (#869).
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
        let project = std::fs::canonicalize(dir.path()).unwrap();
        let ws = project.join("workspace/s1");
        std::fs::create_dir_all(&ws).unwrap();
        for (i, head) in heads.iter().enumerate() {
            let kind = kind_of(head).unwrap_or_else(|| panic!("{i}: not recognised"));
            assert_eq!(fin_probe::place::kind_of(head), Ok(kind), "{i}");
            for (folder, use_) in [
                (&ws, fin_probe::place::Use::Placed),
                (&project, fin_probe::place::Use::Linked),
            ] {
                let path = folder.join(format!("f{i}"));
                let f = std::fs::File::create(&path).unwrap();
                std::io::Write::write_all(&mut &f, head).unwrap();
                let Some(max) = fin_probe::place::max_bytes(use_, kind) else {
                    // No limit: past 4 GiB is still within it, here and at the server.
                    f.set_len((4 << 30) + 1).unwrap();
                    assert!(precheck(&path, Some(&project)).is_ok(), "{i} {use_:?}");
                    assert!(fin_probe::place::check(None, &path).is_ok(), "{i} {use_:?}");
                    drop(f);
                    std::fs::remove_file(&path).unwrap();
                    continue;
                };
                f.set_len(max + 1).unwrap();
                let ours = precheck(&path, Some(&project)).unwrap_err();
                let theirs = match use_ {
                    fin_probe::place::Use::Linked => fin_probe::place::check(None, &path),
                    fin_probe::place::Use::Placed => {
                        fin_probe::place::stage(&project, &path, &project.join(format!("stage{i}")))
                            .map(|s| fin_probe::place::Checked {
                                kind: s.kind,
                                size: s.size,
                            })
                    }
                }
                .unwrap_err();
                assert_eq!(
                    (ours.code, ours.message, ours.details, ours.fix),
                    (theirs.code, theirs.message, theirs.details, theirs.fix),
                    "{i} {use_:?}"
                );
                f.set_len(max).unwrap();
                assert!(precheck(&path, Some(&project)).is_ok(), "{i} {use_:?}");
                // NTFS reserves the length set (no sparse file): one large file at a time, or
                // two dozen of them fill a CI runner's disk (#228).
                drop(f);
                std::fs::remove_file(&path).unwrap();
            }
        }
        // Without a project fin cannot tell a workspace file: the linked (lenient) limits.
        let big = ws.join("big.mp4");
        let f = std::fs::File::create(&big).unwrap();
        std::io::Write::write_all(&mut &f, heads[0]).unwrap();
        f.set_len((2 << 30) + 1).unwrap();
        assert!(precheck(&big, None).is_ok());
        assert_eq!(
            precheck(&big, Some(&project)).unwrap_err().code,
            "ASSET_TOO_LARGE"
        );
        // Not recognised here: left to the server.
        assert_eq!(kind_of(b"OTTO\0\0"), None);
        assert_eq!(kind_of(b"LUT_3D_SIZE 2\n"), None);
        assert_eq!(kind_of(b"\x7fELF"), None);
    }
}

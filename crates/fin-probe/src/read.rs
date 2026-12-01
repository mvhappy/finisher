//! A small file's bytes, read beneath a root (`read_beneath`; arch D52, #324: the frames the
//! built-in agent loop shows a model). The open is [`crate::probe_beneath`]'s: decided on the
//! open handle (Linux `openat2` with `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS`, else one
//! `O_NOFOLLOW` open per component; Windows: no reparse point and the handle's final path
//! inside the root), never blocking on a FIFO, a regular file only.

use std::io::Read;
use std::path::Path;

use fin_core::CoreError;
use serde_json::json;

use crate::open;

fn too_large(path: &Path, max: u64) -> CoreError {
    CoreError::new("FILE_TOO_LARGE", "the file is larger than the limit")
        .with_details(json!({ "path": path.to_string_lossy(), "limit": max }))
}

/// The bytes of `path`, a regular file inside `root` (canonical) reached without a symlink, at
/// most `max` of them: `PATH_NOT_ALLOWED` (`details.reason`: `outsideRoot` or `symlink`),
/// `ASSET_UNREADABLE` (`reason: NotAFile`), `FILE_TOO_LARGE`, or the open's I/O error.
pub fn read_beneath(root: &Path, path: &Path, max: u64) -> Result<Vec<u8>, CoreError> {
    let (file, meta) = open::open_beneath(root, path).map_err(|r| r.into_core(path, Some(root)))?;
    if meta.len() > max {
        return Err(too_large(path, max));
    }
    let mut buf = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
    file.take(max.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| {
            CoreError::new("ASSET_UNREADABLE", "the file could not be read").with_details(
                json!({ "path": path.to_string_lossy(), "cause": e.kind().to_string() }),
            )
        })?;
    if buf.len() as u64 > max {
        return Err(too_large(path, max));
    }
    Ok(buf)
}

/// `path` opened for reading, a regular file inside `root` (canonical) reached without a
/// symlink, and its size: the open of [`read_beneath`] for a caller that streams the file
/// itself (8L Task 4: a file command's input copied into a job's `in/`). `PATH_NOT_ALLOWED`
/// (`details.reason`: `outsideRoot` or `symlink`), `ASSET_UNREADABLE` (`reason: NotAFile`), or
/// the open's I/O error.
pub fn open_beneath(root: &Path, path: &Path) -> Result<(std::fs::File, u64), CoreError> {
    let (file, meta) = open::open_beneath(root, path).map_err(|r| r.into_core(path, Some(root)))?;
    Ok((file, meta.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_beneath_and_refuses_links_large_files_and_folders() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        std::fs::create_dir(root.join("a")).unwrap();
        std::fs::write(root.join("a/x.png"), b"0123456789").unwrap();
        assert_eq!(
            read_beneath(&root, &root.join("a/x.png"), 10).unwrap(),
            b"0123456789"
        );
        assert_eq!(
            read_beneath(&root, &root.join("a/x.png"), 9)
                .unwrap_err()
                .code,
            "FILE_TOO_LARGE"
        );
        assert_eq!(
            read_beneath(&root, &root.join("a"), 10).unwrap_err().code,
            "ASSET_UNREADABLE"
        );
        let outside = tempfile::tempdir().unwrap();
        assert_eq!(
            read_beneath(&root, &outside.path().join("y.png"), 10)
                .unwrap_err()
                .code,
            "PATH_NOT_ALLOWED"
        );
        #[cfg(unix)]
        {
            let other = tempfile::tempdir().unwrap();
            std::fs::write(other.path().join("y.png"), b"y").unwrap();
            std::os::unix::fs::symlink(other.path(), root.join("link")).unwrap();
            let e = read_beneath(&root, &root.join("link/y.png"), 10).unwrap_err();
            assert_eq!(
                (e.code.as_str(), e.details["reason"].as_str()),
                ("PATH_NOT_ALLOWED", Some("symlink"))
            );
            // A FIFO is refused, never waited on.
            let fifo = root.join("a/f.png");
            assert!(
                std::process::Command::new("mkfifo")
                    .arg(&fifo)
                    .status()
                    .unwrap()
                    .success()
            );
            assert_eq!(
                read_beneath(&root, &fifo, 10).unwrap_err().code,
                "ASSET_UNREADABLE"
            );
        }
    }
}

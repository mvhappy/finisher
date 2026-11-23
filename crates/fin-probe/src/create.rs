//! A small file created beneath a root (`create_beneath`; the write twin of
//! [`crate::read::read_beneath`], arch D52, #324: the notes `finisherd` writes into a session's
//! workspace, a folder the sandboxed session can change under it). The parent folder is opened
//! as [`crate::read::read_beneath`] opens a file, decided on the handle (Linux `openat2` with
//! `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS`, else one `O_NOFOLLOW` open per component; Windows: no
//! reparse point and the handle's final path inside the root), and the file is created in that
//! open folder exclusively: a file or link already at the name is never followed or overwritten.
//!
//! On Windows the file is created by its full path (there is no `openat`): a folder swapped for
//! a junction after the folder was opened leaves an empty file where it leads, refused before a
//! byte is written.

use std::io::{self, Write};
use std::path::{Component, Path};

use fin_core::CoreError;
use serde_json::json;

use crate::io_error;
use crate::open::{self, Refused};

fn refusal(r: Refused, root: &Path, path: &Path) -> CoreError {
    match r {
        Refused::Io(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            CoreError::new("ALREADY_EXISTS", "a file or link is already at the path")
                .with_details(json!({ "path": path.to_string_lossy() }))
                .with_fix("create the file under another name")
        }
        Refused::Io(e) => io_error(path, &e),
        Refused::NotAFile => refusal(Refused::Outside("notAFolder"), root, path),
        // The path as given, never canonicalised: a symlink's target is not reported.
        Refused::Outside(reason) => CoreError::new(
            "PATH_NOT_ALLOWED",
            "the path is not inside the allowed folder, or is reached through a symlink",
        )
        .with_details(json!({
            "path": path.to_string_lossy(),
            "root": root.to_string_lossy(),
            "reason": reason,
        }))
        .with_fix("use a path inside the folder, reached through plain folders only"),
    }
}

/// Creates `path` (`root` joined with plain components; `root` canonical) holding `bytes`, owner
/// only. Its parent folder must exist, reached from `root` without a symlink. Otherwise:
/// `ALREADY_EXISTS` (a file or link at the name, left as it is), `PATH_NOT_ALLOWED`
/// (`details.reason`: `outsideRoot`, `symlink` or `notAFolder`), or the open's or write's I/O
/// error (`ASSET_NOT_FOUND` for a missing folder).
pub fn create_beneath(root: &Path, path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    let refuse = |r: Refused| refusal(r, root, path);
    let rel = path
        .strip_prefix(root)
        .map_err(|_| refuse(Refused::Outside("outsideRoot")))?;
    if rel.as_os_str().is_empty() || !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(refuse(Refused::Outside("outsideRoot")));
    }
    let parent = rel.parent().unwrap_or(Path::new(""));
    let dir = open::open_folder_beneath(root, parent).map_err(refuse)?;
    let mut file = open::create_in(&dir, path).map_err(refuse)?;
    file.write_all(bytes).map_err(|e| io_error(path, &e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(r: Result<(), CoreError>) -> (String, Option<String>) {
        let e = r.unwrap_err();
        let reason = e.details["reason"].as_str().map(str::to_owned);
        (e.code, reason)
    }

    #[test]
    fn creates_exclusively_beneath_the_root() {
        let t = tempfile::tempdir().unwrap();
        // The plain canonical form, as `finisherd` passes its roots (Node's `realpath`): below a
        // Windows verbatim root (`\\?\C:\…`) `join` resolves `a/../x.md` to `x.md` itself (#490).
        let root = dunce::canonicalize(t.path()).unwrap();
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        create_beneath(&root, &root.join("a/b/n.md"), b"note").unwrap();
        assert_eq!(std::fs::read(root.join("a/b/n.md")).unwrap(), b"note");
        create_beneath(&root, &root.join("top.md"), b"t").unwrap();
        assert_eq!(std::fs::read(root.join("top.md")).unwrap(), b"t");
        // An existing name is never overwritten.
        let again = create_beneath(&root, &root.join("a/b/n.md"), b"other");
        assert_eq!(code(again).0, "ALREADY_EXISTS");
        assert_eq!(std::fs::read(root.join("a/b/n.md")).unwrap(), b"note");
        // Outside the root, `..`, the root itself; a missing folder; a file as a folder.
        let outside = tempfile::tempdir().unwrap();
        for p in [
            outside.path().join("x.md"),
            root.join("a/../x.md"),
            root.clone(),
        ] {
            assert_eq!(
                code(create_beneath(&root, &p, b"x")).0,
                "PATH_NOT_ALLOWED",
                "{p:?}"
            );
        }
        assert_eq!(
            code(create_beneath(&root, &root.join("none/x.md"), b"x")).0,
            "ASSET_NOT_FOUND"
        );
        let through = create_beneath(&root, &root.join("top.md/x.md"), b"x");
        assert_eq!(
            code(through),
            ("PATH_NOT_ALLOWED".into(), Some("notAFolder".into()))
        );
    }

    /// The twin of `the_walk_refuses_symlinks_at_every_level`: a link at the root, at a folder
    /// on the way, at the parent or at the name creates nothing where it leads.
    #[cfg(unix)]
    #[test]
    fn create_beneath_refuses_a_link_at_every_level() {
        use std::os::unix::fs::symlink;
        let t = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(t.path()).unwrap();
        let root = base.join("root");
        let elsewhere = base.join("elsewhere");
        std::fs::create_dir_all(root.join("ws/notes")).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        symlink(&elsewhere, root.join("wslink")).unwrap();
        symlink(&elsewhere, root.join("ws/notelink")).unwrap();
        symlink(elsewhere.join("planted.md"), root.join("ws/notes/0001.md")).unwrap();
        symlink(&root, base.join("rootlink")).unwrap();
        let symlinked = Some("symlink".to_owned());
        for (r, p) in [
            (root.clone(), root.join("wslink/notes/0001.md")),
            (root.clone(), root.join("ws/notelink/0001.md")),
            (
                base.join("rootlink"),
                base.join("rootlink/ws/notes/0002.md"),
            ),
        ] {
            let got = code(create_beneath(&r, &p, b"x"));
            assert_eq!(got, ("PATH_NOT_ALLOWED".into(), symlinked.clone()), "{p:?}");
        }
        // A link at the name (dangling here) is an existing name, never followed.
        let at_name = create_beneath(&root, &root.join("ws/notes/0001.md"), b"x");
        assert_eq!(code(at_name).0, "ALREADY_EXISTS");
        assert_eq!(
            std::fs::read_dir(&elsewhere).unwrap().count(),
            0,
            "nothing created through a link"
        );
        // The walk (no openat2) refuses the same links on the way.
        let dir = std::fs::File::open(&root).unwrap();
        for rel in ["wslink/notes", "ws/notelink"] {
            let got = open::walk_for_test(&dir, Path::new(rel));
            assert!(
                matches!(got, Err(Refused::Outside("symlink"))),
                "{rel}: {got:?}"
            );
        }
    }
}

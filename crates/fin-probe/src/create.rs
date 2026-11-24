//! A small file created beneath a root (`create_beneath`; the write twin of
//! [`crate::read::read_beneath`], arch D52, #324: the notes `finisherd` writes into a session's
//! workspace, a folder the sandboxed session can change under it). The parent folder is reached
//! from the root's handle one folder at a time, each opened relative to the one before as a folder
//! only and never through a link or reparse point (`openat(O_DIRECTORY | O_NOFOLLOW)`; Windows
//! `NtCreateFile` with the folder as `RootDirectory`), and the file is created in that open
//! folder exclusively: a file or link already at the name is never followed or overwritten.
//!
//! No path is looked up again from anywhere but the root, so a folder swapped for a link or
//! junction after it was opened, or between [`mkdir_beneath`] making the folders and the write
//! (#396, review B2: a junction at `workspace` on Windows), leaves nothing where the link leads.
//! [`mkdir_beneath`] makes the folders the same way, one name at a time from the root's handle.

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
    let rel = beneath(root, path).map_err(refuse)?;
    let parent = rel.parent().unwrap_or(Path::new(""));
    let dir = open::open_folder_beneath(root, parent).map_err(refuse)?;
    let mut file = open::create_in(&dir, path).map_err(refuse)?;
    file.write_all(bytes).map_err(|e| io_error(path, &e))
}

/// `path` below `root`: plain components, at least one.
fn beneath<'a>(root: &Path, path: &'a Path) -> Result<&'a Path, Refused> {
    let rel = path
        .strip_prefix(root)
        .map_err(|_| Refused::Outside("outsideRoot"))?;
    if rel.as_os_str().is_empty() || !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(Refused::Outside("outsideRoot"));
    }
    Ok(rel)
}

/// Makes the folder `path` (`root` joined with plain components; `root` canonical) and the
/// folders on the way, owner-only, each one made relative to its parent's open handle from the
/// root's and opened without following a link (the folder twin of [`create_beneath`], #396).
/// An existing folder is kept. Otherwise `PATH_NOT_ALLOWED` (`details.reason`: `outsideRoot`,
/// `symlink` or `notAFolder`), or the I/O error: nothing is made where a link leads.
pub fn mkdir_beneath(root: &Path, path: &Path) -> Result<(), CoreError> {
    let refuse = |r: Refused| refusal(r, root, path);
    let rel = beneath(root, path).map_err(refuse)?;
    let mut dir = open::open_folder_beneath(root, Path::new("")).map_err(refuse)?;
    for name in rel.iter() {
        dir = open::mkdir_in(&dir, name).map_err(refuse)?;
    }
    Ok(())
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

    #[test]
    fn mkdir_beneath_makes_the_folders_and_keeps_existing_ones() {
        let t = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(t.path()).unwrap();
        mkdir_beneath(&root, &root.join("ws/s1/notes")).unwrap();
        assert!(root.join("ws/s1/notes").is_dir());
        mkdir_beneath(&root, &root.join("ws/s1/notes")).unwrap();
        std::fs::write(root.join("ws/file"), b"x").unwrap();
        let file = mkdir_beneath(&root, &root.join("ws/file/notes"));
        assert_eq!(
            code(file),
            ("PATH_NOT_ALLOWED".into(), Some("notAFolder".into()))
        );
        let outside = tempfile::tempdir().unwrap();
        for p in [outside.path().join("d"), root.join("ws/../d"), root.clone()] {
            assert_eq!(
                code(mkdir_beneath(&root, &p)).0,
                "PATH_NOT_ALLOWED",
                "{p:?}"
            );
        }
    }

    /// #396: a link at the root, on the way or at the last name makes nothing where it leads.
    #[cfg(unix)]
    #[test]
    fn mkdir_beneath_refuses_a_link_at_every_level() {
        use std::os::unix::fs::symlink;
        let t = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(t.path()).unwrap();
        let (root, elsewhere) = (base.join("root"), base.join("elsewhere"));
        std::fs::create_dir_all(root.join("ws")).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        symlink(&elsewhere, root.join("wslink")).unwrap();
        symlink(&elsewhere, root.join("ws/s1")).unwrap();
        symlink(&root, base.join("rootlink")).unwrap();
        for (r, p) in [
            (root.clone(), root.join("wslink/s1/notes")),
            (root.clone(), root.join("ws/s1/notes")),
            (root.clone(), root.join("ws/s1")),
            (base.join("rootlink"), base.join("rootlink/ws/s2/notes")),
        ] {
            let got = code(mkdir_beneath(&r, &p));
            assert_eq!(
                got,
                ("PATH_NOT_ALLOWED".into(), Some("symlink".into())),
                "{p:?}"
            );
        }
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
    }

    /// #396: each name is made relative to its parent's open handle. A parent swapped for a
    /// link after it was opened (the session's own folder, under it) gets the new folder or file
    /// in the folder the handle holds, never where the link leads.
    #[cfg(unix)]
    #[test]
    fn a_folder_swapped_after_its_handle_was_opened_gets_nothing_outside() {
        use std::os::unix::fs::symlink;
        let t = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(t.path()).unwrap();
        let (root, elsewhere) = (base.join("root"), base.join("elsewhere"));
        std::fs::create_dir_all(root.join("ws/s1")).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        let held = open::open_folder_beneath(&root, Path::new("ws/s1")).unwrap();
        std::fs::rename(root.join("ws/s1"), root.join("ws/moved")).unwrap();
        symlink(&elsewhere, root.join("ws/s1")).unwrap();
        let notes = open::mkdir_in(&held, std::ffi::OsStr::new("notes")).unwrap();
        open::create_in(&notes, &root.join("ws/s1/notes/0001.md")).unwrap();
        assert!(root.join("ws/moved/notes/0001.md").is_file());
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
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

    /// #396 (review B2): the note's file is reached from the project root's handle, one folder
    /// handle at a time, as its folder was made. `workspace` swapped for a link between the
    /// folder's creation and the write (to a tree with the same names) gets nothing there.
    #[cfg(unix)]
    #[test]
    fn workspace_swapped_between_mkdir_and_write_writes_nothing_outside() {
        use std::os::unix::fs::symlink;
        let t = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(t.path()).unwrap();
        let (root, elsewhere) = (base.join("root"), base.join("elsewhere"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(elsewhere.join("s1/notes")).unwrap();
        let note = root.join("workspace/s1/notes/0001.md");
        mkdir_beneath(&root, &root.join("workspace/s1/notes")).unwrap();
        std::fs::rename(root.join("workspace"), root.join("moved")).unwrap();
        symlink(&elsewhere, root.join("workspace")).unwrap();
        assert_eq!(
            code(create_beneath(&root, &note, b"x")),
            ("PATH_NOT_ALLOWED".into(), Some("symlink".into()))
        );
        assert_eq!(
            std::fs::read_dir(elsewhere.join("s1/notes"))
                .unwrap()
                .count(),
            0
        );
        assert_eq!(
            std::fs::read_dir(root.join("moved/s1/notes"))
                .unwrap()
                .count(),
            0
        );
    }

    /// The Windows twin: a junction at `workspace` (made with `mklink /J`) between the folder's
    /// creation and the write. Compile-checked on Linux (`--target x86_64-pc-windows-gnu`).
    #[cfg(windows)]
    #[test]
    fn workspace_junction_between_mkdir_and_write_writes_nothing_outside() {
        let t = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(t.path()).unwrap();
        let (root, elsewhere) = (base.join("root"), base.join("elsewhere"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(elsewhere.join("s1/notes")).unwrap();
        let note = root
            .join("workspace")
            .join("s1")
            .join("notes")
            .join("0001.md");
        mkdir_beneath(&root, &root.join("workspace").join("s1").join("notes")).unwrap();
        std::fs::rename(root.join("workspace"), root.join("moved")).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(root.join("workspace"))
            .arg(&elsewhere)
            .output()
            .unwrap();
        assert!(
            made.status.success(),
            "{}",
            String::from_utf8_lossy(&made.stderr)
        );
        assert_eq!(
            code(create_beneath(&root, &note, b"x")),
            ("PATH_NOT_ALLOWED".into(), Some("symlink".into()))
        );
        assert_eq!(
            std::fs::read_dir(elsewhere.join("s1").join("notes"))
                .unwrap()
                .count(),
            0
        );
        // And `mkdir_beneath` through the junction makes nothing there either.
        let again = mkdir_beneath(&root, &root.join("workspace").join("s2"));
        assert_eq!(code(again).0, "PATH_NOT_ALLOWED");
        assert!(!elsewhere.join("s2").exists());
    }

    /// Review should-fix (b): an existing entry is opened as a folder only, so a regular file
    /// the server cannot read (mode 0) is `notAFolder`, not the open's `EACCES`; a link is still
    /// `symlink`.
    #[cfg(unix)]
    #[test]
    fn an_unreadable_file_on_the_way_is_not_a_folder() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let t = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(t.path()).unwrap();
        std::fs::create_dir_all(root.join("ws")).unwrap();
        std::fs::write(root.join("ws/s1"), b"x").unwrap();
        std::fs::set_permissions(root.join("ws/s1"), std::fs::Permissions::from_mode(0o000))
            .unwrap();
        symlink(root.join("ws/s1"), root.join("ws/s2")).unwrap();
        for (name, reason) in [("s1", "notAFolder"), ("s2", "symlink")] {
            for p in [
                root.join("ws").join(name),
                root.join("ws").join(name).join("notes"),
            ] {
                let got = code(mkdir_beneath(&root, &p));
                assert_eq!(
                    got,
                    ("PATH_NOT_ALLOWED".into(), Some(reason.into())),
                    "{p:?}"
                );
                let made = code(create_beneath(&root, &p.join("0001.md"), b"x"));
                assert_eq!(
                    made,
                    ("PATH_NOT_ALLOWED".into(), Some(reason.into())),
                    "{p:?}"
                );
            }
        }
    }
}

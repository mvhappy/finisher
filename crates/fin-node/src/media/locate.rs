//! Where an asset's stored path leads (6E Task 7b containment re-check): the one lookup of an
//! original or a font file for the job manifests (`inputs`) and the render facts (`facts`), so
//! a render's facts and its worker's grant agree.
//!
//! - **Relative, no link on the way** (inside the project folder): walked one component at a
//!   time from the project folder's handle, each stat'd in its parent's handle and opened by
//!   name from it, never following a link; no content check. `..` is taken lexically (never
//!   through the folder it names) and above the folder is [`ESCAPES`]; a directory whose own
//!   attributes say its listing is not local is [`CLOUD_ONLY`] and is never opened, since a
//!   lookup inside it would populate it (5D Decision 13).
//! - **Relative through a link** (a linked footage folder is common) and **absolute** (the user
//!   added the file from where it is): resolved following links (macOS `/var`, `/tmp`, a
//!   symlinked home or volume are normal there), the resolved directory checked for a non-local
//!   listing, and the file looked up by name in it without following a link ([`Located::verify`]).
//!   Their containment is their content: the caller requires the fast fingerprint (media) or the
//!   SHA-256 (fonts) read through the opened handle, which a crafted project cannot forge for a
//!   file it has not read, and refuses a size-0 file (a `/proc`-style file's fingerprint is its
//!   size and mtime alone).
//!
//! The file found is opened only through `fin_library::open_for_read` from the same root and
//! chain with the stat's facts ([`Located::expect`]), which checks the handle's identity
//! against them: the grant's `Expect` is the handle's. Before any of it, the process's dataless
//! materialisation is off ([`deny_dataless`]), so a lookup the checks miss fails on macOS
//! instead of downloading.

use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, OnceLock};

use fin_core::CoreError;
use fin_library::RawRel;
use fin_library::placeholder::attrs_of;
use fin_library::source::{NativeSource, RawEntry, Source};
use fin_library::types::{EntryType, Expect, OpenError};
use serde_json::json;

/// A stored relative path that climbs out of the project folder (or a root or drive prefix on
/// a path that is not absolute: `\x`, `C:x` on Windows).
pub const ESCAPES: &str = "escapes";
/// A component of a relative path, the file included, is a link (on Windows any name
/// surrogate: a symlink or a junction). It is never followed.
pub const LINK: &str = "link";
/// A file whose facts or content are not what the model says (an absolute media original whose
/// fast fingerprint is not the model's; a file that moved between its stat and its open).
pub const CHANGED: &str = "changed";
/// A directory on the way whose listing is not local, or a placeholder file a job may not read.
pub const CLOUD_ONLY: &str = "cloudOnly";
/// The file could not be read (or the dataless policy could not be set).
pub const IO: &str = "io";
/// The location names a library or linked folder this server has no folder for
/// (`super::roots`, `ASSET_ROOT_UNMAPPED`): offline, root not mapped.
pub const UNMAPPED: &str = "unmapped";

/// Where a stored path leads.
pub struct Located {
    /// The folder the file is looked up from (the project folder; for an absolute path its
    /// resolved directory) and the raw chain below it, for `fin_library::open_for_read`.
    pub root: PathBuf,
    pub rel: RawRel,
    /// The file's path as a manifest names it: `root` joined with the chain.
    pub path: PathBuf,
    /// Whether the file was reached by resolving links (an absolute path, or a relative one
    /// whose walk met a link): the caller then checks its content.
    pub verify: bool,
    /// The file's entry in its directory's handle, `None` when the name is not there (a sync
    /// client's stub may stand for it: the opener tells).
    pub leaf: Option<RawEntry>,
}

impl Located {
    /// The opener's expectations of the file found: its stat, with its device so a nested
    /// mount below the root is crossed and checked.
    pub fn expect(&self) -> Option<Expect> {
        self.leaf.as_ref().map(|e| Expect {
            size: e.size,
            mtime_ns: e.mtime_ns,
            file_id: e.file_id.clone(),
            dev: e.dev.clone(),
        })
    }
}

/// Finds `stored` (module docs). `Err(Some(reason))`: refused; `Err(None)`: no regular file can
/// be there (a directory on the way is missing or is not one, the name is a directory or a
/// special file, or is not UTF-8, which a manifest cannot carry).
pub fn locate(project_dir: &Path, stored: &str) -> Result<Located, Option<&'static str>> {
    let p = Path::new(stored);
    if p.is_absolute() {
        let (root, names) = resolved(p)?;
        return walk(root, names, true);
    }
    let names = lexical(p)?;
    match walk(project_dir.to_path_buf(), names.clone(), false) {
        // A link on the way: the path is resolved and its content checked, as an absolute
        // one's is (a `..` above the folder was refused before anything was looked up).
        Err(Some(LINK)) => {
            let mut joined = project_dir.to_path_buf();
            joined.extend(&names);
            let (root, names) = resolved(&joined)?;
            walk(root, names, true)
        }
        found => found,
    }
}

/// The strict walk of `names` from `root` (module docs).
fn walk(root: PathBuf, names: Vec<String>, verify: bool) -> Result<Located, Option<&'static str>> {
    let (leaf, parents) = names.split_last().ok_or(None)?;
    let src = source(&root).map_err(|_| None)?;
    let mut dir = src.open_dir(&RawRel::root()).map_err(|_| None)?;
    for name in parents {
        match src.stat_child(&dir, name.as_bytes()) {
            Ok(Some(e)) if e.entry_type == EntryType::Symlink => return Err(Some(LINK)),
            Ok(Some(e)) if e.entry_type == EntryType::Dir => {
                if attrs_of(EntryType::Dir, e.attrs).is_some() {
                    return Err(Some(CLOUD_ONLY));
                }
            }
            _ => return Err(None),
        }
        // By name from the parent's handle, following no link: one swapped in since the stat
        // fails here.
        dir = src.open_child(&dir, name.as_bytes()).map_err(|_| None)?;
    }
    let leaf = match src.stat_child(&dir, leaf.as_bytes()) {
        Ok(Some(e)) if e.entry_type == EntryType::Symlink => return Err(Some(LINK)),
        Ok(Some(e)) if e.entry_type == EntryType::File => Some(e),
        Ok(None) => None,
        _ => return Err(None),
    };
    let rel =
        RawRel::new(names.iter().map(|n| n.as_bytes().to_vec()).collect()).map_err(|_| None)?;
    let mut path = root.clone();
    path.extend(&names);
    path.to_str().ok_or(None)?;
    Ok(Located {
        root,
        rel,
        path,
        verify,
        leaf,
    })
}

/// An opener refusal as a manifest's `refused` (`None`: nothing is there).
pub fn refusal(e: &OpenError) -> Option<&'static str> {
    match e {
        OpenError::NotFound => None,
        OpenError::NameSurrogate => Some(LINK),
        OpenError::CloudOnly => Some(CLOUD_ONLY),
        OpenError::Escapes => Some(ESCAPES),
        // The file moved between its stat and its open (6A's `changed`).
        OpenError::Changed => Some(CHANGED),
        OpenError::Io(_) => Some(IO),
    }
}

/// Turns the process's dataless materialisation off, once (5D Decision 6; a no-op off macOS),
/// before any original is looked up. A process where it cannot be turned off opens no
/// original: `IO_ERROR`.
pub fn deny_dataless() -> Result<(), CoreError> {
    static DENIED: OnceLock<Result<(), String>> = OnceLock::new();
    DENIED
        .get_or_init(|| {
            fin_library::process::deny_dataless_materialisation().map_err(|e| e.to_string())
        })
        .clone()
        .map_err(|e| {
            CoreError::new(
                "IO_ERROR",
                format!("dataless materialisation cannot be turned off: {e}"),
            )
            .with_details(json!({ "reason": "datalessPolicy" }))
        })
}

/// A relative path's components, `.` dropped and `..` taken lexically.
fn lexical(p: &Path) -> Result<Vec<String>, Option<&'static str>> {
    let mut names = Vec::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::Normal(n) => names.push(n.to_str().ok_or(None)?.to_owned()),
            Component::ParentDir if names.pop().is_some() => {}
            _ => return Err(Some(ESCAPES)),
        }
    }
    Ok(names)
}

/// A path's resolved directory and the name looked up in it. The stored directory's own entry
/// is checked first, then the whole path is resolved (a link at the leaf leads to its target),
/// then the resolved directory's entry is checked: a non-local listing is never looked into. A
/// name that is not there (or a link that leads nowhere) is looked up in the resolved
/// directory, where a dangling link is [`LINK`] and a stub can be told from nothing. Callers
/// have set the dataless policy first ([`deny_dataless`]).
// The one place an original's path is resolved with `std::fs` (`scripts/clippy-allow.json`):
// an absolute original is the user's file wherever it is, and its content is checked through
// the handle opened below the resolved directory.
#[allow(clippy::disallowed_methods)]
fn resolved(p: &Path) -> Result<(PathBuf, Vec<String>), Option<&'static str>> {
    let (Some(dir), Some(name)) = (p.parent(), p.file_name()) else {
        return Err(None);
    };
    check_dir(dir)?;
    let real = match std::fs::canonicalize(p) {
        Ok(real) => real,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::canonicalize(dir).map_err(|_| None)?.join(name)
        }
        Err(_) => return Err(None),
    };
    let real = strip_verbatim(real);
    let (Some(root), Some(leaf)) = (real.parent(), real.file_name()) else {
        return Err(None);
    };
    // The folder the file is looked up in is the resolved one: checked too.
    check_dir(root)?;
    Ok((
        root.to_path_buf(),
        vec![leaf.to_str().ok_or(None)?.to_owned()],
    ))
}

/// `dir` as its own parent lists it, before anything inside it is looked up: a directory whose
/// listing is not local is [`CLOUD_ONLY`]; a name that is gone or not a directory has no file.
/// A link, the filesystem root or a parent that cannot be read is left to the resolution.
fn check_dir(dir: &Path) -> Result<(), Option<&'static str>> {
    let (Some(up), Some(name)) = (dir.parent(), dir.file_name().and_then(|n| n.to_str())) else {
        return Ok(());
    };
    let Ok(src) = source(up) else {
        return Ok(());
    };
    let Ok(root) = src.open_dir(&RawRel::root()) else {
        return Ok(());
    };
    match src.stat_child(&root, name.as_bytes()) {
        Ok(None) => Err(None),
        Ok(Some(e)) => match e.entry_type {
            EntryType::Dir if attrs_of(EntryType::Dir, e.attrs).is_some() => Err(Some(CLOUD_ONLY)),
            EntryType::Dir | EntryType::Symlink => Ok(()),
            _ => Err(None),
        },
        Err(_) => Ok(()),
    }
}

/// Windows' canonical form carries a `\\?\` prefix that the rest of Finisher's paths do not.
fn strip_verbatim(p: PathBuf) -> PathBuf {
    if !cfg!(windows) {
        return p;
    }
    let s = p.to_string_lossy();
    if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    match s.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => p,
    }
}

/// The native source of `dir`, behind the library's test overlay in test builds (which marks
/// real files as placeholders, plan 5D Task 4).
pub fn source(dir: &Path) -> std::io::Result<Arc<dyn Source>> {
    let native: Arc<dyn Source> = Arc::new(NativeSource::new(dir));
    #[cfg(feature = "test-hooks")]
    {
        fin_library::overlay::wrap(dir, native)
    }
    #[cfg(not(feature = "test-hooks"))]
    {
        Ok(native)
    }
}

#[cfg(test)]
mod tests {
    use super::{CHANGED, ESCAPES, IO, LINK, lexical, locate, refusal};
    use fin_library::types::OpenError;
    use std::path::Path;

    #[test]
    fn relative_paths_are_taken_lexically_and_may_not_climb_out() {
        let names = |p: &str| lexical(Path::new(p));
        assert_eq!(
            names("media/a.mov"),
            Ok(vec!["media".into(), "a.mov".into()])
        );
        assert_eq!(names("./a.mov"), Ok(vec!["a.mov".into()]));
        assert_eq!(names("media/../a.mov"), Ok(vec!["a.mov".into()]));
        for p in ["../a.mov", "media/../../a.mov", ".."] {
            assert_eq!(names(p), Err(Some(ESCAPES)), "{p}");
        }
    }

    #[test]
    fn opener_refusals_name_their_reason() {
        assert_eq!(
            refusal(&OpenError::Io(std::io::Error::other("x"))),
            Some(IO)
        );
        assert_eq!(refusal(&OpenError::Changed), Some(CHANGED));
        assert_eq!(refusal(&OpenError::NameSurrogate), Some(LINK));
        assert_eq!(refusal(&OpenError::NotFound), None);
    }

    #[test]
    fn a_relative_stored_path_takes_the_platform_separator() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("assets").join("rel.mp4"), b"x").unwrap();
        let found = locate(&dir, "assets/rel.mp4").ok().unwrap();
        assert_eq!(
            found.path.to_str(),
            dir.join("assets").join("rel.mp4").to_str()
        );
    }
}

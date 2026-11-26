//! [`FolderKey`]: a file's name in the project folder, relative to it.
//!
//! UTF-8 segments joined by `/`; no segment is empty, `.` or `..`, and none holds a `\` or a
//! NUL. The empty key is the folder itself ([`FolderKey::root`]). The constructors name the
//! places the store uses, so `.finisher` is spelled here only.

use std::fmt;
use std::path::{Path, PathBuf};

/// The project folder's Finisher directory.
const DOT: &str = ".finisher";

/// A validated name relative to the project folder (module docs).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FolderKey(String);

/// Why a name is not a [`FolderKey`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyError(String);

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} is not a project-folder key", self.0)
    }
}

impl std::error::Error for KeyError {}

impl From<KeyError> for crate::StoreError {
    fn from(e: KeyError) -> Self {
        crate::StoreError::Core(fin_core::CoreError::new("IO_ERROR", e.to_string()))
    }
}

impl From<KeyError> for std::io::Error {
    fn from(e: KeyError) -> Self {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, e)
    }
}

/// Whether `s` is one valid segment.
fn segment_ok(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && !s.contains(['/', '\\', '\0'])
}

impl FolderKey {
    /// `s` as a key: one or more valid segments joined by `/`.
    pub fn parse(s: &str) -> Result<FolderKey, KeyError> {
        if s.split('/').all(segment_ok) {
            Ok(FolderKey(s.to_owned()))
        } else {
            Err(KeyError(s.to_owned()))
        }
    }

    /// The project folder itself.
    pub fn root() -> FolderKey {
        FolderKey(String::new())
    }

    /// `finisher.project.json`.
    pub fn project_file() -> FolderKey {
        FolderKey(crate::paths::PROJECT_FILE.to_owned())
    }

    /// `.finisher`.
    pub fn dot() -> FolderKey {
        FolderKey(DOT.to_owned())
    }

    /// `.finisher/segments`.
    pub fn segments_root() -> FolderKey {
        FolderKey(format!("{DOT}/segments"))
    }

    /// `.finisher/segments/<branch>`.
    pub fn segments(branch: &str) -> Result<FolderKey, KeyError> {
        FolderKey::segments_root().child(branch)
    }

    /// `.finisher/snapshots`.
    pub fn snapshots_root() -> FolderKey {
        FolderKey(format!("{DOT}/snapshots"))
    }

    /// `.finisher/snapshots/<branch>`.
    pub fn snapshots(branch: &str) -> Result<FolderKey, KeyError> {
        FolderKey::snapshots_root().child(branch)
    }

    /// `.finisher/compaction`.
    pub fn compaction() -> FolderKey {
        FolderKey(format!("{DOT}/compaction"))
    }

    /// `.finisher/devices` (`crate::devices::claims::DIR`).
    pub fn devices() -> FolderKey {
        FolderKey(format!("{DOT}/{}", crate::devices::claims::DIR))
    }

    /// `.finisher/leases` (the per-branch lease files, `crate::lease::names::LEASES_DIR`):
    /// listed by the scan only (the lease reads and writes its own files).
    pub fn leases() -> FolderKey {
        FolderKey(format!("{DOT}/{}", crate::lease::names::LEASES_DIR))
    }

    /// `name` (one segment) in this directory.
    pub fn child(&self, name: &str) -> Result<FolderKey, KeyError> {
        if !segment_ok(name) {
            return Err(KeyError(name.to_owned()));
        }
        Ok(FolderKey(if self.0.is_empty() {
            name.to_owned()
        } else {
            format!("{}/{name}", self.0)
        }))
    }

    /// The directory holding this key; `None` for the root.
    pub fn parent(&self) -> Option<FolderKey> {
        if self.0.is_empty() {
            return None;
        }
        Some(FolderKey(
            self.0
                .rsplit_once('/')
                .map_or("", |(dir, _)| dir)
                .to_owned(),
        ))
    }

    /// The last segment; `None` for the root.
    pub fn name(&self) -> Option<&str> {
        self.segments_iter().last()
    }

    /// The segments, outermost first (none for the root).
    pub fn segments_iter(&self) -> impl Iterator<Item = &str> {
        self.0.split('/').filter(|s| !s.is_empty())
    }

    /// The key as written (`""` for the root).
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The key under `root`, joined segment by segment (the OS separator, as the store's
    /// `.join` chains build it).
    pub fn to_path(&self, root: &Path) -> PathBuf {
        let mut p = root.to_path_buf();
        for s in self.segments_iter() {
            p.push(s);
        }
        p
    }
}

impl fmt::Display for FolderKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_grammar() {
        for bad in [
            "", "/", "/abs", "a/", "a//b", ".", "./a", "a/..", "..", "a\\b", "a\0b",
        ] {
            assert!(FolderKey::parse(bad).is_err(), "{bad:?}");
        }
        let k = FolderKey::parse(".finisher/segments/main/ä.fseg").unwrap();
        assert_eq!(k.as_str(), ".finisher/segments/main/ä.fseg");
        assert_eq!(k.name(), Some("ä.fseg"));
        assert_eq!(k.parent(), Some(FolderKey::segments("main").unwrap()));
        assert!(FolderKey::compaction().child("a/b").is_err());
        assert!(FolderKey::compaction().child("..").is_err());
        assert!(FolderKey::segments("main/x").is_err());
        assert!(FolderKey::snapshots("").is_err());
        assert_eq!(FolderKey::root().as_str(), "");
        assert_eq!(FolderKey::root().name(), None);
        assert_eq!(FolderKey::root().parent(), None);
        assert_eq!(FolderKey::project_file().parent(), Some(FolderKey::root()));
        assert_eq!(FolderKey::root().child("x").unwrap().as_str(), "x");
        assert_eq!(FolderKey::compaction().to_string(), ".finisher/compaction");
    }

    /// The constructors give the paths the store builds today, byte for byte.
    #[test]
    fn keys_are_todays_paths() {
        let root = Path::new("proj dir");
        let dot = root.join(".finisher");
        let cases = [
            (FolderKey::project_file(), crate::paths::project_file(root)),
            (FolderKey::dot(), dot.clone()),
            (
                FolderKey::segments_root(),
                crate::export::segments_root(root),
            ),
            (
                FolderKey::segments("br12").unwrap(),
                crate::export::segments_root(root).join("br12"),
            ),
            (FolderKey::snapshots_root(), dot.join("snapshots")),
            (
                FolderKey::snapshots("main").unwrap(),
                dot.join("snapshots").join("main"),
            ),
            (FolderKey::compaction(), dot.join("compaction")),
            (FolderKey::devices(), crate::devices::claims::dir(root)),
            (FolderKey::leases(), dot.join("leases")),
            (
                FolderKey::segments("main")
                    .unwrap()
                    .child("a.fseg")
                    .unwrap(),
                crate::export::segments_root(root)
                    .join("main")
                    .join("a.fseg"),
            ),
            (FolderKey::root(), root.to_path_buf()),
        ];
        for (key, path) in cases {
            assert_eq!(
                key.to_path(root).as_os_str().as_encoded_bytes(),
                path.as_os_str().as_encoded_bytes(),
                "{key}"
            );
        }
    }
}

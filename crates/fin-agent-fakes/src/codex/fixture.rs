//! The fixture root: the one directory tree `fake-codex` reads its discovery files from.
//!
//! The real binary walks every parent of the workspace up to `/` (or to a project root marker),
//! reads `$HOME/.agents/skills`, and uses `~/.codex` when `CODEX_HOME` is unset (Task 0). A test
//! must never see the real user's home through the fake (on Windows `%TEMP%` lies under the
//! user's profile, so a walk up from a temp workspace reaches `C:\Users\<name>\.agents\skills`).
//! So the fake models those reads only inside the root its test gives it (`FAKE_CODEX_ROOT`, or
//! `root` in the sidecar): the parent walk stops at the root, a `HOME` outside it is not read,
//! and a `CODEX_HOME` outside it (an unset one included) is refused. With no root it refuses to
//! start: it never guesses one.

use std::path::{Component, Path, PathBuf};

pub struct Fixture {
    /// The root as given, and resolved (links, `/private/var`, `\\?\`, 8.3 names).
    given: PathBuf,
    resolved: PathBuf,
}

/// `p` resolved through its nearest existing ancestor (the rest appended as written).
fn resolve(p: &Path) -> Option<PathBuf> {
    let mut rest = vec![];
    let mut at = p;
    loop {
        if let Ok(r) = std::fs::canonicalize(at) {
            let mut out = r;
            for c in rest.iter().rev() {
                out.push(c);
            }
            return Some(out);
        }
        let name = at.file_name()?;
        rest.push(name.to_os_string());
        at = at.parent()?;
    }
}

impl Fixture {
    pub fn new(root: &Path) -> Result<Fixture, String> {
        let resolved = std::fs::canonicalize(root)
            .map_err(|e| format!("the fixture root {}: {e}", root.display()))?;
        Ok(Fixture {
            given: root.to_path_buf(),
            resolved,
        })
    }

    /// Whether `p` (absolute) is the root or under it. A path with `..` is never inside.
    pub fn contains(&self, p: &Path) -> bool {
        if !p.is_absolute() || p.components().any(|c| c == Component::ParentDir) {
            return false;
        }
        p.starts_with(&self.given) || resolve(p).is_some_and(|r| r.starts_with(&self.resolved))
    }

    pub fn display(&self) -> std::path::Display<'_> {
        self.given.display()
    }
}

//! The fixture root: the one directory tree `fake-codex` reads its discovery files from.
//!
//! The real binary walks every parent of the workspace up to `/` (or to a project root marker),
//! reads `$HOME/.agents/skills`, and uses `~/.codex` when `CODEX_HOME` is unset (Task 0). A test
//! must never see the real user's home through the fake (on Windows `%TEMP%` lies under the
//! user's profile, so a walk up from a temp workspace reaches `C:\Users\<name>\.agents\skills`).
//! So the fake models those reads only inside the root its test gives it (`FAKE_CODEX_ROOT`, or
//! `root` in the sidecar): the parent walk stops at the root, a `HOME` outside it is not read,
//! and a `CODEX_HOME` outside it (an unset one included) is refused.
//!
//! Without a root (none given, or the sidecar out of reach: an enforced session sandbox grants
//! the binary, not its directory) the fake never guesses one: it reads the workspace itself but
//! no parent of it and no `HOME`, and it needs `CODEX_HOME` set (an unset one is `~/.codex`).

use std::path::{Component, Path, PathBuf};

pub struct Fixture {
    /// The root as given, and resolved (links, `/private/var`, `\\?\`, 8.3 names) when it can be.
    root: Option<(PathBuf, Option<PathBuf>)>,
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

/// Absolute and without `..`: a path the checks below can compare.
fn plain(p: &Path) -> bool {
    p.is_absolute() && !p.components().any(|c| c == Component::ParentDir)
}

impl Fixture {
    /// `root` must be absolute; it need not be readable (a sandbox that confines the fake may
    /// hide it): then it is compared as given.
    pub fn new(root: Option<&Path>) -> Result<Fixture, String> {
        let Some(root) = root else {
            return Ok(Fixture { root: None });
        };
        if !root.is_absolute() {
            return Err(format!(
                "the fixture root {} is not absolute",
                root.display()
            ));
        }
        let resolved = std::fs::canonicalize(root).ok();
        Ok(Fixture {
            root: Some((root.to_path_buf(), resolved)),
        })
    }

    /// Whether `p` is the root or under it (never without a root). With the root resolved, `p`
    /// is judged by where it resolves to (a link under the root that leads out of it is out);
    /// with the root out of reach, as written.
    fn inside(&self, p: &Path) -> bool {
        let Some((given, resolved)) = &self.root else {
            return false;
        };
        if !plain(p) {
            return false;
        }
        match (resolved, resolve(p)) {
            (Some(root), Some(r)) => r.starts_with(root),
            _ => p.starts_with(given),
        }
    }

    /// Whether the walk up from `cwd` reads `dir` (`cwd` or one of its parents).
    pub fn walks(&self, dir: &Path, cwd: &Path) -> bool {
        if self.root.is_none() {
            return dir == cwd;
        }
        self.inside(dir)
    }

    /// Whether `$HOME/.agents/skills` is read.
    pub fn reads_home(&self, home: &Path) -> bool {
        self.inside(home)
    }

    /// Whether the workspace's own files (`AGENTS.md`) are read.
    pub fn reads_workspace(&self, cwd: &Path) -> bool {
        self.root.is_none() || self.inside(cwd)
    }

    /// `CODEX_HOME` (`set`: from the variable, not `$HOME/.codex`): `Err` with the refusal.
    pub fn check_codex_home(&self, home: &Path, set: bool) -> Result<(), String> {
        match &self.root {
            Some((given, _)) if !self.inside(home) => Err(format!(
                "CODEX_HOME {} is outside the fixture root {}: a test gives the fake its own",
                home.display(),
                given.display()
            )),
            None if !set => Err(format!(
                "CODEX_HOME is not set and there is no fixture root (FAKE_CODEX_ROOT or the sidecar's root), so it would be {}: a test gives the fake its own",
                home.display()
            )),
            _ => Ok(()),
        }
    }
}

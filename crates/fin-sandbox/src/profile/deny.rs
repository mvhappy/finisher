//! The `agent` profile's deny entries (#874, Codex re-checks of 66cb5560f and abf8f38f6): each
//! deny path with the kind of entry it comes from, written and resolved. The CLI-home lift and
//! the program's hole cross a path only when every entry reaching it is the harness's own home
//! ([`DenySource::CliHome`]), never because another kind of entry has the same path. A link
//! whose end cannot be known (a missing folder followed by `..`, a chain over the link limit)
//! refuses the policy: denied only as written, its target could be created later inside a grant.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use crate::error::PolicyError;
use crate::policy::is_normalised;

/// The kernel's limit on the links one path resolution follows (Linux `MAXSYMLINKS`).
pub const MAX_LINKS: usize = 40;

/// Which kind of entry a deny path comes from (`source` of napi `sandboxAgentDenyEntries`: the
/// unconfined guard lifts only `cliHome` entries for the CLI's own home).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DenySource {
    /// Finisher's server data.
    ServerData,
    /// A sensitive home path that is not the harness's own CLI home.
    Sensitive,
    /// The harness's own CLI home root (`~/.codex`, `~/.claude`, `~/.claude.json`).
    CliHome,
    /// A secret file the user's environment names (`secretFiles`, #189).
    SecretFile,
    /// Claude Code's project files (`CLAUDE.md`, `CLAUDE.local.md`, `.claude/`).
    ClaudeProject,
}

/// One deny path: `path` is the entry as written or its resolved form, `real` the entry's
/// resolved form (equal to `path` for the resolved one).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deny {
    pub path: PathBuf,
    pub real: PathBuf,
    pub source: DenySource,
}

/// `entries` in both forms, as written and resolved; a path that is not absolute and normalised
/// on this host, or that cannot be resolved, refuses.
pub fn expand(entries: Vec<(PathBuf, DenySource)>) -> Result<Vec<Deny>, PolicyError> {
    let mut out = Vec::new();
    for (path, source) in entries {
        crate::policy::check_path("denyRead", &path)?;
        let real = resolve(&path)?;
        let resolved = (real != path).then(|| Deny {
            path: real.clone(),
            real: real.clone(),
            source,
        });
        out.push(Deny { path, real, source });
        out.extend(resolved);
    }
    Ok(out)
}

/// The paths of `entries`, each once, in order.
pub fn paths_of(entries: &[Deny]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for d in entries {
        if !out.contains(&d.path) {
            out.push(d.path.clone());
        }
    }
    out
}

/// The paths every entry of which is the harness's own CLI home.
pub fn cli_home_only(entries: &[Deny]) -> Vec<PathBuf> {
    paths_of(entries)
        .into_iter()
        .filter(|p| {
            entries
                .iter()
                .filter(|d| &d.path == p)
                .all(|d| d.source == DenySource::CliHome)
        })
        .collect()
}

/// `p` with every link followed, the way the kernel would resolve it once it exists. A
/// component that does not exist ends the resolution: the rest is taken as written (it can only
/// be created as written). Refused: `..` after a missing component (its folder is not known),
/// more than [`MAX_LINKS`] links, a link or folder that cannot be read, and a result that is not
/// absolute and normalised; so is a path that is not absolute on this host (a relative path,
/// another OS's), which names nothing here.
pub fn resolve(p: &Path) -> Result<PathBuf, PolicyError> {
    let refuse = |why: String| {
        PolicyError::input(
            "denyRead",
            format!("{} cannot be resolved ({why})", p.display()),
        )
    };
    if !p.is_absolute() {
        return Err(refuse("not an absolute path on this host".into()));
    }
    // Pending components, last first.
    let mut todo: Vec<Part> = parts(p);
    todo.reverse();
    let mut out = PathBuf::new();
    let mut missing = false;
    let mut links = 0;
    while let Some(part) = todo.pop() {
        match part {
            Part::Prefix(s) => {
                out = PathBuf::from(s);
                missing = false;
            }
            Part::Root => {
                let prefix = match out.components().next() {
                    Some(Component::Prefix(pre)) => PathBuf::from(pre.as_os_str()),
                    _ => PathBuf::new(),
                };
                out = prefix;
                out.push(Component::RootDir.as_os_str());
                missing = false;
            }
            Part::Parent if missing => {
                return Err(refuse("`..` after a missing folder".into()));
            }
            Part::Parent => {
                out.pop();
            }
            Part::Name(n) => {
                let next = out.join(&n);
                if missing {
                    out = next;
                    continue;
                }
                match std::fs::symlink_metadata(&next) {
                    Ok(m) if m.file_type().is_symlink() => {
                        links += 1;
                        if links > MAX_LINKS {
                            return Err(refuse(format!("more than {MAX_LINKS} links")));
                        }
                        let target = std::fs::read_link(&next)
                            .map_err(|e| refuse(format!("{}: {e}", next.display())))?;
                        let mut more = parts(&target);
                        more.reverse();
                        todo.extend(more);
                    }
                    Ok(_) => out = next,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::NotFound
                            || e.raw_os_error() == Some(not_a_directory()) =>
                    {
                        missing = true;
                        out = next;
                    }
                    Err(e) => return Err(refuse(format!("{}: {e}", next.display()))),
                }
            }
        }
    }
    if !is_normalised(&out) {
        return Err(refuse(format!("ends at {}", out.display())));
    }
    Ok(out)
}

enum Part {
    Prefix(OsString),
    Root,
    Parent,
    Name(OsString),
}

fn parts(p: &Path) -> Vec<Part> {
    p.components()
        .filter_map(|c| match c {
            Component::Prefix(pre) => Some(Part::Prefix(pre.as_os_str().to_owned())),
            Component::RootDir => Some(Part::Root),
            Component::CurDir => None,
            Component::ParentDir => Some(Part::Parent),
            Component::Normal(n) => Some(Part::Name(n.to_owned())),
        })
        .collect()
}

#[cfg(unix)]
fn not_a_directory() -> i32 {
    libc::ENOTDIR
}

#[cfg(windows)]
fn not_a_directory() -> i32 {
    // ERROR_DIRECTORY
    267
}

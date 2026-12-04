//! Policy paths as Seatbelt matches them (plan 7C Task 8): Seatbelt compares the resolved path
//! of every access, so a grant must name resolved paths and must not pass through a link (a
//! link planted in a granted directory must not widen the grant), while an exclusion may follow
//! links (it only narrows).

use std::path::{Path, PathBuf};

use crate::error::ApplyError;
use crate::policy::SandboxPolicy;

/// What a path is granted for, which decides whether it may be a link ([`resolve_real`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// A read root: its last component may be a link (the rule then covers the link itself),
    /// when the link's target is itself readable ([`check_read_links`]).
    Read,
    /// A protected or denied path: links are followed (an exclusion only narrows, and
    /// Seatbelt matches what is reached through a link by its target).
    Exclude,
    /// Anything else (a grant): no component may be a link.
    Other,
}

/// Maps a policy path to the form the kernel matches, or refuses it ([`resolve_real`] on a
/// Mac; tests pass the identity).
pub type Resolve = dyn Fn(&Path, Use) -> Result<PathBuf, ApplyError>;

/// `p` with its existing part canonicalised (links followed), the rest appended.
fn follow(p: &Path) -> PathBuf {
    let mut tail = Vec::new();
    let mut cur = p;
    loop {
        if let Ok(mut real) = std::fs::canonicalize(cur) {
            real.extend(tail.iter().rev());
            return real;
        }
        match (cur.parent(), cur.file_name()) {
            (Some(parent), Some(name)) => {
                tail.push(name.to_owned());
                cur = parent;
            }
            _ => return p.to_path_buf(),
        }
    }
}

/// A read root that is a link is granted as the link alone ([`Use::Read`]); its target must be
/// readable through another read root (`/private/var/select/sh` → `/bin/bash`, under `/bin`),
/// else the root is refused rather than silently granting nothing (a linked library root).
pub fn check_read_links(policy: &SandboxPolicy) -> Result<(), ApplyError> {
    let reads = policy.read_roots();
    let real: Vec<PathBuf> = reads.iter().map(|r| follow(&lexical(r))).collect();
    for r in &reads {
        let l = lexical(r);
        if !l
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
        {
            continue;
        }
        let target = follow(&l);
        let covered = real
            .iter()
            .zip(&reads)
            .any(|(t, other)| other != r && target.starts_with(t));
        if !covered {
            return Err(ApplyError::Rule {
                path: r.clone(),
                error: format!(
                    "is a symbolic link to {}, which no other read root covers",
                    target.display()
                ),
            });
        }
    }
    Ok(())
}

/// A file root (`files`) is granted as that one path (`literal`), so it must be what Landlock's
/// file rule holds it to: an existing regular file. A missing path or a directory is refused (a
/// directory would be granted nothing, or its entries listed). A `one_link` root (the one file
/// granted inside a denied path) must also have one link: another name of it may be a denied
/// file (`~/.codex/auth.json` linked as the granted binary, #874); any other file root may be
/// hard-linked (package stores, job inputs). Seatbelt matches paths, not the inode: a file replaced after this check and
/// before the program runs is granted by name (the spec's accepted residual). Built on a Mac
/// only: it reads the paths in their `/private/…` form ([`SYSTEM_LINKS`]).
#[cfg(target_os = "macos")]
pub fn check_files(policy: &SandboxPolicy) -> Result<(), ApplyError> {
    use std::os::unix::fs::MetadataExt;
    for f in &policy.files {
        let refuse = |error: String| ApplyError::Rule {
            path: f.clone(),
            error,
        };
        let m = std::fs::symlink_metadata(lexical(f)).map_err(|e| {
            refuse(format!(
                "cannot be read ({e}): a file the process is granted"
            ))
        })?;
        if !m.file_type().is_file() {
            return Err(refuse("is not a regular file".into()));
        }
        if policy.one_link.contains(f) && m.nlink() != 1 {
            return Err(refuse(format!(
                "has {} hard links (a file the process is granted has one)",
                m.nlink()
            )));
        }
    }
    Ok(())
}

/// The links macOS ships at the top of the tree; a path through one is resolved, any other
/// link refuses the path (as Landlock refuses a linked root: a link planted in a granted
/// directory must not widen the grant to its target).
pub const SYSTEM_LINKS: &[(&str, &str)] = &[
    ("/etc", "/private/etc"),
    ("/tmp", "/private/tmp"),
    ("/var", "/private/var"),
];

fn lexical(p: &Path) -> PathBuf {
    for (link, target) in SYSTEM_LINKS {
        if let Ok(rest) = p.strip_prefix(link) {
            return Path::new(target).join(rest);
        }
    }
    p.to_path_buf()
}

/// `p` as the kernel matches it: `/etc`, `/tmp` and `/var` resolved to `/private/…`. The
/// existing part of the path is canonicalised and must equal that form, so a path that is, or
/// lies below, any other link is refused (a dangling one too); a part that does not exist yet
/// keeps its name. One exception, for [`Use::Read`]: the path itself may be a link (the
/// toolchain's `/private/var/select/sh`, which `/bin/sh` reads). Seatbelt matches the resolved
/// path of every access through a link, so a rule on the link covers the link alone (`lstat`,
/// `readlink`), never its target.
pub fn resolve_real(p: &Path, u: Use) -> Result<PathBuf, ApplyError> {
    let want = lexical(p);
    if u == Use::Exclude {
        return Ok(follow(&want));
    }
    let refuse = |what: String| ApplyError::Rule {
        path: p.to_path_buf(),
        error: format!("is or lies below a symbolic link ({what})"),
    };
    let is_link = |q: &Path| {
        q.symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
    };
    if u == Use::Read && is_link(&want) {
        let parent = want.parent().ok_or_else(|| refuse("/".into()))?;
        if resolve_real(parent, Use::Other)? == parent {
            return Ok(want);
        }
    }
    let mut tail = Vec::new();
    let mut cur = want.as_path();
    loop {
        match std::fs::canonicalize(cur) {
            Ok(real) if real != cur => return Err(refuse(format!("to {}", real.display()))),
            Ok(real) => {
                let mut out = real;
                out.extend(tail.iter().rev());
                return Ok(out);
            }
            Err(_) if is_link(cur) => return Err(refuse("dangling".into())),
            Err(_) => {}
        }
        match (cur.parent(), cur.file_name()) {
            (Some(parent), Some(name)) => {
                tail.push(name.to_owned());
                cur = parent;
            }
            _ => return Ok(want),
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::policy::{Limits, Net, Os, Profile, ReadPolicy};

    fn with_file(f: PathBuf, one_link: bool) -> SandboxPolicy {
        SandboxPolicy {
            profile: Profile::Agent,
            write: vec![],
            read: ReadPolicy::Only(vec![f.clone()]),
            files: vec![f.clone()],
            one_link: if one_link { vec![f] } else { vec![] },
            protect: vec![],
            deny_read: vec![],
            unix_sockets: vec![],
            net: Net::Open { loopback: vec![] },
            mach: crate::data::mach(Os::Macos, Profile::Agent),
            devices: vec![],
            limits: Limits::default(),
        }
    }

    /// A temp folder whose real path `lexical` keeps: off macOS, `/tmp` and `/var` are not
    /// macOS's links, so a temp folder there would be read through a `/private/…` that does not
    /// exist; the crate's own folder is used instead.
    fn plain_tempdir() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        let real = std::fs::canonicalize(t.path()).unwrap();
        if lexical(&real) == real {
            return t;
        }
        tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap()
    }

    #[test]
    fn a_file_root_is_an_existing_regular_file_and_a_one_link_root_has_one_link() {
        let t = plain_tempdir();
        let root = std::fs::canonicalize(t.path()).unwrap();
        let bin = root.join("codex");
        std::fs::write(&bin, "").unwrap();
        let secret = root.join("auth.json");
        std::fs::write(&secret, "").unwrap();
        let linked = root.join("linked");
        std::fs::hard_link(&secret, &linked).unwrap();
        std::fs::create_dir(root.join("dir")).unwrap();
        // An ordinary file root may be hard-linked (a package store's binary, a job's input).
        for one_link in [false, true] {
            assert!(check_files(&with_file(bin.clone(), one_link)).is_ok());
        }
        assert!(check_files(&with_file(linked.clone(), false)).is_ok());
        for (bad, one_link, why) in [
            (root.join("missing"), false, "cannot be read"),
            (root.join("dir"), false, "is not a regular file"),
            (linked, true, "hard links"),
        ] {
            let e = check_files(&with_file(bad.clone(), one_link))
                .unwrap_err()
                .to_string();
            assert!(e.contains(why), "{bad:?}: {e}");
        }
    }
}

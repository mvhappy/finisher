//! The user's own toolchains in the `agent` profile (owner answer O11, 2026-11-18, spec 7
//! §8.6.5: "the CLI process gets the user's login `PATH`; `~/.npm`, `~/.cache` and the tool
//! shims are readable"; of `~/.cache` only the toolchains' named caches, owner 2026-11-26).
//! `finisherd` resolves the login `PATH` and adds what this answers to a session's
//! `toolchains`: read-only roots, never the home and never a denied path.
//!
//! The candidates are `data/<os>/toolchain-home.txt` under the home and every absolute entry of
//! the login `PATH`, each with its links resolved (a grant through a link is refused by
//! Landlock), plus, for a resolved entry named `bin`, its parent (an install root:
//! `…/node/26.13.0/bin`'s `lib/node_modules` holds `npm`), unless that parent is a top-level
//! directory (`/usr`, `/snap`) or lies in a home (`/home`, `/var/home`, `/root`, `/Users`, the user's)
//! outside the home list's trees: `~/go/bin` grants itself, never `~/go` with its sources, and
//! another user's `~/bin` never that home (review B2). The named install roots of toolchain
//! managers (`data/<os>/toolchain-roots.txt`: conda, sdkman, pyenv, volta, bun, asdf, ghcup,
//! elan, pixi, pnpm, Homebrew) are granted when a candidate lies in one, whole or, for an entry
//! `root/{a,b}`, those subtrees alone (Homebrew's prefix holds `var/`, conda's per-user folder
//! its `.condarc`), so their `bin` finds its `lib` or `Cellar`; a candidate in such a root never
//! grants its install root (`/opt/homebrew/bin` never `/opt/homebrew`). A candidate is dropped, never refused,
//! when it does not exist, lies in a denied path of the profile (`agent_deny_read`: server data,
//! the sensitive home paths), or is or holds the home, the project folder, a library root or a
//! denied path (`deny_read` takes out only the listed paths, so `~/.local` would grant everything
//! beside `~/.local/share/keyrings`); each of those is compared both as named and where its links
//! lead, so a stow-style `~/.ssh` linked into `~/dotfiles` keeps `~/dotfiles` out (review B3).
//! So the result always passes `agent_on`'s toolchain checks.
//! Linux and macOS (the macOS `agent` row, #189); Windows's row is not in `READY`, and its lists
//! come with it.

use std::path::{Component, Path, PathBuf};

use super::agent::agent_deny_read;
use crate::inputs::AgentInput;
use crate::policy::Os;

/// [`user_toolchains_in`] on this host's file system.
pub fn user_toolchains(os: Os, i: &AgentInput, path: &[String]) -> Vec<PathBuf> {
    let files = |d: &Path| -> Vec<PathBuf> {
        let Ok(rd) = std::fs::read_dir(d) else {
            return Vec::new();
        };
        rd.flatten()
            .map(|e| e.path())
            // A regular file with one link: a hard link could name a denied file by another path.
            .filter(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file() && nlink(&m) == 1))
            .collect()
    };
    user_toolchains_in(os, i, path, &|p| std::fs::canonicalize(p).ok(), &files)
}

/// The number of hard links of a file (Unix; elsewhere 1).
fn nlink(m: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        m.nlink()
    }
    #[cfg(not(unix))]
    {
        let _ = m;
        1
    }
}

/// [`user_toolchains_in`] where no folder lists any file (tests of the other rules).
pub fn user_toolchains_with(
    os: Os,
    i: &AgentInput,
    path: &[String],
    canonical: &dyn Fn(&Path) -> Option<PathBuf>,
) -> Vec<PathBuf> {
    user_toolchains_in(os, i, path, canonical, &|_| Vec::new())
}

/// The read roots the login `PATH` entries `path` and the home list add to `i`'s toolchains on
/// `os` (module docs), sorted, none inside another; `canonical` stands for the file system and
/// `files` for a folder's regular files (a home-list entry `dir/*.toml`).
pub fn user_toolchains_in(
    os: Os,
    i: &AgentInput,
    path: &[String],
    canonical: &dyn Fn(&Path) -> Option<PathBuf>,
    files: &dyn Fn(&Path) -> Vec<PathBuf>,
) -> Vec<PathBuf> {
    if os == Os::Windows {
        return Vec::new();
    }
    // Each path as given and where its links lead: a denied `~/.ssh` that is a link into the
    // user's dotfiles is denied there too (review B3).
    let both = |v: Vec<PathBuf>| -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = v
            .into_iter()
            .flat_map(|p| {
                let real = canonical(&p);
                std::iter::once(p).chain(real)
            })
            .collect();
        out.sort();
        out.dedup();
        out
    };
    // A deny path that cannot be resolved refuses the session's policy: grant nothing here.
    let Ok(deny) = agent_deny_read(os, i) else {
        return Vec::new();
    };
    let deny = both(deny);
    // A secret file (`secret_files`, #189) is carved out of a root that holds it (Seatbelt's
    // deeper deny, Landlock's `enumerate`), so it guards nothing above it: only what lies in it.
    let secrets = both(i.secret_files.clone());
    let mut guarded: Vec<PathBuf> = deny
        .iter()
        .filter(|d| !secrets.contains(d))
        .cloned()
        .collect();
    guarded.extend(both(
        [i.home.clone(), i.project_dir.clone()]
            .into_iter()
            .chain(i.library_roots.iter().cloned())
            .collect(),
    ));
    let keep = |p: &Path| {
        p.is_absolute()
            && !deny.iter().any(|d| p.starts_with(d))
            && !guarded.iter().any(|g| g.starts_with(p))
    };
    let under_home = |rel: &str| rel.split('/').fold(i.home.clone(), |p, c| p.join(c));
    let listed: Vec<PathBuf> = crate::data::toolchain_home(os)
        .into_iter()
        .flat_map(|rel| match rel.strip_suffix("/*.toml") {
            Some(dir) => files(&under_home(dir))
                .into_iter()
                .filter(|f| f.extension().is_some_and(|e| e == "toml"))
                .collect(),
            None => vec![under_home(rel)],
        })
        .collect();
    // Where an install root may not come from a `bin`'s parent: any home (review B2), except
    // inside the home list's own trees.
    let homes = both(
        HOMES
            .iter()
            .map(PathBuf::from)
            .chain([i.home.clone()])
            .collect(),
    );
    let trees = both(listed.clone());
    // The named install roots of toolchain managers and what each grants (its subtrees, or the
    // whole root), where their links lead (a grant is a real path); a subtree whose link leads
    // out of its root is left out.
    let managers: Vec<(PathBuf, Vec<PathBuf>, bool, Vec<PathBuf>)> =
        crate::data::toolchain_roots(os)
            .into_iter()
            .filter_map(|entry| {
                let (r, subtrees) = manager_root(entry);
                let root = match r.strip_prefix("~/") {
                    Some(rel) => rel.split('/').fold(i.home.clone(), |p, c| p.join(c)),
                    None => Some(PathBuf::from(r)).filter(|p| p.is_absolute())?,
                };
                let root = canonical(&root)?;
                let whole = subtrees.is_none();
                let links = subtree_links(&root, subtrees.as_deref().unwrap_or(&[]), canonical);
                let grants = subtree_grants(&root, subtrees, canonical);
                Some((root, grants, whole, links))
            })
            .collect();
    let parent_ok = |root: &Path| {
        !homes.iter().any(|h| root.starts_with(h))
            || trees.iter().any(|t| root.starts_with(t))
            || managers
                .iter()
                .any(|(_, grants, _, _)| grants.iter().any(|g| root.starts_with(g)))
    };
    let given = path
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && !p.components().any(|c| c == Component::ParentDir));
    let mut out: Vec<PathBuf> = Vec::new();
    // Links that Seatbelt must be granted by themselves to follow (macOS: `file-read-metadata` on
    // the link; Landlock checks only the target), each kept if its target is granted (below).
    let mut links: Vec<PathBuf> = Vec::new();
    for p in listed.iter().cloned().chain(given) {
        let Some(real) = canonical(&p) else {
            continue;
        };
        if real != p && listed.contains(&p) && p.extension().is_some_and(|e| e == "toml") {
            links.push(p.clone());
        }
        // In a manager root granted by subtrees, those subtrees stand for its install root.
        let in_subtrees = managers
            .iter()
            .any(|(root, _, whole, _)| !whole && real.starts_with(root));
        if let Some(root) = install_root(&real).filter(|_| !in_subtrees)
            && parent_ok(&root)
            && keep(&root)
        {
            out.push(root);
        }
        // A manager's tree (or its listed subtrees), when the entry lies in its root.
        for (root, grants, _, root_links) in &managers {
            if real.starts_with(root) {
                out.extend(grants.iter().filter(|g| keep(g)).cloned());
                links.extend(root_links.iter().cloned());
            }
        }
        if keep(&real) {
            out.push(real);
        }
    }
    out.sort();
    out.dedup();
    let all = out.clone();
    out.retain(|p| !all.iter().any(|q| q != p && p.starts_with(q)));
    // macOS: a link (its last component only, `macos::resolve`'s `Use::Read`) whose target lies
    // in a granted root and passes the guards is granted as the link (re-check 2 of #189).
    if os == Os::Macos {
        let granted = out.clone();
        for l in links {
            let target = canonical(&l);
            let parent_real = l.parent().and_then(canonical);
            if let Some(t) = target
                && parent_real.as_deref() == l.parent()
                && keep(&t)
                && keep(&l)
                && granted.iter().any(|g| t.starts_with(g))
                && !granted.iter().any(|g| l.starts_with(g))
            {
                out.push(l);
            }
        }
        out.sort();
        out.dedup();
    }
    out
}

/// The named subtrees of a manager root that are links in their last component alone
/// (`openssl@3/cert.pem` → `../ca-certificates/cert.pem`): candidates for a macOS link grant.
fn subtree_links(
    root: &Path,
    subtrees: &[&str],
    canonical: &dyn Fn(&Path) -> Option<PathBuf>,
) -> Vec<PathBuf> {
    subtrees
        .iter()
        .filter(|s| {
            Path::new(s)
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
        })
        .map(|s| root.join(s))
        .filter(|p| canonical(p).is_some_and(|t| t != *p))
        .collect()
}

/// A roots-list entry: its root and the subtrees `root/{a,b}` names (`None`: the whole root).
fn manager_root(entry: &str) -> (&str, Option<Vec<&str>>) {
    match entry.strip_suffix('}').and_then(|e| e.split_once("/{")) {
        Some((root, list)) => (
            root,
            Some(
                list.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect(),
            ),
        ),
        None => (entry, None),
    }
}

/// What a manager root (a real path) grants: the whole root, or exactly the named subtrees that
/// exist as named. Empty braces grant nothing; a subtree that is the root, climbs out of it or
/// is a link anywhere along its path (to a sibling such as `var`) is left out (re-review round 3).
fn subtree_grants(
    root: &Path,
    subtrees: Option<Vec<&str>>,
    canonical: &dyn Fn(&Path) -> Option<PathBuf>,
) -> Vec<PathBuf> {
    let Some(subtrees) = subtrees else {
        return vec![root.to_path_buf()];
    };
    subtrees
        .iter()
        .filter(|s| {
            Path::new(s)
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
        })
        .map(|s| root.join(s))
        .filter(|p| canonical(p).as_deref() == Some(p.as_path()))
        .collect()
}

/// The folders that hold users' homes: no `bin` below them grants its parent (review B2), since
/// that parent is a home or a folder in one (`~/go` with its sources, `~/dotfiles`, another
/// user's home). The user's own home, wherever it is, counts too.
const HOMES: [&str; 4] = ["/home", "/var/home", "/root", "/Users"];

/// The parent of a `bin` directory, unless it is `/` or a top-level directory.
fn install_root(p: &Path) -> Option<PathBuf> {
    if p.file_name()? != "bin" {
        return None;
    }
    let parent = p.parent()?;
    let depth = parent
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    (depth >= 2).then(|| parent.to_path_buf())
}

#[cfg(all(test, unix))]
#[path = "toolchain_tests.rs"]
mod tests;

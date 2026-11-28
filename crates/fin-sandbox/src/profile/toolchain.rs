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

/// [`user_toolchains_with`] on this host's file system.
pub fn user_toolchains(os: Os, i: &AgentInput, path: &[String]) -> Vec<PathBuf> {
    user_toolchains_with(os, i, path, &|p| std::fs::canonicalize(p).ok())
}

/// The read roots the login `PATH` entries `path` and the home list add to `i`'s toolchains on
/// `os` (module docs), sorted, none inside another; `canonical` stands for the file system.
pub fn user_toolchains_with(
    os: Os,
    i: &AgentInput,
    path: &[String],
    canonical: &dyn Fn(&Path) -> Option<PathBuf>,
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
    let deny = both(agent_deny_read(os, i));
    let mut guarded = deny.clone();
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
    let listed: Vec<PathBuf> = crate::data::toolchain_home(os)
        .into_iter()
        .map(|rel| rel.split('/').fold(i.home.clone(), |p, c| p.join(c)))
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
    let managers: Vec<(PathBuf, Vec<PathBuf>, bool)> = crate::data::toolchain_roots(os)
        .into_iter()
        .filter_map(|entry| {
            let (r, subtrees) = manager_root(entry);
            let root = match r.strip_prefix("~/") {
                Some(rel) => rel.split('/').fold(i.home.clone(), |p, c| p.join(c)),
                None => Some(PathBuf::from(r)).filter(|p| p.is_absolute())?,
            };
            let root = canonical(&root)?;
            let whole = subtrees.is_none();
            let grants = subtree_grants(&root, subtrees, canonical);
            Some((root, grants, whole))
        })
        .collect();
    let parent_ok = |root: &Path| {
        !homes.iter().any(|h| root.starts_with(h))
            || trees.iter().any(|t| root.starts_with(t))
            || managers
                .iter()
                .any(|(_, grants, _)| grants.iter().any(|g| root.starts_with(g)))
    };
    let given = path
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && !p.components().any(|c| c == Component::ParentDir));
    let mut out: Vec<PathBuf> = Vec::new();
    for p in listed.iter().cloned().chain(given) {
        let Some(real) = canonical(&p) else {
            continue;
        };
        // In a manager root granted by subtrees, those subtrees stand for its install root.
        let in_subtrees = managers
            .iter()
            .any(|(root, _, whole)| !whole && real.starts_with(root));
        if let Some(root) = install_root(&real).filter(|_| !in_subtrees)
            && parent_ok(&root)
            && keep(&root)
        {
            out.push(root);
        }
        // A manager's tree (or its listed subtrees), when the entry lies in its root.
        for (root, grants, _) in &managers {
            if real.starts_with(root) {
                out.extend(grants.iter().filter(|g| keep(g)).cloned());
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
    out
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
mod tests {
    use super::*;
    use crate::profile::for_os;
    use fin_core::events::payloads::agent::{AgentMode, Harness};
    use std::collections::BTreeMap;

    fn input(harness: Harness) -> AgentInput {
        let project = PathBuf::from("/r/w/p");
        let data = PathBuf::from("/r/data");
        AgentInput {
            session_id: "s1".into(),
            mode: AgentMode::Draft,
            harness,
            workspace_dir: project.join("workspace").join("s1"),
            shared_dir: Some(project.join("workspace").join("shared")),
            project_dir: project,
            library_roots: vec![PathBuf::from("/media/lib")],
            session_dir: data.join("agents").join("s1"),
            cli_home: vec![],
            toolchains: vec![],
            server_data: data,
            home: PathBuf::from("/h"),
            fin: None,
        }
    }

    /// A file system of the listed paths, each mapped to its target (itself when not a link).
    fn fs(entries: &[(&str, &str)]) -> impl Fn(&Path) -> Option<PathBuf> {
        let m: BTreeMap<PathBuf, PathBuf> = entries
            .iter()
            .map(|(a, b)| (PathBuf::from(a), PathBuf::from(b)))
            .collect();
        move |p: &Path| m.get(p).cloned()
    }

    fn strs(v: &[PathBuf]) -> Vec<&str> {
        v.iter().map(|p| p.to_str().unwrap()).collect()
    }

    #[test]
    fn the_home_list_and_the_login_path_are_read_without_the_home_or_a_secret() {
        let fs = fs(&[
            // The home list (`toolchain-home.txt`).
            ("/h/.local/bin", "/h/.local/bin"),
            ("/h/.local/share/mise", "/h/.local/share/mise"),
            ("/h/.cargo/bin", "/h/.cargo/bin"),
            ("/h/.npm", "/h/.npm"),
            // `~/.cache` itself is never granted (owner, 2026-11-26): only its named caches.
            ("/h/.cache", "/h/.cache"),
            ("/h/.cache/pnpm", "/h/.cache/pnpm"),
            ("/h/.nvm", "/h/.nvm"),
            // mise's `lts` link, an nvm install, a plain `~/bin`, a system entry, a tool under /opt.
            (
                "/h/.local/share/mise/installs/node/lts/bin",
                "/h/.local/share/mise/installs/node/26.13.0/bin",
            ),
            (
                "/h/.nvm/versions/node/v22/bin",
                "/h/.nvm/versions/node/v22/bin",
            ),
            ("/h/bin", "/h/bin"),
            ("/usr/bin", "/usr/bin"),
            ("/bin", "/usr/bin"),
            ("/snap/bin", "/snap/bin"),
            ("/opt/go/bin", "/opt/go/bin"),
            // Entries no grant may come from: the home, a secret, server data, the project.
            ("/h", "/h"),
            ("/h/.ssh", "/h/.ssh"),
            ("/h/.ssh/bin", "/h/.ssh/bin"),
            ("/h/.aws/bin", "/h/.aws/bin"),
            ("/h/sneaky", "/h/.ssh"),
            ("/r/data/bin", "/r/data/bin"),
            ("/r/w/bin", "/r/w/bin"),
            ("/media/lib/bin", "/media/lib/bin"),
            ("/h/.config/bin", "/h/.config/bin"),
        ]);
        let path: Vec<String> = [
            "/h/.local/share/mise/installs/node/lts/bin",
            "/h/.nvm/versions/node/v22/bin",
            "/h/bin",
            "/usr/bin",
            "/bin",
            "/snap/bin",
            "/opt/go/bin",
            "/h",
            "/h/.ssh",
            "/h/.ssh/bin",
            "/h/.aws/bin",
            "/h/sneaky",
            "/r/data/bin",
            "/r/w/bin",
            "/media/lib/bin",
            "/h/.config/bin",
            "relative/bin",
            "/h/x/../.ssh",
            "/missing/bin",
            "",
        ]
        .map(String::from)
        .to_vec();
        let i = input(Harness::Codex);
        let got = user_toolchains_with(Os::Linux, &i, &path, &fs);
        assert_eq!(
            strs(&got),
            [
                // `~/.cargo` holds its credentials and `~/.local` the keyrings: their `bin` only.
                "/h/.cache/pnpm",
                "/h/.cargo/bin",
                // `~/.config` holds `gh`'s and gcloud's sign-ins: its `bin` alone.
                "/h/.config/bin",
                "/h/.local/bin",
                // mise's whole tree covers its installs; nvm's install root, not its `bin` alone.
                "/h/.local/share/mise",
                "/h/.npm",
                // nvm's whole tree, from the home list, covers its installs.
                "/h/.nvm",
                // `~/bin`'s parent is the home: the entry alone.
                "/h/bin",
                // Inside a library root (already read): kept; its parent is the root itself.
                "/media/lib/bin",
                // `/opt/go/bin`'s install root.
                "/opt/go",
                // Its parent holds the project; `/r/data/bin` lies in server data: dropped.
                "/r/w/bin",
                "/snap/bin",
                "/usr/bin",
            ],
            "{got:?}"
        );
        // Whatever it adds passes the profile's own toolchain checks, for every harness.
        for h in [Harness::Codex, Harness::ClaudeCode, Harness::Fake] {
            let mut i = input(h);
            i.toolchains = user_toolchains_with(Os::Linux, &i, &path, &fs);
            for_os::agent(Os::Linux, &i).unwrap();
        }
    }

    /// A login `PATH` entry named `bin` under a home grants itself alone, never its parent
    /// (review B2): `~/go` holds `~/go/src`, `~/dotfiles` and `~/code` hold anything, and another
    /// user's `~/bin` would grant that user's home. A system prefix keeps its install root.
    #[test]
    fn a_bin_under_a_home_grants_itself_alone() {
        let fs = fs(&[
            ("/h/go/bin", "/h/go/bin"),
            ("/h/dotfiles/bin", "/h/dotfiles/bin"),
            ("/h/code/tool/bin", "/h/code/tool/bin"),
            ("/home/other/bin", "/home/other/bin"),
            ("/home/other/app/bin", "/home/other/app/bin"),
            // A link from a system prefix into the home is judged where it leads.
            ("/opt/mine/bin", "/h/Documents/mine/bin"),
            ("/usr/local/bin", "/usr/local/bin"),
            ("/opt/x/bin", "/opt/x/bin"),
        ]);
        let path: Vec<String> = [
            "/h/go/bin",
            "/h/dotfiles/bin",
            "/h/code/tool/bin",
            "/home/other/bin",
            "/home/other/app/bin",
            "/opt/mine/bin",
            "/usr/local/bin",
            "/opt/x/bin",
        ]
        .map(String::from)
        .to_vec();
        let got = user_toolchains_with(Os::Linux, &input(Harness::Codex), &path, &fs);
        assert_eq!(
            strs(&got),
            [
                "/h/Documents/mine/bin",
                "/h/code/tool/bin",
                "/h/dotfiles/bin",
                "/h/go/bin",
                "/home/other/app/bin",
                "/home/other/bin",
                "/opt/x",
                "/usr/local",
            ],
            "{got:?}"
        );
    }

    /// A denied path that is a link (stow-style dotfiles) is denied where it leads too, both as
    /// a place a candidate lies in and as one it holds (review B3).
    #[test]
    fn a_denied_path_behind_a_link_is_denied_where_it_leads() {
        let fs = fs(&[
            ("/h/.npmrc", "/h/dotfiles/npm/.npmrc"),
            ("/h/.ssh", "/h/dotfiles/ssh"),
            ("/h/dotfiles/npm", "/h/dotfiles/npm"),
            ("/h/dotfiles/ssh/bin", "/h/dotfiles/ssh/bin"),
            ("/h/dotfiles/tools", "/h/dotfiles/tools"),
            // A home-list entry linked into the dotfiles that hold a secret.
            ("/h/.config/mise", "/h/dotfiles"),
        ]);
        let path: Vec<String> = [
            "/h/dotfiles/npm",
            "/h/dotfiles/ssh/bin",
            "/h/dotfiles/tools",
        ]
        .map(String::from)
        .to_vec();
        let i = input(Harness::Codex);
        let got = user_toolchains_with(Os::Linux, &i, &path, &fs);
        assert_eq!(strs(&got), ["/h/dotfiles/tools"], "{got:?}");
    }

    /// The home list names toolchain caches one by one, never `~/.cache` itself (owner,
    /// 2026-11-26): it holds browser profiles, sign-in tokens and other programs' state.
    #[test]
    fn the_home_list_names_caches_never_the_whole_cache() {
        let list = crate::data::toolchain_home(Os::Linux);
        assert!(!list.contains(&".cache"), "{list:?}");
        assert!(list.iter().any(|e| e.starts_with(".cache/")), "{list:?}");
    }

    /// The named install roots of toolchain managers (`data/linux/toolchain-roots.txt`) are
    /// granted whole when a login `PATH` entry lies in one: conda's python loads
    /// `../lib/libpython*`, sdkman's java `../lib/libjli.so`, Homebrew's `bin` links into
    /// `../Cellar`. A root no entry names is not granted; `~/go` and the like stay out, and the
    /// usual guards still apply (review of 50a4fe298).
    #[test]
    fn a_named_manager_root_is_granted_whole_when_the_path_lies_in_it() {
        let fs = fs(&[
            ("/h/miniconda3", "/h/miniconda3"),
            ("/h/miniconda3/bin", "/h/miniconda3/bin"),
            ("/h/miniconda3/envs/ml/bin", "/h/miniconda3/envs/ml/bin"),
            ("/h/.sdkman", "/h/.sdkman"),
            (
                "/h/.sdkman/candidates/java/current/bin",
                "/h/.sdkman/candidates/java/21.0.1-tem/bin",
            ),
            ("/home/linuxbrew/.linuxbrew", "/home/linuxbrew/.linuxbrew"),
            (
                "/home/linuxbrew/.linuxbrew/bin",
                "/home/linuxbrew/.linuxbrew/bin",
            ),
            (
                "/home/linuxbrew/.linuxbrew/Cellar",
                "/home/linuxbrew/.linuxbrew/Cellar",
            ),
            (
                "/home/linuxbrew/.linuxbrew/etc",
                "/home/linuxbrew/.linuxbrew/etc",
            ),
            // brew's openssl reads its certificates here; the rest of `etc` (service configs,
            // `redis.conf`'s password) is never granted (re-review round 3).
            (
                "/home/linuxbrew/.linuxbrew/etc/openssl@3",
                "/home/linuxbrew/.linuxbrew/etc/openssl@3",
            ),
            (
                "/home/linuxbrew/.linuxbrew/opt",
                "/home/linuxbrew/.linuxbrew/opt",
            ),
            // brew services' data (postgres, redis): never granted (re-review S1).
            (
                "/home/linuxbrew/.linuxbrew/var",
                "/home/linuxbrew/.linuxbrew/var",
            ),
            // conda's per-user folder: its envs and packages, never its `.condarc` (channel tokens).
            ("/h/.conda", "/h/.conda"),
            ("/h/.conda/envs", "/h/.conda/envs"),
            ("/h/.conda/envs/py/bin", "/h/.conda/envs/py/bin"),
            ("/h/.conda/pkgs", "/h/.conda/pkgs"),
            ("/h/.pyenv", "/h/.pyenv"),
            ("/h/.pyenv/shims", "/h/.pyenv/shims"),
            // On disk but named by no entry: not granted.
            ("/h/anaconda3", "/h/anaconda3"),
            // Not a manager root: its `bin` alone.
            ("/h/go/bin", "/h/go/bin"),
            // A manager root that is a link into dotfiles holding a secret: the guards drop it.
            ("/h/.ssh", "/h/dotfiles/ssh"),
            ("/h/.volta", "/h/dotfiles"),
            ("/h/.volta/bin", "/h/dotfiles/bin"),
        ]);
        let path: Vec<String> = [
            "/h/miniconda3/bin",
            "/h/miniconda3/envs/ml/bin",
            "/h/.sdkman/candidates/java/current/bin",
            "/home/linuxbrew/.linuxbrew/bin",
            "/h/.conda/envs/py/bin",
            "/h/.pyenv/shims",
            "/h/go/bin",
            "/h/.volta/bin",
        ]
        .map(String::from)
        .to_vec();
        let got = user_toolchains_with(Os::Linux, &input(Harness::Codex), &path, &fs);
        assert_eq!(
            strs(&got),
            [
                "/h/.conda/envs",
                "/h/.conda/pkgs",
                "/h/.pyenv",
                "/h/.sdkman",
                "/h/dotfiles/bin",
                "/h/go/bin",
                "/h/miniconda3",
                // Homebrew's tool subtrees that exist, never its prefix (`var/`).
                "/home/linuxbrew/.linuxbrew/Cellar",
                "/home/linuxbrew/.linuxbrew/bin",
                "/home/linuxbrew/.linuxbrew/etc/openssl@3",
                "/home/linuxbrew/.linuxbrew/opt",
            ],
            "{got:?}"
        );
    }

    /// A `root/{a,b}` entry grants exactly those subtrees as named: empty braces grant nothing
    /// (never the whole root), and a subtree that is the root itself (`.`), climbs out (`..`)
    /// or is a link (to a sibling such as `var`, or anywhere else) is left out (re-review
    /// round 3).
    #[test]
    fn a_subtree_entry_grants_only_its_named_subtrees() {
        let fs = fs(&[
            ("/r", "/r"),
            ("/r/bin", "/r/bin"),
            ("/r/etc/ssl", "/r/etc/ssl"),
            ("/r/data", "/r/var"),
            ("/r/var", "/r/var"),
        ]);
        let root = Path::new("/r");
        let grants = |e: &str| -> Vec<String> {
            let got = subtree_grants(root, manager_root(e).1, &fs);
            strs(&got).into_iter().map(String::from).collect()
        };
        assert_eq!(grants("/r/{bin,etc/ssl}"), ["/r/bin", "/r/etc/ssl"]);
        assert!(grants("/r/{}").is_empty());
        assert!(grants("/r/{ , }").is_empty());
        assert!(grants("/r/{.,..,data,missing}").is_empty());
        assert_eq!(grants("/r"), ["/r"]);
    }

    /// The manager roots are a named list (owner's named-caches style), never "any hidden
    /// folder under the home".
    #[test]
    fn the_manager_roots_are_named() {
        let roots = crate::data::toolchain_roots(Os::Linux);
        for want in [
            "~/miniconda3",
            "~/anaconda3",
            "~/miniforge3",
            "~/.sdkman",
            "~/.pyenv",
            "~/.volta",
            "~/.bun",
            "~/.asdf",
            "~/.ghcup",
            "~/.local/share/pnpm",
            "~/.elan",
            // Homebrew, pixi and conda's per-user folder by their tool subtrees only (re-reviews).
            "~/.pixi/{bin,envs}",
            "~/.conda/{envs,pkgs}",
        ] {
            assert!(roots.contains(&want), "{want} {roots:?}");
        }
        let brew = roots
            .iter()
            .find(|r| r.starts_with("/home/linuxbrew/"))
            .expect("Homebrew's entry");
        let (root, subtrees) = manager_root(brew);
        assert_eq!(root, "/home/linuxbrew/.linuxbrew");
        let subtrees = subtrees.expect("Homebrew's subtrees");
        assert!(subtrees.contains(&"Cellar") && subtrees.contains(&"etc/openssl@3"));
        assert!(!subtrees.contains(&"var") && !subtrees.contains(&"etc"));
        let pixi = roots.iter().find(|r| r.starts_with("~/.pixi")).unwrap();
        assert_eq!(manager_root(pixi).1, Some(vec!["bin", "envs"]));
        assert_eq!(manager_root("~/.sdkman"), ("~/.sdkman", None));
        assert!(!roots.contains(&"~/.local"));
        assert!(
            roots
                .iter()
                .all(|r| r.starts_with("~/") || r.starts_with('/')),
            "{roots:?}"
        );
        assert!(
            !roots
                .iter()
                .any(|r| ["~/go", "~/dotfiles", "~/code", "~"].contains(r)),
            "{roots:?}"
        );
    }

    #[test]
    fn windows_has_no_list_yet() {
        let fs = fs(&[("/h/.npm", "/h/.npm"), ("/opt/go/bin", "/opt/go/bin")]);
        let path = vec!["/opt/go/bin".to_owned()];
        assert!(user_toolchains_with(Os::Windows, &input(Harness::Codex), &path, &fs).is_empty());
    }
}

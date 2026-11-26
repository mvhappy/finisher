//! The user's own toolchains in the `agent` profile (owner answer O11, 2026-11-18, spec 7
//! §8.6.5: "the CLI process gets the user's login `PATH`; `~/.npm`, `~/.cache` and the tool
//! shims are readable"). `finisherd` resolves the login `PATH` and adds what this answers to a
//! session's `toolchains`: read-only roots, never the home and never a denied path.
//!
//! The candidates are `data/<os>/toolchain-home.txt` under the home and every absolute entry of
//! the login `PATH`, each with its links resolved (a grant through a link is refused by
//! Landlock), plus, for a resolved entry named `bin`, its parent (an install root:
//! `…/node/26.13.0/bin`'s `lib/node_modules` holds `npm`), unless that parent is a top-level
//! directory (`/usr`, `/snap`). A candidate is dropped, never refused, when it does not exist,
//! lies in a denied path of the profile (`agent_deny_read`: server data, the sensitive home
//! paths), or is or holds the home, the project folder, a library root or a denied path
//! (`deny_read` takes out only the listed paths, so `~/.local` would grant everything beside
//! `~/.local/share/keyrings`). So the result always passes `agent_on`'s toolchain checks.
//! Linux only: macOS's and Windows's rows are not in `READY`, and their lists come with them.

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
    if os != Os::Linux {
        return Vec::new();
    }
    let deny = agent_deny_read(os, i);
    let mut guarded: Vec<&Path> = deny.iter().map(PathBuf::as_path).collect();
    guarded.extend([i.home.as_path(), i.project_dir.as_path()]);
    guarded.extend(i.library_roots.iter().map(PathBuf::as_path));
    let keep = |p: &Path| {
        p.is_absolute()
            && !deny.iter().any(|d| p.starts_with(d))
            && !guarded.iter().any(|g| g.starts_with(p))
    };
    let home = crate::data::toolchain_home(os)
        .into_iter()
        .map(|rel| rel.split('/').fold(i.home.clone(), |p, c| p.join(c)));
    let given = path
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && !p.components().any(|c| c == Component::ParentDir));
    let mut out: Vec<PathBuf> = Vec::new();
    for p in home.chain(given) {
        let Some(real) = canonical(&p) else {
            continue;
        };
        if let Some(root) = install_root(&real)
            && keep(&root)
        {
            out.push(root);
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
            ("/h/.cache", "/h/.cache"),
            // mise's `lts` link, an nvm install, a plain `~/bin`, a system entry, a tool under /opt.
            (
                "/h/.local/share/mise/installs/node/lts/bin",
                "/h/.local/share/mise/installs/node/26.13.0/bin",
            ),
            ("/h/.nvm/versions/node/v22/bin", "/h/.nvm/versions/node/v22/bin"),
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
                "/h/.cache",
                "/h/.cargo/bin",
                // `~/.config` holds `gh`'s and gcloud's sign-ins: its `bin` alone.
                "/h/.config/bin",
                "/h/.local/bin",
                // mise's whole tree covers its installs; nvm's install root, not its `bin` alone.
                "/h/.local/share/mise",
                "/h/.npm",
                "/h/.nvm/versions/node/v22",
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

    #[test]
    fn only_linux_has_the_list_yet() {
        let fs = fs(&[("/h/.npm", "/h/.npm"), ("/opt/go/bin", "/opt/go/bin")]);
        let path = vec!["/opt/go/bin".to_owned()];
        for os in [Os::Macos, Os::Windows] {
            assert!(user_toolchains_with(os, &input(Harness::Codex), &path, &fs).is_empty());
        }
    }
}

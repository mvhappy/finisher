//! The user's own toolchains in the `agent` profile on macOS (owner answer O11, spec 7 §8.6.5;
//! #189): the macOS home list (`data/macos/toolchain-home.txt`) and manager roots
//! (`data/macos/toolchain-roots.txt`), with the same guards as on Linux, `/Users` counting as a
//! folder of homes. Pure: the file system is a table.
#![cfg(unix)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use fin_core::events::payloads::agent::{AgentMode, Harness};
use fin_sandbox::profile::{for_os, user_toolchains_in, user_toolchains_with};
use fin_sandbox::{AgentInput, Os};

fn input(harness: Harness) -> AgentInput {
    let project = PathBuf::from("/Users/u/film");
    let data = PathBuf::from("/Users/u/Library/Application Support/Finisher");
    AgentInput {
        session_id: "s1".into(),
        mode: AgentMode::Draft,
        harness,
        workspace_dir: project.join("workspace").join("s1"),
        shared_dir: Some(project.join("workspace").join("shared")),
        project_dir: project,
        library_roots: vec![],
        session_dir: data.join("agents").join("s1"),
        cli_home: vec![],
        secret_files: vec![],
        cli_tmp: None,
        program: None,
        helper: None,
        package_manifest: None,
        toolchains: vec![],
        server_data: data,
        home: PathBuf::from("/Users/u"),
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
fn the_macos_home_list_and_login_path_grant_toolchains_without_the_home_or_a_secret() {
    let fs = fs(&[
        ("/Users/u/.local/bin", "/Users/u/.local/bin"),
        ("/Users/u/.local/share/mise", "/Users/u/.local/share/mise"),
        (
            "/Users/u/.local/share/mise/installs/node/lts/bin",
            "/Users/u/.local/share/mise/installs/node/26.13.0/bin",
        ),
        ("/Users/u/.npm", "/Users/u/.npm"),
        // macOS's caches live under `~/Library/Caches`: the named ones only, never the folder.
        ("/Users/u/Library/Caches", "/Users/u/Library/Caches"),
        (
            "/Users/u/Library/Caches/pnpm",
            "/Users/u/Library/Caches/pnpm",
        ),
        (
            "/Users/u/Library/Caches/go-build",
            "/Users/u/Library/Caches/go-build",
        ),
        // pnpm's home on macOS, a manager root (`PNPM_HOME`).
        ("/Users/u/Library/pnpm", "/Users/u/Library/pnpm"),
        ("/Users/u/Library/pnpm/bin", "/Users/u/Library/pnpm/bin"),
        // A `bin` under the home grants itself alone (review B2), on `/Users` too.
        ("/Users/u/go/bin", "/Users/u/go/bin"),
        ("/Users/other/tool/bin", "/Users/other/tool/bin"),
        // Homebrew's prefixes grant their tool subtrees, never `var/` (services' databases) or
        // `etc/` (their configs): no install root from a `bin` in a manager root with subtrees.
        ("/opt/homebrew", "/opt/homebrew"),
        ("/opt/homebrew/bin", "/opt/homebrew/bin"),
        ("/opt/homebrew/Cellar", "/opt/homebrew/Cellar"),
        ("/opt/homebrew/var", "/opt/homebrew/var"),
        ("/opt/homebrew/etc", "/opt/homebrew/etc"),
        ("/usr/local", "/usr/local"),
        ("/usr/local/bin", "/usr/local/bin"),
        ("/usr/local/var", "/usr/local/var"),
        // Never: the home, a secret, server data, the project's parent, the keychains.
        ("/Users/u", "/Users/u"),
        ("/Users/u/.ssh/bin", "/Users/u/.ssh/bin"),
        (
            "/Users/u/Library/Keychains/bin",
            "/Users/u/Library/Keychains/bin",
        ),
        (
            "/Users/u/Library/Application Support/Finisher/bin",
            "/Users/u/Library/Application Support/Finisher/bin",
        ),
        ("/Users/u/film/bin", "/Users/u/film/bin"),
        ("/Users/u/Library/bin", "/Users/u/Library/bin"),
    ]);
    let path: Vec<String> = [
        "/Users/u/.local/share/mise/installs/node/lts/bin",
        "/Users/u/Library/pnpm/bin",
        "/Users/u/go/bin",
        "/Users/other/tool/bin",
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/Users/u",
        "/Users/u/.ssh/bin",
        "/Users/u/Library/Keychains/bin",
        "/Users/u/Library/Application Support/Finisher/bin",
        "/Users/u/film/bin",
        "/Users/u/Library/bin",
    ]
    .map(String::from)
    .to_vec();
    let i = input(Harness::Codex);
    let got = user_toolchains_with(Os::Macos, &i, &path, &fs);
    assert_eq!(
        strs(&got),
        [
            "/Users/other/tool/bin",
            "/Users/u/.local/bin",
            "/Users/u/.local/share/mise",
            "/Users/u/.npm",
            "/Users/u/Library/Caches/go-build",
            "/Users/u/Library/Caches/pnpm",
            // `~/Library` holds the keychains: its `bin` alone.
            "/Users/u/Library/bin",
            "/Users/u/Library/pnpm",
            // Inside the project (read anyway): kept, as on Linux; never its parent.
            "/Users/u/film/bin",
            "/Users/u/go/bin",
            "/opt/homebrew/Cellar",
            "/opt/homebrew/bin",
            "/usr/local/bin",
        ],
        "{got:?}"
    );
    for h in [Harness::Codex, Harness::ClaudeCode, Harness::Fake] {
        let mut i = input(h);
        i.toolchains = user_toolchains_with(Os::Macos, &i, &path, &fs);
        for_os::agent(Os::Macos, &i).unwrap();
    }
}

/// Of `~/Library` and `~/.cache` only named caches, never the folders (owner, 2026-11-26).
#[test]
fn the_macos_home_list_names_caches_never_the_whole_cache_or_library() {
    let list = fin_sandbox::data::toolchain_home(Os::Macos);
    for whole in [
        ".cache",
        "Library",
        "Library/Caches",
        "Library/Application Support",
    ] {
        assert!(!list.contains(&whole), "{whole} {list:?}");
    }
    for want in [
        ".local/share/mise",
        ".npm",
        "Library/Caches/pnpm",
        ".cargo/bin",
    ] {
        assert!(list.contains(&want), "{want} {list:?}");
    }
    let roots = fin_sandbox::data::toolchain_roots(Os::Macos);
    for want in [
        "~/.volta",
        "~/.bun",
        "~/.pyenv",
        "~/Library/pnpm",
        "~/miniconda3",
    ] {
        assert!(roots.contains(&want), "{want} {roots:?}");
    }
    assert!(!roots.iter().any(|r| r.starts_with("/home/")), "{roots:?}");
}

/// The official Go installer's `/usr/local/go` is granted whole from its `bin` (`go` finds
/// GOROOT there, review S2), Homebrew's code (`/opt/homebrew/Library`) with its prefix's tools
/// (O1); `/usr/local/mysql`, which holds `data/`, gives its `bin` alone.
#[test]
fn usr_local_go_and_homebrews_library_are_granted_mysql_is_not() {
    let fs = fs(&[
        ("/usr/local", "/usr/local"),
        ("/usr/local/go", "/usr/local/go"),
        ("/usr/local/go/bin", "/usr/local/go/bin"),
        ("/usr/local/mysql", "/usr/local/mysql"),
        ("/usr/local/mysql/bin", "/usr/local/mysql/bin"),
        ("/usr/local/mysql/data", "/usr/local/mysql/data"),
        ("/opt/homebrew", "/opt/homebrew"),
        ("/opt/homebrew/bin", "/opt/homebrew/bin"),
        ("/opt/homebrew/Library", "/opt/homebrew/Library"),
    ]);
    let path: Vec<String> = [
        "/usr/local/go/bin",
        "/usr/local/mysql/bin",
        "/opt/homebrew/bin",
    ]
    .map(String::from)
    .to_vec();
    let got = user_toolchains_with(Os::Macos, &input(Harness::Codex), &path, &fs);
    assert_eq!(
        strs(&got),
        [
            "/opt/homebrew/Library",
            "/opt/homebrew/bin",
            "/usr/local/go",
            "/usr/local/mysql/bin",
        ],
        "{got:?}"
    );
}

/// Seatbelt follows a link only with `file-read-metadata` on the link itself (re-check 2 of #189:
/// Homebrew's `openssl@3/cert.pem` → `../ca-certificates/cert.pem`, `openssl verify` error 18
/// confined): on macOS a link subtree, or a listed `*.toml` link (a stow-style mise config),
/// whose target lies in another granted root is granted as the link itself; a link whose target
/// is denied (a secret, server data) or ungranted is not.
#[test]
fn a_link_whose_target_is_granted_is_granted_itself_on_macos() {
    let fs = fs(&[
        ("/opt/homebrew", "/opt/homebrew"),
        ("/opt/homebrew/bin", "/opt/homebrew/bin"),
        (
            "/opt/homebrew/etc/ca-certificates",
            "/opt/homebrew/etc/ca-certificates",
        ),
        ("/opt/homebrew/etc/openssl@3", "/opt/homebrew/etc/openssl@3"),
        (
            "/opt/homebrew/etc/openssl@3/certs",
            "/opt/homebrew/etc/openssl@3/certs",
        ),
        // Homebrew's current openssl (`OPENSSLDIR` `etc/openssl@4`), the same layout.
        ("/opt/homebrew/etc/openssl@4", "/opt/homebrew/etc/openssl@4"),
        (
            "/opt/homebrew/etc/openssl@4/cert.pem",
            "/opt/homebrew/etc/ca-certificates/cert.pem",
        ),
        (
            "/opt/homebrew/etc/openssl@3/cert.pem",
            "/opt/homebrew/etc/ca-certificates/cert.pem",
        ),
        ("/Users/u/.config/mise", "/Users/u/.config/mise"),
        (
            "/Users/u/.config/mise/config.toml",
            "/Users/u/dotfiles/mise/config.toml",
        ),
        (
            "/Users/u/.config/mise/evil.toml",
            "/Users/u/.ssh/id_ed25519",
        ),
        (
            "/Users/u/.config/mise/data.toml",
            "/Users/u/Library/Application Support/Finisher/auth/local.key",
        ),
    ]);
    let files = |d: &Path| -> Vec<PathBuf> {
        if d != Path::new("/Users/u/.config/mise") {
            return vec![];
        }
        ["config.toml", "evil.toml", "data.toml"]
            .iter()
            .map(|f| d.join(f))
            .collect()
    };
    let path = vec!["/opt/homebrew/bin".to_owned()];
    let got = user_toolchains_in(Os::Macos, &input(Harness::Codex), &path, &fs, &files);
    assert_eq!(
        strs(&got),
        [
            // The stow target and its link (mise opens the link).
            "/Users/u/.config/mise/config.toml",
            "/Users/u/dotfiles/mise/config.toml",
            "/opt/homebrew/bin",
            "/opt/homebrew/etc/ca-certificates",
            "/opt/homebrew/etc/openssl@3/cert.pem",
            "/opt/homebrew/etc/openssl@3/certs",
            "/opt/homebrew/etc/openssl@4/cert.pem",
        ],
        "{got:?}"
    );
    // Linux needs no link grant (Landlock checks the target alone): the link is left out.
    let linux = user_toolchains_in(Os::Linux, &input(Harness::Codex), &path, &fs, &files);
    assert!(
        !strs(&linux)
            .iter()
            .any(|p| p.ends_with("openssl@3/cert.pem")),
        "{linux:?}"
    );
}

/// The macOS link grant's two guards (re-check 3 of #189), each failing this test if removed: a
/// link whose parent is itself a link (Seatbelt's link read root covers the last component only)
/// and a link whose target lies in no granted root are not granted.
#[test]
fn a_link_grant_needs_a_real_parent_and_a_granted_target() {
    let fs = fs(&[
        ("/opt/homebrew", "/opt/homebrew"),
        ("/opt/homebrew/bin", "/opt/homebrew/bin"),
        (
            "/opt/homebrew/etc/ca-certificates",
            "/opt/homebrew/etc/ca-certificates",
        ),
        // `openssl@3` itself a link: its `cert.pem` link has a linked parent.
        ("/opt/homebrew/etc/openssl@3", "/opt/homebrew/etc/ssl-real"),
        (
            "/opt/homebrew/etc/openssl@3/cert.pem",
            "/opt/homebrew/etc/ca-certificates/cert.pem",
        ),
        ("/opt/homebrew/etc/openssl@4", "/opt/homebrew/etc/openssl@4"),
        // A target outside every grant.
        (
            "/opt/homebrew/etc/openssl@4/cert.pem",
            "/somewhere/else/cert.pem",
        ),
    ]);
    let path = vec!["/opt/homebrew/bin".to_owned()];
    let got = user_toolchains_in(Os::Macos, &input(Harness::Codex), &path, &fs, &|_| vec![]);
    for p in [
        "/opt/homebrew/etc/openssl@3/cert.pem",
        "/opt/homebrew/etc/openssl@4/cert.pem",
    ] {
        assert!(!strs(&got).contains(&p), "{p}: {got:?}");
    }
    assert!(
        strs(&got).contains(&"/opt/homebrew/etc/ca-certificates"),
        "{got:?}"
    );
}

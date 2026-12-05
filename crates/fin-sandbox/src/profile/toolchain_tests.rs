//! Tests of `toolchain.rs` (split out: the source file limit).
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
        secret_files: vec![],
        cli_tmp: None,
        program: None,
        helper: None,
        package_manifest: None,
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
        // brew's openssl reads its certificates and its config here; the rest of its `etc`
        // (service configs, `redis.conf`'s password; openssl's own `private/`) is never
        // granted (re-review round 3; re-check of #189). `cert.pem` is a link into
        // `ca-certificates/`, which is granted; on Linux the link needs no grant (Landlock checks
        // only the target) and is left out; macOS grants it as the link (re-check 2, the
        // macOS test file).
        (
            "/home/linuxbrew/.linuxbrew/etc/openssl@3",
            "/home/linuxbrew/.linuxbrew/etc/openssl@3",
        ),
        (
            "/home/linuxbrew/.linuxbrew/etc/openssl@3/certs",
            "/home/linuxbrew/.linuxbrew/etc/openssl@3/certs",
        ),
        (
            "/home/linuxbrew/.linuxbrew/etc/openssl@3/openssl.cnf",
            "/home/linuxbrew/.linuxbrew/etc/openssl@3/openssl.cnf",
        ),
        (
            "/home/linuxbrew/.linuxbrew/etc/openssl@3/cert.pem",
            "/home/linuxbrew/.linuxbrew/etc/ca-certificates/cert.pem",
        ),
        (
            "/home/linuxbrew/.linuxbrew/etc/ca-certificates",
            "/home/linuxbrew/.linuxbrew/etc/ca-certificates",
        ),
        (
            "/home/linuxbrew/.linuxbrew/etc/openssl@3/private",
            "/home/linuxbrew/.linuxbrew/etc/openssl@3/private",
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
            "/home/linuxbrew/.linuxbrew/etc/ca-certificates",
            "/home/linuxbrew/.linuxbrew/etc/openssl@3/certs",
            "/home/linuxbrew/.linuxbrew/etc/openssl@3/openssl.cnf",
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
    assert!(subtrees.contains(&"Cellar") && subtrees.contains(&"etc/openssl@3/certs"));
    assert!(!subtrees.contains(&"etc/openssl@3"), "{subtrees:?}");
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

/// mise's configuration folder holds its sops age key (`age.txt`) beside the tool configuration:
/// every regular `*.toml` file directly in it (`config.toml`, `mise.toml`, `config.<env>.toml`,
/// their `.local` forms; mise 2026.11's `mise config ls`) and `conf.d/` are granted, each file by
/// itself, never the folder, the key or any other file (review S1, re-check B1, #189).
#[test]
fn mise_config_files_are_read_never_its_folder_or_its_key() {
    for os in [Os::Linux, Os::Macos] {
        let list = crate::data::toolchain_home(os);
        assert!(!list.contains(&".config/mise"), "{os:?} {list:?}");
        for f in [".config/mise/*.toml", ".config/mise/conf.d"] {
            assert!(list.contains(&f), "{os:?} {f} {list:?}");
        }
        assert!(!list.iter().any(|e| e.contains("age")), "{os:?} {list:?}");
        let i = input(Harness::Codex);
        let fs = fs(&[
            ("/h/.config/mise", "/h/.config/mise"),
            ("/h/.config/mise/config.toml", "/h/.config/mise/config.toml"),
            ("/h/.config/mise/mise.toml", "/h/.config/mise/mise.toml"),
            (
                "/h/.config/mise/config.dev.toml",
                "/h/.config/mise/config.dev.toml",
            ),
            ("/h/.config/mise/conf.d", "/h/.config/mise/conf.d"),
            ("/h/.config/mise/age.txt", "/h/.config/mise/age.txt"),
            ("/h/.config/mise/notes.md", "/h/.config/mise/notes.md"),
            ("/h/.config/mise/sub.toml", "/h/.config/mise/sub.toml"),
        ]);
        // `sub.toml` is a folder: only regular files are listed.
        let list_dir = |d: &Path| -> Vec<PathBuf> {
            if d != Path::new("/h/.config/mise") {
                return vec![];
            }
            [
                "config.toml",
                "mise.toml",
                "config.dev.toml",
                "age.txt",
                "notes.md",
            ]
            .iter()
            .map(|f| d.join(f))
            .collect()
        };
        let got = user_toolchains_in(os, &i, &[], &fs, &list_dir);
        assert_eq!(
            strs(&got),
            [
                "/h/.config/mise/conf.d",
                "/h/.config/mise/config.dev.toml",
                "/h/.config/mise/config.toml",
                "/h/.config/mise/mise.toml",
            ],
            "{os:?}"
        );
        // And the key is denied outright, as a second layer.
        assert!(
            super::super::agent::agent_deny_read(os, &i)
                .unwrap()
                .contains(&PathBuf::from("/h/.config/mise/age.txt")),
            "{os:?}"
        );
    }
}

/// On the real file system: only regular `*.toml` files with one link are listed: a folder named
/// `sub.toml` is not a file, and a hard-linked `*.toml` (`nlink > 1`) could name a file the deny
/// list knows by another path, so neither is granted (re-check 2 of #189).
#[test]
fn the_mise_listing_takes_single_link_regular_files_only() {
    let dir = tempfile::tempdir().unwrap();
    let home = std::fs::canonicalize(dir.path()).unwrap();
    let mise = home.join(".config/mise");
    std::fs::create_dir_all(mise.join("sub.toml")).unwrap();
    std::fs::write(mise.join("config.toml"), "[tools]\n").unwrap();
    std::fs::write(home.join("secret"), "s").unwrap();
    std::fs::hard_link(home.join("secret"), mise.join("linked.toml")).unwrap();
    let mut i = input(Harness::Codex);
    i.home = home.clone();
    for os in [Os::Linux, Os::Macos] {
        let got = user_toolchains(os, &i, &[]);
        let mise_grants: Vec<&PathBuf> = got.iter().filter(|p| p.starts_with(&mise)).collect();
        assert_eq!(mise_grants, [&mise.join("config.toml")], "{os:?} {got:?}");
    }
}

/// sops's age keys are denied on both OSes (orchestration decision on #189): its default key
/// file (`~/.config/sops/age/keys.txt`; macOS also `~/Library/Application Support/sops/age/`)
/// and the one the login environment names (`SOPS_AGE_KEY_FILE`, `AgentInput.secret_files`); a
/// mise `*.toml` that is a link to one is not granted.
#[test]
fn sops_age_keys_are_denied_and_never_granted_through_mise() {
    for os in [Os::Linux, Os::Macos] {
        let mut i = input(Harness::Codex);
        i.secret_files = vec![PathBuf::from("/keys/age.txt")];
        let deny = super::super::agent::agent_deny_read(os, &i).unwrap();
        for want in ["/h/.config/sops/age/keys.txt", "/keys/age.txt"] {
            assert!(
                deny.contains(&PathBuf::from(want)),
                "{os:?} {want} {deny:?}"
            );
        }
        if os == Os::Macos {
            let p = PathBuf::from("/h/Library/Application Support/sops/age/keys.txt");
            assert!(deny.contains(&p), "{deny:?}");
        }
        let fs = fs(&[
            ("/h/.config/mise", "/h/.config/mise"),
            ("/h/.config/mise/config.toml", "/h/.config/mise/config.toml"),
            ("/h/.config/mise/k.toml", "/keys/age.txt"),
            ("/h/.config/mise/s.toml", "/h/.config/sops/age/keys.txt"),
        ]);
        let files = |d: &Path| -> Vec<PathBuf> {
            ["config.toml", "k.toml", "s.toml"]
                .iter()
                .map(|f| d.join(f))
                .collect()
        };
        let got = user_toolchains_in(os, &i, &[], &fs, &files);
        assert_eq!(strs(&got), ["/h/.config/mise/config.toml"], "{os:?}");
    }
}

/// A deny list that cannot be built (a link through a missing folder and `..`, #874) grants no
/// toolchain at all: the session's policy refuses it anyway, and nothing is granted beside it.
#[cfg(unix)]
#[test]
fn an_unresolvable_deny_grants_no_toolchain() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let home = root.join("h");
    let bin = root.join("tools/bin");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    let mut i = input(Harness::Codex);
    i.home = home.clone();
    let path = [bin.to_string_lossy().into_owned()];
    for os in [Os::Linux, Os::Macos] {
        let got = user_toolchains(os, &i, &path);
        assert!(got.iter().any(|g| bin.starts_with(g)), "{os:?}: {got:?}");
    }
    std::os::unix::fs::symlink("gone/../elsewhere", home.join(".ssh")).unwrap();
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(
            user_toolchains(os, &i, &path),
            Vec::<PathBuf>::new(),
            "{os:?}"
        );
    }
}

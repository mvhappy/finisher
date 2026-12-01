//! A CLI installed inside its own denied home (#874, lane B's #831 review): Codex's standalone
//! installer puts `codex` at `~/.codex/packages/standalone/releases/<version>-<triple>/bin/codex`
//! (`~/.local/bin/codex` links to it), and `~/.codex` is a denied path. The binary is granted as
//! that one file (a hole, `files`), never its folder, and nothing else of the home is lifted.

use super::*;
use std::path::Path;

fn input(root: &Path) -> AgentInput {
    let project = root.join("p");
    let data = root.join("data");
    AgentInput {
        session_id: "s1".into(),
        mode: AgentMode::Draft,
        harness: Harness::Codex,
        workspace_dir: project.join("workspace").join("s1"),
        shared_dir: Some(project.join("workspace").join("shared")),
        project_dir: project,
        library_roots: vec![],
        session_dir: data.join("agents").join("s1"),
        cli_home: vec![],
        secret_files: vec![],
        cli_tmp: None,
        toolchains: vec![],
        server_data: data,
        home: root.join("home"),
        fin: None,
    }
}

/// The standalone installer's release binary under `home`.
fn standalone(home: &Path) -> PathBuf {
    under(
        home,
        ".codex/packages/standalone/releases/0.167.0-aarch64-apple-darwin/bin/codex",
    )
}

#[test]
fn a_standalone_codex_in_the_denied_codex_home_is_granted_as_one_file() {
    let root = PathBuf::from("/r");
    let home = root.join("home");
    let bin = standalone(&home);
    for os in [Os::Macos, Os::Linux] {
        // The probe and detection's `--version`: no CLI home, so `~/.codex` stays denied.
        let mut i = input(&root);
        i.toolchains = vec![bin.clone()];
        let p = agent_on(os, &i).unwrap_or_else(|e| panic!("{os:?}: {e}"));
        assert_eq!(
            p.files,
            std::slice::from_ref(&bin),
            "{os:?}: the binary alone, as a file"
        );
        assert!(p.read_roots().contains(&bin), "{os:?}");
        assert!(
            p.deny_read.contains(&home.join(".codex")),
            "{os:?}: the home stays denied"
        );
        assert!(
            !p.read_roots()
                .iter()
                .any(|r| r != &bin && r.starts_with(home.join(".codex"))),
            "{os:?}: nothing else of the home is read"
        );
        // A session on another Codex home (`CODEX_HOME`): `~/.codex` is denied there too.
        i.cli_home = vec![root.join("codex-home")];
        let p = agent_on(os, &i).unwrap_or_else(|e| panic!("{os:?} on CODEX_HOME: {e}"));
        assert_eq!(p.files, std::slice::from_ref(&bin), "{os:?}");
        // A session on `~/.codex` itself reads its home anyway: no file hole is needed.
        i.cli_home = vec![home.join(".codex")];
        let p = agent_on(os, &i).unwrap_or_else(|e| panic!("{os:?} on ~/.codex: {e}"));
        assert!(p.files.is_empty(), "{os:?}");
        assert!(p.read_roots().contains(&bin), "{os:?}");
    }
}

#[test]
fn only_a_file_inside_the_harnesss_own_home_is_a_hole() {
    let root = PathBuf::from("/r");
    let home = root.join("home");
    let mut i = input(&root);
    // Another harness's install in `~/.codex`, Codex's in another denied path, the home itself,
    // a server-data path inside it and a secret file inside it: each refused, as before.
    let mut claude = input(&root);
    claude.harness = Harness::ClaudeCode;
    claude.toolchains = vec![standalone(&home)];
    let e = agent_on(Os::Macos, &claude).unwrap_err().to_string();
    assert!(
        e.contains("toolchains") && e.contains("is inside the denied path"),
        "{e}"
    );
    for bad in [
        home.join(".codex"),
        under(&home, ".ssh/codex"),
        under(&home, ".claude/bin/codex"),
    ] {
        i.toolchains = vec![bad.clone()];
        let e = agent_on(Os::Macos, &i).unwrap_err().to_string();
        assert!(e.contains("toolchains"), "{bad:?}: {e}");
    }
    let key = under(&home, ".codex/age/keys.txt");
    i.secret_files = vec![key.clone()];
    i.toolchains = vec![key];
    let e = agent_on(Os::Linux, &i).unwrap_err().to_string();
    assert!(e.contains("toolchains"), "a secret file: {e}");
}

#[test]
fn windows_grants_no_file_inside_a_denied_home() {
    // The Windows layer does not hold a file root to one regular file (`files` is checked by
    // Seatbelt and Landlock only), so a hole there could become a folder's subtree: refused, as
    // the CLI home itself is (owner question O10).
    let root = PathBuf::from("C:\\r");
    let home = root.join("home");
    let mut i = input(&root);
    i.home = home.clone();
    i.toolchains = vec![under(
        &home,
        ".codex/packages/standalone/releases/0.167.0-x86_64-pc-windows-msvc/bin/codex.exe",
    )];
    if !cfg!(windows) {
        return; // Windows paths are not absolute on POSIX
    }
    let e = agent_on(Os::Windows, &i).unwrap_err().to_string();
    assert!(e.contains("is inside the denied path"), "{e}");
}

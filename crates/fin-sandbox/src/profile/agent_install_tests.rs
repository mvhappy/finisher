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
        program: None,
        helper: None,
        package_manifest: None,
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
        i.program = Some(bin.clone());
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
        // Only the denied-home program must have one link (#874); other file roots need not.
        assert_eq!(p.one_link, p.files, "{os:?}");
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
    claude.program = Some(standalone(&home));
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
        i.program = Some(bad.clone());
        let e = agent_on(Os::Macos, &i).unwrap_err().to_string();
        assert!(e.contains("toolchains"), "{bad:?}: {e}");
    }
    let key = under(&home, ".codex/age/keys.txt");
    i.secret_files = vec![key.clone()];
    i.toolchains = vec![key.clone()];
    i.program = Some(key);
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
    i.program = i.toolchains.first().cloned();
    if !cfg!(windows) {
        return; // Windows paths are not absolute on POSIX
    }
    let e = agent_on(Os::Windows, &i).unwrap_err().to_string();
    assert!(e.contains("is inside the denied path"), "{e}");
}

#[test]
fn only_the_launched_program_is_a_hole() {
    // The hole is the spawn's own executable (`program`, which the launcher holds `argv[0]` to),
    // never another entry of the home: `auth.json` supplied as a toolchain is refused.
    let root = PathBuf::from("/r");
    let home = root.join("home");
    let bin = standalone(&home);
    let auth = under(&home, ".codex/auth.json");
    let sibling = bin.with_file_name("auth.json");
    for os in [Os::Macos, Os::Linux] {
        for (toolchains, program) in [
            (vec![auth.clone()], Some(bin.clone())),
            (vec![sibling.clone()], Some(bin.clone())),
            (vec![bin.clone(), auth.clone()], Some(bin.clone())),
            (vec![bin.clone()], None),
            (vec![bin.clone()], Some(root.join("usr/bin/codex"))),
        ] {
            let mut i = input(&root);
            i.toolchains = toolchains.clone();
            i.program = program.clone();
            let e = refusal(agent_on(os, &i));
            assert!(
                e.contains("toolchains") && e.contains("is inside the denied path"),
                "{os:?} {toolchains:?} {program:?}: {e}"
            );
        }
    }
}

/// The standalone release's code-mode host, in its `codex-resources` (#831).
fn standalone_host(home: &Path) -> PathBuf {
    under(
        home,
        ".codex/packages/standalone/releases/0.167.0-aarch64-apple-darwin/codex-resources/codex-code-mode-host",
    )
}

/// The standalone release's package manifest (#831): with it the release is a package.
fn standalone_manifest(home: &Path) -> PathBuf {
    under(
        home,
        ".codex/packages/standalone/releases/0.167.0-aarch64-apple-darwin/codex-package.json",
    )
}

#[test]
fn the_standalone_codex_host_is_granted_as_one_file_beside_the_program() {
    // A session on another `CODEX_HOME` with Codex's standalone install in `~/.codex` (#831): the
    // host Codex starts is the second file of the hole, `~/.codex` itself stays denied.
    let root = PathBuf::from("/r");
    let home = root.join("home");
    let (bin, host) = (standalone(&home), standalone_host(&home));
    let manifest = standalone_manifest(&home);
    for os in [Os::Macos, Os::Linux] {
        let mut i = input(&root);
        i.cli_home = vec![root.join("codex-home")];
        i.toolchains = vec![bin.clone(), host.clone()];
        i.program = Some(bin.clone());
        i.helper = Some(host.clone());
        i.package_manifest = Some(manifest.clone());
        let p = agent_on(os, &i).unwrap_or_else(|e| panic!("{os:?}: {e}"));
        assert_eq!(
            p.files,
            vec![bin.clone(), host.clone(), manifest.clone()],
            "{os:?}"
        );
        assert_eq!(p.one_link, p.files, "{os:?}: each holds one link");
        assert!(p.deny_read.contains(&home.join(".codex")), "{os:?}");
        assert!(
            !p.read_roots()
                .iter()
                .any(|r| !p.files.contains(r) && r.starts_with(home.join(".codex"))),
            "{os:?}: nothing else of the home is read"
        );
    }
}

#[test]
fn only_the_named_helper_is_a_hole_and_only_codexs_host() {
    let root = PathBuf::from("/r");
    let home = root.join("home");
    let (bin, host) = (standalone(&home), standalone_host(&home));
    let auth = under(&home, ".codex/auth.json");
    let sibling = host.with_file_name("rg");
    for os in [Os::Macos, Os::Linux] {
        // Another file beside it, or the host not named as the helper: refused as before.
        for (toolchains, helper) in [
            (vec![bin.clone(), auth.clone()], Some(host.clone())),
            (vec![bin.clone(), sibling.clone()], Some(host.clone())),
            (vec![bin.clone(), host.clone()], None),
        ] {
            let mut i = input(&root);
            i.toolchains = toolchains.clone();
            i.program = Some(bin.clone());
            i.helper = helper.clone();
            let e = refusal(agent_on(os, &i));
            assert!(
                e.contains("toolchains") && e.contains("is inside the denied path"),
                "{os:?} {toolchains:?} {helper:?}: {e}"
            );
        }
        // A helper that is not Codex's host (`auth.json`): no hole, so denied as any toolchain.
        let mut i = input(&root);
        i.program = Some(bin.clone());
        i.helper = Some(auth.clone());
        i.toolchains = vec![bin.clone(), auth.clone()];
        let e = refusal(agent_on(os, &i));
        assert!(
            e.contains("toolchains") && e.contains("auth.json is inside the denied path"),
            "{os:?} auth.json: {e}"
        );
        // Another harness's, or one without a launched program: refused whatever the toolchains.
        i.helper = Some(host.clone());
        i.toolchains = vec![host.clone()];
        i.program = None;
        let e = refusal(agent_on(os, &i));
        assert!(e.contains("helper"), "{os:?} no program: {e}");
        i.harness = Harness::ClaudeCode;
        i.program = Some(bin.clone());
        let e = refusal(agent_on(os, &i));
        assert!(e.contains("helper"), "{os:?} Claude Code: {e}");
    }
}

#[test]
fn the_helper_is_a_hole_only_where_the_launched_codex_looks_for_it() {
    // Codex review of 2e9457965: an unrelated program (`/bin/cat`) with a host-named file of the
    // Codex home, or a host of another install, is no hole; `auth.json` stays denied.
    let root = PathBuf::from("/r");
    let home = root.join("home");
    let (bin, host) = (standalone(&home), standalone_host(&home));
    let other = under(
        &home,
        ".codex/packages/standalone/releases/0.166.0-aarch64-apple-darwin",
    );
    let loose = under(&home, ".codex/codex-code-mode-host");
    for os in [Os::Macos, Os::Linux] {
        for (program, helper) in [
            (root.join("bin/cat"), host.clone()),
            (root.join("usr/local/bin/codex"), host.clone()),
            (other.join("bin/codex"), host.clone()),
            (
                bin.clone(),
                under(&other, "codex-resources/codex-code-mode-host"),
            ),
            (bin.clone(), loose.clone()),
        ] {
            let mut i = input(&root);
            i.cli_home = vec![root.join("codex-home")];
            i.toolchains = vec![program.clone(), helper.clone()];
            i.program = Some(program.clone());
            i.helper = Some(helper.clone());
            let e = refusal(agent_on(os, &i));
            assert!(
                e.contains(&format!(
                    "toolchains: {} is inside the denied path",
                    helper.display()
                )),
                "{os:?} {program:?} {helper:?}: {e}"
            );
        }
        // Each place the launched Codex looks: its package's `codex-resources` and `bin` (with
        // its manifest); without one, its sibling and the standalone release's resources.
        let manifest = standalone_manifest(&home);
        let sibling = bin.with_file_name("codex-code-mode-host");
        let bin_resources = bin
            .with_file_name("codex-resources")
            .join("codex-code-mode-host");
        for (helper, m) in [
            (host.clone(), Some(&manifest)),
            (sibling.clone(), Some(&manifest)),
            (sibling.clone(), None),
            (bin_resources.clone(), None),
        ] {
            let p = agent_on(os, &with_helper(&root, &bin, &helper, m))
                .unwrap_or_else(|e| panic!("{os:?} {helper:?} {m:?}: {e}"));
            assert!(p.files.contains(&helper), "{os:?}");
        }
        // Where the resolver does not look: a package's resources without its manifest, the
        // standalone layout's `bin/codex-resources` beside a package.
        for (helper, m) in [
            (host.clone(), None),
            (bin_resources.clone(), Some(&manifest)),
        ] {
            let e = refusal(agent_on(os, &with_helper(&root, &bin, &helper, m)));
            assert!(
                e.contains(&format!(
                    "toolchains: {} is inside the denied path",
                    helper.display()
                )),
                "{os:?} {helper:?} {m:?}: {e}"
            );
        }
    }
}

/// A session on another Codex home launching `bin` with `helper` (and its manifest `m`).
fn with_helper(root: &Path, bin: &Path, helper: &Path, m: Option<&PathBuf>) -> AgentInput {
    let mut i = input(root);
    i.cli_home = vec![root.join("codex-home")];
    i.toolchains = vec![bin.to_path_buf(), helper.to_path_buf()];
    i.program = Some(bin.to_path_buf());
    i.helper = Some(helper.to_path_buf());
    i.package_manifest = m.cloned();
    i
}

#[test]
fn an_unrelated_program_in_a_codex_layout_gets_its_own_file_only() {
    // Codex review of fb9170507: any executable in the denied home shaped like a release
    // (`bin/<tool>`), launched as `program`, is granted its own file; never a file of another
    // name beside it as its host or manifest.
    let root = PathBuf::from("/r");
    let home = root.join("home");
    let rel = under(
        &home,
        ".codex/packages/standalone/releases/0.167.0-aarch64-apple-darwin",
    );
    let tool = rel.join("bin/tool");
    for os in [Os::Macos, Os::Linux] {
        let mut i = input(&root);
        i.cli_home = vec![root.join("codex-home")];
        i.toolchains = vec![tool.clone()];
        i.program = Some(tool.clone());
        let p = agent_on(os, &i).unwrap_or_else(|e| panic!("{os:?}: {e}"));
        assert_eq!(p.files, std::slice::from_ref(&tool), "{os:?}");
        for (helper, m) in [
            (rel.join("bin/auth.json"), None),
            (
                rel.join("codex-resources/rg"),
                Some(rel.join("codex-package.json")),
            ),
            (rel.join("bin/codex"), None),
            (
                under(&home, ".codex/auth.json"),
                Some(rel.join("codex-package.json")),
            ),
        ] {
            let e = refusal(agent_on(
                os,
                &with_helper(&root, &tool, &helper, m.as_ref()),
            ));
            assert!(
                e.contains(&format!("{} is inside the denied path", helper.display())),
                "{os:?} {helper:?}: {e}"
            );
        }
        // A manifest of another name, given as the package's: no hole.
        let mut i = input(&root);
        i.cli_home = vec![root.join("codex-home")];
        let bad = rel.join("codex-package.json.bak");
        i.toolchains = vec![tool.clone(), bad.clone()];
        i.program = Some(tool.clone());
        i.package_manifest = Some(bad.clone());
        let e = refusal(agent_on(os, &i));
        assert!(e.contains(&bad.display().to_string()), "{os:?}: {e}");
    }
}

#[test]
fn the_launched_codexs_package_manifest_is_a_hole_and_no_other_file() {
    // Codex review of 2e9457965: Codex's resolver tests `<package>/codex-package.json` to find its
    // package, and so the host in `codex-resources`; inside the denied `~/.codex` that one file is
    // granted with the program, nothing beside it.
    let root = PathBuf::from("/r");
    let home = root.join("home");
    let (bin, host) = (standalone(&home), standalone_host(&home));
    let release = under(
        &home,
        ".codex/packages/standalone/releases/0.167.0-aarch64-apple-darwin",
    );
    let manifest = release.join("codex-package.json");
    let other = under(
        &home,
        ".codex/packages/standalone/releases/0.166.0-aarch64-apple-darwin/codex-package.json",
    );
    for os in [Os::Macos, Os::Linux] {
        let mut i = input(&root);
        i.cli_home = vec![root.join("codex-home")];
        i.toolchains = vec![bin.clone(), host.clone()];
        i.program = Some(bin.clone());
        i.helper = Some(host.clone());
        i.package_manifest = Some(manifest.clone());
        let p = agent_on(os, &i).unwrap_or_else(|e| panic!("{os:?}: {e}"));
        let mut files = p.files.clone();
        files.sort();
        let mut want = vec![bin.clone(), host.clone(), manifest.clone()];
        want.sort();
        assert_eq!(files, want, "{os:?}");
        assert_eq!(p.one_link, p.files, "{os:?}: each holds one link");
        assert!(p.deny_read.contains(&home.join(".codex")), "{os:?}");
        // Another release's manifest, `auth.json` named as one, or a manifest the program's
        // Codex does not test: no hole.
        for bad in [
            other.clone(),
            under(&home, ".codex/auth.json"),
            bin.with_file_name("codex-package.json"),
        ] {
            i.toolchains = vec![bin.clone()];
            i.helper = None;
            i.package_manifest = Some(bad.clone());
            let e = refusal(agent_on(os, &i));
            assert!(
                e.contains(&format!(
                    "packageManifest: {} is not the launched program's package manifest",
                    bad.display()
                )),
                "{os:?} {bad:?}: {e}"
            );
        }
        // Never as a toolchain too (blocker 2 of the review of fb9170507).
        i.toolchains = vec![bin.clone(), manifest.clone()];
        i.package_manifest = Some(manifest.clone());
        let e = refusal(agent_on(os, &i));
        assert!(e.contains("not a toolchain"), "{os:?}: {e}");
        i.toolchains = vec![bin.clone()];
        // Only with a launched Codex.
        i.toolchains = vec![manifest.clone()];
        i.package_manifest = Some(manifest.clone());
        i.program = None;
        assert!(
            refusal(agent_on(os, &i)).contains("packageManifest"),
            "{os:?}"
        );
        i.program = Some(bin.clone());
        i.harness = Harness::ClaudeCode;
        assert!(
            refusal(agent_on(os, &i)).contains("packageManifest"),
            "{os:?}"
        );
    }
}

#[test]
fn a_manifest_outside_the_home_is_one_read_and_never_in_another_denied_path() {
    // Codex review of fb9170507: the manifest is granted only as `packageManifest`, the launched
    // program's own; outside the denied home that one file is read (not a hole), inside another
    // denied path (`~/.ssh`) refused.
    let root = PathBuf::from("/r");
    let home = root.join("home");
    let bin = root.join("opt/codex/bin/codex");
    let manifest = root.join("opt/codex/codex-package.json");
    for os in [Os::Macos, Os::Linux] {
        let mut i = input(&root);
        i.toolchains = vec![bin.clone()];
        i.program = Some(bin.clone());
        i.package_manifest = Some(manifest.clone());
        let p = agent_on(os, &i).unwrap_or_else(|e| panic!("{os:?}: {e}"));
        assert!(p.read_roots().contains(&manifest), "{os:?}");
        assert!(p.files.is_empty(), "{os:?}: {:?}", p.files);
        // An unrelated file named as it is no manifest of the program: refused.
        i.package_manifest = Some(root.join("etc/notes.json"));
        let e = refusal(agent_on(os, &i));
        assert!(
            e.contains("not the launched program's package manifest"),
            "{os:?}: {e}"
        );
        // A program in `~/.ssh`'s shape: its manifest stays denied.
        let ssh = home.join(".ssh/pkg");
        i.toolchains = vec![];
        i.program = Some(ssh.join("bin/codex"));
        i.package_manifest = Some(ssh.join("codex-package.json"));
        let e = refusal(agent_on(os, &i));
        assert!(
            e.contains("packageManifest: ") && e.contains("is inside the denied path"),
            "{os:?}: {e}"
        );
    }
}

/// The refusal's text, or what was granted.
fn refusal(r: Result<SandboxPolicy, PolicyError>) -> String {
    match r {
        Ok(p) => format!(
            "not refused: files {:?}, reads {:?}",
            p.files,
            p.read_roots()
        ),
        Err(e) => e.to_string(),
    }
}

#[cfg(unix)]
#[test]
fn a_linked_codex_home_is_denied_by_its_target_too() {
    // `~/.codex` a link to elsewhere (dotfiles on another volume): `finisherd` hands over
    // resolved paths, so the deny paths are compared, and denied, in both forms.
    let t = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(t.path()).unwrap();
    let home = root.join("home");
    let store = root.join("store/codex");
    let release = store.join("packages/standalone/releases/0.167.0-aarch64-apple-darwin");
    std::fs::create_dir_all(release.join("bin")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::os::unix::fs::symlink(&store, home.join(".codex")).unwrap();
    let bin = release.join("bin/codex");
    std::fs::write(&bin, "").unwrap();
    for os in [Os::Macos, Os::Linux] {
        let mut i = input(&root);
        // A folder of the linked home's target: refused as inside `~/.codex`.
        i.toolchains = vec![store.join("packages")];
        let e = refusal(agent_on(os, &i));
        assert!(e.contains("is inside the denied path"), "{os:?}: {e}");
        // The probe's binary there: the one file, and the target denied beside the link.
        i.toolchains = vec![bin.clone()];
        i.program = Some(bin.clone());
        let p = agent_on(os, &i).unwrap_or_else(|e| panic!("{os:?}: {e}"));
        assert_eq!(p.files, std::slice::from_ref(&bin), "{os:?}");
        assert!(p.deny_read.contains(&home.join(".codex")), "{os:?}");
        assert!(p.deny_read.contains(&store), "{os:?}: {:?}", p.deny_read);
        // A session on that home, named resolved (`CODEX_HOME` unset): both forms lifted.
        i.cli_home = vec![store.clone()];
        let p = agent_on(os, &i).unwrap_or_else(|e| panic!("{os:?} on the home: {e}"));
        assert!(p.files.is_empty(), "{os:?}");
        assert!(
            !p.deny_read
                .iter()
                .any(|d| d == &store || d == &home.join(".codex")),
            "{os:?}: {:?}",
            p.deny_read
        );
    }
}

#[cfg(unix)]
#[test]
fn a_codex_home_linked_to_another_denied_path_lifts_nothing_of_it() {
    // `~/.codex` a link to `~/.ssh`: both deny entries resolve to one folder, which stays the
    // `~/.ssh` entry's however the CLI's home is lifted or the program excepted.
    let t = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(t.path()).unwrap();
    let home = root.join("home");
    let ssh = home.join(".ssh");
    let release = ssh.join("packages/standalone/releases/0.167.0-aarch64-apple-darwin");
    std::fs::create_dir_all(release.join("bin")).unwrap();
    std::os::unix::fs::symlink(&ssh, home.join(".codex")).unwrap();
    let bin = release.join("bin/codex");
    std::fs::write(&bin, "").unwrap();
    for os in [Os::Macos, Os::Linux] {
        let mut i = input(&root);
        assert!(agent_deny_read(os, &i).unwrap().contains(&ssh), "{os:?}");
        // A session on that home, named either way: refused, `~/.ssh` is not the CLI's.
        for named in [ssh.clone(), home.join(".codex")] {
            i.cli_home = vec![named.clone()];
            let e = refusal(agent_on(os, &i));
            assert!(
                e.contains("cliHome") && e.contains("denied path"),
                "{os:?} {named:?}: {e}"
            );
        }
        // The program in it: refused as inside `~/.ssh`, never a hole in it.
        i.cli_home = vec![];
        i.toolchains = vec![bin.clone()];
        i.program = Some(bin.clone());
        let e = refusal(agent_on(os, &i));
        assert!(
            e.contains("toolchains") && e.contains("is inside the denied path"),
            "{os:?}: {e}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_dangling_codex_home_is_denied_at_its_missing_target() {
    // `~/.codex` a chain of links to a folder not created yet: the target is denied as it will
    // be, so a session cannot read it once it exists, whatever grant lies above it.
    let t = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(t.path()).unwrap();
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(root.join("p")).unwrap();
    let target = root.join("p/later/codex");
    std::os::unix::fs::symlink(root.join("hop"), home.join(".codex")).unwrap();
    std::os::unix::fs::symlink("p/later/codex", root.join("hop")).unwrap();
    for os in [Os::Macos, Os::Linux] {
        let i = input(&root);
        let deny = agent_deny_read(os, &i).unwrap();
        assert!(deny.contains(&home.join(".codex")), "{os:?}: {deny:?}");
        assert!(deny.contains(&target), "{os:?}: {deny:?}");
    }
}

#[test]
fn a_secret_file_naming_the_codex_home_is_never_crossed() {
    // A deny entry of another kind (`secretFiles`) at the CLI home's own path: the path is not
    // the harness's alone, so neither the program's hole nor the home's lift crosses it.
    let root = PathBuf::from("/r");
    let home = root.join("home");
    let bin = standalone(&home);
    for os in [Os::Macos, Os::Linux] {
        let mut i = input(&root);
        i.secret_files = vec![home.join(".codex")];
        i.toolchains = vec![bin.clone()];
        i.program = Some(bin.clone());
        let e = refusal(agent_on(os, &i));
        assert!(
            e.contains("toolchains") && e.contains("is inside the denied path"),
            "{os:?}: {e}"
        );
        i.toolchains = vec![];
        i.program = None;
        i.cli_home = vec![home.join(".codex")];
        let e = refusal(agent_on(os, &i));
        assert!(e.contains("cliHome"), "{os:?}: {e}");
    }
}

#[cfg(unix)]
#[test]
fn a_deny_link_that_cannot_be_resolved_refuses_the_policy() {
    // A dangling chain through a missing folder and `..`, or longer than the link limit: where
    // it ends is not known, so the session is refused rather than denied only as written.
    let t = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(t.path()).unwrap();
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::os::unix::fs::symlink("gone/../elsewhere", home.join(".codex")).unwrap();
    std::fs::create_dir_all(root.join("chain")).unwrap();
    for n in 0..=40 {
        std::os::unix::fs::symlink(format!("l{}", n + 1), root.join(format!("chain/l{n}")))
            .unwrap();
    }
    std::os::unix::fs::symlink(root.join("chain/l0"), home.join(".ssh")).unwrap();
    for os in [Os::Macos, Os::Linux] {
        let e = refusal(agent_on(os, &input(&root)));
        assert!(e.contains("cannot be resolved"), "{os:?}: {e}");
        assert!(e.contains(".codex") || e.contains(".ssh"), "{os:?}: {e}");
    }
    std::fs::remove_file(home.join(".codex")).unwrap();
    for os in [Os::Macos, Os::Linux] {
        let e = refusal(agent_on(os, &input(&root)));
        assert!(
            e.contains("cannot be resolved") && e.contains("links"),
            "{os:?}: {e}"
        );
    }
}

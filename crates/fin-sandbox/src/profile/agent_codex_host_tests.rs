//! Codex's code-mode host and package manifest in the denied Codex home (#831): granted beside
//! the launched program as one file each, only where its Codex looks for them
//! (`codex_install`), and the manifest only as `packageManifest`, the program's own package's.

use super::install_tests::{input, refusal, root, standalone};
use super::*;
use std::path::Path;

/// The standalone release's code-mode host, in its `codex-resources` (#831).
fn standalone_host(home: &Path) -> PathBuf {
    under(
        home,
        ".codex/packages/standalone/releases/0.167.0-aarch64-apple-darwin/codex-resources/codex-code-mode-host",
    )
}

#[cfg(unix)] // a macOS or Linux policy's device rules (`/dev/null`) are not absolute on Windows
/// The standalone release's package manifest (#831): with it the release is a package.
fn standalone_manifest(home: &Path) -> PathBuf {
    under(
        home,
        ".codex/packages/standalone/releases/0.167.0-aarch64-apple-darwin/codex-package.json",
    )
}

#[cfg(unix)] // a macOS or Linux policy's device rules (`/dev/null`) are not absolute on Windows
#[test]
fn the_standalone_codex_host_is_granted_as_one_file_beside_the_program() {
    // A session on another `CODEX_HOME` with Codex's standalone install in `~/.codex` (#831): the
    // host Codex starts is the second file of the hole, `~/.codex` itself stays denied.
    let root = root();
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
    let root = root();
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

#[cfg(unix)] // a macOS or Linux policy's device rules (`/dev/null`) are not absolute on Windows
#[test]
fn the_helper_is_a_hole_only_where_the_launched_codex_looks_for_it() {
    // Codex review of 2e9457965: an unrelated program (`/bin/cat`) with a host-named file of the
    // Codex home, or a host of another install, is no hole; `auth.json` stays denied.
    let root = root();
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

#[cfg(unix)] // a macOS or Linux policy's device rules (`/dev/null`) are not absolute on Windows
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

#[cfg(unix)] // a macOS or Linux policy's device rules (`/dev/null`) are not absolute on Windows
#[test]
fn an_unrelated_program_in_a_codex_layout_gets_its_own_file_only() {
    // Codex review of fb9170507: any executable in the denied home shaped like a release
    // (`bin/<tool>`), launched as `program`, is granted its own file; never a file of another
    // name beside it as its host or manifest.
    let root = root();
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

#[cfg(unix)] // a macOS or Linux policy's device rules (`/dev/null`) are not absolute on Windows
#[test]
fn the_launched_codexs_package_manifest_is_a_hole_and_no_other_file() {
    // Codex review of 2e9457965: Codex's resolver tests `<package>/codex-package.json` to find its
    // package, and so the host in `codex-resources`; inside the denied `~/.codex` that one file is
    // granted with the program, nothing beside it.
    let root = root();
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

#[cfg(unix)] // a macOS or Linux policy's device rules (`/dev/null`) are not absolute on Windows
#[test]
fn a_manifest_outside_the_home_is_one_file_read_and_never_in_another_denied_path() {
    // Codex review of fb9170507: the manifest is granted only as `packageManifest`, the launched
    // program's own; outside the denied home that one file is read (not a hole), inside another
    // denied path (`~/.ssh`) refused.
    let root = root();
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
        // One regular file, never a folder's subtree (Codex review of 3bd3cfb15): a file root,
        // checked where the grant is made; a package store's hard links are accepted there.
        assert_eq!(p.files, std::slice::from_ref(&manifest), "{os:?}");
        assert!(p.one_link.is_empty(), "{os:?}: {:?}", p.one_link);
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

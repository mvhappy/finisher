//! Where a launched Codex looks for its own files (#831): the agent profile admits Codex's
//! code-mode host (`AgentInput::helper`) inside the denied CLI home only where the launched
//! program's Codex 0.167 would look for it (`codex-rs/install-context/src/lib.rs` at
//! `rust-v0.167.0`; finisherd's port is `apps/finisherd/src/agent/codex/host-resolve.ts`), never
//! another file of that home and never another install's, and its package manifest
//! (`AgentInput::package_manifest`) only as the program's own package's. By path shape alone
//! (the policy reads no file), with finisherd's answer whether the program has a package: the
//! manifest given is the package (the resolver found one), none given is none.
//!
//! - the package (`CodexPackageLayout::from_exe`): the program's folder is `<package>/bin`,
//!   `<package>/codex-resources` or `<package>/CodexCLI.app/Contents/MacOS`; its manifest is
//!   `<package>/codex-package.json`;
//! - the host, with a package: `<package>/codex-resources/<host>`, `<package>/bin/<host>`, or the
//!   program's sibling (Codex's last answer); without one: the program's sibling, or a standalone
//!   release's `<folder>/codex-resources/<host>` (the program's folder under
//!   `<CODEX_HOME>/packages/standalone/releases`; the denied CLI home is the only home a hole can
//!   lie in).
//!
//! The trust binding is finisherd's: only the `codex` detection found and trust-checked is
//! launched as `program`, and `helper` and `packageManifest` are only the resolver's answer for
//! that `codex` (`codex/host.ts` `codexLaunchGuard`), the manifest checked a regular file at its
//! own path (no link). This module only keeps any other program from reaching a file of the
//! home it does not start: an unrelated `program` gets its own file and no other.

use std::path::{Path, PathBuf};

/// The file name of Codex's code-mode host off Windows, the only systems with these holes (the
/// agent profile grants no file inside a CLI home on Windows; `host-resolve.ts`'s
/// `codeModeHostName`).
const HOST: &str = "codex-code-mode-host";
const MANIFEST: &str = "codex-package.json";
const RESOURCES: &str = "codex-resources";

/// The package folder of the Codex at `program` by its folder's shape (module docs), if any.
fn package(program: &Path) -> Option<&Path> {
    let dir = program.parent()?;
    match dir.file_name()?.to_str()? {
        "bin" | RESOURCES => dir.parent(),
        "MacOS" => {
            let contents = dir.parent()?;
            let bundle = contents.parent()?;
            let shaped =
                contents.file_name()? == "Contents" && bundle.file_name()? == "CodexCLI.app";
            if shaped { bundle.parent() } else { None }
        }
        _ => None,
    }
}

/// Whether `helper` is the code-mode host the Codex at `program` may start, its package being
/// `manifest`'s (none: no package) and `homes` the Codex homes a standalone release may lie in.
pub fn is_host_of(
    program: &Path,
    helper: &Path,
    manifest: Option<&Path>,
    homes: &[PathBuf],
) -> bool {
    let named = helper.file_name().is_some_and(|n| n == HOST);
    let (Some(dir), Some(folder)) = (program.parent(), helper.parent()) else {
        return false;
    };
    let mut places = vec![dir.to_path_buf()];
    match manifest {
        Some(m) => match package(program) {
            Some(pkg) if m == pkg.join(MANIFEST) => {
                places.extend([pkg.join(RESOURCES), pkg.join("bin")]);
            }
            _ => return false,
        },
        None => {
            let releases = |h: &PathBuf| h.join("packages").join("standalone").join("releases");
            if homes.iter().any(|h| dir.starts_with(releases(h))) {
                places.push(dir.join(RESOURCES));
            }
        }
    }
    named && places.iter().any(|p| p == folder)
}

/// Whether `manifest` is the package manifest Codex at `program` tests.
pub fn is_manifest_of(program: &Path, manifest: &Path) -> bool {
    package(program).is_some_and(|pkg| manifest == pkg.join(MANIFEST))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const H: &str = "codex-code-mode-host";

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn a_package_admits_its_own_places_only() {
        // A package's `bin`: its resources, its bin; the manifest beside `bin`.
        let exe = p("/r/bin/codex");
        let m = p("/r/codex-package.json");
        let host = |exe: &Path, d: &str, m: Option<&Path>| is_host_of(exe, &p(d).join(H), m, &[]);
        for ok in ["/r/codex-resources", "/r/bin"] {
            assert!(host(&exe, ok, Some(&m)), "{ok}");
        }
        // Not where the resolver looks with a package (`bin/codex-resources` is the standalone
        // layout's), nor elsewhere.
        for bad in [
            "/r/bin/codex-resources",
            "/r",
            "/r/codex-resources/x",
            "/other/bin",
            "/r/bin/sub",
        ] {
            assert!(!host(&exe, bad, Some(&m)), "{bad}");
        }
        assert!(!is_host_of(&exe, &p("/r/bin/auth.json"), Some(&m), &[]));
        assert!(!is_host_of(
            &exe,
            &p("/r/bin/codex-code-mode-host.exe"),
            Some(&m),
            &[]
        ));
        // A manifest of another package: nothing.
        assert!(!host(&exe, "/r/bin", Some(&p("/o/codex-package.json"))));
        assert!(is_manifest_of(&exe, &m));
        assert!(!is_manifest_of(&exe, &p("/r/bin/codex-package.json")));
        assert!(!is_manifest_of(&exe, &p("/other/codex-package.json")));
        // A binary in `codex-resources`: the package's `bin`, its own folder.
        let exe = p("/r/codex-resources/codex");
        assert!(host(&exe, "/r/bin", Some(&m)));
        assert!(host(&exe, "/r/codex-resources", Some(&m)));
        assert!(!host(&exe, "/r/codex-resources/codex-resources", Some(&m)));
        assert!(is_manifest_of(&exe, &m));
        // macOS's provisioned bundle: the outer package, or the bundle's own folder.
        let exe = p("/o/CodexCLI.app/Contents/MacOS/codex");
        let om = p("/o/codex-package.json");
        for ok in [
            "/o/bin",
            "/o/codex-resources",
            "/o/CodexCLI.app/Contents/MacOS",
        ] {
            assert!(host(&exe, ok, Some(&om)), "{ok}");
        }
        assert!(!host(
            &exe,
            "/o/CodexCLI.app/Contents/MacOS/codex-resources",
            Some(&om)
        ));
        assert!(is_manifest_of(&exe, &om));
        let other = p("/o/Other.app/Contents/MacOS/codex");
        assert!(!host(&other, "/o/bin", Some(&om)));
        assert!(!is_manifest_of(&other, &om));
    }

    #[test]
    fn without_a_package_the_sibling_and_a_standalone_releases_resources() {
        let homes = [p("/h/.codex")];
        let rel = p("/h/.codex/packages/standalone/releases/0.167.0-x");
        let exe = rel.join("codex");
        let at = |exe: &Path, d: &Path, homes: &[PathBuf]| is_host_of(exe, &d.join(H), None, homes);
        assert!(at(&exe, &rel, &homes));
        assert!(at(&exe, &rel.join("codex-resources"), &homes));
        // The same release's `bin` with no manifest: no package, so the standalone release's places.
        let exe = rel.join("bin/codex");
        assert!(at(&exe, &rel.join("bin"), &homes));
        assert!(at(&exe, &rel.join("bin/codex-resources"), &homes));
        for bad in [rel.join("codex-resources"), rel.clone()] {
            assert!(
                !at(&exe, &bad, &homes),
                "{bad:?}: a package's place, and none was given"
            );
        }
        // Not a standalone release (another folder of the home, or not the home's): the sibling only.
        for exe in [
            p("/h/.codex/bin/codex"),
            p("/x/packages/standalone/releases/r/codex"),
        ] {
            let dir = exe.parent().unwrap().to_path_buf();
            assert!(at(&exe, &dir, &homes), "{exe:?}");
            assert!(!at(&exe, &dir.join("codex-resources"), &homes), "{exe:?}");
        }
        assert!(!at(&exe, &rel.join("bin/codex-resources"), &[]));
        assert!(!is_manifest_of(&p("/rel/codex"), &p("/codex-package.json")));
        assert!(!is_manifest_of(
            &p("/rel/codex"),
            &p("/rel/codex-package.json")
        ));
    }
}

//! Where a launched Codex looks for its own files (#831): the agent profile admits Codex's
//! code-mode host (`AgentInput::helper`) and its package's manifest
//! (`AgentInput::package_manifest`) inside the denied CLI home only where the launched program's
//! Codex 0.167 would look for them (`codex-rs/install-context/src/lib.rs` at `rust-v0.167.0`;
//! finisherd's port is `apps/finisherd/src/agent/codex/host-resolve.ts`), never another file of
//! that home and never another install's. By path shape alone (the policy reads no file), so a
//! path counts here wherever some state of that install's files would make Codex use it:
//!
//! - the package (`CodexPackageLayout::from_exe`): the program's folder is `<package>/bin`,
//!   `<package>/codex-resources` or `<package>/CodexCLI.app/Contents/MacOS`; its manifest is
//!   `<package>/codex-package.json`;
//! - the host: `<package>/codex-resources/<host>`, `<package>/bin/<host>`, or, without a package
//!   (no manifest), a standalone release's `<folder>/codex-resources/<host>` and `<folder>/<host>`,
//!   where the folder is the program's; and last the program's own sibling.

use std::path::Path;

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

/// Whether `helper` is a code-mode host where the Codex at `program` looks for one.
pub fn is_host_of(program: &Path, helper: &Path) -> bool {
    let named = helper.file_name().is_some_and(|n| n == HOST);
    let (Some(dir), Some(folder)) = (program.parent(), helper.parent()) else {
        return false;
    };
    let mut places = vec![dir.to_path_buf(), dir.join(RESOURCES)];
    if let Some(pkg) = package(program) {
        places.extend([pkg.join(RESOURCES), pkg.join("bin")]);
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

    #[test]
    fn the_places_of_each_layout() {
        let p = |s: &str| PathBuf::from(s);
        let h = "codex-code-mode-host";
        // A package's `bin`: its resources, its bin; the manifest beside `bin`.
        let exe = p("/r/bin/codex");
        for ok in ["/r/codex-resources", "/r/bin", "/r/bin/codex-resources"] {
            assert!(is_host_of(&exe, &p(ok).join(h)), "{ok}");
        }
        for bad in ["/r", "/r/codex-resources/x", "/other/bin", "/r/bin/sub"] {
            assert!(!is_host_of(&exe, &p(bad).join(h)), "{bad}");
        }
        assert!(!is_host_of(&exe, &p("/r/bin/auth.json")));
        assert!(!is_host_of(&exe, &p("/r/bin/codex-code-mode-host.exe")));
        assert!(is_manifest_of(&exe, &p("/r/codex-package.json")));
        assert!(!is_manifest_of(&exe, &p("/r/bin/codex-package.json")));
        assert!(!is_manifest_of(&exe, &p("/other/codex-package.json")));
        // A binary in `codex-resources`: the package's `bin`.
        let exe = p("/r/codex-resources/codex");
        assert!(is_host_of(&exe, &p("/r/bin").join(h)));
        assert!(is_manifest_of(&exe, &p("/r/codex-package.json")));
        // macOS's provisioned bundle: the outer package, or the bundle's own folder.
        let exe = p("/o/CodexCLI.app/Contents/MacOS/codex");
        for ok in [
            "/o/bin",
            "/o/codex-resources",
            "/o/CodexCLI.app/Contents/MacOS",
        ] {
            assert!(is_host_of(&exe, &p(ok).join(h)), "{ok}");
        }
        assert!(is_manifest_of(&exe, &p("/o/codex-package.json")));
        let other = p("/o/Other.app/Contents/MacOS/codex");
        assert!(!is_host_of(&other, &p("/o/bin").join(h)));
        assert!(!is_manifest_of(&other, &p("/o/codex-package.json")));
        // A bare folder (a legacy standalone release): beside it, or its `codex-resources`; no manifest.
        let exe = p("/rel/codex");
        assert!(is_host_of(&exe, &p("/rel").join(h)));
        assert!(is_host_of(&exe, &p("/rel/codex-resources").join(h)));
        assert!(!is_manifest_of(&exe, &p("/codex-package.json")));
        assert!(!is_manifest_of(&exe, &p("/rel/codex-package.json")));
    }
}

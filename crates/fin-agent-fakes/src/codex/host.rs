//! `fake-codex fake-code-mode-host [--read <path>]...` (#831): which code-mode host this binary
//! would start, by Codex 0.167's resolver (`codex-rs/install-context/src/lib.rs` at
//! `rust-v0.167.0`; finisherd's port is `apps/finisherd/src/agent/codex/host-resolve.ts`), run
//! where the fake runs: inside a sandbox, every `is_file` and `is_dir` is what the sandbox lets
//! Codex see. Prints `{"host", "found", "read": {<path>: bool}}` (`read`: whether each named file
//! could be read) and exits 0; reads no sidecar, so it runs from a folder the sandbox denies.

use std::path::{Path, PathBuf};

const MANIFEST: &str = "codex-package.json";
const RESOURCES: &str = "codex-resources";
const HOST: &str = if cfg!(windows) {
    "codex-code-mode-host.exe"
} else {
    "codex-code-mode-host"
};

/// The subcommand's name.
pub const COMMAND: &str = "fake-code-mode-host";

struct Layout {
    bin: PathBuf,
    resources: Option<PathBuf>,
}

fn from_bin(bin: PathBuf) -> Option<Layout> {
    let pkg = bin.parent()?.to_path_buf();
    if !bin.is_dir() || !pkg.join(MANIFEST).is_file() {
        return None;
    }
    let res = pkg.join(RESOURCES);
    Some(Layout {
        bin,
        resources: res.is_dir().then_some(res),
    })
}

/// `CodexPackageLayout::from_exe` off Windows (WinGet's root layout is Windows-only).
fn layout(exe: &Path) -> Option<Layout> {
    let dir = exe.parent()?;
    let name = dir.file_name()?.to_str()?;
    match name {
        "bin" => from_bin(dir.to_path_buf()),
        RESOURCES => from_bin(dir.parent()?.join("bin")),
        "MacOS" => {
            let contents = dir.parent()?;
            let bundle = contents.parent()?;
            if contents.file_name()? != "Contents" || bundle.file_name()? != "CodexCLI.app" {
                return None;
            }
            from_bin(bundle.parent()?.join("bin"))
        }
        _ => None,
    }
}

/// The host Codex at `exe` (canonical) starts with `codex_home` as its `CODEX_HOME`.
fn resolve(exe: &Path, codex_home: Option<PathBuf>) -> PathBuf {
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    let layout = layout(exe);
    let release = layout
        .as_ref()
        .and_then(|l| l.bin.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| dir.clone());
    let standalone = codex_home
        .and_then(|h| std::fs::canonicalize(h).ok())
        .is_some_and(|h| release.starts_with(h.join("packages/standalone/releases")));
    let standalone_res = release.join(RESOURCES);
    let standalone_res = (standalone && standalone_res.is_dir()).then_some(standalone_res);
    for res in [
        layout.as_ref().and_then(|l| l.resources.clone()),
        standalone_res,
    ]
    .into_iter()
    .flatten()
    {
        if res.join(HOST).is_file() {
            return res.join(HOST);
        }
    }
    let folder = match &layout {
        Some(l) => Some(l.bin.clone()),
        None if standalone => Some(release),
        None => std::fs::canonicalize(&dir).ok(),
    };
    if let Some(f) = folder.filter(|f| f.join(HOST).is_file()) {
        return f.join(HOST);
    }
    dir.join(HOST)
}

/// Runs the subcommand with the arguments after its name; the exit code.
pub fn main(args: &[String]) -> i32 {
    let mut reads = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match (a.as_str(), it.next()) {
            ("--read", Some(p)) => reads.push(p.clone()),
            _ => {
                eprintln!("usage: fake-codex {COMMAND} [--read <path>]...");
                return 2;
            }
        }
    }
    let exe = match std::env::current_exe().and_then(std::fs::canonicalize) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("fake-codex: current_exe: {e}");
            return 1;
        }
    };
    let home = std::env::var_os("CODEX_HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from);
    let host = resolve(&exe, home);
    let read: serde_json::Map<String, serde_json::Value> = reads
        .into_iter()
        .map(|p| {
            let ok = std::fs::read(&p).is_ok();
            (p, ok.into())
        })
        .collect();
    let out = serde_json::json!({ "host": host, "found": host.is_file(), "read": read });
    println!("{out}");
    0
}

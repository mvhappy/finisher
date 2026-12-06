//! The plugin under test: its manifest, validated as the host validates it at install, and the
//! program its runtime runs on this host (spec §3.2): a `native` plugin's executable for this
//! platform, or a `node` plugin's bundled `.mjs` under Node's permission flags.

use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use fin_jobhost::{ProcessTree, TreeCommand};

use fin_plugin_api::{
    Manifest, PackageFiles, Platform, PluginKind, Runtime, StructuralChecks, ValidateCtx, host_api,
    validate,
};
use serde_json::{Value, json};

use crate::HarnessError;

/// How the plugin's process starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Program {
    /// The executable, run with no arguments but a warm process's `--warm`.
    Native { exe: PathBuf },
    /// `node <permission flags> <main> [--warm]`.
    Node { node: PathBuf, main: PathBuf },
}

impl Program {
    pub fn runtime(&self) -> &'static str {
        match self {
            Program::Native { .. } => "native",
            Program::Node { .. } => "node",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Plugin {
    pub manifest: Manifest,
    /// The package folder, absolute (the context's `dirs.plugin`).
    pub dir: PathBuf,
    pub program: Program,
}

impl Plugin {
    /// `<id>@<version>`.
    pub fn name(&self) -> String {
        format!("{}@{}", self.manifest.id, self.manifest.version)
    }
}

/// The package's files, with the runtime's executables present whatever the folder holds:
/// a source tree has none of its build outputs, and the one this host runs is checked when it
/// is resolved.
struct Folder<'a> {
    dir: &'a Path,
    executables: Vec<String>,
}

impl PackageFiles for Folder<'_> {
    fn exists(&self, path: &str) -> bool {
        self.executables.iter().any(|e| e == path) || self.dir.join(path).is_file()
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(self.dir.join(path)).ok()
    }
}

/// `path` made absolute with links resolved (Node's permission flags and the host's grants
/// name canonical paths); on Windows without the `\\?\` prefix `canonicalize` adds.
pub fn absolute(path: &Path) -> Result<PathBuf, HarnessError> {
    let io = |e: std::io::Error| {
        HarnessError::new("IO_ERROR", format!("resolve {}: {e}", path.display()))
            .with("op", "resolve")
            .with("path", path.display().to_string())
    };
    if cfg!(windows) {
        std::path::absolute(path).map_err(io)
    } else {
        path.canonicalize().map_err(io)
    }
}

/// This host's platform in the manifest's spelling, if a manifest can name it.
pub fn host_platform() -> Option<Platform> {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    serde_json::from_value(json!(format!("{os}-{arch}"))).ok()
}

/// The executables the raw manifest's runtime names (before it is validated).
pub(crate) fn raw_executables(bytes: &[u8]) -> Vec<String> {
    let v: Value = serde_json::from_slice(bytes).unwrap_or(Value::Null);
    v.pointer("/runtime/exec")
        .and_then(Value::as_object)
        .map(|m| {
            m.values()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// Resolves a code plugin's executable or Node runtime from its validated `manifest`.
pub(crate) fn resolve_program(
    dir: &Path,
    manifest: &Manifest,
    exec: Option<&Path>,
    node: Option<&Path>,
) -> Result<Program, HarnessError> {
    if manifest.kind != PluginKind::Code {
        return Err(HarnessError::new(
            "PLUGIN_RUNTIME_UNAVAILABLE",
            format!(
                "{} is a content plugin: it runs no code to test",
                manifest.id
            ),
        )
        .with("reason", "notCode"));
    }
    match &manifest.runtime {
        Some(Runtime::Native { exec: by_platform }) => native(dir, by_platform, exec),
        Some(Runtime::Node { main, node: need }) => {
            let main = dir.join(main);
            if !main.is_file() {
                return Err(HarnessError::new(
                    "PLUGIN_RUNTIME_UNAVAILABLE",
                    format!("the runtime's main file {} is missing", main.display()),
                )
                .with("reason", "noMain")
                .fix("build the plugin's bundle first"));
            }
            let node = node.map_or_else(|| PathBuf::from("node"), Path::to_path_buf);
            let node = check_node(&node, need)?;
            Ok(Program::Node { node, main })
        }
        None => Err(HarnessError::new(
            "PLUGIN_RUNTIME_UNAVAILABLE",
            "the manifest names no runtime",
        )
        .with("reason", "noRuntime")),
    }
}

/// Reads and validates `dir`'s manifest and resolves its program. `exec` replaces a native
/// plugin's executable for this platform; `node` is the Node a `node` plugin runs on.
pub fn load(dir: &Path, exec: Option<&Path>, node: Option<&Path>) -> Result<Plugin, HarnessError> {
    load_with(dir, exec, node, &[])
}

/// [`load`] as a host that also has the features `extra` (a profile that tests a kind before
/// the host advertises it: `codec` and `kind:codecBackends`, which Task 31 advertises).
pub fn load_with(
    dir: &Path,
    exec: Option<&Path>,
    node: Option<&Path>,
    extra: &[&str],
) -> Result<Plugin, HarnessError> {
    let dir = absolute(dir)?;
    let path = dir.join(fin_plugin_api::MANIFEST_FILE);
    let bytes = std::fs::read(&path).map_err(|e| {
        HarnessError::new("IO_ERROR", format!("read {}: {e}", path.display()))
            .with("op", "read")
            .with("path", path.display().to_string())
    })?;
    let ctx = ValidateCtx {
        host_api: host_api(),
        features: features(extra)?,
        platform: None,
        source: fin_plugin_api::provenance::publishable(),
        node: None,
        content_checks: &StructuralChecks,
    };
    let files = Folder {
        dir: &dir,
        executables: raw_executables(&bytes),
    };
    let manifest = validate(&bytes, &files, &ctx).map_err(|problems| {
        let first = problems
            .first()
            .map(|p| p.message.clone())
            .unwrap_or_default();
        HarnessError::new(
            "PLUGIN_MANIFEST_INVALID",
            format!("{} problem(s); first: {first}", problems.len()),
        )
        .with("problems", json!(problems))
    })?;
    let program = resolve_program(&dir, &manifest, exec, node)?;
    Ok(Plugin {
        manifest,
        dir,
        program,
    })
}

/// The host's features and `extra`.
fn features(
    extra: &[&str],
) -> Result<std::collections::BTreeSet<fin_plugin_api::FeatureId>, HarnessError> {
    let mut all = fin_plugin_api::host_features();
    for f in extra {
        let id = fin_plugin_api::FeatureId::parse(f)
            .map_err(|e| HarnessError::new("INTERNAL", format!("feature {f:?}: {e}")))?;
        all.insert(id);
    }
    Ok(all)
}

fn native(
    dir: &Path,
    by_platform: &std::collections::BTreeMap<Platform, String>,
    exec: Option<&Path>,
) -> Result<Program, HarnessError> {
    if let Some(exe) = exec {
        if !exe.is_file() {
            return Err(HarnessError::new(
                "PLUGIN_RUNTIME_UNAVAILABLE",
                format!("--exec {} is not a file", exe.display()),
            )
            .with("reason", "noExecutable"));
        }
        return Ok(Program::Native {
            exe: absolute(exe)?,
        });
    }
    let platform = host_platform();
    let Some(rel) = platform.and_then(|p| by_platform.get(&p)) else {
        let name = platform.map_or("unknown", Platform::as_str);
        return Err(HarnessError::new(
            "PLUGIN_PLATFORM",
            format!("the plugin has no executable for {name}"),
        )
        .with("platform", name));
    };
    let exe = dir.join(rel);
    if !exe.is_file() {
        return Err(HarnessError::new(
            "PLUGIN_RUNTIME_UNAVAILABLE",
            format!("the executable {rel} is not in the plugin's folder"),
        )
        .with("reason", "noExecutable")
        .with("exec", rel.as_str())
        .fix("build it and pass its path with --exec, or test the packed folder"));
    }
    Ok(Program::Native { exe })
}

/// How long `node --version` may take.
const VERSION_WAIT: Duration = Duration::from_secs(10);
/// The most of its output read.
const VERSION_BYTES: u64 = 4096;

/// Node's absolute path, once it runs and its version satisfies the manifest's
/// `runtime.node`. The path is found once, with [`fin_jobhost::resolve_program`] (a bare name on
/// `PATH`, never in the current directory), and is the file both validated here and spawned
/// later, so a different `node` (one in the working directory, say) can never run in its place.
/// The version probe starts through [`ProcessTree`], as the plugin does, so it runs that exact
/// pathname: std's `Command` would try a `.exe` sibling first on Windows (`node.cmd.exe` before
/// `node.cmd`).
fn check_node(node: &Path, need: &semver::VersionReq) -> Result<PathBuf, HarnessError> {
    let unavailable = |reason: &str, message: String| {
        HarnessError::new("PLUGIN_RUNTIME_UNAVAILABLE", message)
            .with("runtime", "node")
            .with("reason", reason)
            .with("need", need.to_string())
    };
    let not_found = |e: std::io::Error| {
        unavailable("notFound", format!("{} does not run: {e}", node.display()))
            .fix("install Node or pass its path with --node")
    };
    let node = fin_jobhost::resolve_program(node).map_err(not_found)?;
    let text = probe_version(&node, VERSION_WAIT).map_err(|e| {
        if e.kind() == std::io::ErrorKind::InvalidData {
            unavailable("version", format!("cannot read Node's version: {e}"))
        } else {
            not_found(e)
        }
    })?;
    let version = semver::Version::parse(text.trim().trim_start_matches('v')).map_err(|_| {
        unavailable(
            "version",
            format!("cannot read Node's version from {text:?}"),
        )
    })?;
    if !need.matches(&version) {
        return Err(unavailable(
            "version",
            format!("Node {version} does not satisfy the plugin's {need}"),
        )
        .with("found", version.to_string()));
    }
    Ok(node)
}

/// `<node> --version`'s stdout, started as a plugin is started (a [`TreeCommand`] with the
/// plugin's base environment, in a kill domain of its own) and read for at most `wait`; the
/// process and anything it started are then killed and reaped. Its stderr stays open and is
/// read and discarded (a shim that writes a startup diagnostic there must not die on a closed
/// pipe). Stdout longer than [`VERSION_BYTES`] is not a version: an error, never cut short.
fn probe_version(node: &Path, wait: Duration) -> io::Result<String> {
    let cmd = TreeCommand {
        program: node.to_path_buf(),
        args: vec!["--version".into()],
        env: crate::process::base_env(),
        cwd: std::env::temp_dir(),
    };
    let mut tree = ProcessTree::spawn(&cmd)?;
    drop(tree.take_stdin());
    if let Some(mut stderr) = tree.take_stderr() {
        // Ends at EOF: the process's exit, or the kill below.
        std::thread::spawn(move || io::copy(&mut stderr, &mut io::sink()));
    }
    let stdout = tree
        .take_stdout()
        .ok_or_else(|| io::Error::other("no stdout"))?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let r = stdout
            .take(VERSION_BYTES + 1)
            .read_to_end(&mut buf)
            .and_then(|_| {
                if buf.len() as u64 > VERSION_BYTES {
                    Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("--version wrote more than {VERSION_BYTES} bytes"),
                    ))
                } else {
                    Ok(buf)
                }
            });
        let _ = tx.send(r);
    });
    let read = rx.recv_timeout(wait);
    // Ends it (and its descendants) whether or not it answered; the reader thread then sees EOF.
    let _ = tree.kill();
    match read {
        Ok(r) => r.map(|b| String::from_utf8_lossy(&b).into_owned()),
        Err(_) => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("no answer to --version within {wait:?}"),
        )),
    }
}

#[cfg(test)]
mod tests;

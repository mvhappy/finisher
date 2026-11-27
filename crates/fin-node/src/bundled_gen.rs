//! The compiled-in bundled list's generator (8A Task 10, Decision 24; 8C Decision 18), shared by
//! `build.rs` (which writes its [`source`] into `$OUT_DIR/bundled_plugins.rs`) and the tests
//! (`tests/bundled_native.rs`, by path). napi-free and build-script-free: it reads a resources
//! folder and answers values.
//!
//! **Two hashes for a native package** (8C Decision 18, a deviation recorded there): the
//! repository's `resources/plugins/bundled/<name>/` names its executables for every platform
//! but holds none; `scripts/bundle-native-plugins.mjs` assembles a folder (named by
//! `FIN_BUNDLED_NATIVE_DIR`) with the build's `bin/<platform>/…` and the manifest narrowed to
//! that platform. A native package's entry carries its `rest_hash` (`fin_registry::package::
//! rest_hash`: everything but `bin/` and the manifest's `platforms` and `runtime`, which both
//! trees share) and, only when built from the assembled folder, its whole `tree_hash`. A build
//! without the folder has no whole hash for it: its executables are **unverified** (a dev or
//! test build); a release build without it is refused ([`refuse_release`]). A content pack has
//! one hash, its whole tree, as in 8A.

use std::path::{Path, PathBuf};

use fin_registry::package::{rest_hash, tree_hash};

const MANIFEST: &str = "finisher-plugin.json";
/// The variable naming the assembled folder (Decision 18).
pub const NATIVE_DIR_ENV: &str = "FIN_BUNDLED_NATIVE_DIR";
/// Set to `1` by a release build: then [`NATIVE_DIR_ENV`] is required.
pub const RELEASE_ENV: &str = "FIN_RELEASE_BUILD";
/// The marker's prefix in the binary; `scripts/check-bundled-native.mjs` reads the marker in a
/// built `fin-node` (`…=verified` or `…=unverified`).
pub const MARKER_PREFIX: &str = "finisher-bundled-executables=";

/// One package as the generator found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenEntry {
    pub id: String,
    pub version: String,
    /// The whole tree's hash: always for a content pack, for a native package only when built
    /// from the assembled folder.
    pub tree_hash: Option<String>,
    /// A native package's platform-free hash; `None` for a content pack.
    pub rest_hash: Option<String>,
}

/// What a build compiles in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Generated {
    pub entries: Vec<GenEntry>,
    /// `verified` when built from an assembled folder, else `unverified`.
    pub executables: &'static str,
}

/// A release build needs the assembled folder (Decision 18; the build fails, and
/// `check-bundled-native.mjs` refuses an artifact built without it).
pub fn refuse_release(release: bool, native_dir: Option<&Path>) -> Result<(), String> {
    match (release, native_dir) {
        (true, None) => Err(format!(
            "{RELEASE_ENV}=1 needs {NATIVE_DIR_ENV}: run `node scripts/bundle-native-plugins.mjs --out <dir>` and build with {NATIVE_DIR_ENV}=<dir>, so the compiled-in hashes cover the bundled executables"
        )),
        _ => Ok(()),
    }
}

/// Whether `manifest` is a native code plugin's.
fn is_native(manifest: &serde_json::Value) -> bool {
    manifest["runtime"]["type"].as_str() == Some("native")
}

fn folders(root: &Path) -> Result<Vec<PathBuf>, String> {
    let rd = std::fs::read_dir(root).map_err(|e| format!("cannot read {}: {e}", root.display()))?;
    let mut dirs: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    Ok(dirs)
}

fn read_manifest(dir: &Path) -> Result<serde_json::Value, String> {
    let bytes = std::fs::read(dir.join(MANIFEST))
        .map_err(|e| format!("{}: no {MANIFEST}: {e}", dir.display()))?;
    serde_json::from_slice(&bytes)
        .map_err(|e| format!("{}: {MANIFEST} is not JSON: {e}", dir.display()))
}

/// The entries of the repository's bundled folder `repo` (every folder is one package, named
/// `@finisher/<folder>`), hashed from `native_dir` when given: that folder must hold every
/// package of `repo`, and each native one its executables.
pub fn generate(repo: &Path, native_dir: Option<&Path>) -> Result<Generated, String> {
    let mut entries = Vec::new();
    for dir in folders(repo)? {
        let folder = dir
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("a folder name is not UTF-8")?;
        let m = read_manifest(&dir)?;
        let id = m["id"]
            .as_str()
            .ok_or_else(|| format!("{folder}: the manifest has no id"))?;
        let version = m["version"]
            .as_str()
            .ok_or_else(|| format!("{folder}: the manifest has no version"))?;
        if id != format!("@finisher/{folder}") {
            return Err(format!(
                "a bundled plugin lives in resources/plugins/bundled/<name> and is @finisher/<name>, not {id} in {folder}"
            ));
        }
        let hashed = native_dir.map_or_else(|| dir.clone(), |n| n.join(folder));
        let hm = read_manifest(&hashed)?;
        if hm["id"] != m["id"] || hm["version"] != m["version"] {
            return Err(format!(
                "{}: not the repository's {id} {version}",
                hashed.display()
            ));
        }
        let hash = |r: Result<String, fin_registry::package::PackageError>| {
            r.map_err(|e| format!("{}: cannot hash: {}", hashed.display(), e.message))
        };
        // The assembled folder must be the repository's tree (a stale assembly would bake in
        // stale hashes under a `verified` marker): the same platform-free hash for a native
        // package, the same whole tree for a content pack.
        let stale = || {
            format!(
                "{}: not the repository's {folder} (assemble it again)",
                hashed.display()
            )
        };
        let (tree, rest) = if is_native(&m) {
            let rest = hash(rest_hash(&hashed))?;
            if native_dir.is_some() && rest != hash(rest_hash(&dir))? {
                return Err(stale());
            }
            let tree = match native_dir {
                None => None,
                Some(_) => {
                    for exec in hm["runtime"]["exec"]
                        .as_object()
                        .into_iter()
                        .flat_map(|o| o.values())
                    {
                        let rel = exec.as_str().unwrap_or_default();
                        if rel.is_empty() || !hashed.join(rel).is_file() {
                            return Err(format!(
                                "{}: the assembled package lacks its executable {rel:?}",
                                hashed.display()
                            ));
                        }
                    }
                    Some(hash(tree_hash(&hashed))?)
                }
            };
            (tree, Some(rest))
        } else {
            let tree = hash(tree_hash(&hashed))?;
            if native_dir.is_some() && tree != hash(tree_hash(&dir))? {
                return Err(stale());
            }
            (Some(tree), None)
        };
        entries.push(GenEntry {
            id: id.into(),
            version: version.into(),
            tree_hash: tree,
            rest_hash: rest,
        });
    }
    Ok(Generated {
        entries,
        executables: if native_dir.is_some() {
            "verified"
        } else {
            "unverified"
        },
    })
}

/// The Rust source `build.rs` writes: the list and the marker.
pub fn source(g: &Generated) -> String {
    use std::fmt::Write as _;
    let mut src = String::from(
        "/// The bundled plugins this binary was built with: `(id, version, whole tree hash, platform-free hash)`.\n\
         pub const BUNDLED_PLUGINS: &[(&str, &str, Option<&str>, Option<&str>)] = &[\n",
    );
    for e in &g.entries {
        writeln!(
            src,
            "    ({:?}, {:?}, {:?}, {:?}),",
            e.id, e.version, e.tree_hash, e.rest_hash
        )
        .expect("write to a string");
    }
    src.push_str("];\n");
    writeln!(
        src,
        "/// Whether the list covers the bundled executables (read by `executables()` and by\n\
         /// `scripts/check-bundled-native.mjs` in a built binary).\n\
         pub static BUNDLED_EXECUTABLES_MARKER: &str = {:?};",
        format!("{MARKER_PREFIX}{}", g.executables)
    )
    .expect("write to a string");
    src
}

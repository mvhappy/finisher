//! The checked commit of an artifact out of a cold plugin job's `out/` (plan 8C Decision 14;
//! pl §3.5 rules 1–2), napi-free.
//!
//! The plugin answers `AnalyzeResult {artifacts: [{kind, file, bytes, contentBlake3}]}`; once its
//! process has exited the host commits each artifact:
//! 1. `file` must be a **plain name** (`[a-z0-9][a-z0-9._-]{0,63}`, no `..`, not a Windows
//!    reserved name), joined by the host to **this job's** `out/` ([`plain_name`]);
//! 2. the file is opened with `fin_shm::checked_open` (no link at any segment, a regular file
//!    with `nlink == 1`) with the declared size as its cap, and its size must equal the declared
//!    size (≤ 64 MiB);
//! 3. it is **copied** into host memory with positional reads ([`read_output`]): a short read is
//!    `truncated` (nothing is mapped, so never a `SIGBUS`), a file that grew is `size`;
//! 4. the copy's BLAKE3 must be the declared `contentBlake3`, and the copy is parsed with the
//!    fin-core type of its kind (`deny_unknown_fields`) and validated ([`parse_content`]); a
//!    pack's kind (#313) must be a JSON object and match the `artifactSchema` its analyzer
//!    declares (#451), which the host passes as [`CommitArgs::schema`] (fin-node reads no
//!    manifest) and fin-node compiles per commit;
//! 5. the store writes it to `cache/analysis/.tmp-*`, renames it to `<kind>/<hex16>.json`
//!    (`@<publisher>/<name>/<kind>/<hex16>.json` for a pack's kind) beside
//!    its host-written `<hex16>.meta.json` ([`Meta`]) and inserts the index row (`store.rs`).
//!
//! Any failure of the plugin's output is `PLUGIN_OUTPUT_INVALID {reason}` with `reason` one of
//! `link`, `notRegular`, `linked`, `size`, `truncated`, `schema` (pl §13), never retried:
//! - `notRegular` also covers a file the host cannot open or read at all (the plugin left it
//!   unreadable, e.g. mode 000, or any other I/O failure on the plugin's own file, `EACCES` and
//!   `EMFILE` included, with the OS error as `details.cause`): it is not a regular file the host
//!   can copy. Such a failure is attributed to the plugin and never retried (the artifact is
//!   regenerable by a new job);
//! - `truncated` is a short read during the copy; `size` a size other than the declared one,
//!   over 64 MiB, or one that grew during the copy;
//! - `schema` is a name that is not a plain name (`rule: file`), a listed file that is not there,
//!   a declared hash that does not match (`rule: contentBlake3`), content the fin-core type
//!   refuses (`rule` from its validation), a pack kind's copy that is not a JSON object
//!   (`rule: object`, checked first) or does not match its schema (`rule: artifactSchema`, with
//!   `problems: [{path, reason}]`, at most [`MAX_SCHEMA_PROBLEMS`], each path cut to
//!   [`MAX_PROBLEM_PATH`] bytes, and `truncated`; no message per problem, since it would carry the
//!   plugin's values). A recommit of an existing ref is checked the same way, against the schema
//!   passed with it, and never answers a cached copy outside that schema: a cached copy with
//!   another BLAKE3 is read and checked, and one that fails refuses the commit
//!   (`rule: artifactSchema, cached: true`) with nothing changed and the new copy not kept
//!   (`store.rs`). A present `null` `schema` does not parse.
//!
//! The details carry `reason` (and `rule` or `cause` where named), never a path. A bad `out/`
//! (not absolute, with `.` or `..`) is the host's own mistake, `INVALID_REQUEST`, as is a pack
//! kind's commit without a schema, a built-in's with one, or a schema outside 8B's subset
//! (`INVALID_REQUEST {reason: artifactSchema}`, in [`check_args`], before the file is touched); a
//! failure of the host's staging, rename or index is `CACHE_IO`.

// Job outputs and the cache's own files under server data, never a library path.
#![allow(clippy::disallowed_methods)]

use std::fs::File;
use std::path::{Path, PathBuf};

use fin_core::CoreError;
use fin_core::analysis::{
    ArtifactKind, ArtifactRef, BuiltinArtifactKind, MAX_JSON_BYTES, Recipe, Transcript,
};
use fin_plugin_api::schema_subset::{CompiledArgs, SchemaSubset};

use super::index::cache_io;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The largest artifact file (Decision 2: 64 MiB of JSON).
pub const MAX_ARTIFACT_BYTES: u64 = MAX_JSON_BYTES as u64;

/// The most problems a refusal of a pack kind's copy lists (#451).
pub const MAX_SCHEMA_PROBLEMS: usize = 16;
/// The longest problem path a refusal carries, in bytes.
pub const MAX_PROBLEM_PATH: usize = 256;

/// The largest `<hex16>.meta.json` read at adoption.
pub const META_CAP: u64 = 1 << 20;

/// One artifact to commit: the plugin's declared `{file, bytes, contentBlake3}`, and the host's
/// own `artifact` (computed from `recipe` before the job ran), the input's duration the content
/// is validated against, and the projects it serves (none for a library stage).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommitArgs {
    /// The job's `out/` (absolute; the host's own path).
    pub out_dir: PathBuf,
    pub file: String,
    pub bytes: u64,
    pub content_blake3: String,
    pub artifact: ArtifactRef,
    pub recipe: Recipe,
    pub duration_ms: u64,
    #[serde(default)]
    pub projects: Vec<String>,
    // The producing analyzer's `artifactSchema` (#451): required for a pack's kind, refused for a
    // built-in (a plain comment, as the manifest's `params` has). Present means a schema: `null`
    // does not parse.
    #[serde(
        default,
        deserialize_with = "fin_plugin_api::schema_subset::present_schema"
    )]
    pub schema: Option<SchemaSubset>,
}

/// What a commit made (fin-core's wire value): the entry, and whether the ref was cached already.
pub use fin_core::analysis::AnalysisCommitted as Committed;

/// `<kind>/<hex16>.meta.json`, written by the host beside each artifact: what the adoption at
/// start needs to rebuild a row (the recipe recomputes the ref; the hash checks the file).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Meta {
    pub artifact: String,
    pub recipe: Recipe,
    pub bytes: u64,
    pub content_blake3: String,
    pub duration_ms: u64,
    pub created_at: i64,
}

/// `PLUGIN_OUTPUT_INVALID {reason, rule?, cause?}`.
pub fn invalid(reason: &str, message: impl Into<String>) -> CoreError {
    CoreError::new("PLUGIN_OUTPUT_INVALID", message)
        .with_details(json!({ "reason": reason }))
        .with_fix(
            "the analyzer wrote an output the host refuses; re-run it, and report it if it repeats",
        )
}

fn bad_request(reason: &str, message: impl Into<String>) -> CoreError {
    CoreError::new("INVALID_REQUEST", message)
        .with_details(json!({ "reason": reason, "cache": "analysis" }))
}

const WINDOWS_RESERVED: [&str; 4] = ["con", "prn", "aux", "nul"];

/// `[a-z0-9][a-z0-9._-]{0,63}`, no `..`, and not a Windows device name (`con`, `prn`, `aux`,
/// `nul`, `com1`–`com9`, `lpt1`–`lpt9`, with or without an extension).
pub fn plain_name(name: &str) -> bool {
    let b = name.as_bytes();
    let shape = (1..=64).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"._-".contains(c));
    if !shape || name.contains("..") {
        return false;
    }
    let stem = name.split('.').next().unwrap_or("");
    let device = WINDOWS_RESERVED.contains(&stem)
        || ((stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.len() == 4
            && (b'1'..=b'9').contains(&stem.as_bytes()[3]));
    !device
}

/// `SHM_REFUSED {reason}` of the plugin's file as `PLUGIN_OUTPUT_INVALID {reason}` (module
/// docs); a bad `out/` path is the host's (`INVALID_REQUEST`).
fn from_shm(e: CoreError) -> CoreError {
    if e.code != fin_shm::SHM_REFUSED {
        return e;
    }
    let reason = match e.details["reason"].as_str().unwrap_or_default() {
        "link" => "link",
        "hardLinked" | "busy" => "linked",
        "notRegular" | "io" => "notRegular",
        "overCap" | "sizeMismatch" | "changed" => "size",
        "truncated" => "truncated",
        "notAbsolute" | "badName" => {
            return bad_request(
                "outDir",
                format!(
                    "the job's out/ is not a usable absolute path: {}",
                    e.message
                ),
            );
        }
        _ => "schema",
    };
    // fin-shm's message is `<path>: <why>`; a refusal never names a host path.
    let why = e.details["file"]
        .as_str()
        .and_then(|f| e.message.strip_prefix(f))
        .and_then(|m| m.strip_prefix(": "))
        .unwrap_or("the job's output was refused");
    let mut out = invalid(reason, format!("the artifact: {why}"));
    if let Some(cause) = e.details.get("cause") {
        out.details["cause"] = cause.clone();
    }
    out
}

/// An I/O failure on the plugin's own file: `PLUGIN_OUTPUT_INVALID {reason: notRegular, cause}`.
fn unreadable(e: &std::io::Error) -> CoreError {
    let mut out = invalid("notRegular", format!("the artifact could not be read: {e}"));
    out.details["cause"] = json!(
        e.raw_os_error()
            .map_or_else(|| format!("{:?}", e.kind()), |c| c.to_string())
    );
    out
}

#[cfg(unix)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buf, offset)
}

#[cfg(windows)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buf, offset)
}

/// Reads the plugin's file at `path` into host memory under the module's rules 2–3.
/// `after_open` runs between the checks and the copy (a test fault: it may change the file).
pub fn read_output(
    path: &Path,
    declared: u64,
    after_open: Option<Box<dyn FnMut() + Send>>,
) -> Result<Vec<u8>, CoreError> {
    let size = |message: String| invalid("size", message);
    if declared > MAX_ARTIFACT_BYTES {
        return Err(size(format!(
            "the artifact declares {declared} bytes, over {MAX_ARTIFACT_BYTES}"
        )));
    }
    let file = fin_shm::checked_open(path, declared).map_err(from_shm)?;
    let len = file.metadata().map_err(|e| unreadable(&e))?.len();
    if len != declared {
        return Err(size(format!(
            "the artifact is {len} bytes, the result declares {declared}"
        )));
    }
    if let Some(mut f) = after_open {
        f();
    }
    let mut buf = vec![0u8; declared as usize];
    let mut at = 0usize;
    while at < buf.len() {
        match read_at(&file, &mut buf[at..], at as u64) {
            Ok(0) => {
                return Err(invalid(
                    "truncated",
                    format!(
                        "the artifact ended at {at} of its {declared} bytes while it was copied"
                    ),
                ));
            }
            Ok(n) => at += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(unreadable(&e)),
        }
    }
    let mut one = [0u8; 1];
    loop {
        match read_at(&file, &mut one, declared) {
            Ok(0) => break,
            Ok(_) => return Err(size("the artifact grew while it was copied".into())),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(unreadable(&e)),
        }
    }
    Ok(buf)
}

/// The plugin's file name quoted, cut to 64 bytes (it may be any length when refused).
fn brief_name(name: &str) -> String {
    if name.len() <= 64 {
        return format!("{name:?}");
    }
    let mut end = 64;
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    format!("{:?}…", &name[..end])
}

/// `path` cut to at most [`MAX_PROBLEM_PATH`] bytes, at a character boundary.
fn cut_path(mut path: String) -> String {
    if path.len() > MAX_PROBLEM_PATH {
        let mut end = MAX_PROBLEM_PATH;
        while !path.is_char_boundary(end) {
            end -= 1;
        }
        path.truncate(end);
    }
    path
}

/// Parses and validates the **copy** with the fin-core type of `kind` (only `transcript` is made
/// in 8C; the reserved kinds are refused before a job runs, so here they are `schema`). A pack's
/// kind has no fin-core type: its copy (at most `MAX_JSON_BYTES`, checked before it was read)
/// must be a JSON object, `schema` (`rule: object`) otherwise, and match `schema`, its analyzer's
/// compiled `artifactSchema` (#451; `rule: artifactSchema` with the capped `problems`). A pack
/// kind's `schema` is checked present by [`check_args`]; without one only the object is checked.
pub fn parse_content(
    kind: &ArtifactKind,
    bytes: &[u8],
    duration_ms: u64,
    schema: Option<&CompiledArgs>,
) -> Result<(), CoreError> {
    match kind.builtin() {
        Some(BuiltinArtifactKind::Transcript) => {
            Transcript::from_json(bytes, duration_ms).map(drop)
        }
        Some(_) => Err(invalid("schema", format!("no {kind} artifact is made yet"))),
        None => {
            let parsed = if bytes.len() <= MAX_JSON_BYTES {
                serde_json::from_slice::<serde_json::Value>(bytes)
                    .ok()
                    .filter(serde_json::Value::is_object)
            } else {
                None
            };
            let Some(value) = parsed else {
                let mut e = invalid("schema", format!("a {kind} artifact is not a JSON object"));
                e.details["rule"] = json!("object");
                return Err(e);
            };
            let Some(schema) = schema else {
                return Ok(());
            };
            let (problems, truncated) = schema.validate_capped(&value, MAX_SCHEMA_PROBLEMS);
            if problems.is_empty() {
                return Ok(());
            }
            let n = problems.len();
            let listed: Vec<_> = problems
                .into_iter()
                .map(|p| json!({ "path": cut_path(p.path), "reason": p.reason }))
                .collect();
            let mut e = invalid(
                "schema",
                format!(
                    "a {kind} artifact does not match the schema its analyzer declares ({}{n} \
                     problem{})",
                    if truncated { "more than " } else { "" },
                    if n == 1 && !truncated { "" } else { "s" }
                ),
            );
            e.details["rule"] = json!("artifactSchema");
            e.details["problems"] = json!(listed);
            e.details["truncated"] = json!(truncated);
            Err(e)
        }
    }
}

/// The host's own checks of a commit's arguments, before the plugin's file is touched: the
/// recipe is well formed and makes `artifact` (the id is the host's, Decision 1), and a pack's
/// kind comes with a schema inside 8B's subset, a built-in without one (#451); the compiled
/// schema.
pub fn check_args(a: &CommitArgs) -> Result<Option<CompiledArgs>, CoreError> {
    a.recipe.check()?;
    if a.recipe.artifact_ref(a.artifact.kind.clone()) != a.artifact {
        return Err(bad_request(
            "recipe",
            format!("{} is not the id of the recipe given with it", a.artifact),
        ));
    }
    let kind = &a.artifact.kind;
    match (&a.schema, kind.pack().is_some()) {
        (None, false) => Ok(None),
        (None, true) => Err(bad_request(
            "artifactSchema",
            format!("a {kind} commit needs its analyzer's artifactSchema"),
        )),
        (Some(_), false) => Err(bad_request(
            "artifactSchema",
            format!("{kind} is built in: its commit takes no artifactSchema"),
        )),
        (Some(s), true) => CompiledArgs::new(s).map(Some).map_err(|e| {
            bad_request(
                "artifactSchema",
                format!(
                    "the {kind} artifactSchema is outside the subset at {:?}: {}",
                    e.at, e.message
                ),
            )
        }),
    }
}

/// Every check of rule 1–4 on the plugin's output, `schema` being what [`check_args`] compiled;
/// the checked copy.
pub fn checked_copy(
    a: &CommitArgs,
    schema: Option<&CompiledArgs>,
    after_open: Option<Box<dyn FnMut() + Send>>,
) -> Result<Vec<u8>, CoreError> {
    if !plain_name(&a.file) {
        let mut e = invalid(
            "schema",
            format!(
                "{} is not a plain file name of this job's out/",
                brief_name(&a.file)
            ),
        );
        e.details["rule"] = json!("file");
        return Err(e);
    }
    let bytes = read_output(&a.out_dir.join(&a.file), a.bytes, after_open)?;
    let hash = blake3::hash(&bytes).to_hex();
    if hash.as_str() != a.content_blake3 {
        let mut e = invalid(
            "schema",
            "the artifact's BLAKE3 is not the contentBlake3 its result declares",
        );
        e.details["rule"] = json!("contentBlake3");
        return Err(e);
    }
    parse_content(&a.artifact.kind, &bytes, a.duration_ms, schema)?;
    Ok(bytes)
}

/// Makes `kind`'s directory under the cache `root` one segment at a time and answers it; a
/// segment that is there but not a real directory (a link, a junction, a file) refuses the
/// commit, `CACHE_IO`, rather than placing files through it (#616): `create_dir_all` and the
/// renames would follow it, and the adoption leaves a pack kind's `@<publisher>`/`<name>` links
/// alone, so files written there would never be counted, evicted or adopted.
pub fn make_kind_dir(root: &Path, kind: &ArtifactKind) -> Result<PathBuf, CoreError> {
    let refuse = |dir: &Path, why: String| {
        cache_io(
            "io",
            format!("cannot place an artifact under {}: {why}", dir.display()),
        )
        .with_fix(format!(
            "replace {} with a real folder (or remove it), then retry",
            dir.display()
        ))
    };
    let mut dir = root.to_path_buf();
    for segment in kind.dir_segments() {
        dir.push(&*segment);
        match std::fs::symlink_metadata(&dir) {
            Ok(m) if m.is_dir() => continue,
            Ok(_) => return Err(refuse(&dir, "a kind folder is a link or a file".into())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(refuse(&dir, e.to_string())),
        }
        match std::fs::create_dir(&dir) {
            Ok(()) => {}
            // Made meanwhile: checked again, not followed.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if !std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
                    return Err(refuse(&dir, "a kind folder is a link or a file".into()));
                }
            }
            Err(e) => return Err(refuse(&dir, e.to_string())),
        }
    }
    Ok(dir)
}

/// Removes what `meta` (not followed) says is not a directory: a file or a link. On Windows a
/// link to a directory (a directory symlink or a junction) is removed with `remove_dir`, which
/// `remove_file` refuses (#616).
pub fn remove_link_or_file(path: &Path, meta: &std::fs::Metadata) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt;
        if meta.file_type().is_symlink_dir() {
            return std::fs::remove_dir(path);
        }
    }
    #[cfg(not(windows))]
    let _ = meta;
    std::fs::remove_file(path)
}

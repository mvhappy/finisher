//! An export's outputs (plan 8L Task 6, Decision 6), napi-free so `tests/file_out.rs` includes
//! it. After the plugin's process exited (5C runs `onSucceeded` once its whole group is gone),
//! [`check_outputs`] holds `out/` to the answer's declared files before anything is placed:
//!
//! - each declared name is a plain name ([`file_name_ok`]: `name`, named `#<index>`, never
//!   echoed) whose extension is that of its `mediaType`, one of the command's `produces`
//!   (`extension`);
//! - each is opened by fin-shm's rule 1 ([`fin_shm::checked_open`], from the job directory
//!   resolved once as [`fin_shm::JobDir::resolve`] does): no link at any component (`link`), a
//!   regular file (`notRegular`) with one link (`linked`), there at all (`missing`); it is read
//!   whole through a hashing reader and must be exactly its declared bytes (`size`);
//! - nothing else is in `out/`, a file or a folder (`undeclared`; a name that is not plain is
//!   named `#out`).
//!
//! Each refusal is `FILE_OUTPUT_INVALID {file, reason}`, its message naming no server path; any
//! other failure of the open (an I/O error) keeps fin-shm's `SHM_REFUSED`. A restart's re-run
//! passes the names an earlier run placed (`placed`): such a file gone from `out/` is answered
//! without a hash; one still there is checked as any other.

use std::io::{self, Read};
use std::path::Path;

use fin_core::CoreError;
use fin_plugin_api::media_types;
use fin_plugin_api::protocol::{FileOutput, MAX_EXPORT_BYTES, file_name_ok};
use serde::Serialize;
use serde_json::json;

/// One declared output as checked: the answer's `name`, `mediaType` and `bytes`, and the hash of
/// what `out/` holds (`None`: placed by an earlier run and gone from `out/`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckedOutput {
    pub name: String,
    pub media_type: String,
    pub bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blake3: Option<String>,
}

fn invalid(file: &str, reason: &str) -> CoreError {
    CoreError::new(
        "FILE_OUTPUT_INVALID",
        "an output of the export is not what the host accepts",
    )
    .with_details(json!({ "file": file, "reason": reason }))
    .with_fix("the plugin's export wrote other files than it declared; report it to its author")
}

/// The lower-case extension's media type of `name`, when the table has it.
fn type_of_name(name: &str) -> Option<&'static str> {
    let (_, ext) = name.rsplit_once('.')?;
    media_types::type_of_extension(&ext.to_ascii_lowercase())
}

/// Opens `out/<name>` by rule 1 and hashes it: `Ok(None)` when it is missing and `may_be_gone`.
fn hashed(out: &Path, f: &FileOutput, may_be_gone: bool) -> Result<Option<String>, CoreError> {
    let file = match fin_shm::checked_open(&out.join(&f.name), MAX_EXPORT_BYTES) {
        Ok(file) => file,
        Err(e) if e.code == fin_shm::SHM_REFUSED => {
            let reason = match e.details["reason"].as_str() {
                Some("missing") if may_be_gone => return Ok(None),
                Some("missing") => "missing",
                Some("link") => "link",
                Some("notRegular") => "notRegular",
                Some("hardLinked") => "linked",
                Some("overCap") => "size",
                _ => return Err(e),
            };
            return Err(invalid(&f.name, reason));
        }
        Err(e) => return Err(e),
    };
    match exact_hash(file, f.bytes) {
        Ok(Some(hex)) => Ok(Some(hex)),
        Ok(None) => Err(invalid(&f.name, "size")),
        Err(e) => Err(
            CoreError::new("IO_ERROR", "an export's output could not be read").with_details(
                json!({ "path": format!("out/{}", f.name), "cause": e.kind().to_string() }),
            ),
        ),
    }
}

/// Whether `file` (read from its start) is exactly `bytes` long with the BLAKE3 `blake3`: the
/// evidence an export's removal holds a file to beyond its identity (#942 review round 3).
pub(crate) fn file_is(file: &std::fs::File, bytes: u64, blake3: &str) -> io::Result<bool> {
    exact_hash(file.try_clone()?, bytes).map(|h| h.as_deref() == Some(blake3))
}

/// The BLAKE3 of `file` read whole, when it is exactly `bytes` long (`None` otherwise).
fn exact_hash(file: std::fs::File, bytes: u64) -> io::Result<Option<String>> {
    let mut hasher = blake3::Hasher::new();
    let mut reader = file.take(bytes.saturating_add(1));
    let mut buf = vec![0u8; 1 << 16];
    let mut read: u64 = 0;
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        hasher.update(&buf[..n]);
        read += n as u64;
    }
    Ok((read == bytes).then(|| hasher.finalize().to_hex().to_string()))
}

/// What [`file_matches`] holds a file to beyond its content: its identity (`(dev, ino)`) and its
/// birth time ([`fin_shm::birth_of`]), each when given.
#[derive(Debug, Clone, Copy, Default)]
pub struct Held {
    pub id: Option<(u64, u64)>,
    pub birth: Option<u128>,
}

/// Whether `path` (absolute, canonical) is, by fin-shm's rule 1 (no link at any component, a
/// regular file with one link), a file of exactly `bytes` bytes with BLAKE3 `blake3`: an export's
/// staged copy held to the output that was checked before it is placed (8L Task 6 review). A file
/// that is missing or breaks the rule is `false`; an I/O failure is `IO_ERROR`.
pub fn file_matches(
    path: &Path,
    bytes: u64,
    blake3: &str,
    expect: &Held,
) -> Result<bool, CoreError> {
    let file = match fin_shm::checked_open(path, bytes) {
        Ok(file) => file,
        Err(e) if e.code == fin_shm::SHM_REFUSED && e.details["reason"] != "io" => {
            return Ok(false);
        }
        Err(e) => return Err(e),
    };
    // Its identity and birth from the handle hashed (#942 review round 5): one file, not a name
    // read twice.
    if expect
        .id
        .is_some_and(|id| fin_shm::identity_of(&file) != Some(id))
        || expect
            .birth
            .is_some_and(|b| fin_shm::birth_of(&file) != Some(b))
    {
        return Ok(false);
    }
    exact_hash(file, bytes)
        .map(|h| h.as_deref() == Some(blake3))
        .map_err(|e| {
            CoreError::new("IO_ERROR", "an export's staged file could not be read")
                .with_details(json!({ "cause": e.kind().to_string() }))
        })
}

/// The declared `files` held to `out_dir` (the job's `out/`; module docs), in their order.
pub fn check_outputs(
    out_dir: &Path,
    files: &[FileOutput],
    produces: &[String],
    placed: &[String],
) -> Result<Vec<CheckedOutput>, CoreError> {
    let (Some(job), Some(last)) = (out_dir.parent(), out_dir.file_name()) else {
        return Err(CoreError::new(
            "INTERNAL",
            "a job's out/ has a job directory",
        ));
    };
    let out = fin_shm::JobDir::resolve(job)?.root.join(last);
    for (i, f) in files.iter().enumerate() {
        if !file_name_ok(&f.name) {
            return Err(invalid(&format!("#{i}"), "name"));
        }
        if !produces.contains(&f.media_type) || type_of_name(&f.name) != Some(f.media_type.as_str())
        {
            return Err(invalid(&f.name, "extension"));
        }
    }
    let mut checked = Vec::with_capacity(files.len());
    for f in files {
        let blake3 = hashed(&out, f, placed.contains(&f.name))?;
        checked.push(CheckedOutput {
            name: f.name.clone(),
            media_type: f.media_type.clone(),
            bytes: f.bytes,
            blake3,
        });
    }
    // Nothing else: a name `out/` holds that no declared file has (compared exactly).
    let entries = fs_entries(&out)?;
    if let Some(extra) = entries
        .iter()
        .find(|n| !files.iter().any(|f| f.name == **n))
    {
        let named = if file_name_ok(extra) {
            extra.as_str()
        } else {
            "#out"
        };
        return Err(invalid(named, "undeclared"));
    }
    Ok(checked)
}

/// The names in `out/`, sorted (a name that is not UTF-8 is never a declared one: `#out`).
#[allow(clippy::disallowed_methods)] // a job's `out/` (server data), never a library path
fn fs_entries(out: &Path) -> Result<Vec<String>, CoreError> {
    let io_error = |e: io::Error| {
        CoreError::new("IO_ERROR", "an export's out/ could not be listed")
            .with_details(json!({ "path": "out", "cause": e.kind().to_string() }))
    };
    let mut names = Vec::new();
    for entry in std::fs::read_dir(out).map_err(io_error)? {
        let name = entry.map_err(io_error)?.file_name();
        names.push(name.into_string().unwrap_or_else(|_| "\u{0}".into()));
    }
    names.sort();
    Ok(names)
}

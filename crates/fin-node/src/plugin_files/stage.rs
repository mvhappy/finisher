//! A `plugin.file` job's input (plan 8L Task 4, Decision 4), napi-free so `tests/file_stage.rs`
//! includes it. The host never hands the plugin a source path: it copies the file into the
//! job's `in/<name>` before the process starts.
//!
//! - [`measure_input`] (at submit): the source's extension maps to one of the command's
//!   `accepts` (`FILE_TYPE_REFUSED {accepts}`); the file is opened beneath its canonical root
//!   with no link at any component and is a regular file (fin-probe's `read::open_beneath`:
//!   `PATH_NOT_ALLOWED`, `ASSET_UNREADABLE`), at most 2 GiB (`FILE_INPUT_TOO_LARGE {max}`), and
//!   is read whole through a hashing reader: the run's [`FileInput`] (`name`, `mediaType`,
//!   `bytes`, `blake3`).
//! - [`stage_input`] (the kind's `prepare`, before the process starts): the same checks, then
//!   `fin_shm::write_input_from` copies exactly the run's `bytes` into `in/<name>` (made new,
//!   no link at any segment, synced) through a hashing reader; a source whose size or hash is
//!   no longer the run's is `JOB_INPUT_INVALID {file: in/<name>, reason: changed}` and leaves no
//!   file. An earlier attempt's copy of the same name is replaced.
//!
//! No refusal's message names a server path; `PATH_NOT_ALLOWED` and `ASSET_UNREADABLE` carry
//! the path the caller named in their details, as `asset.probe`'s do.

use std::io::{self, Read};
use std::path::{Path, PathBuf};

use fin_core::CoreError;
use fin_plugin_api::media_types;
use fin_plugin_api::protocol::{FileInput, MAX_FILE_INPUT_BYTES, file_name_ok};
use serde_json::json;

/// The longest stem an input name keeps (its extension added after).
const STEM_MAX: usize = 64;

/// `inner`, hashed and counted as it is read.
struct Hashing<R> {
    inner: R,
    hasher: blake3::Hasher,
    read: u64,
}

impl<R: Read> Hashing<R> {
    fn new(inner: R) -> Self {
        Hashing {
            inner,
            hasher: blake3::Hasher::new(),
            read: 0,
        }
    }

    fn hex(&self) -> String {
        self.hasher.finalize().to_hex().to_string()
    }
}

impl<R: Read> Read for Hashing<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.hasher.update(&buf[..n]);
        self.read += n as u64;
        Ok(n)
    }
}

fn type_refused(accepts: &[String]) -> CoreError {
    CoreError::new(
        "FILE_TYPE_REFUSED",
        "the file's type is not one this file command accepts",
    )
    .with_details(json!({ "accepts": accepts }))
    .with_fix("choose a file of a type the command accepts")
}

fn too_large() -> CoreError {
    CoreError::new(
        "FILE_INPUT_TOO_LARGE",
        "the file is larger than a file command's input may be",
    )
    .with_details(json!({ "max": MAX_FILE_INPUT_BYTES }))
}

fn changed(name: &str) -> CoreError {
    CoreError::new(
        "JOB_INPUT_INVALID",
        "the input file changed after the run was submitted",
    )
    .with_details(json!({ "file": format!("in/{name}"), "reason": "changed" }))
    .with_fix("run the file command again")
}

/// The lower-case extension of `path`, when it has one.
fn extension(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
}

/// The media type of `path`'s extension, when it is one of `accepts`.
fn accepted(path: &Path, accepts: &[String]) -> Result<&'static str, CoreError> {
    extension(path)
        .and_then(|e| media_types::type_of_extension(&e))
        .filter(|t| accepts.iter().any(|a| a == t))
        .ok_or_else(|| type_refused(accepts))
}

/// The name a source of `media_type` gets in `in/`: its stem made plain (runs of anything but
/// `[A-Za-z0-9._-]` become one `-`, no leading `.` or `-`, at most 64 bytes) and its extension
/// lower-case (the type's first when the source's is not the type's); `input.<ext>` when no
/// stem is left or the name is not a plain file name (a device name).
pub fn input_name(path: &Path, media_type: &str) -> String {
    let ext = extension(path)
        .filter(|e| media_types::type_of_extension(e) == Some(media_type))
        .or_else(|| {
            media_types::extensions(media_type)
                .and_then(|x| x.first())
                .map(|e| (*e).to_string())
        })
        .unwrap_or_default();
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut plain = String::with_capacity(stem.len());
    for c in stem.chars() {
        if c.is_ascii_alphanumeric() || "._-".contains(c) {
            plain.push(c);
        } else if !plain.ends_with('-') {
            plain.push('-');
        }
    }
    let plain = plain.trim_start_matches(['.', '-']);
    // ASCII only by now: any byte is a character boundary.
    let plain = &plain[..plain.len().min(STEM_MAX)];
    let name = format!("{plain}.{ext}");
    if plain.is_empty() || !file_name_ok(&name) {
        format!("input.{ext}")
    } else {
        name
    }
}

/// The source at `path` (beneath the canonical `root`), measured for a run (module docs).
pub fn measure_input(root: &Path, path: &Path, accepts: &[String]) -> Result<FileInput, CoreError> {
    let media_type = accepted(path, accepts)?;
    let (file, size) = fin_probe::read::open_beneath(root, path)?;
    if size > MAX_FILE_INPUT_BYTES {
        return Err(too_large());
    }
    let mut hashing = Hashing::new(file.take(MAX_FILE_INPUT_BYTES + 1));
    io::copy(&mut hashing, &mut io::sink()).map_err(|e| {
        CoreError::new("ASSET_UNREADABLE", "the file could not be read")
            .with_details(json!({ "path": path.to_string_lossy(), "cause": e.kind().to_string() }))
    })?;
    if hashing.read > MAX_FILE_INPUT_BYTES {
        return Err(too_large());
    }
    Ok(FileInput {
        name: input_name(path, media_type),
        media_type: media_type.to_string(),
        bytes: hashing.read,
        blake3: hashing.hex(),
    })
}

/// `dir` with its parent canonicalised once (the host's own links above the job directory, as
/// `JobDir::resolve` does; a link at `in/` itself is still refused by the copy).
fn resolved(dir: &Path) -> Result<PathBuf, CoreError> {
    match (dir.parent(), dir.file_name()) {
        (Some(job), Some(last)) => Ok(fin_shm::JobDir::resolve(job)?.root.join(last)),
        _ => Ok(dir.to_path_buf()),
    }
}

/// Removes `in/<name>` when an earlier attempt left it (the host's own `in/`, which the plugin
/// cannot write; a link there is removed, never followed).
fn clear(dir: &Path, name: &str) -> Result<(), CoreError> {
    match std::fs::remove_file(dir.join(name)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(CoreError::new(
            "IO_ERROR",
            format!("in/{name} could not be replaced: {e}"),
        )
        .with_details(json!({ "path": format!("in/{name}") }))),
        _ => Ok(()),
    }
}

/// Copies the source at `path` (beneath the canonical `root`) into `in_dir` as `input.name`,
/// exactly the run's `input` (module docs).
pub fn stage_input(
    root: &Path,
    path: &Path,
    in_dir: &Path,
    input: &FileInput,
    accepts: &[String],
) -> Result<(), CoreError> {
    if accepted(path, accepts)? != input.media_type {
        return Err(type_refused(accepts));
    }
    let (file, size) = fin_probe::read::open_beneath(root, path)?;
    if size > MAX_FILE_INPUT_BYTES {
        return Err(too_large());
    }
    if size != input.bytes {
        return Err(changed(&input.name));
    }
    let dir = resolved(in_dir)?;
    clear(&dir, &input.name)?;
    let mut hashing = Hashing::new(file);
    fin_shm::write_input_from(&dir, &input.name, input.bytes, &mut hashing).map_err(|e| {
        // The source shrank while it was copied (the copy is gone).
        if e.code == fin_shm::SHM_REFUSED && e.details["reason"] == "truncated" {
            changed(&input.name)
        } else {
            e
        }
    })?;
    if hashing.hex() != input.blake3 {
        let _ = std::fs::remove_file(dir.join(&input.name));
        return Err(changed(&input.name));
    }
    Ok(())
}

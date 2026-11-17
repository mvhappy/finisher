//! A matte job's inputs from a producer's staged chunks (6D Task 17, Decision 22), napi-free so
//! `tests/media_matte_stage.rs` includes it: `in/table.bin` and the staged chunks, each checked
//! (`fin-shm`'s checked open: no link, one link, at most its size; then its header against the
//! shape, `JOB_INPUT_INVALID {reason: header}`, and its size, `SHM_REFUSED {reason:
//! truncated}`) and copied into `in/` with `fin_shm::write_input`, one at a time.
//!
//! Both the job directory and the staging are the host's own, below `<server-data>`: a link the
//! host has above them (macOS `/var`, a symlinked home) is resolved once, as `JobDir::resolve`
//! does, while a link at or below them is refused by every open. A staged chunk's errors name it
//! as `staged/<name>` with its `producer` (it is not in `in/` yet).

use std::io::Read;
use std::path::{Path, PathBuf};

use fin_core::CoreError;
use fin_media::jobs::{AlphaChunkHeader, MatteEncodeParams, chunk_file, chunk_header};
use fin_media::{SampleTable, table_bin};
use serde_json::json;

/// `dir` with its parent canonicalised once (the host's own links above it resolved; a link at
/// `dir` itself is still refused by the opens).
fn resolved(dir: &Path) -> Result<PathBuf, CoreError> {
    Ok(fin_shm::JobDir::resolve(dir)?.root)
}

/// Where a staged chunk's error points: `staged/<name>` of `producer`.
fn staged_details(staged: &Path, name: &str, reason: &str) -> serde_json::Value {
    let producer = staged.file_name().map(|n| n.to_string_lossy().into_owned());
    json!({ "file": format!("staged/{name}"), "producer": producer, "reason": reason })
}

/// The checked open's refusal of staged chunk `name` (at `path`) named as staged, with its
/// producer: its code, reason and cause kept, the host's absolute path left out.
fn as_staged(e: CoreError, staged: &Path, path: &Path, name: &str) -> CoreError {
    let mut details = e.details;
    let named = staged_details(staged, name, "");
    if let (Some(d), Some(n)) = (details.as_object_mut(), named.as_object()) {
        d.insert("file".into(), n["file"].clone());
        d.insert("producer".into(), n["producer"].clone());
    }
    let message = e
        .message
        .replacen(&path.display().to_string(), &format!("staged/{name}"), 1);
    CoreError {
        message,
        details,
        ..e
    }
}

/// Staged chunk `k`, checked against the shape (module docs).
fn read_chunk(staged: &Path, k: u32, want: &AlphaChunkHeader) -> Result<Vec<u8>, CoreError> {
    let name = chunk_file(k);
    let path = staged.join(&name);
    let file = fin_shm::checked_open(&path, want.file_bytes())
        .map_err(|e| as_staged(e, staged, &path, &name))?;
    let mut bytes = Vec::with_capacity(want.file_bytes() as usize);
    file.take(want.file_bytes())
        .read_to_end(&mut bytes)
        .map_err(|e| {
            CoreError::new("JOB_INPUT_INVALID", format!("{name}: {e}"))
                .with_details(staged_details(staged, &name, "io"))
        })?;
    if AlphaChunkHeader::decode(&bytes) != Some(*want) {
        return Err(CoreError::new(
            "JOB_INPUT_INVALID",
            format!("{name}: not the chunk of frames {}…", want.first),
        )
        .with_details(staged_details(staged, &name, "header")));
    }
    if bytes.len() as u64 != want.file_bytes() {
        return Err(CoreError::new(
            fin_shm::SHM_REFUSED,
            format!("{name}: {} bytes of {}", bytes.len(), want.file_bytes()),
        )
        .with_details(staged_details(staged, &name, "truncated")));
    }
    Ok(bytes)
}

/// Writes `table.bin` and copies the chunks staged in `staged` into `input` (the job's `in/`,
/// which must exist), each checked first (module docs); answers the chunk count.
pub fn stage_inputs(
    table: &SampleTable,
    p: &MatteEncodeParams,
    staged: &Path,
    input: &Path,
) -> Result<u32, CoreError> {
    // The job directory's parent (`jobs/`) is resolved, as `write_json` does; `in/` below it.
    let input = match (input.parent(), input.file_name()) {
        (Some(job), Some(last)) => resolved(job)?.join(last),
        _ => input.to_path_buf(),
    };
    let staged = resolved(staged)?;
    fin_shm::write_input(&input, "table.bin", &table_bin::encode(table))?;
    let n = p.chunk_names().len() as u32;
    for k in 0..n {
        let bytes = read_chunk(&staged, k, &chunk_header(k, p.frames, p.size()))?;
        fin_shm::write_input(&input, &chunk_file(k), &bytes)?;
    }
    Ok(n)
}

/// A matte follows its source frame for frame from the source's first `pts`, which must not be
/// negative: the mux would shift every matte frame by it (`Track::slot` starts at the first
/// frame, and only a later start becomes an empty edit). `ASSET_TYPE_UNSUPPORTED {asset,
/// reason: negativeStart, firstPts}` otherwise.
pub fn check_start(asset: &str, table: &SampleTable) -> Result<(), CoreError> {
    match table.frames().first() {
        Some(f) if f.pts < 0 => Err(CoreError::new(
            "ASSET_TYPE_UNSUPPORTED",
            format!("asset {asset} presents its first frame before time 0"),
        )
        .with_details(json!({ "asset": asset, "reason": "negativeStart", "firstPts": f.pts }))
        .with_fix("remux the source so its first frame starts at 0, then make the matte")),
        _ => Ok(()),
    }
}

//! `copyPcmRange` (plan 8C Decision 15, Task 16): frames of a `pcm16m` (or `pcm48`) cache entry
//! copied into a job's `in/` as one `f32` little-endian file, for the `media.pcm` host call.
//! The entry is read through fin-media's one checked reader ([`PcmReader`]: the meta recomputes
//! the key asked for, each chunk is its listed size and BLAKE3, opened with no link at any
//! segment) and written through `fin_shm::write_input_from` at its declared length, made new
//! (an existing name is refused), so a refusal leaves nothing in `in/`. The plugin never sees
//! the entry's path and cannot touch it. napi-free: `tests/pcm_copy.rs` drives it.

use std::io::Read;
use std::path::{Path, PathBuf};

use fin_core::CoreError;
use fin_media::jobs::{EntryFiles, PcmReader};
use serde::Serialize;

/// What a copy wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopiedPcm {
    /// Sample frames in the file.
    pub frames: u64,
    /// The first frame's index in the whole entry.
    pub start_sample: u64,
    /// The file's size.
    pub bytes: u64,
}

/// An entry's files under `dir`, through the checked open.
pub struct EntryDir(pub PathBuf);

impl EntryFiles for EntryDir {
    fn read(&mut self, name: &str, cap: u64) -> Result<Vec<u8>, CoreError> {
        fin_shm::read_checked(&self.0.join(name), cap)
    }
}

/// The bytes of frames `[from, from + frames)`, clipped to the entry, as a stream.
struct RangeRead<F> {
    reader: PcmReader<F>,
    at: u64,
    end: u64,
    buf: Vec<u8>,
    pos: usize,
    /// The reader's own refusal (a bad chunk), answered instead of the stream's `io`.
    failed: Option<CoreError>,
}

impl<F: EntryFiles> Read for RangeRead<F> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.pos == self.buf.len() {
            if self.at >= self.end {
                return Ok(0);
            }
            // At most one chunk's part at a time.
            let per = self.reader.entry().layout.chunk_frames();
            let take = (self.end - self.at).min(per - self.at % per);
            let mut next = Vec::with_capacity(take as usize * 4);
            self.reader
                .read_range(self.at, take, |s| {
                    next.extend(s.iter().flat_map(|x| x.to_le_bytes()));
                    Ok(())
                })
                .map_err(|e| {
                    let io = std::io::Error::other(e.message.clone());
                    self.failed = Some(e);
                    io
                })?;
            self.at += take;
            self.buf = next;
            self.pos = 0;
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

/// Copies frames `[start, start + frames)` of the entry `key` in `entry_dir` (clipped to its
/// end) into `in_dir/name` (module docs). A range that starts past the end is
/// `INVALID_REQUEST {field: range, reason: pastEnd}`.
pub fn copy_pcm_range(
    entry_dir: &Path,
    key: &str,
    in_dir: &Path,
    name: &str,
    start: u64,
    frames: u64,
) -> Result<CopiedPcm, CoreError> {
    let reader = PcmReader::open(EntryDir(entry_dir.to_path_buf()), key)?;
    let total = reader.entry().frames;
    let ch = reader.entry().layout.channels() as u64;
    if start >= total || frames == 0 {
        return Err(CoreError::new(
            "INVALID_REQUEST",
            format!("the range starts at frame {start}, past the input's {total} frames"),
        )
        .with_details(serde_json::json!({ "field": "range", "reason": "pastEnd" })));
    }
    let end = start.saturating_add(frames).min(total);
    let bytes = (end - start) * ch * 4;
    let mut src = RangeRead {
        reader,
        at: start,
        end,
        buf: Vec::new(),
        pos: 0,
        failed: None,
    };
    if let Err(e) = fin_shm::write_input_from(in_dir, name, bytes, &mut src) {
        return Err(src.failed.take().unwrap_or(e));
    }
    Ok(CopiedPcm {
        frames: end - start,
        start_sample: start,
        bytes,
    })
}

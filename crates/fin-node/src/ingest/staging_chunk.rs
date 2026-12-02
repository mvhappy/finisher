//! The one chunk being written to a session (`staging.rs`, [`Sessions::write`]).
//!
//! Its pieces (at most [`MAX_PIECE`] bytes each) are written at their offsets as they come, so no
//! chunk is held whole in memory, and hashed by a chunk hasher and a clone of the whole file's;
//! [`Chunk::end`] needs exactly `len` bytes and the chunk hash, `fsync`s, then adopts the clone and
//! the new offset, so the whole-file hash only ever covers verified chunks (the clone costs no
//! re-read and no buffered copy). The chunk at offset 0 covers the sniff's head, which is gathered
//! before anything is written and refused when `fin_probe::place::kind_of` does not take it
//! (`ASSET_TYPE_UNSUPPORTED`). A refusal, an I/O failure, [`Chunk::abort`] or a dropped chunk cuts
//! the file back to the committed offset and nothing advances. A failed write or sync, or a cut
//! back that fails (then the call's error: `IO_ERROR {op: truncate, problem?}`), poisons the
//! session; a refusal, abort or drop whose cut back succeeds does not.
//!
//! [`Sessions::write`]: super::Sessions::write

use serde_json::json;

use super::err::{ended, invalid, io_error, truncate_error};
use super::{Error, MAX_PIECE, Map, SNIFF_HEAD, Staging, settle};
use fin_core::CoreError;

pub struct Chunk {
    home: Map,
    session: String,
    /// `None` once the chunk ended (its staging went back to the session).
    staging: Option<Box<Staging>>,
    offset: u64,
    len: u64,
    /// Bytes pushed so far (the gathered head included).
    received: u64,
    expected: blake3::Hash,
    chunk: blake3::Hasher,
    /// The whole file's hasher with this chunk's pieces, adopted when the chunk holds.
    whole: blake3::Hasher,
    /// The head of the chunk at offset 0, gathered until it is sniffed.
    head: Option<Vec<u8>>,
}

impl Chunk {
    pub(super) fn new(
        home: Map,
        session: &str,
        staging: Box<Staging>,
        offset: u64,
        len: u64,
        expected: blake3::Hash,
    ) -> Chunk {
        Chunk {
            home,
            session: session.to_string(),
            whole: staging.hasher.clone(),
            staging: Some(staging),
            offset,
            len,
            received: 0,
            expected,
            chunk: blake3::Hasher::new(),
            head: (offset == 0).then(Vec::new),
        }
    }

    /// Writes the next piece of the body at its offset. A piece over [`MAX_PIECE`] or a body
    /// longer than declared is `INVALID_REQUEST`, a head the probe does not take
    /// `ASSET_TYPE_UNSUPPORTED` (nothing written), a failed write `IO_ERROR`; each ends the chunk,
    /// cut back.
    pub fn push(&mut self, piece: &[u8]) -> Result<(), Error> {
        if self.staging.is_none() {
            return Err(ended());
        }
        if piece.len() > MAX_PIECE {
            return Err(self.refuse(piece_too_large()));
        }
        if piece.len() as u64 > self.len - self.received {
            return Err(self.fail(invalid(
                "the chunk's body is longer than its declared length",
                json!({ "offset": self.offset, "len": self.len }),
            )));
        }
        let mut rest = piece;
        if let Some(head) = self.head.as_mut() {
            // `write` made the first chunk cover the head: `len` is at least `need`.
            let need = usize::try_from(SNIFF_HEAD.min(self.len)).unwrap_or(usize::MAX);
            let take = (need - head.len()).min(rest.len());
            head.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if head.len() == need {
                let head = self.head.take().unwrap_or_default();
                self.flush_head(&head)?;
            }
        }
        if self.head.is_none() && !rest.is_empty() {
            let at = self.offset + self.received + (piece.len() - rest.len()) as u64;
            self.write(rest, at)?;
        }
        self.chunk.update(piece);
        self.whole.update(piece);
        self.received += piece.len() as u64;
        Ok(())
    }

    /// Ends the chunk: exactly `len` bytes came and they hash to the declared chunk hash
    /// (`INGEST_CHUNK_HASH {offset}`), the file is synced, and the new committed offset is
    /// returned. A refusal cuts the file back and nothing advances.
    pub fn end(mut self) -> Result<u64, Error> {
        if self.staging.is_none() {
            return Err(ended());
        }
        if self.received != self.len || self.head.is_some() {
            return Err(self.fail(invalid(
                "the chunk's body is shorter than its declared length",
                json!({ "offset": self.offset, "len": self.len, "received": self.received }),
            )));
        }
        if self.chunk.finalize() != self.expected {
            let offset = self.offset;
            return Err(self.fail(
                CoreError::new(
                    "INGEST_CHUNK_HASH",
                    "the chunk does not hash to its declared hash",
                )
                .with_details(json!({ "offset": offset }))
                .with_fix("send the chunk again"),
            ));
        }
        let Some(mut staging) = self.staging.take() else {
            return Err(ended());
        };
        if let Err(e) = fin_store::fsio::sync_file(&staging.file) {
            staging.poisoned = true;
            self.staging = Some(staging);
            return Err(self.fail(io_error("sync", &e)));
        }
        staging.committed = self.offset + self.len;
        staging.hasher = self.whole.clone();
        let committed = staging.committed;
        settle(&self.home, &self.session, Some(staging));
        Ok(committed)
    }

    /// Ends the chunk without committing it: the file is cut back to the committed offset
    /// (`IO_ERROR {op: truncate}` when that fails; the session is then poisoned).
    pub fn abort(mut self) -> Result<(), Error> {
        self.release().map_err(|e| truncate_error(&e, None))
    }

    /// Ends the chunk with `e` (the napi wrapper's refusal of a piece it did not copy).
    pub fn refuse(&mut self, e: Error) -> Error {
        self.fail(e)
    }

    /// The next cut back of this chunk's session fails.
    #[cfg(test)]
    #[allow(dead_code)]
    pub fn fail_truncate_for_test(&mut self) {
        if let Some(st) = self.staging.as_mut() {
            st.hooks.fail_truncate = true;
        }
    }

    fn flush_head(&mut self, head: &[u8]) -> Result<(), Error> {
        if let Err(detected) = fin_probe::place::kind_of(head) {
            let mut details = json!({});
            if let Some(d) = detected {
                details["detected"] = json!(d);
            }
            return Err(self.fail(
                CoreError::new(
                    "ASSET_TYPE_UNSUPPORTED",
                    "the upload is not a type Finisher adds as an asset",
                )
                .with_details(details),
            ));
        }
        self.write(head, 0)
    }

    fn write(&mut self, buf: &[u8], at: u64) -> Result<(), Error> {
        let Some(st) = self.staging.as_mut() else {
            return Err(ended());
        };
        match st.write_at(buf, at) {
            Ok(()) => Ok(()),
            Err(e) => {
                st.poisoned = true;
                Err(self.fail(io_error("write", &e)))
            }
        }
    }

    /// Ends the chunk with `e`, cut back; a failed cut back is the error instead.
    fn fail(&mut self, e: Error) -> Error {
        match self.release() {
            Ok(()) => e,
            Err(cut) => truncate_error(&cut, Some(&e)),
        }
    }

    /// Cuts the file back to the committed offset and gives the staging back to its session.
    fn release(&mut self) -> std::io::Result<()> {
        let Some(mut st) = self.staging.take() else {
            return Ok(());
        };
        let cut = st.truncate();
        settle(&self.home, &self.session, Some(st));
        cut
    }
}

/// `INVALID_REQUEST {reason: pieceTooLarge}`.
pub fn piece_too_large() -> Error {
    invalid(
        "a piece of a chunk is at most 1 MiB",
        json!({ "reason": "pieceTooLarge", "max": MAX_PIECE }),
    )
}

impl std::fmt::Debug for Chunk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Chunk({} at {} of {})",
            self.session, self.offset, self.len
        )
    }
}

impl Drop for Chunk {
    fn drop(&mut self) {
        // A failed cut back poisons the session (its next call says so).
        let _ = self.release();
    }
}

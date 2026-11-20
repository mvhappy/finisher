//! The one sampling rule in the browser (Decision 11, spec §10.2): the source frame of a layer
//! is [`fin_media::frame_at`] over the original's sample table (the proxy entry's `table.bin`),
//! the same function `fin look` and export call. The proxy's own sample table is for byte
//! offsets only; its decode index is the original's presented index (Decision 10).

use fin_core::{CoreError, Rational};
use fin_media::{FrameAt, SampleTable, frame_at, table_bin};

/// A decoded `table.bin`, kept per asset so each lookup is `O(log n)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceTable {
    table: SampleTable,
}

impl SourceTable {
    /// `MEDIA_CORRUPT` for bytes that are not a `table.bin` of this version.
    pub fn from_bin(bytes: &[u8]) -> Result<SourceTable, CoreError> {
        Ok(SourceTable {
            table: table_bin::decode(bytes)?,
        })
    }

    pub fn table(&self) -> &SampleTable {
        &self.table
    }

    /// The original frame shown at source time `t` (seconds).
    pub fn frame(&self, t: Rational) -> FrameAt {
        frame_at(&self.table, t)
    }

    /// The proxy's video sample (decode order) that holds that frame: the same index, as a
    /// proxy holds exactly one frame per original frame in order (spec §7.1).
    pub fn proxy_sample(&self, t: Rational) -> u64 {
        self.frame(t).index as u64
    }
}

/// [`frame_at`] over the `table.bin` bytes (spec §10.2).
pub fn source_frame(table_bin: &[u8], t: Rational) -> Result<FrameAt, CoreError> {
    Ok(SourceTable::from_bin(table_bin)?.frame(t))
}

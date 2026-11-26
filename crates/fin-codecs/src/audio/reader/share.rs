//! What readers of one file share (#788): an MP4's parsed audio track, its sample table among
//! it, which a second reader of the file reads through its own handle instead of parsing (and
//! holding) the table again. Each reader keeps its own read position, decoder and buffers. Other
//! containers have no table to share: a reader of one opens the file afresh.

use std::io::{Read, Seek};
use std::sync::Arc;

use fin_container::ParsedFile;
use fin_core::CoreError;

use super::super::mp4;
use super::{AudioLimits, AudioReader};

/// What [`AudioReader::share`] gives: [`AudioShare::open`] opens another reader of the file.
#[derive(Debug, Clone)]
pub struct AudioShare {
    pub(super) limits: AudioLimits,
    /// The MP4's parsed file; `None` for the containers that are reopened.
    pub(super) mp4: Option<Arc<ParsedFile>>,
}

impl AudioReader {
    /// What another reader of this file shares with this one.
    pub fn share(&self) -> AudioShare {
        self.share.clone()
    }
}

impl AudioShare {
    /// A reader of the file the share was made from, through `r` (another handle on it), at
    /// its first frame, under the first reader's limits. An MP4's tracks are the first reader's,
    /// not read again, and nothing checks that `r` still holds the file they came from
    /// ([`ParsedFile::demuxer`]: a sample past its end is `MEDIA_CORRUPT`; a rewrite of the same
    /// size is decoded through the old table). Any other container is opened as
    /// [`AudioReader::open`] opens it. The caller checks the file it opens (`fin-workers` binds
    /// its size, modification time and id).
    pub fn open<R: Read + Seek + Send + Sync + 'static>(
        &self,
        r: R,
    ) -> Result<AudioReader, CoreError> {
        match &self.mp4 {
            Some(p) => AudioReader::from_mp4(mp4::reopen(r, p)?, &self.limits)?.check(&self.limits),
            None => AudioReader::open(r, &self.limits),
        }
    }

    /// Whether the two hold one sample table between them (one allocation, not equal copies): the
    /// tests' check, in this crate's and the workers' (which build it with `testing`).
    #[cfg(any(test, feature = "testing"))]
    pub fn same_table(&self, other: &AudioShare) -> bool {
        match (&self.mp4, &other.mp4) {
            (Some(a), Some(b)) => match (a.audio_arc(), b.audio_arc()) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            },
            _ => false,
        }
    }
}

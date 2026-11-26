//! A file's codec facts from its headers alone (MEDIAIO-2 part 2): the container, the first
//! video track's codec and profile and the first audio track's codec, as [`super::Demuxer`]
//! reports them in `MediaInfo`, **without expanding a sample table**. An MP4/MOV's `moov`, its
//! tracks' boxes and their `stsd` are read; a WebM/Matroska file's EBML header and `Tracks`
//! (its cluster positions are listed under `max_boxes`, never their blocks). Render facts read
//! these, so an export's codec check costs a few boxes even for a file whose tables a probe
//! hands to a worker.

use std::io::{Read, Seek};

use fin_core::CoreError;
use fin_media::{AudioCodec, ContainerKind, VideoCodec};

use super::reader::Reader;
use super::{codec_config, movie, webm};
use crate::Limits;

/// The first video track's codec as its sample entry and record say it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeaderVideo {
    pub codec: VideoCodec,
    pub profile: Option<u8>,
}

/// What [`header_facts`] reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeaderFacts {
    pub container: ContainerKind,
    pub video: Option<HeaderVideo>,
    pub audio: Option<AudioCodec>,
}

/// The codec facts of the file `r` (module docs). A video track with no `stsd` is
/// `MEDIA_CORRUPT`, as an open says; an audio track without one is left out, as an open leaves
/// it. Every other refusal is an open's (`MEDIA_CORRUPT`, `MEDIA_LIMIT`,
/// `UNSUPPORTED_CONTAINER`), none of them a table's.
pub fn header_facts<R: Read + Seek>(mut r: R, limits: &Limits) -> Result<HeaderFacts, CoreError> {
    if webm::sniff(&mut r)? {
        return webm::header_facts(&mut r, *limits);
    }
    let mut rd = Reader::new(&mut r, *limits)?;
    let m = movie(&mut rd)?;
    let video = match m.vi.map(|i| &m.traks[i]) {
        Some(t) => {
            let stsd = t.boxes.stsd.ok_or_else(|| {
                crate::error::corrupt(
                    "the video track has no stsd",
                    t.stbl.map_or(0, |s| s.start),
                    "stbl",
                )
            })?;
            let e = codec_config::entry(&mut rd, &stsd, true, 6)?;
            Some(HeaderVideo {
                codec: VideoCodec::from_fourcc(&e.fourcc),
                profile: e.profile,
            })
        }
        None => None,
    };
    let audio = match m.ai.and_then(|i| m.traks[i].boxes.stsd) {
        Some(stsd) => {
            let e = codec_config::entry(&mut rd, &stsd, false, 6)?;
            Some(AudioCodec::from_fourcc(&e.fourcc))
        }
        None => None,
    };
    Ok(HeaderFacts {
        container: m.container,
        video,
        audio,
    })
}

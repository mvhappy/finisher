//! Every other target: **Windows, whose Media Foundation probe (`probe/mf.rs`) is owed** to a
//! Windows 11 host (plan 6B-1 Tasks 6–8). Until it lands this reports what Windows reported
//! before Task 8: 6A's software pair (dav1d, SVT-AV1), no OS codec and no Windows guidance code
//! (the table's Windows rows are text only), and AAC `laterBatch` 6C (Media Foundation's AAC
//! is 6C Task 16's). What `mf.rs` owes is listed in `TASKS.md` (6B-1 Task 8).

use fin_media::jobs::{AudioProfile, CapLevel, Profile};
use fin_media::{AudioCodec, VideoCodec};

use super::Gap;
use crate::registry::ProbeResult;

pub(super) fn backends() -> ProbeResult {
    ProbeResult::software_only()
}

pub(super) fn hw_decode(_codec: VideoCodec, _profile: Option<Profile>) -> Option<bool> {
    None
}

pub(super) fn gaps(_codec: VideoCodec, _decode: CapLevel, _encode: CapLevel) -> Vec<Gap> {
    Vec::new()
}

/// AAC (both rows) waits for Media Foundation (6C Task 16), failing closed until then.
pub(super) fn audio_gaps(
    codec: AudioCodec,
    _profile: Option<AudioProfile>,
    decode: CapLevel,
    encode: CapLevel,
) -> Vec<Gap> {
    let none = decode == CapLevel::None || encode == CapLevel::None;
    if codec == AudioCodec::Aac && none {
        vec![Gap::OsAacLater]
    } else {
        Vec::new()
    }
}

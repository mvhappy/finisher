//! `--decoders software|platform`: which decoders open the originals and the export.
//!
//! `software` (the default) is 6A's pair: dav1d reads every AV1 stream, and only an export none
//! of it decodes (an H.264 one) opens with this machine's backends; an original it does not
//! decode (an iPhone's HEVC) is skipped as `CODEC_UNAVAILABLE`. `platform` opens both with this
//! machine's backends as a media worker without an avoid set does
//! (`fin_codecs::probe::backends()`: VideoToolbox before dav1d on macOS, Media Foundation on
//! Windows), so an HEVC original is drawn and a platform AV1 decoder (VideoToolbox on an M3 or
//! later) decodes the export. Either way each stream's decoder is written to stderr when it
//! opens, and `--export` reports them (`decoders`). A frame the decoder already tone-mapped
//! (VideoToolbox's HLG and PQ, `toneMapped: os`) keeps its own BT.709 SDR tags and drops the
//! track's HDR metadata ([`colour_of`]), as the worker reads it, so the reference does not map
//! it twice.

use std::fs::File;
use std::path::Path;

use fin_codecs::{DecodedFrame, FrameReader, ProbeResult};
use fin_container::Limits;
use fin_core::CoreError;
use fin_media::{ColourTags, HdrInfo, VideoTrackInfo};

use crate::fail;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Decoders {
    #[default]
    Software,
    Platform,
}

impl Decoders {
    /// `--decoders`' value.
    pub(crate) fn parse(value: Option<String>) -> Decoders {
        match value.as_deref() {
            Some("software") => Decoders::Software,
            Some("platform") => Decoders::Platform,
            other => fail(&format!(
                "--decoders is software or platform, not {other:?}"
            )),
        }
    }

    /// The backends a stream opens with first.
    fn caps(self) -> ProbeResult {
        match self {
            Decoders::Software => ProbeResult::software_only(),
            Decoders::Platform => fin_codecs::probe::backends(),
        }
    }

    /// An original's first video track (`what` names it on stderr), opened with these decoders.
    pub(crate) fn original(self, file: File, what: &str) -> Result<FrameReader<File>, CoreError> {
        let r = FrameReader::open(file, &Limits::default(), &self.caps())?;
        announce(what, &r);
        Ok(r)
    }

    /// The export at `path`, opened with these decoders; in software mode a codec 6A's pair
    /// does not decode opens with this machine's backends.
    pub(crate) fn export(self, path: &Path) -> FrameReader<File> {
        let open = |caps: &ProbeResult| {
            let f = File::open(path).unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())));
            FrameReader::open(f, &Limits::default(), caps)
        };
        let r = match (self, open(&self.caps())) {
            (Decoders::Software, Err(e)) if e.code == "CODEC_UNAVAILABLE" => {
                open(&fin_codecs::probe::backends())
            }
            (_, other) => other,
        }
        .unwrap_or_else(|e| fail(&format!("{}: {}", path.display(), e.code)));
        announce(&format!("export {}", path.display()), &r);
        r
    }
}

/// The colour tags and HDR metadata the reference reads `f` of `video` with: the frame's own
/// once the decoder tone-mapped it (the worker's `scale::colour_of` and `hdr_of`), else the
/// container's tags (the fixtures' bitstreams agree with them) by spec §10.1's rule.
pub(crate) fn colour_of(f: &DecodedFrame, video: &VideoTrackInfo) -> (ColourTags, Option<HdrInfo>) {
    if f.tone_mapped.is_some() {
        return (f.colour, None);
    }
    (video.colour.resolve_defaults(f.size.height), video.hdr)
}

/// `reference_render: <what>: <codec> <bit depth>-bit decoded by <backend>` on stderr.
fn announce(what: &str, r: &FrameReader<File>) {
    let codec = (r.info().video.as_ref())
        .map(|v| format!("{} {}-bit", v.fourcc, v.bit_depth))
        .unwrap_or_default();
    eprintln!(
        "reference_render: {what}: {codec} decoded by {}",
        r.backend().0
    );
}

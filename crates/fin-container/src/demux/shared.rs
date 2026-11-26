//! A demuxer's parsed file, without its reader (#788): another handle on the same file reads
//! its samples with the tracks already built, shared rather than parsed (and held) again. A mix
//! decodes one original through several decoders at once (`fin-workers`' decoder pools), each
//! reading forward from its own sample; with this they hold one sample table between them.

use std::io::{Read, Seek};
use std::sync::Arc;

use fin_media::MediaInfo;

use super::{AudioTrack, Demuxer, VideoTrack};
use crate::Limits;

/// What [`Demuxer::parsed`] keeps of an open file: its limits, its `MediaInfo` and its tracks,
/// the tracks shared (an `Arc` each), not copied.
#[derive(Debug, Clone)]
pub struct ParsedFile {
    limits: Limits,
    info: MediaInfo,
    video: Option<Arc<VideoTrack>>,
    audio: Option<Arc<AudioTrack>>,
}

impl<R: Read + Seek> Demuxer<R> {
    /// This demuxer's parsed file, for [`ParsedFile::demuxer`].
    pub fn parsed(&self) -> ParsedFile {
        ParsedFile {
            limits: self.limits,
            info: self.info.clone(),
            video: self.video.clone(),
            audio: self.audio.clone(),
        }
    }

    /// The audio track as the demuxer holds it: shared with the demuxers of the same
    /// [`ParsedFile`] (#788). For tests (`testing`: other crates' checks that it is shared).
    #[cfg(any(test, feature = "testing"))]
    pub fn audio_arc(&self) -> Option<&Arc<AudioTrack>> {
        self.audio.as_ref()
    }
}

impl ParsedFile {
    /// A demuxer of the file this was parsed from, reading through `r` (another handle on it):
    /// nothing is read or parsed, the tracks are this one's. Nothing checks that `r` still holds
    /// the file they were parsed from: a sample past its end reads as `MEDIA_CORRUPT` (cut short),
    /// and any other change (a rewrite of the same size) is read through the old tables, its bytes
    /// handed to the decoder as they are.
    pub fn demuxer<R: Read + Seek>(&self, r: R) -> Demuxer<R> {
        Demuxer {
            r,
            limits: self.limits,
            info: self.info.clone(),
            video: self.video.clone(),
            audio: self.audio.clone(),
        }
    }

    /// The audio track its demuxers share. For tests (`testing`: `fin-codecs`'
    /// `AudioShare::same_table`).
    #[cfg(any(test, feature = "testing"))]
    pub fn audio_arc(&self) -> Option<&Arc<AudioTrack>> {
        self.audio.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::{AudioTrackConfig, CodecConfig, Mp4Options, Mp4Writer};

    fn file() -> Vec<u8> {
        let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Mp4Options::default()).unwrap();
        let t = w
            .add_audio(AudioTrackConfig {
                config: CodecConfig::Other { fourcc: *b"alac" },
                sample_rate: 48_000,
                channels: 2,
                priming: 0,
                presented: None,
            })
            .unwrap();
        for i in 0..10i64 {
            let data = vec![i as u8; 100 + i as usize];
            w.write(t, &data, i * 1024, i * 1024, 1024, true).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn a_reopened_demuxer_shares_the_audio_table_and_reads_the_same_samples() {
        let bytes = file();
        let first = Demuxer::open_audio(Cursor::new(bytes.clone()), &Limits::default()).unwrap();
        let parsed = first.parsed();
        let mut second = parsed.demuxer(Cursor::new(bytes.clone()));
        let mut third = parsed.demuxer(Cursor::new(bytes));
        let (a, b) = (first.audio_arc().unwrap(), second.audio_arc().unwrap());
        assert!(Arc::ptr_eq(a, b), "the table is shared, not copied");
        assert!(Arc::ptr_eq(a, third.audio_arc().unwrap()));
        assert_eq!(second.info(), first.info());
        let track = a.track;
        // Each reads on its own handle, from any sample.
        let (mut x, mut y) = (Vec::new(), Vec::new());
        for i in [3u32, 0, 9] {
            second.read_sample(track, i, &mut x).unwrap();
            third.read_sample(track, 9 - i, &mut y).unwrap();
            assert_eq!(x, vec![i as u8; 100 + i as usize]);
            assert_eq!(y, vec![(9 - i) as u8; 109 - i as usize]);
        }
        // Dropping the demuxers leaves the parsed file the only holder besides `first`.
        drop((second, third));
        assert_eq!(Arc::strong_count(first.audio_arc().unwrap()), 2);
    }
}

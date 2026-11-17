//! `AudioReader` over symphonia's format readers (WAV, AIFF, CAF, FLAC, Ogg, MP3): the track's
//! parameters, its stated length, and which decoder takes its packets.

use std::io::{Read, Seek, SeekFrom};

use fin_core::CoreError;
use fin_media::audio_layout::ChannelLayout;
use fin_media::{AudioCodec, AudioTrackInfo};
use serde_json::json;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

use super::super::ogg_opus::OpusStart;
use super::super::registry::{open_audio_decoder, symphonia_decodes};
use super::super::sniff::Kind;
use super::super::symphonia::{SymphoniaDecoder, codec_of, error, fourcc, guarded};
use super::super::traits::{AudioConfig, SymphoniaParams};
use super::super::trim::Trim;
use super::{AudioLimits, AudioReader, Packets, check_bounds};

/// A `Read + Seek` source as symphonia's `MediaSource`.
pub(super) struct Source<R> {
    pub(super) r: R,
    pub(super) len: u64,
}

impl<R: Read> Read for Source<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.r.read(buf)
    }
}

impl<R: Seek> Seek for Source<R> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.r.seek(pos)
    }
}

impl<R: Read + Seek + Send + Sync> MediaSource for Source<R> {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

impl AudioReader {
    pub(super) fn open_symphonia<R: Read + Seek + Send + Sync + 'static>(
        src: Source<R>,
        kind: Kind,
        layout: Option<ChannelLayout>,
        opus: Option<OpusStart>,
        exact: bool,
        limits: &AudioLimits,
    ) -> Result<Self, CoreError> {
        let format = guarded("reading the container", || {
            let mss = MediaSourceStream::new(Box::new(src), MediaSourceStreamOptions::default());
            symphonia::default::get_probe()
                .probe(
                    &Hint::new(),
                    mss,
                    FormatOptions::default(),
                    MetadataOptions::default(),
                )
                .map_err(|e| error(e, true))
        })?;
        let corrupt = |what: &str| {
            CoreError::new("MEDIA_CORRUPT", what.to_string())
                .with_details(json!({ "at": "header", "format": kind.name() }))
        };
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| corrupt("the file has no audio track"))?;
        let Some(CodecParameters::Audio(params)) = &track.codec_params else {
            return Err(corrupt("the audio track has no parameters"));
        };
        let codec = codec_of(params.codec);
        let info = AudioTrackInfo {
            codec,
            fourcc: fourcc(codec).to_string(),
            sample_rate: params.sample_rate.unwrap_or(0),
            channels: params.channels.as_ref().map_or(0, |c| c.count()) as u16,
            priming: track.delay.unwrap_or(0),
            padding: track.padding.unwrap_or(0),
            start: 0,
        };
        // An untagged MP3's length is guessed from its first frames' bitrate: no stated length.
        // LAME delay or padding means symphonia read a tag `mp3_exact` missed (past junk).
        let estimated =
            kind == Kind::Mp3 && !exact && track.delay.is_none() && track.padding.is_none();
        let (id, mut declared) = (track.id, track.num_frames.filter(|_| !estimated));
        let (packets, trim) = if codec == AudioCodec::Opus {
            // libopus does not trim: the reader cuts the pre-skip and the padding. The last
            // granule counts from the stream's start offset, pre-skip included (RFC 7845 §4).
            let offset = match opus {
                Some(s) if s.serial == id => s.offset,
                Some(_) => return Err(corrupt("the Ogg Opus stream is not the first audio track")),
                None => 0,
            };
            let skip = info.priming as u64;
            let first = offset.saturating_add(skip);
            // A last granule before the pre-skip ends is invalid (RFC 7845 §4.5).
            if declared.is_some_and(|n| n < first) {
                return Err(corrupt("the Ogg Opus stream ends before its pre-skip"));
            }
            declared = declared.map(|n| n - first);
            check_bounds(&info, declared, limits)?;
            let config = AudioConfig::Symphonia(SymphoniaParams(params.clone()));
            let dec = open_audio_decoder(&info, &config)?;
            let p = Packets::Trimmed {
                format,
                track: id,
                dec,
            };
            (p, Trim::span(skip, declared))
        } else {
            check_bounds(&info, declared, limits)?;
            symphonia_decodes(info.codec)?;
            let dec = SymphoniaDecoder::open(params)?;
            let p = Packets::Symphonia {
                format,
                track: id,
                dec,
                estimated,
            };
            (p, Trim::default())
        };
        Ok(AudioReader {
            layout: layout.filter(|l| l.channels() == info.channels as usize),
            info,
            kind,
            packets,
            declared,
            exact,
            decoded: 0,
            chunk_layout: ChannelLayout::default(),
            max_frames: 0,
            trim,
            out: 0,
            ended: false,
        })
    }
}

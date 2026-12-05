//! AAC through AudioToolbox (macOS; 6C plan Task 15, Decisions 3, 9, 22 and 24): decoding AAC-LC,
//! HE-AAC and HE-AAC v2 and encoding AAC-LC with the OS codec, backend `audiotoolbox`, class
//! `os`. Finisher's own AAC code is not in macOS builds (spec §16.4).
//!
//! Decoding: the track's AudioSpecificConfig (from the MP4 `esds`, or the extra data a symphonia
//! reader found) is checked (`MEDIA_CORRUPT` when it does not parse), rewritten as the MPEG-4
//! ES_Descriptor AudioToolbox takes as its magic cookie, and the format the OS plays from it
//! (the highest layer: HE-AAC v2, HE-AAC, AAC-LC) is converted packet by packet to interleaved
//! `f32` at its output rate (48 kHz for HE-AAC over a 24 kHz core), labelled by the output
//! layout the converter reports. Encoding: AAC-LC, 1 or 2 channels, a rate of the AAC table up to
//! 48 kHz, the requested bitrate exactly (one the encoder would change is refused); its
//! `kAudioConverterPrimeInfo` leading frames are the `priming`, and `finish` keeps exactly the
//! packets that hold the input past the priming, so `padding < 1024`. Errors carry the
//! `OSStatus` as a number (`details.status`), never the OS's text.

use std::collections::VecDeque;

use fin_container::CodecConfig;
use fin_core::CoreError;
use fin_media::audio_layout::{ChannelLayout, ChannelPos};
use fin_media::backend_audio::{AudioBackendEntry, audio_backend};
use fin_media::{AudioCodec, AudioTrackInfo};
use objc2_audio_toolbox::{
    kAudioConverterCompressionMagicCookie, kAudioConverterDecompressionMagicCookie,
    kAudioConverterEncodeBitRate, kAudioConverterOutputChannelLayout, kAudioConverterPrimeInfo,
    kAudioConverterPropertyMaximumOutputPacketSize,
};
use objc2_core_audio_types::{
    AudioStreamPacketDescription, kAudioChannelLayoutTag_AAC_6_0, kAudioChannelLayoutTag_AAC_6_1,
    kAudioChannelLayoutTag_AAC_7_0, kAudioChannelLayoutTag_AAC_7_1,
    kAudioChannelLayoutTag_AAC_7_1_B, kAudioChannelLayoutTag_AAC_Octagonal,
    kAudioChannelLayoutTag_AAC_Quadraphonic, kAudioChannelLayoutTag_MPEG_3_0_B,
    kAudioChannelLayoutTag_MPEG_4_0_B, kAudioChannelLayoutTag_MPEG_5_0_D,
    kAudioChannelLayoutTag_MPEG_5_1_D, kAudioChannelLayoutTag_Mono, kAudioChannelLayoutTag_Stereo,
    kAudioFormatMPEG4AAC, kAudioFormatMPEG4AAC_HE,
};
use serde_json::json;

use super::toolbox_sys::{
    Converter, Input, NO_INPUT, Status, compressed, float_pcm, playable_format,
};
use crate::audio::aac_config::{asc_of_esds, esds, lc_asc, parse_asc};
use crate::audio::registry::{AudioEncoderBackend, AudioOpenToken, needs_config};
use crate::audio::traits::{
    AudioConfig, AudioDecoder, AudioEncoder, AudioEncoderConfig, DecodedAudio, EncodedLength,
};
use crate::frame::EncodedPacket;
use crate::traits::BackendId;

/// Decision 24's name.
const BACKEND: BackendId = BackendId("audiotoolbox");
/// AAC-LC's frame: 1,024 samples a channel (HE-AAC: 2,048 at the output rate).
const FRAME: u32 = 1024;

fn status_error(code: &'static str, during: &str, direction: &str, status: Status) -> CoreError {
    CoreError::new(
        code,
        format!("AudioToolbox failed while {during} (status {status})"),
    )
    .with_details(json!({
        "backend": BACKEND.0, "codec": "aac", "direction": direction, "during": during,
        "status": status,
    }))
}

fn unavailable(direction: &str, during: &str, status: Status) -> CoreError {
    status_error("CODEC_UNAVAILABLE", during, direction, status)
        .with_fix("see `fin media caps` for what this machine decodes; the codec plugin adds more")
}

/// An MPEG-4 ES_Descriptor (the `esds` body after its version and flags) → its
/// AudioSpecificConfig; anything else is taken as the AudioSpecificConfig itself (whose first
/// byte is never the descriptor's tag 3: object type 0 is not a codec).
fn asc_of_cookie(cookie: &[u8]) -> Option<Vec<u8>> {
    if cookie.first() == Some(&0x03) {
        let mut body = vec![0, 0, 0, 0];
        body.extend_from_slice(cookie);
        asc_of_esds(&body).map(<[u8]>::to_vec)
    } else {
        Some(cookie.to_vec())
    }
}

/// The positions of an AudioToolbox channel layout tag (AAC's orders, ISO/IEC 14496-3 Table
/// 1.19); `None` for a tag without a rule here.
fn layout_of_tag(tag: u32) -> Option<ChannelLayout> {
    use ChannelPos::*;
    let p: &[ChannelPos] = match tag {
        t if t == kAudioChannelLayoutTag_Mono => &[C],
        t if t == kAudioChannelLayoutTag_Stereo => &[L, R],
        t if t == kAudioChannelLayoutTag_MPEG_3_0_B => &[C, L, R],
        t if t == kAudioChannelLayoutTag_MPEG_4_0_B => &[C, L, R, Cb],
        t if t == kAudioChannelLayoutTag_MPEG_5_0_D => &[C, L, R, Ls, Rs],
        t if t == kAudioChannelLayoutTag_MPEG_5_1_D => &[C, L, R, Ls, Rs, Lfe],
        t if t == kAudioChannelLayoutTag_AAC_Quadraphonic => &[L, R, Ls, Rs],
        t if t == kAudioChannelLayoutTag_AAC_6_0 => &[C, L, R, Ls, Rs, Cb],
        t if t == kAudioChannelLayoutTag_AAC_6_1 => &[C, L, R, Ls, Rs, Cb, Lfe],
        // Rls/Rrs (rear surround) behind the side pair: back left/right.
        t if t == kAudioChannelLayoutTag_AAC_7_0 => &[C, L, R, Ls, Rs, Lb, Rb],
        t if t == kAudioChannelLayoutTag_AAC_7_1 => &[C, Lw, Rw, L, R, Ls, Rs, Lfe],
        t if t == kAudioChannelLayoutTag_AAC_7_1_B => &[C, L, R, Ls, Rs, Lb, Rb, Lfe],
        t if t == kAudioChannelLayoutTag_AAC_Octagonal => &[C, L, R, Ls, Rs, Lb, Rb, Cb],
        // Height layouts (AAC_7_1_C's Vhl/Vhr) have no rule here: `Unknown`, refused later.
        _ => return None,
    };
    Some(ChannelLayout(p.to_vec()))
}

/// The decoder's output order, from what the converter reports as its output layout
/// (`report`, an `AudioChannelLayout`; `None` when it reports none): its tag's positions when
/// the tag has a rule here for `channels` channels, else mono/stereo by count, else `Unknown`
/// (refused downstream). Never the compressed format's tag: that names the stream's order, not
/// the PCM's, and an output layout of descriptions or a tag without a rule must not be
/// labelled by it.
fn output_layout(report: Option<&[u8]>, channels: usize) -> ChannelLayout {
    report
        .and_then(|b| b.first_chunk::<4>())
        .and_then(|t| layout_of_tag(u32::from_ne_bytes(*t)))
        .filter(|l| l.channels() == channels)
        .unwrap_or_else(|| match channels {
            1 => ChannelLayout(vec![ChannelPos::C]),
            2 => ChannelLayout(vec![ChannelPos::L, ChannelPos::R]),
            n => ChannelLayout::unknown(n),
        })
}

/// `CODEC_UNAVAILABLE {reason: channels, outputLayout}` when `output_layout` gives `channels`
/// (3 or more) no order: the converter reported none (`outputLayout: null`), or a tag without a
/// rule here for that count (the raw tag: 0 is channel descriptions, 65536 a bitmap). Multichannel AAC needs the converter's
/// report; its order is never guessed (#468: a wrong guess swaps speakers silently).
fn layout_refusal(report: Option<&[u8]>, layout: &ChannelLayout) -> Option<CoreError> {
    if !layout.0.contains(&ChannelPos::Unknown) {
        return None;
    }
    let channels = layout.channels();
    let tag = report
        .and_then(|b| b.first_chunk::<4>())
        .map(|t| u32::from_ne_bytes(*t));
    Some(
        CoreError::new(
            "CODEC_UNAVAILABLE",
            format!(
                "AudioToolbox did not report the order of this AAC track's {channels} channels"
            ),
        )
        .with_details(json!({
            "reason": "channels", "backend": BACKEND.0, "codec": "aac", "direction": "decode",
            "channels": channels, "outputLayout": tag,
        }))
        .with_fix(
            "convert the audio to stereo, or to a multichannel codec other than AAC (FLAC or PCM)",
        ),
    )
}

/// A decoder for an AAC track (LC, HE-AAC, HE-AAC v2): `MEDIA_CORRUPT` for a configuration
/// that does not parse, `CODEC_UNAVAILABLE {status}` for one AudioToolbox does not decode.
pub(crate) fn open_decoder(
    info: &AudioTrackInfo,
    config: &AudioConfig,
) -> Result<Box<dyn AudioDecoder>, CoreError> {
    let corrupt = || {
        CoreError::new(
            "MEDIA_CORRUPT",
            "the AAC configuration record (AudioSpecificConfig) is malformed",
        )
        .with_details(json!({ "at": "esds", "codec": "aac" }))
    };
    let asc: Vec<u8> = match config {
        AudioConfig::Record(CodecConfig::Aac { esds }) => {
            asc_of_esds(esds).ok_or_else(corrupt)?.to_vec()
        }
        AudioConfig::Symphonia(p) => match p.0.extra_data.as_deref() {
            Some(extra) => asc_of_cookie(extra).ok_or_else(corrupt)?,
            None => return Err(needs_config(info.codec)),
        },
        AudioConfig::Record(_) => return Err(needs_config(info.codec)),
    };
    parse_asc(&asc).ok_or_else(corrupt)?;
    // On a thread of its own, so the decode is the same from every caller (#1114).
    let decoder =
        super::toolbox_thread::OnThread::open(BACKEND, move || ToolboxDecoder::open(&asc))?;
    Ok(Box::new(decoder))
}

struct ToolboxDecoder {
    /// Declared before `input`, so it is disposed of first: the converter may hold a pointer
    /// into `input` until then.
    conv: Converter,
    input: Box<Input>,
    rate: u32,
    channels: u32,
    /// Output frames a packet decodes to (1,024; 2,048 for HE-AAC).
    frames: u32,
    layout: ChannelLayout,
    /// Set when `layout` has no order (`layout_refusal`): every decode fails with it, so the
    /// track opens (and probes) but never yields unplaced channels.
    refusal: Option<CoreError>,
    buf: Vec<u8>,
    out: VecDeque<DecodedAudio>,
    next_pts: Option<i64>,
}

impl ToolboxDecoder {
    fn open(asc: &[u8]) -> Result<Self, CoreError> {
        // The ES_Descriptor around the configuration: what AudioToolbox reads as the cookie.
        let cookie = esds(asc, 0, 0).split_off(4);
        let item = playable_format(&cookie)
            .map_err(|s| unavailable("decode", "reading the AAC configuration", s))?;
        let src = item.mASBD;
        let (rate, channels) = (src.mSampleRate, src.mChannelsPerFrame);
        if !(rate >= 1.0 && rate <= u32::MAX as f64) || !(1..=64).contains(&channels) {
            return Err(unavailable("decode", "reading the AAC configuration", -50));
        }
        let conv = Converter::new(&src, &float_pcm(rate, channels))
            .map_err(|s| unavailable("decode", "opening the decoder", s))?;
        conv.set(kAudioConverterDecompressionMagicCookie, &cookie)
            .map_err(|s| unavailable("decode", "configuring the decoder", s))?;
        let frames = if src.mFramesPerPacket > 0 {
            src.mFramesPerPacket
        } else {
            FRAME
        };
        // The whole property: a layout of channel descriptions is longer than its header.
        let report = conv.get_bytes(kAudioConverterOutputChannelLayout).ok();
        let layout = output_layout(report.as_deref(), channels as usize);
        let refusal = layout_refusal(report.as_deref(), &layout);
        Ok(ToolboxDecoder {
            conv,
            input: Input::new(0, channels),
            rate: rate as u32,
            channels,
            frames,
            layout,
            refusal,
            buf: vec![0; (frames * 2 * channels * 4) as usize],
            out: VecDeque::new(),
            next_pts: None,
        })
    }

    /// Converts until the input runs dry (or, at the end, until nothing is left).
    fn drain(&mut self) -> Result<(), CoreError> {
        if let Some(e) = &self.refusal {
            return Err(e.clone());
        }
        let cap = self.frames * 2;
        loop {
            let (n, bytes, status) =
                self.conv
                    .fill(&mut self.input, &mut self.buf, self.channels, cap, None);
            let samples = (bytes as usize / 4).min((n * self.channels) as usize);
            if samples > 0 {
                let interleaved: Vec<f32> = self.buf[..samples * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| f32::from_ne_bytes(*b))
                    .collect();
                let pts = self.next_pts.unwrap_or(0);
                let frames = (samples / self.channels as usize) as i64;
                self.next_pts = Some(pts + frames);
                self.out.push_back(DecodedAudio {
                    interleaved,
                    layout: self.layout.clone(),
                    rate: self.rate,
                    pts,
                });
            }
            match status {
                0 if n > 0 => continue,
                0 | NO_INPUT => return Ok(()),
                s => {
                    return Err(status_error(
                        "DECODE_FAILED",
                        "decoding a packet",
                        "decode",
                        s,
                    ));
                }
            }
        }
    }
}

impl AudioDecoder for ToolboxDecoder {
    fn send(&mut self, packet: &[u8], pts: i64) -> Result<(), CoreError> {
        if packet.is_empty() {
            return Err(status_error(
                "DECODE_FAILED",
                "decoding a packet",
                "decode",
                -50,
            ));
        }
        self.next_pts.get_or_insert(pts);
        self.input.pending = packet.to_vec();
        self.drain()
    }

    fn receive(&mut self) -> Result<Option<DecodedAudio>, CoreError> {
        Ok(self.out.pop_front())
    }

    fn finish(&mut self) -> Result<(), CoreError> {
        self.input.end = true;
        self.drain()
    }

    fn flush(&mut self) -> Result<(), CoreError> {
        self.input.clear();
        self.out.clear();
        self.next_pts = None;
        self.conv
            .reset()
            .map_err(|s| status_error("DECODE_FAILED", "resetting the decoder", "decode", s))
    }

    fn backend(&self) -> BackendId {
        BACKEND
    }
}

/// The AAC object an encoder makes: AAC-LC for the registry; HE-AAC for test fixtures only
/// (`audio::testing`), never through `open_audio_encoder`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Object {
    Lc,
    #[cfg_attr(not(feature = "testing"), allow(dead_code))]
    He,
}

pub(crate) struct ToolboxAacEncoder {
    /// Declared before `input` (dropped first), as in the decoder.
    conv: Converter,
    input: Box<Input>,
    channels: u32,
    /// Input frames a packet holds.
    frame: u32,
    priming: u32,
    config: CodecConfig,
    buf: Vec<u8>,
    descs: Vec<AudioStreamPacketDescription>,
    out: VecDeque<EncodedPacket>,
    sent: u64,
    packets: u64,
    pts0: Option<i64>,
    finished: Option<EncodedLength>,
}

fn encode_failed(why: &str, details: serde_json::Value) -> CoreError {
    CoreError::new("ENCODE_FAILED", format!("AAC encode failed: {why}")).with_details(details)
}

impl ToolboxAacEncoder {
    pub(crate) fn open(cfg: &AudioEncoderConfig, object: Object) -> Result<Self, CoreError> {
        let refuse = |reason: &str, extra: serde_json::Value| {
            let mut d = json!({
                "codec": "aac", "direction": "encode", "backend": BACKEND.0, "reason": reason,
                "rate": cfg.rate, "channels": cfg.channels, "bitrate": cfg.bitrate,
            });
            if let (Some(d), Some(x)) = (d.as_object_mut(), extra.as_object()) {
                d.extend(x.clone());
            }
            CoreError::new(
                "CODEC_UNAVAILABLE",
                format!(
                    "AudioToolbox does not encode AAC with {} channels at {} Hz and {} b/s",
                    cfg.channels, cfg.rate, cfg.bitrate
                ),
            )
            .with_details(d)
        };
        if !(1..=2).contains(&cfg.channels) {
            return Err(refuse("channels", json!({})));
        }
        if cfg.rate > 48_000 || lc_asc(cfg.rate, cfg.channels).is_none() {
            return Err(refuse("rate", json!({})));
        }
        let (format, frame) = match object {
            Object::Lc => (kAudioFormatMPEG4AAC, FRAME),
            Object::He => (kAudioFormatMPEG4AAC_HE, 2 * FRAME),
        };
        let channels = u32::from(cfg.channels);
        let (rate, src) = (
            f64::from(cfg.rate),
            float_pcm(f64::from(cfg.rate), channels),
        );
        let conv = Converter::new(&src, &compressed(format, rate, channels, frame))
            .map_err(|s| unavailable("encode", "opening the encoder", s))?;
        // The requested bitrate exactly: one the encoder would round is refused.
        let applied = conv
            .set_u32(kAudioConverterEncodeBitRate, cfg.bitrate)
            .and_then(|_| conv.get_u32(kAudioConverterEncodeBitRate));
        match applied {
            Ok(b) if b == cfg.bitrate => {}
            Ok(b) => return Err(refuse("bitrate", json!({ "applied": b }))),
            Err(s) => return Err(refuse("bitrate", json!({ "status": s }))),
        }
        let prime = conv
            .get::<8>(kAudioConverterPrimeInfo)
            .map_err(|s| unavailable("encode", "reading the encoder's priming", s))?;
        let priming = u32::from_ne_bytes([prime[0], prime[1], prime[2], prime[3]]);
        let max = conv
            .get_u32(kAudioConverterPropertyMaximumOutputPacketSize)
            .map_err(|s| unavailable("encode", "reading the packet size", s))?
            .max(1);
        let cookie = conv
            .get_bytes(kAudioConverterCompressionMagicCookie)
            .map_err(|s| unavailable("encode", "reading the encoder's configuration", s))?;
        let asc = asc_of_cookie(&cookie)
            .filter(|a| parse_asc(a).is_some())
            .ok_or_else(|| unavailable("encode", "reading the encoder's configuration", -50))?;
        const BATCH: usize = 8;
        Ok(ToolboxAacEncoder {
            conv,
            input: Input::new(4 * channels, channels),
            channels,
            frame,
            priming,
            config: CodecConfig::Aac {
                esds: esds(&asc, cfg.bitrate, max),
            },
            buf: vec![0; max as usize * BATCH],
            descs: vec![
                AudioStreamPacketDescription {
                    mStartOffset: 0,
                    mVariableFramesInPacket: 0,
                    mDataByteSize: 0,
                };
                BATCH
            ],
            out: VecDeque::new(),
            sent: 0,
            packets: 0,
            pts0: None,
            finished: None,
        })
    }

    /// Encodes until the input runs dry (or, at the end, until the encoder is empty).
    fn drain(&mut self) -> Result<(), CoreError> {
        loop {
            let (n, bytes, status) = self.conv.fill(
                &mut self.input,
                &mut self.buf,
                self.channels,
                self.descs.len() as u32,
                Some(&mut self.descs),
            );
            for d in &self.descs[..n as usize] {
                let from = usize::try_from(d.mStartOffset).ok();
                let range = from.and_then(|f| Some(f..f.checked_add(d.mDataByteSize as usize)?));
                let Some(data) = range
                    .filter(|r| r.end <= bytes as usize)
                    .and_then(|r| self.buf.get(r))
                else {
                    return Err(status_error(
                        "ENCODE_FAILED",
                        "encoding a frame",
                        "encode",
                        -50,
                    ));
                };
                let pts = self.pts0.unwrap_or(0) + (self.packets * u64::from(self.frame)) as i64;
                self.packets += 1;
                self.out.push_back(EncodedPacket {
                    data: data.to_vec(),
                    pts,
                    dts: pts,
                    keyframe: true,
                });
            }
            match status {
                0 if n > 0 => continue,
                0 | NO_INPUT => return Ok(()),
                s => {
                    return Err(status_error(
                        "ENCODE_FAILED",
                        "encoding a frame",
                        "encode",
                        s,
                    ));
                }
            }
        }
    }
}

impl AudioEncoder for ToolboxAacEncoder {
    fn send(&mut self, pcm: &[f32], pts: i64) -> Result<(), CoreError> {
        let details =
            json!({ "backend": BACKEND.0, "samples": pcm.len(), "channels": self.channels });
        if self.finished.is_some() {
            return Err(encode_failed("samples after the end", details));
        }
        if !pcm.len().is_multiple_of(self.channels as usize) {
            return Err(encode_failed("a partial frame", details));
        }
        if pcm.iter().any(|x| !x.is_finite()) {
            return Err(encode_failed(
                "a sample that is not a finite number",
                json!({ "backend": BACKEND.0, "reason": "nonFinite" }),
            ));
        }
        self.pts0.get_or_insert(pts);
        self.sent += (pcm.len() / self.channels as usize) as u64;
        self.input
            .pending
            .extend(pcm.iter().flat_map(|x| x.to_ne_bytes()));
        self.drain()
    }

    fn receive(&mut self) -> Result<Option<EncodedPacket>, CoreError> {
        Ok(self.out.pop_front())
    }

    /// Flushes the encoder, then keeps exactly the packets that hold `priming + valid` samples
    /// (a later packet holds only padding: AAC decodes packet `k` to samples `[k·1024,
    /// (k+1)·1024)`, so dropping it changes no earlier sample). With nothing sent, one frame of
    /// silence (not counted) gives the encoder something to flush.
    fn finish(&mut self) -> Result<EncodedLength, CoreError> {
        if let Some(len) = self.finished {
            return Ok(len);
        }
        if self.sent == 0 {
            let zeros = (self.frame * self.channels * 4) as usize;
            self.input.pending.extend(std::iter::repeat_n(0, zeros));
        }
        self.input.end = true;
        self.drain()?;
        let frame = u64::from(self.frame);
        let keep = (u64::from(self.priming) + self.sent).div_ceil(frame).max(1);
        let made = self.packets;
        if made < keep {
            return Err(encode_failed(
                "the encoder ended before the last sample",
                json!({ "backend": BACKEND.0, "packets": made, "needed": keep }),
            ));
        }
        let surplus = (made - keep) as usize;
        self.out.truncate(self.out.len().saturating_sub(surplus));
        self.packets = keep;
        let len = EncodedLength {
            priming: self.priming,
            valid: self.sent,
            padding: (keep * frame - u64::from(self.priming) - self.sent) as u32,
        };
        self.finished = Some(len);
        Ok(len)
    }

    fn config(&self) -> CodecConfig {
        self.config.clone()
    }

    fn priming(&self) -> u32 {
        self.priming
    }

    fn frame_size(&self) -> u32 {
        self.frame
    }

    fn backend(&self) -> BackendId {
        BACKEND
    }
}

/// AudioToolbox in the audio encoder registry (macOS only): AAC-LC.
pub(crate) struct AudioToolbox;

impl AudioEncoderBackend for AudioToolbox {
    fn entry(&self) -> &'static AudioBackendEntry {
        audio_backend(BACKEND.0).expect("AUDIO_BACKENDS lists audiotoolbox on macOS")
    }

    fn encodes(&self, cfg: &AudioEncoderConfig) -> bool {
        cfg.codec == AudioCodec::Aac
    }

    fn open(
        &self,
        cfg: &AudioEncoderConfig,
        _: AudioOpenToken,
    ) -> Result<Box<dyn AudioEncoder>, CoreError> {
        Ok(Box::new(ToolboxAacEncoder::open(cfg, Object::Lc)?))
    }
}

#[cfg(test)]
#[path = "toolbox_tests.rs"]
mod tests;

//! AAC through Media Foundation (Windows 11; 6C plan Task 16, Decisions 9 and 22): Microsoft's
//! AAC decoder MFT (`CLSID_MSAACDecMFT`: AAC-LC and HE-AAC, the AudioSpecificConfig in
//! `MF_MT_USER_DATA` behind its `HEAACWAVEINFO` head, float PCM out) and Microsoft's AAC encoder
//! MFT (AAC-LC from 16-bit PCM, 44.1 or 48 kHz; mono 48–192 kb/s, stereo 96–320 kb/s, 5.1
//! 128–1,152 kb/s at the steps it takes; raw access units of 1,024 samples).
//! Backend `mediafoundation`, class `os`. Both are Microsoft's own, created by CLSID (nothing
//! else is used); no Media Foundation (an N edition) is `CODEC_UNAVAILABLE` with the
//! `mediaFeaturePack` fix. The MF calls go through `crate::mf::sys`, the one `unsafe` module.
//!
//! The encoder's delay (`PRIMING`) is measured, not reported by the MFT: none (an impulse
//! train decodes in place, `tests/audio_mf.rs`). `finish` drains the MFT, which gives
//! ⌈valid / 1024⌉ packets, so the decoded total is `priming + valid + padding`, `padding < 1024`.

use std::collections::VecDeque;

use fin_container::CodecConfig;
use fin_core::CoreError;
use fin_media::audio_layout::ChannelLayout;
use fin_media::backend_audio::{AudioBackendEntry, audio_backend};
use fin_media::{AudioCodec, AudioTrackInfo};
use serde_json::json;
use windows::Win32::Media::MediaFoundation::{
    CLSID_MSAACDecMFT, MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, MF_MT_AAC_PAYLOAD_TYPE,
    MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
    MF_MT_AUDIO_CHANNEL_MASK, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
    MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_MT_USER_DATA, MFAudioFormat_AAC, MFAudioFormat_Float,
    MFAudioFormat_PCM, MFMediaType_Audio, MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_COMMAND_FLUSH,
    MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_END_OF_STREAM,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM,
};
use windows::core::GUID;

use super::super::aac_config::{asc_of_esds, esds, parse_asc};
use super::super::registry::{AudioEncoderBackend, AudioOpenToken, needs_config};
use super::super::traits::{
    AudioConfig, AudioDecoder, AudioEncoder, AudioEncoderConfig, DecodedAudio, EncodedLength,
};
use crate::frame::EncodedPacket;
use crate::mf::sys::{self, Hr, MediaType, Mfplat, Mft, Output};
use crate::probe::guidance::{Gap, row};
use crate::traits::BackendId;

/// The backend's name (Decision 24).
const NAME: &str = "mediafoundation";

/// Microsoft's AAC encoder MFT (`CLSID_AACMFTEncoder`, `mfaacenc.dll`; not in the SDK's
/// generated bindings).
const AAC_ENCODER: GUID = GUID::from_u128(0x93af0c51_2275_45d2_a35b_f2ba21caed00);

/// AAC's frame: 1,024 samples a channel.
const FRAME: u32 = 1024;

/// The encoder's delay in samples: none. Measured on Windows 11 build 26300 with two decoders
/// (Media Foundation's, and ffmpeg's reading the MP4 with no edit): an impulse at input sample
/// 2,000 decodes at 2,000, so the MFT's first packet already holds the first input samples
/// (`aac_priming_is_the_whole_delay_for_impulses`).
const PRIMING: u32 = 0;

/// The profile level Microsoft's encoder needs for `channels` and the bitrates it then takes
/// (`MF_MT_AUDIO_AVG_BYTES_PER_SECOND` × 8), at 44.1 and 48 kHz alike. Measured on Windows 11
/// build 26300 (every multiple of 8 kb/s to 1,536 tried): AAC Profile level 2 (0x29) for mono
/// and stereo, level 4 (0x2A) for 5.1, which level 2 refuses at every bitrate.
fn accepted(channels: u16) -> (u32, &'static [u32]) {
    match channels {
        1 => (0x29, &[48_000, 64_000, 96_000, 128_000, 160_000, 192_000]),
        // The set the export choice checks templates against (one list).
        2 => (
            0x29,
            fin_media::backend_audio::MEDIAFOUNDATION_AAC_STEREO_BITRATES,
        ),
        _ => (
            0x2a,
            &[
                128_000, 192_000, 256_000, 320_000, 480_000, 512_000, 576_000, 640_000, 720_000,
                768_000, 960_000, 1_152_000,
            ],
        ),
    }
}

/// A profile level the encoder writes instead of [`accepted`]'s (0: none). Tests set 0x2C
/// (HE-AAC) to make HE-AAC for the decoder (`aac_encoder_profile`).
static PROFILE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[cfg(feature = "testing")]
pub(crate) fn encoder_profile(indication: u32) {
    PROFILE.store(indication, std::sync::atomic::Ordering::SeqCst);
}

/// The decoder's next output acts as `MF_E_TRANSFORM_STREAM_CHANGE` (the test hook).
static STREAM_CHANGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(feature = "testing")]
pub(crate) fn force_stream_change() {
    STREAM_CHANGE.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// `HEAACWAVEINFO`'s fields after `WAVEFORMATEX`: payload type 0 (raw), profile level 0xFE
/// (unspecified), struct type 0, reserved: what `MF_MT_USER_DATA` holds before the ASC.
const WAVE_INFO: [u8; 12] = [0, 0, 0xfe, 0, 0, 0, 0, 0, 0, 0, 0, 0];

fn missing(direction: &str, hr: Hr) -> CoreError {
    let r = row(Gap::MediaFeaturePack);
    crate::registry::unavailable("aac", direction)
        .with_details(json!({
            "codec": "aac", "direction": direction, "os": "windows", "backend": NAME,
            "hresult": hr, "guidance": r.code,
        }))
        .with_fix(r.fix)
}

fn failed(code: &'static str, during: &str, hr: Option<Hr>) -> CoreError {
    let mut d = json!({ "backend": NAME, "codec": "aac", "during": during });
    if let Some(h) = hr {
        d["hresult"] = json!(h);
    }
    CoreError::new(
        code,
        format!("Media Foundation's AAC codec failed ({during})"),
    )
    .with_details(d)
}

/// Media Foundation, or why there is none, on this thread.
fn mf(direction: &str) -> Result<&'static Mfplat, CoreError> {
    sys::startup().map_err(|m| missing(direction, m.0))
}

/// Media Foundation's AAC MFT of `clsid`, or `CODEC_UNAVAILABLE` (an N edition has none).
fn create(clsid: &GUID, direction: &str) -> Result<(&'static Mfplat, Mft), CoreError> {
    let mf = mf(direction)?;
    let mft = Mft::create(clsid).map_err(|hr| missing(direction, hr))?;
    Ok((mf, mft))
}

/// Interleaved `f32` from a sample of 32-bit float PCM.
fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect()
}

/// A decoder for an AAC track (LC or HE-AAC) from its AudioSpecificConfig.
pub(crate) fn open_decoder(
    info: &AudioTrackInfo,
    config: &AudioConfig,
) -> Result<Box<dyn AudioDecoder>, CoreError> {
    let corrupt = || {
        CoreError::new(
            "MEDIA_CORRUPT",
            "the AAC configuration record (AudioSpecificConfig) is malformed",
        )
        .with_details(json!({ "at": "esds", "codec": "aac", "backend": NAME }))
    };
    let asc: Vec<u8> = match config {
        AudioConfig::Record(CodecConfig::Aac { esds }) => {
            asc_of_esds(esds).ok_or_else(corrupt)?.to_vec()
        }
        AudioConfig::Symphonia(p) => match p.0.extra_data.as_deref() {
            Some(asc) => asc.to_vec(),
            None => return Err(needs_config(info.codec)),
        },
        AudioConfig::Record(_) => return Err(needs_config(info.codec)),
    };
    let a = parse_asc(&asc).ok_or_else(corrupt)?;
    if !(1..=8).contains(&a.channels) {
        return Err(corrupt());
    }
    Ok(Box::new(MfAacDecoder::open(&asc, a.rate, a.channels)?))
}

pub(crate) struct MfAacDecoder {
    mf: &'static Mfplat,
    mft: Mft,
    layout: ChannelLayout,
    rate: u32,
    out: VecDeque<DecodedAudio>,
    /// The pts of a packet the MFT gave no time back for (the last sent).
    last_pts: i64,
    packets: u64,
}

/// Sets the decoder's float PCM output (at open, and again after a stream change): its rate
/// and layout as the MFT gives them (`rate`, `channels` where it does not say).
fn float_output(
    mft: &mut Mft,
    rate: u32,
    channels: u32,
) -> Result<(u32, ChannelLayout), Option<Hr>> {
    let float = (0..32)
        .map_while(|i| mft.output_type(i))
        .find(|t| t.guid(&MF_MT_SUBTYPE) == Some(MFAudioFormat_Float))
        .ok_or(None)?;
    mft.set_output(&float).map_err(Some)?;
    let cur = mft.current_output().unwrap_or(float);
    let rate = cur.u32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(rate);
    let n = cur.u32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(channels) as usize;
    let layout = match cur.u32(&MF_MT_AUDIO_CHANNEL_MASK) {
        Some(mask) if n > 2 => ChannelLayout::wave_mask(mask, n),
        _ if n <= 2 => ChannelLayout::aac_config(n),
        _ => ChannelLayout::wave_default(n),
    };
    Ok((rate, layout))
}

/// Stream changes one drain follows before it gives up (a decoder that keeps changing).
const MAX_CHANGES: u32 = 8;

impl MfAacDecoder {
    fn open(asc: &[u8], rate: u32, channels: u32) -> Result<Self, CoreError> {
        let (mf, mut mft) = create(&CLSID_MSAACDecMFT, "decode")?;
        let corrupt = |hr| failed("MEDIA_CORRUPT", "type", Some(hr));
        let input = MediaType::new(mf).map_err(|hr| failed("DECODE_FAILED", "type", Some(hr)))?;
        let user: Vec<u8> = WAVE_INFO.iter().chain(asc).copied().collect();
        (|| {
            input.set_guid(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            input.set_guid(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
            input.set_u32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
            input.set_u32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
            input.set_u32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
            input.set_blob(&MF_MT_USER_DATA, &user)
        })()
        .map_err(corrupt)?;
        mft.set_input(&input).map_err(corrupt)?;
        let (rate_out, layout) = float_output(&mut mft, rate, channels)
            .map_err(|hr| failed("DECODE_FAILED", "outputType", hr))?;
        for m in [
            MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
            MFT_MESSAGE_NOTIFY_START_OF_STREAM,
        ] {
            mft.message(m)
                .map_err(|hr| failed("DECODE_FAILED", "start", Some(hr)))?;
        }
        Ok(MfAacDecoder {
            mf,
            mft,
            layout,
            rate: rate_out,
            out: VecDeque::new(),
            last_pts: 0,
            packets: 0,
        })
    }

    fn drain(&mut self) -> Result<(), Hr> {
        let mut changes = 0;
        loop {
            let forced = STREAM_CHANGE.swap(false, std::sync::atomic::Ordering::SeqCst);
            let out = if forced {
                Output::StreamChange
            } else {
                self.mft.output(self.mf)?
            };
            match out {
                Output::Sample(s) => {
                    let bytes = sys::bytes(&s)?;
                    let pts = sys::time(&s).unwrap_or(self.last_pts);
                    self.out.push_back(DecodedAudio {
                        interleaved: floats(&bytes),
                        layout: self.layout.clone(),
                        rate: self.rate,
                        pts,
                    });
                }
                Output::NeedMore => return Ok(()),
                // The output format changed (HE-AAC's SBR or PS found late): float again, with
                // the new rate and layout for the samples that follow.
                Output::StreamChange => {
                    changes += 1;
                    let unexpected = windows::Win32::Foundation::E_UNEXPECTED.0;
                    if changes > MAX_CHANGES {
                        return Err(unexpected);
                    }
                    let channels = self.layout.0.len() as u32;
                    let (rate, layout) = float_output(&mut self.mft, self.rate, channels)
                        .map_err(|hr| hr.unwrap_or(unexpected))?;
                    (self.rate, self.layout) = (rate, layout);
                }
            }
        }
    }
}

impl AudioDecoder for MfAacDecoder {
    fn send(&mut self, packet: &[u8], pts: i64) -> Result<(), CoreError> {
        mf("decode")?;
        let frame = self.packets;
        let bad = |hr| {
            failed("DECODE_FAILED", "packet", Some(hr)).with_details(json!({
                "backend": NAME, "codec": "aac", "packet": frame, "hresult": hr,
            }))
        };
        self.packets += 1;
        self.last_pts = pts;
        if packet.is_empty() {
            return Ok(());
        }
        let s = sys::input(self.mf, packet, pts, 0, true).map_err(bad)?;
        let mut tries = 0;
        while !self.mft.input(&s).map_err(bad)? {
            tries += 1;
            if tries > 64 {
                return Err(bad(
                    windows::Win32::Media::MediaFoundation::MF_E_NOTACCEPTING.0,
                ));
            }
            self.drain().map_err(bad)?;
        }
        self.drain().map_err(bad)
    }

    fn receive(&mut self) -> Result<Option<DecodedAudio>, CoreError> {
        Ok(self.out.pop_front())
    }

    fn finish(&mut self) -> Result<(), CoreError> {
        mf("decode")?;
        let end = |d: &mut Self| -> Result<(), Hr> {
            d.mft.message(MFT_MESSAGE_NOTIFY_END_OF_STREAM)?;
            d.mft.message(MFT_MESSAGE_COMMAND_DRAIN)?;
            d.drain()
        };
        end(self).map_err(|hr| failed("DECODE_FAILED", "finish", Some(hr)))
    }

    fn flush(&mut self) -> Result<(), CoreError> {
        mf("decode")?;
        self.mft
            .message(MFT_MESSAGE_COMMAND_FLUSH)
            .map_err(|hr| failed("DECODE_FAILED", "flush", Some(hr)))?;
        self.out.clear();
        Ok(())
    }

    fn backend(&self) -> BackendId {
        BackendId(NAME)
    }
}

pub(crate) struct MfAacEncoder {
    mf: &'static Mfplat,
    mft: Mft,
    channels: usize,
    rate: u32,
    config: CodecConfig,
    out: VecDeque<EncodedPacket>,
    /// Frames sent (`valid`).
    sent: u64,
    packets: u64,
    pts0: Option<i64>,
    finished: Option<EncodedLength>,
}

impl MfAacEncoder {
    fn open(cfg: &AudioEncoderConfig) -> Result<Self, CoreError> {
        let refuse = |reason: &str| {
            CoreError::new(
                "CODEC_UNAVAILABLE",
                format!(
                    "Media Foundation's AAC encoder does not encode {} channels at {} Hz and {} b/s",
                    cfg.channels, cfg.rate, cfg.bitrate
                ),
            )
            .with_details(json!({
                "codec": "aac", "direction": "encode", "backend": NAME, "reason": reason,
                "rate": cfg.rate, "channels": cfg.channels, "bitrate": cfg.bitrate,
            }))
        };
        if !matches!(cfg.channels, 1 | 2 | 6) {
            return Err(refuse("channels"));
        }
        if !matches!(cfg.rate, 44_100 | 48_000) {
            return Err(refuse("rate"));
        }
        let (level, bitrates) = accepted(cfg.channels);
        if !bitrates.contains(&cfg.bitrate) {
            return Err(refuse("bitrate"));
        }
        let (mf, mut mft) = create(&AAC_ENCODER, "encode")?;
        let ty = |during| move |hr| failed("ENCODE_FAILED", during, Some(hr));
        let channels = u32::from(cfg.channels);
        let out = MediaType::new(mf).map_err(ty("type"))?;
        (|| {
            out.set_guid(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            out.set_guid(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
            out.set_u32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            out.set_u32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, cfg.rate)?;
            out.set_u32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
            out.set_u32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, cfg.bitrate / 8)?;
            out.set_u32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
            out.set_u32(
                &MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION,
                match PROFILE.load(std::sync::atomic::Ordering::SeqCst) {
                    0 => level,
                    hook => hook,
                },
            )
        })()
        .map_err(ty("type"))?;
        let input = MediaType::new(mf).map_err(ty("type"))?;
        (|| {
            input.set_guid(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            input.set_guid(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            input.set_u32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            input.set_u32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, cfg.rate)?;
            input.set_u32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
            input.set_u32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 2 * channels)?;
            input.set_u32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 2 * channels * cfg.rate)
        })()
        .map_err(ty("type"))?;
        mft.set_output(&out).map_err(ty("outputType"))?;
        mft.set_input(&input).map_err(ty("inputType"))?;
        mft.refresh_output_info().map_err(ty("outputType"))?;
        for m in [
            MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
            MFT_MESSAGE_NOTIFY_START_OF_STREAM,
        ] {
            mft.message(m).map_err(ty("start"))?;
        }
        // The AudioSpecificConfig: `MF_MT_USER_DATA` after its `HEAACWAVEINFO` head.
        let user = (mft.current_output())
            .and_then(|t| t.blob(&MF_MT_USER_DATA))
            .filter(|u| u.len() > WAVE_INFO.len())
            .ok_or_else(|| failed("ENCODE_FAILED", "noConfig", None))?;
        let asc = user[WAVE_INFO.len()..].to_vec();
        let max = 6144 / 8 * channels;
        Ok(MfAacEncoder {
            mf,
            mft,
            channels: cfg.channels as usize,
            rate: cfg.rate,
            config: CodecConfig::Aac {
                esds: esds(&asc, cfg.bitrate, max),
            },
            out: VecDeque::new(),
            sent: 0,
            packets: 0,
            pts0: None,
            finished: None,
        })
    }

    fn drain(&mut self) -> Result<(), Hr> {
        loop {
            match self.mft.output(self.mf)? {
                Output::Sample(s) => {
                    let data = sys::bytes(&s)?;
                    let pts = self.pts0.unwrap_or(0) + (self.packets * u64::from(FRAME)) as i64;
                    self.packets += 1;
                    self.out.push_back(EncodedPacket {
                        data,
                        pts,
                        dts: pts,
                        keyframe: true,
                    });
                }
                Output::NeedMore => return Ok(()),
                Output::StreamChange => return Err(windows::Win32::Foundation::E_UNEXPECTED.0),
            }
        }
    }
}

/// `x` as 16-bit PCM, little-endian: `round(x × 32767)`, clamped.
fn pcm16(pcm: &[f32]) -> Vec<u8> {
    pcm.iter()
        .flat_map(|&x| ((x as f64 * 32767.0).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes())
        .collect()
}

impl AudioEncoder for MfAacEncoder {
    fn send(&mut self, pcm: &[f32], pts: i64) -> Result<(), CoreError> {
        let bad = |why: &str| {
            CoreError::new(
                "ENCODE_FAILED",
                format!("Media Foundation's AAC encoder: {why}"),
            )
            .with_details(json!({ "backend": NAME }))
        };
        if self.finished.is_some() {
            return Err(bad("samples after the end"));
        }
        if !pcm.len().is_multiple_of(self.channels) {
            return Err(bad("a partial frame"));
        }
        if pcm.iter().any(|x| !x.is_finite()) {
            return Err(bad("a sample that is not a finite number")
                .with_details(json!({ "backend": NAME, "reason": "nonFinite" })));
        }
        if pcm.is_empty() {
            return Ok(());
        }
        mf("encode")?;
        self.pts0.get_or_insert(pts);
        let frames = (pcm.len() / self.channels) as u64;
        // 100 ns times of the samples sent (the MFT wants a time and a duration).
        let hns = |f: u64| (i128::from(f) * 10_000_000 / i128::from(self.rate)) as i64;
        let (t0, t1) = (hns(self.sent), hns(self.sent + frames));
        self.sent += frames;
        let fail = |hr| failed("ENCODE_FAILED", "frame", Some(hr));
        let s = sys::input(self.mf, &pcm16(pcm), t0, t1 - t0, false).map_err(fail)?;
        let mut tries = 0;
        while !self.mft.input(&s).map_err(fail)? {
            tries += 1;
            if tries > 64 {
                return Err(fail(
                    windows::Win32::Media::MediaFoundation::MF_E_NOTACCEPTING.0,
                ));
            }
            self.drain().map_err(fail)?;
        }
        self.drain().map_err(fail)
    }

    fn receive(&mut self) -> Result<Option<EncodedPacket>, CoreError> {
        Ok(self.out.pop_front())
    }

    /// Drains the MFT: every input sample is out past the delay.
    fn finish(&mut self) -> Result<EncodedLength, CoreError> {
        if let Some(len) = self.finished {
            return Ok(len);
        }
        mf("encode")?;
        let fail = |hr| failed("ENCODE_FAILED", "finish", Some(hr));
        self.mft
            .message(MFT_MESSAGE_NOTIFY_END_OF_STREAM)
            .map_err(fail)?;
        self.mft.message(MFT_MESSAGE_COMMAND_DRAIN).map_err(fail)?;
        self.drain().map_err(fail)?;
        let total = self.packets * u64::from(FRAME);
        let need = u64::from(PRIMING) + self.sent;
        if total < need {
            return Err(failed("ENCODE_FAILED", "short", None).with_details(json!({
                "backend": NAME, "reason": "short", "decoded": total, "needed": need,
            })));
        }
        let len = EncodedLength {
            priming: PRIMING,
            valid: self.sent,
            padding: (total - need) as u32,
        };
        self.finished = Some(len);
        Ok(len)
    }

    fn config(&self) -> CodecConfig {
        self.config.clone()
    }

    fn priming(&self) -> u32 {
        PRIMING
    }

    fn frame_size(&self) -> u32 {
        FRAME
    }

    fn backend(&self) -> BackendId {
        BackendId(NAME)
    }
}

/// Media Foundation's AAC encoder in the audio encoder registry (Windows only).
pub(crate) struct MfAac;

impl AudioEncoderBackend for MfAac {
    fn entry(&self) -> &'static AudioBackendEntry {
        audio_backend(NAME).expect("AUDIO_BACKENDS lists mediafoundation on Windows")
    }

    fn encodes(&self, cfg: &AudioEncoderConfig) -> bool {
        cfg.codec == AudioCodec::Aac
    }

    fn open(
        &self,
        cfg: &AudioEncoderConfig,
        _: AudioOpenToken,
    ) -> Result<Box<dyn AudioEncoder>, CoreError> {
        Ok(Box::new(MfAacEncoder::open(cfg)?))
    }
}

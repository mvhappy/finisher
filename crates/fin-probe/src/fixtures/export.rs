//! An export as a render worker writes it, and the report it gives (`checkExportOutput`, #778).

use std::path::Path;

use fin_container::{AudioTrackConfig, CodecConfig, Mp4Options, Mp4Writer, VideoTrackConfig};
use fin_core::Rational;
use fin_media::backend::VendorClass;
use fin_media::jobs::{
    ExportFile, ExportReport, FrameQuality, LoudnessMeasured, PlanSample, Profile, RenderPurpose,
    ReportAudio, ReportDigests, ReportLoudness, ReportRange, ReportVerify, ReportVideo,
    TemplateRef,
};
use fin_media::{AudioCodec, ColourTags, Rotation, Size, VideoCodec};

/// The video's timescale and frame duration: 30000/1001 fps.
const TIMESCALE: u32 = 30_000;
const TICK: u32 = 1001;
/// Opus's encoder delay, written as the audio edit's media time.
const PRIMING: u32 = 312;
/// The audio's packet: Opus's longest (120 ms), so a long export has fewer packets.
const PACKET: u32 = 5760;

/// An `av1C` body: profile 0, level 8, 4:2:0.
fn av1c() -> Vec<u8> {
    vec![0x81, 0x08, 0x0c, 0x00]
}

/// A `dOps` body: stereo, `pre_skip`, 48 kHz, no gain, mapping family 0.
fn dops(pre_skip: u16) -> Vec<u8> {
    let mut b = vec![0, 2];
    b.extend_from_slice(&pre_skip.to_be_bytes());
    b.extend_from_slice(&48_000u32.to_be_bytes());
    b.extend_from_slice(&[0, 0, 0]);
    b
}

fn measured() -> LoudnessMeasured {
    LoudnessMeasured {
        integrated: Some(-14.0),
        range: 4.5,
        true_peak: Some(-1.2),
        sample_peak: Some(-1.9),
    }
}

/// Writes an export of `frames` AV1 frames (320x180, one byte each) at 30000/1001 fps and Opus
/// (stereo, 48 kHz, 312 samples of priming) presenting exactly the video's duration, as a render
/// worker writes one, to the new file `path`; answers the report the worker gives for it.
pub fn write_export_mp4(path: &Path, frames: u32) -> ExportReport {
    let file = std::fs::File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap();
    let ticks = i64::from(frames) * i64::from(TICK);
    let presented = u64::try_from(ticks * 48_000 / i64::from(TIMESCALE)).unwrap();
    let mut w = Mp4Writer::new(file, Mp4Options::default()).unwrap();
    let v = w
        .add_video(VideoTrackConfig {
            config: CodecConfig::Av1 { av1c: av1c() },
            coded: Size::new(320, 180),
            timescale: TIMESCALE,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            colour: ColourTags::BT709,
            hdr: None,
        })
        .unwrap();
    let a = w
        .add_audio(AudioTrackConfig {
            config: CodecConfig::Opus {
                dops: dops(PRIMING as u16),
            },
            sample_rate: 48_000,
            channels: 2,
            priming: PRIMING,
            presented: Some(presented),
        })
        .unwrap();
    for i in 0..i64::from(frames) {
        let t = i * i64::from(TICK);
        w.write(v, &[i as u8], t, t, TICK, i == 0).unwrap();
    }
    let packets = (u64::from(PRIMING) + presented).div_ceil(u64::from(PACKET));
    for i in 0..packets as i64 {
        let t = i * i64::from(PACKET);
        w.write(a, &[i as u8], t, t, PACKET, true).unwrap();
    }
    w.finish().unwrap();
    let duration = Rational::new(ticks, i64::from(TIMESCALE)).unwrap();
    ExportReport {
        file: ExportFile::inside("workspace/shared/exports/tl1-av1-web.mp4"),
        bytes: std::fs::metadata(path).unwrap().len(),
        blake3: "cd".repeat(32),
        duration,
        frames: u64::from(frames),
        rate: Rational::new(i64::from(TIMESCALE), i64::from(TICK)).unwrap(),
        size: Size::new(320, 180),
        range: ReportRange {
            from: Rational::zero(),
            to: duration,
        },
        template: TemplateRef {
            name: "av1-web".into(),
            version: 1,
            pack: None,
        },
        purpose: RenderPurpose::Export,
        video: ReportVideo {
            codec: VideoCodec::Av1,
            profile: Profile::Main,
            level: None,
            encoder: "svt-av1".into(),
            class: VendorClass::Software,
            hw: false,
            bitrate: 6_220_800,
            qualified: None,
        },
        audio: ReportAudio {
            codec: AudioCodec::Opus,
            encoder: "libopus".into(),
            rate: 48_000,
            channels: 2,
            bitrate: 160_000,
            priming: PRIMING,
            loudness: ReportLoudness {
                target: None,
                before: measured(),
                after: measured(),
                gain_db: 0.0,
                limited: false,
                ceiling: None,
            },
        },
        av_offset_samples: 0.0,
        fell_back: vec![],
        verify: ReportVerify {
            frames: u64::from(frames),
            samples: presented,
            first: FrameQuality::new(f64::INFINITY, 1.0),
            last: FrameQuality::new(41.25, 0.985),
            loudness_lu: None,
        },
        digests: ReportDigests {
            plan: "01".repeat(32),
            render: "02".repeat(32),
            mix: "03".repeat(32),
        },
        warnings: vec![],
        render_version: fin_media::RENDER_VERSION,
        audio_version: fin_media::AUDIO_VERSION,
        text_engine: None,
        plan_samples: vec![PlanSample {
            at: Rational::zero(),
            blake3: "04".repeat(32),
        }],
        rev: 1,
        branch: "main".into(),
    }
}

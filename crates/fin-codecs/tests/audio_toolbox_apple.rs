//! Real M4A files from Apple's own `afconvert` (6C Task 15 follow-up) through the MP4 demuxer,
//! the audio reader and AudioToolbox: a 5.1 file, whose sample entry says 2 channels, reads as 6
//! channels, and the `iTunSMPB` trim (no edit list) presents exactly the source's frames from
//! its first sample. The WAV sources are generated and converted in a temporary directory at
//! test time; nothing is committed. The measured numbers are printed (`--nocapture`).
#![cfg(target_os = "macos")]

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;

use fin_codecs::audio::testing::wav::{WavFormat, wav};
use fin_codecs::{AudioLimits, AudioReader};
use fin_container::{Demuxer, Limits};

const RATE: u32 = 48_000;
/// Frames of silence before the tones start.
const ONSET: usize = 12_000;
/// AAC-LC's encoder delay in Apple's files (afconvert's `iTunSMPB` priming).
const PRIMING: u32 = 2112;

/// A platform feature this machine lacks: a notice, or a failure on validation hosts.
fn skip(what: &str) {
    assert!(
        std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
        "FIN_REQUIRE_PLATFORM_CODECS=1 but {what}"
    );
    eprintln!("notice: {what}; skipped");
}

/// A scratch directory under the temporary directory, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("fin-apple-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `channels` of `frames`: silence to [`ONSET`], then a tone of its own per channel at −12 dBFS.
fn source(channels: u16, frames: usize) -> Vec<f32> {
    let mut pcm = Vec::with_capacity(frames * channels as usize);
    for i in 0..frames {
        for c in 0..channels {
            let hz = 300.0 + 200.0 * c as f64;
            let x = match i >= ONSET {
                true => 0.25 * (2.0 * std::f64::consts::PI * hz * i as f64 / RATE as f64).sin(),
                false => 0.0,
            };
            pcm.push(x as f32);
        }
    }
    pcm
}

/// `afconvert -f m4af -d <format> [-c channels]` of a WAV of [`source`]; `None` without
/// afconvert. An afconvert that runs and fails is a failure, never a skip.
fn afconvert(dir: &Path, format: &str, channels: u16, frames: usize) -> Option<PathBuf> {
    let (src, out) = (dir.join("in.wav"), dir.join("out.m4a"));
    let pcm = source(channels, frames);
    std::fs::write(&src, wav(&pcm, channels, RATE, WavFormat::Pcm16, None)).unwrap();
    let status = Command::new("/usr/bin/afconvert")
        .args(["-f", "m4af", "-d", format, "-c", &channels.to_string()])
        .arg(&src)
        .arg(&out)
        .status();
    match status {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => panic!("afconvert did not start: {e}"),
        Ok(s) => {
            assert!(
                s.success(),
                "afconvert -d {format} -c {channels} failed: {s}"
            );
            Some(out)
        }
    }
}

struct Read {
    rate: u32,
    channels: u16,
    entry_priming: u32,
    entry_padding: u32,
    frames: usize,
    /// The first frame louder than −32 dBFS in any channel.
    onset: Option<usize>,
}

fn read(path: &Path) -> Read {
    let d = Demuxer::open(File::open(path).unwrap(), &Limits::default()).unwrap();
    let a = d.info().audio.clone().unwrap();
    let mut r = AudioReader::open(File::open(path).unwrap(), &AudioLimits::default()).unwrap();
    let n = r.info().channels as usize;
    let (mut pcm, mut channels) = (Vec::new(), 0);
    while let Some(c) = r.next().unwrap() {
        channels = c.layout.channels();
        pcm.extend(c.interleaved);
    }
    assert_eq!(channels, n, "the reader's layout");
    let onset = pcm
        .chunks(n)
        .position(|f| f.iter().any(|x| x.abs() > 0.025));
    Read {
        rate: r.info().sample_rate,
        channels: n as u16,
        entry_priming: a.priming,
        entry_padding: a.padding,
        frames: pcm.len() / n,
        onset,
    }
}

fn check(channels: u16, frames: usize) {
    let dir = Scratch::new(&format!("{channels}ch"));
    let Some(path) = afconvert(&dir.0, "aac", channels, frames) else {
        return skip("afconvert is not installed");
    };
    let got = read(&path);
    eprintln!(
        "afconvert {channels} ch, {frames} frames: {} channels, priming {}, padding {}, \
         {} frames decoded, first loud frame {:?} (source {ONSET})",
        got.channels, got.entry_priming, got.entry_padding, got.frames, got.onset
    );
    assert_eq!(got.channels, channels);
    assert_eq!(got.entry_priming, PRIMING);
    let packets = (frames as u32 + PRIMING).div_ceil(1024);
    assert_eq!(got.entry_padding, packets * 1024 - PRIMING - frames as u32);
    assert_eq!(got.frames, frames, "exactly the source's frames");
    // Untrimmed, the tones would start 2,112 frames late; AAC's transform can only spread them
    // a little earlier (pre-echo, under one 1,024-sample frame).
    let onset = got.onset.expect("audible");
    assert!(
        (ONSET - 1024..=ONSET + 8).contains(&onset),
        "first loud frame {onset}, source {ONSET}"
    );
}

/// afconvert `-c 6`: the sample entry says 2, the AudioSpecificConfig 6.
#[test]
fn afconvert_five_one_reads_six_channels_gapless() {
    check(6, 48_000);
}

#[test]
fn afconvert_stereo_reads_gapless() {
    check(2, 48_000);
    // A length that ends inside a packet.
    check(2, 30_001);
}

/// afconvert `-d aach` (stereo and mono) and `-d aacp`: the sample entry and the `iTunSMPB`
/// state the 24 kHz core, the config signals SBR (and PS); AudioToolbox decodes at 48 kHz (a
/// mono core with PS to stereo) and the trim, scaled to that rate, presents exactly the
/// source's frames.
#[test]
fn afconvert_he_aac_reads_at_the_sbr_rate_gapless() {
    for (format, channels) in [("aach", 2u16), ("aach", 1), ("aacp", 2)] {
        let dir = Scratch::new(&format!("{format}-{channels}ch"));
        let Some(path) = afconvert(&dir.0, format, channels, 48_000) else {
            return skip("afconvert is not installed");
        };
        let got = read(&path);
        eprintln!(
            "afconvert {format} {channels} ch: {} Hz, {} channels, priming {}, padding {}, \
             {} frames decoded, first loud frame {:?} (source {ONSET})",
            got.rate, got.channels, got.entry_priming, got.entry_padding, got.frames, got.onset
        );
        assert_eq!((got.rate, got.channels), (RATE, channels), "{format}");
        // afconvert's core-rate 2,112, at the SBR rate.
        assert_eq!(got.entry_priming, 2 * PRIMING, "{format}");
        assert_eq!(
            got.frames, 48_000,
            "{format} {channels} ch: the source's frames"
        );
        let onset = got.onset.expect("audible");
        assert!(
            (ONSET - 1024..=ONSET + 8).contains(&onset),
            "{format}: first loud frame {onset}, source {ONSET}"
        );
    }
}

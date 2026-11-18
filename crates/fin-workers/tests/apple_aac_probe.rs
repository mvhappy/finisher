//! AAC-LC, HE-AAC and HE-AAC v2 from macOS's own `afconvert`, in CAF and in M4A: what
//! `fin-probe` reports (the rate and channels the host plans a PCM feed or a mix with, and the
//! length it presents) is what `AudioReader` presents (6C Task 15 follow-up). The files are
//! generated in a temporary directory at test time; nothing is committed. The measured numbers
//! are printed (`--nocapture`).
#![cfg(target_os = "macos")]
// Tests build fixtures by path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;

use fin_codecs::audio::testing::wav::{WavFormat, wav};
use fin_codecs::audio::{AudioLimits, AudioReader};

const RATE: u32 = 48_000;

/// `afconvert -f <container> -d <format>` of `frames` of a tone a channel; `None` when
/// afconvert cannot run here (`FIN_REQUIRE_PLATFORM_CODECS=1` fails then).
fn afconvert(dir: &Path, container: &str, format: &str, channels: u16) -> Option<PathBuf> {
    let frames = 48_000;
    let mut pcm = Vec::with_capacity(frames * channels as usize);
    for i in 0..frames {
        for c in 0..channels {
            let hz = 440.0 + 220.0 * f64::from(c);
            let t = i as f64 / f64::from(RATE);
            pcm.push((0.25 * (2.0 * std::f64::consts::PI * hz * t).sin()) as f32);
        }
    }
    let src = dir.join("src.wav");
    std::fs::write(&src, wav(&pcm, channels, RATE, WavFormat::Pcm16, None)).unwrap();
    let ext = if container == "caff" { "caf" } else { "m4a" };
    let out = dir.join(format!("{format}-{channels}.{ext}"));
    let status = Command::new("/usr/bin/afconvert")
        .args(["-f", container, "-d", format])
        .arg(&src)
        .arg(&out)
        .status();
    if matches!(status, Ok(s) if s.success()) {
        return Some(out);
    }
    assert!(
        std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
        "FIN_REQUIRE_PLATFORM_CODECS=1 but afconvert failed: {status:?}"
    );
    eprintln!("notice: afconvert is not usable here ({status:?}); skipped");
    None
}

/// `(rate, channels, frames)` as `fin-probe` reports them: the length is its duration at its
/// rate, which must be whole frames.
fn probed(path: &Path) -> (u32, u16, i64) {
    let p = fin_probe::probe(path).unwrap_or_else(|e| panic!("{path:?}: {e:?}"));
    let a = p.audio.unwrap();
    let d = p.duration.unwrap();
    let n = i128::from(d.num()) * i128::from(a.sample_rate);
    assert_eq!(
        n % i128::from(d.den()),
        0,
        "{path:?}: {d:?} at {}",
        a.sample_rate
    );
    (a.sample_rate, a.channels, (n / i128::from(d.den())) as i64)
}

/// `(rate, channels, frames)` as `AudioReader` presents them, decoded to the end.
fn presented(path: &Path) -> (u32, u16, i64) {
    let mut r = AudioReader::open(File::open(path).unwrap(), &AudioLimits::default())
        .unwrap_or_else(|e| panic!("{path:?}: {e:?}"));
    let (rate, channels) = (r.info().sample_rate, r.info().channels);
    let mut frames = 0usize;
    while let Some(c) = r.next().unwrap_or_else(|e| panic!("{path:?}: {e:?}")) {
        assert_eq!(c.layout.channels(), channels as usize, "{path:?}");
        frames += c.interleaved.len() / channels as usize;
    }
    (rate, channels, frames as i64)
}

#[test]
fn the_probe_reports_what_the_reader_presents() {
    let dir = tempfile::tempdir().unwrap();
    for container in ["caff", "m4af"] {
        for (format, channels, want) in [
            ("aac", 2u16, (48_000, 2)),
            ("aach", 2, (48_000, 2)),
            ("aach", 1, (48_000, 1)),
            // HE-AAC v2: a mono core with parametric stereo.
            ("aacp", 2, (48_000, 2)),
        ] {
            let Some(path) = afconvert(dir.path(), container, format, channels) else {
                return;
            };
            let (probe, read) = (probed(&path), presented(&path));
            eprintln!(
                "afconvert {container} {format} {channels} ch: probe {probe:?}, reader {read:?}"
            );
            assert_eq!(probe, read, "{container} {format} {channels} ch");
            assert_eq!(
                (probe.0, probe.1),
                want,
                "{container} {format} {channels} ch"
            );
            assert_eq!(probe.2, 48_000, "{container} {format}: the source's frames");
        }
    }
}

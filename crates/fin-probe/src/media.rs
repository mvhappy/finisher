//! Media (MP4/MOV, WebM/Matroska) as a probe reads it, and the sample limits it reads under
//! (MEDIAIO-2 part 2): the calling process expands at most [`IN_PROCESS_MAX_SAMPLES`] samples a
//! track, the cold `media.probe` worker [`WORKER_MAX_SAMPLES`].

use std::io::{self, Read, Seek};
use std::path::Path;

use fin_container::{Demuxer, Limits};
use fin_core::{AssetKind, AudioInfo, CoreError, DisplaySize, Rational, VideoInfo};
use serde_json::json;

use super::{Probe, gate, unsupported, with_path};

/// The samples per track a probe expands in the calling process (MEDIAIO-2 part 2): every entry
/// but [`super::probe_reader_with_limit`] parses under it. A file over it is refused before its tables
/// are expanded with `MEDIA_LIMIT {limit: maxSamples, inProcessLimit: true, fingerprint}`
/// ([`in_process_limit`]), which `finisherd` answers by handing the file to a cold `media.probe`
/// worker; one over [`WORKER_MAX_SAMPLES`] too is a plain `MEDIA_LIMIT` with that `max`.
pub const IN_PROCESS_MAX_SAMPLES: u32 = 1 << 20;

/// The samples per track a worker expands (16 Mi, the owner's decision of 2026-11-26 on #224):
/// the cold `media.probe` and `media.exportCheck`, a library scan and every decoder read under it
/// (`fin_container::DEFAULT_MAX_SAMPLES`), so a file one of them reads the others read too; past
/// it `MEDIA_LIMIT`.
pub const WORKER_MAX_SAMPLES: u32 = fin_container::DEFAULT_MAX_SAMPLES;

/// The most a demuxer open of two tracks at [`WORKER_MAX_SAMPLES`] allocates at its peak, a
/// probe's included (#224; `tests/worker_memory.rs`, a counting allocator, a reallocation
/// counted as a copy): 3,264 MiB measured in release for the worst shapes (an MP4's tables, run
/// by run or sample by sample, one fragment of a fragmented MP4, a WebM's blocks, each of a video
/// and an audio track), bounded here with about 10 % over it. The workers' memory limits were
/// sized from it and from the cold worker's measured peaks; nothing reads it at run time. They
/// live in `fin-workers` (`media/media_probe.rs` `ADDRESS_SPACE`, Linux `RLIMIT_AS`) and in
/// `finisherd` (`media/memory.ts`: `MEDIA_PROBE_MEMORY`, the batch rules' caps); the spec's
/// MEDIAIO-2 note (media engine §6.1) records the numbers. The per-track figures the test prints
/// (each track alone, peak and held) are, divided by the cap, the bytes a sample costs in
/// `finisherd`'s memory preflight of the batch media jobs (`media/table-memory.ts`
/// `TABLE_BYTES`, #224).
pub const WORKER_HEAP_PEAK: u64 = 3584 << 20;

/// What such a demuxer holds once open (a decoder keeps it for its job): 2,304 MiB measured,
/// bounded with about 10 % over it.
pub const WORKER_HEAP_HELD: u64 = 2560 << 20;

/// Whether `e` is the in-process sample limit's refusal that a worker probe may lift
/// ([`IN_PROCESS_MAX_SAMPLES`]).
pub fn in_process_limit(e: &CoreError) -> bool {
    e.code == "MEDIA_LIMIT" && e.details.get("inProcessLimit") == Some(&json!(true))
}

/// `e` of a parse under [`IN_PROCESS_MAX_SAMPLES`], refused by that limit, marked for a worker
/// probe (`inProcessLimit`, the file's `fingerprint` and `size`). The limits it covers are the
/// ones the container derives from `max_samples`: `maxSamples` (a track's samples),
/// `maxPresentedFrames` (an edit list's frames, the same bound) and `maxEditWork` (twice it).
/// Not handed off, so no worker is started for them: a limit the file's own length set (the
/// container caps a run's samples at the file's bytes too), a table that declares more samples
/// than the file has bytes (`MEDIA_CORRUPT`: each sample is at least a byte), and a count already
/// past the worker's limit (`MEDIA_LIMIT` at that limit). Any other error as it is.
pub(crate) fn handed_off(mut e: CoreError, fingerprint: &str, size: u64) -> CoreError {
    let scale = match e.details.get("limit").and_then(|l| l.as_str()) {
        _ if e.code != "MEDIA_LIMIT" => return e,
        Some("maxSamples" | "maxPresentedFrames") => 1,
        Some("maxEditWork") => 2,
        _ => return e,
    };
    let at = |n: u32| scale * u64::from(n);
    if e.details.get("max").and_then(|m| m.as_u64()) != Some(at(IN_PROCESS_MAX_SAMPLES)) {
        return e;
    }
    let value = e.details.get("value").and_then(|v| v.as_u64()).unwrap_or(0);
    if e.details["limit"] == "maxSamples" && value > size {
        return CoreError::new(
            "MEDIA_CORRUPT",
            format!("the file declares {value} samples in {size} bytes"),
        )
        .with_details(json!({ "path": e.details["path"], "value": value, "size": size }));
    }
    if value > at(WORKER_MAX_SAMPLES) {
        let max = at(WORKER_MAX_SAMPLES);
        let limit = e.details["limit"].as_str().unwrap_or_default().to_owned();
        e.details["max"] = json!(max);
        e.message = format!("the file exceeds the container limit {limit} ({value} > {max})");
        return e;
    }
    e.details["inProcessLimit"] = json!(true);
    e.details["fingerprint"] = json!(fingerprint);
    e.details["size"] = json!(size);
    e
}

/// The model's fields keep their 4C meaning (spec §4.4): `width`/`height` the coded size, the
/// rate the average (`samples × timescale / track duration`), the audio rate the audio's own
/// sample rate (sample entry, else the AAC config; never the media timescale). Schema 5 adds
/// the display geometry (`display`, `rotation`, `pixelAspect`, as `MediaInfo` reads them);
/// `media` carries the rest and is never stored.
pub(crate) fn parse<R: Read + Seek>(
    file: &mut R,
    path: &Path,
    max_samples: u32,
) -> Result<Probe, CoreError> {
    // Held until the tables drop at the end of this function (MEDIAIO-2); else `MEDIA_BUSY`.
    let _permit = gate::permit().map_err(|e| with_path(e, path))?;
    let limits = Limits {
        max_samples,
        ..Limits::default()
    };
    let d = Demuxer::open(io::BufReader::new(file), &limits).map_err(|e| with_path(e, path))?;
    let info = d.info().clone();
    let video = match (d.video(), &info.video) {
        (Some(t), Some(v)) => {
            let total: u64 = (0..t.sample_count())
                .filter_map(|i| t.sample(i))
                .map(|s| u64::from(s.duration))
                .sum();
            let rate = i64::try_from(t.sample_count() as u64 * u64::from(t.table.timescale()))
                .ok()
                .zip(i64::try_from(total).ok())
                .filter(|(n, d)| *n > 0 && *d > 0)
                .and_then(|(n, d)| Rational::new(n, d).ok())
                .ok_or_else(|| unsupported(path, "unknown frame rate"))?;
            Some(VideoInfo {
                width: v.coded.width,
                height: v.coded.height,
                rate,
                display: Some(DisplaySize {
                    width: v.display.width,
                    height: v.display.height,
                }),
                rotation: Some(v.rotation),
                pixel_aspect: Some(v.pixel_aspect),
            })
        }
        _ => None,
    };
    let audio = match (d.audio(), &info.audio) {
        (Some(_), Some(a)) if a.channels > 0 => Some(AudioInfo {
            sample_rate: a.sample_rate,
            channels: a.channels,
        }),
        _ => None,
    };
    if video.is_none() && audio.is_none() {
        return Err(unsupported(path, "no video or audio track"));
    }
    if !info.duration.is_positive() {
        return Err(unsupported(path, "invalid movie duration"));
    }
    Ok(Probe {
        duration: Some(info.duration),
        video,
        audio,
        media: Some(info),
        ..Probe::of(AssetKind::Media)
    })
}

/// What render facts read of a media original ([`header_probe_reader`]).
#[derive(Debug)]
pub struct HeaderProbe {
    /// As [`super::ProbeOutcome::fingerprint`].
    pub fingerprint: Option<String>,
    /// MP4/MOV and WebM/Matroska: the container and first tracks' codecs from the headers
    /// (`fin_container::header_facts`); any other file `None` when it probes. The probe's error
    /// otherwise, with `details.path`.
    pub codecs: Result<Option<fin_container::HeaderFacts>, CoreError>,
}

/// The fingerprint and the codec facts of the reader's `meta.size` bytes, read as
/// [`super::probe_reader`] reads them but **without expanding a sample table** (MEDIAIO-2 part
/// 2): render facts need the codecs alone, so a file whose tables a probe hands to a worker
/// still has them. A file `fin-container` does not read is probed as before (its codecs are
/// none).
pub fn header_probe_reader<R: Read + Seek + Send + Sync>(
    mut r: R,
    meta: super::FileMeta,
    path: &Path,
) -> HeaderProbe {
    let fp = super::fingerprint_reader(&mut r, meta);
    let codecs = super::bounded::Bounded::new(&mut r, meta.size)
        .map_err(|e| super::io_error(path, &e))
        .and_then(|mut file| {
            let mut head = Vec::with_capacity(16);
            file.seek(io::SeekFrom::Start(0))
                .and_then(|_| (&mut file).take(16).read_to_end(&mut head))
                .and_then(|_| file.seek(io::SeekFrom::Start(0)))
                .map_err(|e| super::io_error(path, &e))?;
            if super::sniff(&head) != super::Sniffed::Media {
                return super::probe_kind(&mut file, path, None, IN_PROCESS_MAX_SAMPLES)
                    .map(|_| None);
            }
            // As the probe's parse: a panic is a corrupt file, never the server's end.
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                fin_container::header_facts(io::BufReader::new(&mut file), &Limits::default())
            }))
            .unwrap_or_else(|_| {
                Err(CoreError::new(
                    "MEDIA_CORRUPT",
                    "the container could not be read",
                ))
            })
            .map(Some)
            .map_err(|e| with_path(e, path))
        });
    let codecs = match (codecs, &fp) {
        (Ok(_), Err(e)) => Err(super::io_error(path, e)),
        (c, _) => c,
    };
    HeaderProbe {
        fingerprint: fp.ok(),
        codecs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit(name: &str, value: u64, max: u64) -> CoreError {
        CoreError::new("MEDIA_LIMIT", "over")
            .with_details(json!({ "limit": name, "value": value, "max": max, "path": "/f" }))
    }

    const IN: u64 = IN_PROCESS_MAX_SAMPLES as u64;
    const WORKER: u64 = WORKER_MAX_SAMPLES as u64;

    #[test]
    fn the_limits_derived_from_max_samples_are_handed_off() {
        let size = 1 << 30;
        for (name, max) in [
            ("maxSamples", IN),
            ("maxPresentedFrames", IN),
            ("maxEditWork", 2 * IN),
        ] {
            let e = handed_off(limit(name, max + 1, max), "fp2:x", size);
            assert!(in_process_limit(&e), "{name}: {e:?}");
            assert_eq!(e.details["fingerprint"], "fp2:x");
        }
        // Another limit, or one the file's length set, is no hand-off.
        for e in [
            limit("maxBoxes", IN + 1, IN),
            limit("maxSamples", 1000, 999),
            limit("maxEditWork", IN + 1, IN),
        ] {
            assert!(!in_process_limit(&handed_off(e, "fp2:x", size)));
        }
    }

    #[test]
    fn a_count_past_the_file_or_the_worker_starts_no_worker() {
        let e = handed_off(limit("maxSamples", 2 * IN, IN), "fp2:x", 1024);
        assert_eq!(e.code, "MEDIA_CORRUPT");
        assert_eq!(e.details["path"], "/f");
        let e = handed_off(limit("maxSamples", WORKER + 1, IN), "fp2:x", 1 << 40);
        assert_eq!(
            (e.code.as_str(), &e.details["max"]),
            ("MEDIA_LIMIT", &json!(WORKER))
        );
        assert!(!in_process_limit(&e));
        let e = handed_off(
            limit("maxEditWork", 2 * WORKER + 1, 2 * IN),
            "fp2:x",
            1 << 40,
        );
        assert_eq!(e.details["max"], 2 * WORKER);
        assert!(!in_process_limit(&e));
    }
}

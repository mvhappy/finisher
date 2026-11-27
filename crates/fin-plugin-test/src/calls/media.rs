//! `media.pcm` for a cold analyzer job (plan 8C Task 16's rules, `calls-analysis.ts` the real
//! one): the run's input is a synthetic signal (a 440 Hz sine at half scale), copied range by
//! range into the job's `in/` as `pcm-<n>.f32` (`f32` little-endian, 16 kHz mono). In order: a
//! job that is not cold (no `in/`) is `INVALID_REQUEST {reason: notCold}`; an `asset` (the fake
//! host has none) `ARTIFACT_NOT_FOUND {asset}`, another fingerprint `ARTIFACT_NOT_FOUND
//! {fingerprint}`; a rate or layout no feed recipe makes `INVALID_REQUEST {reason: feed}`; a
//! whole-input request over 30 minutes or a longer range `MEDIA_LIMIT {limit: rangeMs, max,
//! value?}`; a range starting at or past the end `INVALID_REQUEST {reason: pastEnd}`; copies
//! over 4 GiB in one job `MEDIA_LIMIT {limit: inputBytes, bytes, max}`.

use std::path::PathBuf;

use fin_plugin_api::protocol::calls_analysis::{MAX_JOB_INPUT_BYTES, MAX_PCM_RANGE_MS, MediaPcm};
use serde_json::json;

use super::{Answer, Calls, clip, err};

/// The one feed recipe 8C serves.
pub const RATE: u32 = 16_000;
pub const CHANNELS: u8 = 1;

/// The running analyzer job's input and its `in/`.
#[derive(Debug, Clone)]
pub struct Media {
    /// The job's `in/` (the handle `in`'s root).
    pub input: PathBuf,
    pub fingerprint: String,
    pub duration_ms: u64,
    /// Every range copied, in ms, in order.
    pub ranges: Vec<(u64, u64)>,
    bytes: u64,
}

impl Media {
    pub fn new(input: PathBuf, fingerprint: &str, duration_ms: u64) -> Media {
        Media {
            input,
            fingerprint: fingerprint.into(),
            duration_ms,
            ranges: Vec::new(),
            bytes: 0,
        }
    }

    fn frames(&self) -> u64 {
        self.duration_ms * u64::from(RATE) / 1000
    }
}

/// Sample `i` of the synthetic input.
pub fn sample(i: u64) -> f32 {
    let t = i as f64 / f64::from(RATE);
    (0.5 * (t * 440.0 * std::f64::consts::TAU).sin()) as f32
}

fn invalid(reason: &str, message: String) -> Answer {
    Answer::refused(err("INVALID_REQUEST", message, json!({ "reason": reason })))
}

impl Calls {
    pub(super) fn pcm(&mut self, p: &MediaPcm) -> Answer {
        let Some(m) = self.media.as_mut() else {
            return invalid(
                "notCold",
                "media.pcm delivers a file, which only a cold job's in/ takes".into(),
            );
        };
        if let Err(why) = p.check() {
            let e = err(
                "INVALID_REQUEST",
                format!("media.pcm: {why}"),
                json!({ "reason": "params" }),
            );
            return Answer::violation(e, "protocol", format!("media.pcm: {why}"));
        }
        if let Some(asset) = &p.asset {
            let asset = clip(asset);
            return Answer::refused(err(
                "ARTIFACT_NOT_FOUND",
                format!("no asset {asset} is reachable"),
                json!({ "asset": asset }),
            ));
        }
        let fp = p.fingerprint.as_deref().unwrap_or_default();
        if fp != m.fingerprint {
            let fp = clip(fp);
            return Answer::refused(err(
                "ARTIFACT_NOT_FOUND",
                format!("no input {fp} is reachable"),
                json!({ "fingerprint": fp }),
            ));
        }
        if (p.rate, p.channels) != (RATE, CHANNELS) {
            return invalid(
                "feed",
                format!(
                    "no feed recipe makes {} Hz, {} channels",
                    p.rate, p.channels
                ),
            );
        }
        let (from_ms, to_ms) = match p.range {
            Some(r) => (r.from_ms, r.to_ms.min(m.duration_ms.max(r.from_ms))),
            None => (0, m.duration_ms),
        };
        let asked = p.range.map_or(m.duration_ms, |r| r.to_ms - r.from_ms);
        if asked > MAX_PCM_RANGE_MS {
            let mut details = json!({ "limit": "rangeMs", "max": MAX_PCM_RANGE_MS });
            if p.range.is_some() {
                details["value"] = json!(asked);
            }
            return Answer::refused(err(
                "MEDIA_LIMIT",
                format!("a media.pcm range is at most {MAX_PCM_RANGE_MS} ms"),
                details,
            ));
        }
        let per_ms = u64::from(RATE) / 1000;
        let (start, end) = (from_ms * per_ms, (to_ms * per_ms).min(m.frames()));
        if start >= m.frames() {
            return invalid(
                "pastEnd",
                format!("the range starts at {from_ms} ms, past the input's end"),
            );
        }
        let bytes = (end - start) * 4;
        if m.bytes + bytes > MAX_JOB_INPUT_BYTES {
            return Answer::refused(err(
                "MEDIA_LIMIT",
                "the job's in/ copies pass 4 GiB",
                json!({ "limit": "inputBytes", "bytes": m.bytes + bytes, "max": MAX_JOB_INPUT_BYTES }),
            ));
        }
        m.ranges.push((from_ms, to_ms));
        let file = format!("pcm-{}.f32", m.ranges.len());
        let data: Vec<u8> = (start..end).flat_map(|i| sample(i).to_le_bytes()).collect();
        if let Err(e) = std::fs::write(m.input.join(&file), data) {
            return Answer::refused(err(
                "INTERNAL",
                format!("the copy into in/ failed: {e}"),
                json!({ "reason": "io" }),
            ));
        }
        m.bytes += bytes;
        Answer::ok(json!({
            "file": file, "rate": RATE, "channels": CHANNELS,
            "frames": end - start, "startSample": start
        }))
    }
}

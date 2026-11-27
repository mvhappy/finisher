//! `media.pcm` for a cold analyzer job (plan 8C Task 16; `calls-analysis.ts` `mediaPcm` is the
//! real one, whose order and details this follows): the run's input is a synthetic signal (a
//! 440 Hz sine at half scale), copied range by range into the job's `in/` as `pcm-<n>.f32`
//! (`n` from 0; `f32` little-endian, 16 kHz mono). In order: a rate or layout no feed recipe
//! makes is `INVALID_REQUEST {method, field: rate, reason: feed, rate, channels}`; a range over
//! 30 minutes `MEDIA_LIMIT {limit: rangeMs, max}`; a job that is not cold (no `in/`)
//! `INVALID_REQUEST {method, reason: notCold}`; an `asset` (an analyze job has no branch)
//! `INVALID_REQUEST {method, reason: noProject}`; another fingerprint `ARTIFACT_NOT_FOUND
//! {fingerprint}`; a whole-input request over 30 minutes `MEDIA_LIMIT {limit: rangeMs, max,
//! value}` (the input's ms); a range starting at or past the end `INVALID_REQUEST {method,
//! field: range, reason: pastEnd, inputMs}`; copies over 4 GiB in one job `MEDIA_LIMIT {limit:
//! inputBytes, maxBytes, bytes}` (the bytes used before this copy).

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

fn invalid(message: String, details: serde_json::Value) -> Answer {
    Answer::refused(err("INVALID_REQUEST", message, details))
}

impl Calls {
    pub(super) fn pcm(&mut self, p: &MediaPcm) -> Answer {
        let method = "media.pcm";
        if let Err(why) = p.check() {
            let e = err(
                "INVALID_REQUEST",
                format!("media.pcm: {why}"),
                json!({ "method": method, "reason": "params" }),
            );
            return Answer::violation(e, "protocol", format!("media.pcm: {why}"));
        }
        if (p.rate, p.channels) != (RATE, CHANNELS) {
            return invalid(
                format!("only {RATE} Hz mono is served"),
                json!({ "method": method, "field": "rate", "reason": "feed", "rate": p.rate, "channels": p.channels }),
            );
        }
        if p.range
            .is_some_and(|r| r.to_ms - r.from_ms > MAX_PCM_RANGE_MS)
        {
            return Answer::refused(err(
                "MEDIA_LIMIT",
                format!("one media.pcm call copies at most {MAX_PCM_RANGE_MS} ms"),
                json!({ "limit": "rangeMs", "max": MAX_PCM_RANGE_MS }),
            ));
        }
        let Some(m) = self.media.as_mut() else {
            return invalid(
                "media.pcm delivers a file into in/, which only a cold job has".into(),
                json!({ "method": method, "reason": "notCold" }),
            );
        };
        if p.asset.is_some() {
            return invalid(
                "an asset is read on the job's branch, and this job has none".into(),
                json!({ "method": method, "reason": "noProject" }),
            );
        }
        let fp = p.fingerprint.as_deref().unwrap_or_default();
        if fp != m.fingerprint {
            let fp = clip(fp);
            return Answer::refused(err(
                "ARTIFACT_NOT_FOUND",
                "nothing in this job's reach answers that",
                json!({ "fingerprint": fp }),
            ));
        }
        let per_ms = u64::from(RATE) / 1000;
        let total = m.frames();
        if p.range.is_none() && total > MAX_PCM_RANGE_MS * per_ms {
            return Answer::refused(err(
                "MEDIA_LIMIT",
                "the input is longer than one media.pcm call copies: name a range",
                json!({ "limit": "rangeMs", "max": MAX_PCM_RANGE_MS, "value": total / per_ms }),
            ));
        }
        let start = p.range.map_or(0, |r| r.from_ms * per_ms);
        if start >= total {
            return invalid(
                "the range starts past the input's end".into(),
                json!({ "method": method, "field": "range", "reason": "pastEnd", "inputMs": total / per_ms }),
            );
        }
        let frames = p
            .range
            .map_or(total, |r| r.to_ms * per_ms - start)
            .min(total - start);
        let bytes = frames * 4;
        if m.bytes + bytes > MAX_JOB_INPUT_BYTES {
            return Answer::refused(err(
                "MEDIA_LIMIT",
                format!("a job may copy at most {MAX_JOB_INPUT_BYTES} bytes into in/"),
                json!({ "limit": "inputBytes", "maxBytes": MAX_JOB_INPUT_BYTES, "bytes": m.bytes }),
            ));
        }
        let file = format!("pcm-{}.f32", m.ranges.len());
        m.ranges
            .push((start / per_ms, (start + frames).div_ceil(per_ms)));
        let data: Vec<u8> = (start..start + frames)
            .flat_map(|i| sample(i).to_le_bytes())
            .collect();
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
            "frames": frames, "startSample": start
        }))
    }
}

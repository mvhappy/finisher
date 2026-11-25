//! `media.render` v1 (sub-project 6E plan Decisions 1, 2, 6, 9, 20): [`RenderParams`] (the rev
//! preflight checked, the range, the resolved template, the purpose), [`RenderResult`] and the
//! export report (spec §9.3), and [`RenderRange`], the frame and sample arithmetic of a range.
//!
//! - **One kind for exports and QA renders** (Decision 1): [`RenderPurpose`] maps to
//!   `EncodePurpose::Export` / `QaRender`; nothing else here depends on it.
//! - **The template is copied in** (Decision 2): the params carry the parsed [`FormatTemplate`]
//!   (and, for a content pack's, the pack it came from), so a job replays from `in/params.json`
//!   without the template table or the pack.
//! - **The range** (Decision 6): output frame `n` is at `from + n / rate` for
//!   `n < N = ⌈(to − from) × rate⌉`; the audio covers samples `sample_at(from) … sample_at(to)`,
//!   each boundary from its own rational time, so the start is off by at most ½ sample and
//!   nothing accumulates.

use fin_core::{CoreError, Rational};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{PlanSample, invalid};
use crate::Size;
use crate::backend::EncodePurpose;
use crate::export::template::{self, FormatTemplate};

pub use super::render_report::*;

/// The audio is mixed and encoded at this rate (spec §8; every template's `audio.rate`).
pub const RENDER_AUDIO_RATE: i64 = 48_000;

/// Why a render runs (Decision 1): the policy purpose, the default destination
/// (`workspace/shared/exports/` or `workspace/shared/qa/`) and the journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RenderPurpose {
    Export,
    /// A QA render follows export, so the QA gate checks the encoder that ships (spec §6.2).
    QaRender,
}

impl RenderPurpose {
    /// The purpose the encoder policy is asked about (`encoder_allowed`, `open_encoder`).
    pub fn encode_purpose(self) -> EncodePurpose {
        match self {
            RenderPurpose::Export => EncodePurpose::Export,
            RenderPurpose::QaRender => EncodePurpose::QaRender,
        }
    }
}

/// The content pack a template came from (Decision 2 as amended 2026-11-15).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TemplatePack {
    /// `@<pub>/<pack>`.
    pub id: String,
    /// The installed pack's version.
    pub version: String,
}

/// Windows device names a plugin id segment may not be (`fin_plugin_api`'s
/// `RESERVED_DEVICE_NAMES`; this crate does not depend on the plugin API).
const DEVICE_NAMES: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// One segment of a plugin id, as `fin_plugin_api::PluginId::parse` checks it: 2 to
/// `max_rest + 1` of `[a-z0-9-]`, starting with a letter or digit, no `--`, no trailing `-`,
/// not a device name.
fn segment_ok(s: &str, max_rest: usize) -> bool {
    let b = s.as_bytes();
    let ok_char = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    b.len() >= 2
        && b.len() <= max_rest + 1
        && ok_char(b[0])
        && b.iter().all(|&c| ok_char(c) || c == b'-')
        && !s.contains("--")
        && !s.ends_with('-')
        && !DEVICE_NAMES.iter().any(|d| d.eq_ignore_ascii_case(s))
}

impl TemplatePack {
    /// `@<pub>/<pack>` by the plugin id grammar (`PluginId::parse`, publisher ≤ 39, name ≤ 64)
    /// and a version of 1–64 of `[0-9A-Za-z.+-]`.
    fn id_ok(&self) -> bool {
        self.id
            .strip_prefix('@')
            .and_then(|rest| rest.split_once('/'))
            .is_some_and(|(publisher, pack)| segment_ok(publisher, 38) && segment_ok(pack, 63))
            && (1..=64).contains(&self.version.len())
            && self
                .version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-'))
    }
}

/// The template a render used, as the report names it: a first-party name bare, a pack's
/// `@<pub>/<pack>:<name>` with the pack beside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TemplateRef {
    pub name: String,
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<TemplatePack>,
}

/// Where an export may be committed (6E Task 14 review B1): set for an agent's or an MCP
/// principal's export, whose destination's real folder must lie inside the project's real
/// folder (no library root, no link out), at preflight and again at the commit; absent: a
/// person's, anywhere but the protected folders (Decision 17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ExportConfine {
    Project,
}

/// `media.render` v1: render `[from, to)` of `timeline` at `rev` with `template`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RenderParams {
    pub project_id: String,
    /// The branch of the snapshot (an id, a name or `<name>#<id>`).
    pub branch: String,
    /// The rev preflight checked; the kind's `prepare` snapshots the branch at it (Decision 9).
    pub rev: u64,
    /// BLAKE3 (lowercase hex) of the preflight facts' canonical JSON; `prepare` recomputes the
    /// facts at `rev` and refuses when they moved.
    pub facts_digest: String,
    pub timeline: String,
    pub from: Rational,
    pub to: Rational,
    /// The resolved template, copied in.
    pub template: FormatTemplate,
    /// The content pack `template` came from; absent for a first-party template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<TemplatePack>,
    pub purpose: RenderPurpose,
    /// The file the worker writes in `out/` (`export.mp4`).
    pub out_name: String,
    /// Where `finisherd` commits the file (`--out`, Decision 17): absolute, or relative to the
    /// project folder; absent: `workspace/shared/exports/<timeline>-<template>.mp4` (QA renders:
    /// `workspace/shared/qa/`). Never read by the worker, which writes `out/` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<String>,
    /// Replace an existing file at the destination (Owner question 9); without it the commit
    /// refuses one atomically (`EXPORT_DESTINATION {reason: exists}`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub overwrite: bool,
    /// The timeline's resolution at `rev` (the preflight facts' `resolution`), when the submitter
    /// names it: `finisherd` sizes the job's memory by the frame a `size: timeline` template
    /// renders; `prepare` refuses one that is not the timeline's (`JOB_PARAMS_INVALID`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<Size>,
    /// The timeline's rate at `rev` (the preflight facts' `range.rate`), when the submitter names
    /// it: the commit hook's bound counts the range's frames at it (`preflight::commit_bound`),
    /// so it holds below 1 fps; `prepare` refuses one that is not the timeline's, and params
    /// without one when the timeline runs below 1 fps (`JOB_PARAMS_INVALID {field: rate}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate: Option<Rational>,
    /// The destination's confinement (`project` for an agent's or an MCP principal's export);
    /// read by `finisherd` only, at preflight and at the commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confine: Option<ExportConfine>,
    /// The plan samples of Decision 8. A submitter leaves them out: the kind's `prepare`
    /// computes them from the snapshot it writes and hands them to the worker as
    /// `start.job.extra.planSamples` (and in `in/params.json` for `--replay`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plan_samples: Vec<PlanSample>,
    /// The audio plan's hash over the range (`audio_plan_hash`), filled as `plan_samples` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_plan: Option<String>,
    /// The hardware video encoders the export chooser took as qualified on this machine (6E
    /// Task 31, OD4), each with its check; filled as `plan_samples` is (`start.job.extra.qualified`).
    /// The worker opens no other hardware encoder (`render_encode::qualified_only_in`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub qualified: Vec<super::QualifiedEncoder>,
    /// The video encoders the export chooser took as software (6E Task 31): the probe row's `hw`
    /// was false (VideoToolbox gives a software session on a VM), so the worker opens them
    /// without a check; filled as `qualified` is (`start.job.extra.software`). Absent (an older
    /// host): the worker goes by each backend's own `hw()`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub software: Option<Vec<String>>,
}

/// The longest side a named timeline resolution may have.
const MAX_RESOLUTION: u32 = 16_384;

fn hex_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `<stem>.mp4` with a stem of 1–64 of `[A-Za-z0-9_-]` (the allow-list of `LookParams`), so no
/// separator, wildcard, space or device-name trick reaches the worker's `out/`.
fn out_name_ok(name: &str) -> bool {
    name.strip_suffix(".mp4").is_some_and(|stem| {
        (1..=64).contains(&stem.len())
            && stem
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            && !DEVICE_NAMES.iter().any(|d| d.eq_ignore_ascii_case(stem))
    })
}

impl RenderParams {
    /// The checks serde cannot make: the range starts at 0 or later and ends after it starts
    /// (its end past the timeline's is [`RenderRange::of`]'s check, with the snapshot), a
    /// digest, an `out/` file name, a pack id, and the template through `template::parse`'s
    /// own validation (a first-party one's zone against the frozen v1 zones, as compiled in).
    /// `JOB_PARAMS_INVALID {field}`.
    pub fn check(&self) -> Result<(), CoreError> {
        if self.from.is_negative() {
            return Err(invalid(
                "from",
                format!("the range starts at 0 or later, not {}", self.from),
            ));
        }
        if self.to <= self.from {
            return Err(invalid(
                "to",
                format!(
                    "the range ends after it starts ({} to {})",
                    self.from, self.to
                ),
            ));
        }
        if !hex_digest(&self.facts_digest) {
            return Err(invalid(
                "factsDigest",
                "a BLAKE3 digest, 64 lowercase hex digits".into(),
            ));
        }
        if !out_name_ok(&self.out_name) {
            return Err(invalid(
                "outName",
                format!("{:?} is not a file name ending in .mp4", self.out_name),
            ));
        }
        if let Some(out) = &self.out
            && (out.is_empty() || out.len() > 4096 || out.contains('\0'))
        {
            return Err(invalid(
                "out",
                "a file path of at most 4096 bytes, without a NUL".into(),
            ));
        }
        if let Some(r) = self.resolution
            && (!(1..=MAX_RESOLUTION).contains(&r.width)
                || !(1..=MAX_RESOLUTION).contains(&r.height))
        {
            return Err(invalid(
                "resolution",
                format!(
                    "{}x{} is not a frame of 1 to {MAX_RESOLUTION} pixels a side",
                    r.width, r.height
                ),
            ));
        }
        if let Some(rate) = self.rate
            && !rate.is_positive()
        {
            return Err(invalid(
                "rate",
                format!("{rate} is not a positive frame rate"),
            ));
        }
        if let Some(pack) = &self.pack
            && !pack.id_ok()
        {
            return Err(invalid(
                "pack",
                format!(
                    "{:?} is not a pack id @<pub>/<pack> with a version",
                    pack.id
                ),
            ));
        }
        let json = serde_json::to_string(&self.template).expect("a template serialises");
        // A first-party template's zone names the frozen v1 table, a pack's the catalogue.
        let parsed = match self.pack {
            None => template::parse_compiled(&json),
            Some(_) => template::parse(&json),
        };
        parsed.map_err(|e| invalid("template", e.message))?;
        Ok(())
    }

    /// The template as the report names it (Decision 2).
    pub fn template_ref(&self) -> TemplateRef {
        let name = match &self.pack {
            Some(pack) => format!("{}:{}", pack.id, self.template.name),
            None => self.template.name.clone(),
        };
        TemplateRef {
            name,
            version: self.template.version,
            pack: self.pack.clone(),
        }
    }
}

/// `round_half_up(t × 48000)`, exact (never through a float): `floor((2·n·48000 + d) / 2d)` for
/// `t = n/d`. The one definition of the rule: `fin_audio::time::sample_at` calls it (`fin-audio`
/// depends on this crate). `TIME_OVERFLOW` when the index does not fit an `i64`.
pub fn audio_sample_at(t: Rational) -> Result<i64, CoreError> {
    let n = i128::from(t.num()) * i128::from(RENDER_AUDIO_RATE);
    let d = i128::from(t.den());
    let rounded = (2 * n + d).div_euclid(2 * d);
    i64::try_from(rounded).map_err(|_| time_overflow())
}

fn time_overflow() -> CoreError {
    CoreError::new("TIME_OVERFLOW", "a time does not fit a 64-bit sample index")
        .with_fix("use a smaller time")
}

/// The frames and samples of `[from, to)` at `rate` (Decision 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderRange {
    pub from: Rational,
    pub to: Rational,
    pub rate: Rational,
    /// `N = ⌈(to − from) × rate⌉`.
    pub frames: u64,
    /// `sample_at(from)`.
    pub first_sample: i64,
    /// `sample_at(to) − sample_at(from)`: what the audio edit list presents after priming.
    pub samples: u64,
}

fn range_refused(reason: &str, message: String, details: serde_json::Value) -> CoreError {
    let mut details = details;
    details["reason"] = json!(reason);
    CoreError::new("INVALID_RANGE", message)
        .with_details(details)
        .with_fix("give a range inside the timeline, ending after it starts, from 0 or later")
}

impl RenderRange {
    /// The range `[from, to)` of a timeline lasting `end`, at `rate`. `INVALID_RANGE
    /// {reason: empty | negative | pastEnd, from, to, end}` when it ends at or before its start,
    /// starts before 0, or ends after the timeline (`references` does not refuse one, Task 5
    /// as built); `INVALID_RANGE` for a rate that is not positive; `TIME_OVERFLOW`.
    pub fn of(
        from: Rational,
        to: Rational,
        rate: Rational,
        end: Rational,
    ) -> Result<RenderRange, CoreError> {
        let details = json!({ "from": from, "to": to, "end": end });
        if to <= from {
            return Err(range_refused(
                "empty",
                format!("the range {from} to {to} is empty"),
                details,
            ));
        }
        if from.is_negative() {
            return Err(range_refused(
                "negative",
                format!("the range {from} to {to} starts before 0"),
                details,
            ));
        }
        if to > end {
            return Err(range_refused(
                "pastEnd",
                format!("the range {from} to {to} ends after the timeline's end at {end}"),
                details,
            ));
        }
        fin_core::frame_duration(rate)?;
        let span = to.checked_sub(from)?.checked_mul(rate)?;
        let (n, d) = (i128::from(span.num()), i128::from(span.den()));
        let frames = u64::try_from((n + d - 1).div_euclid(d)).map_err(|_| time_overflow())?;
        let first_sample = audio_sample_at(from)?;
        let samples = u64::try_from(i128::from(audio_sample_at(to)?) - i128::from(first_sample))
            .map_err(|_| time_overflow())?;
        Ok(RenderRange {
            from,
            to,
            rate,
            frames,
            first_sample,
            samples,
        })
    }

    /// Output frame `n`'s time on the timeline: `from + n / rate`.
    pub fn frame_time(&self, n: u64) -> Result<Rational, CoreError> {
        let n = i64::try_from(n).map_err(|_| time_overflow())?;
        self.from
            .checked_add(Rational::from_int(n).checked_div(self.rate)?)
    }

    /// The video's duration in the MP4: `N / rate`.
    pub fn duration(&self) -> Result<Rational, CoreError> {
        let n = i64::try_from(self.frames).map_err(|_| time_overflow())?;
        Rational::from_int(n).checked_div(self.rate)
    }

    /// The range's samples before output frame `n` starts: `sample_at(from + n / rate) −
    /// sample_at(from)`, from the rational time (never by adding chunk lengths). Past the
    /// range's end the caller clamps to [`samples`](Self::samples).
    pub fn samples_before(&self, n: u64) -> Result<u64, CoreError> {
        let at = audio_sample_at(self.frame_time(n)?)?;
        u64::try_from(i128::from(at) - i128::from(self.first_sample)).map_err(|_| time_overflow())
    }

    /// `|sample_at(from) − from × 48000|`, exact: at most ½.
    pub fn start_offset(&self) -> Result<Rational, CoreError> {
        let exact = self
            .from
            .checked_mul(Rational::from_int(RENDER_AUDIO_RATE))?;
        let off = Rational::from_int(self.first_sample).checked_sub(exact)?;
        if off.is_negative() {
            off.checked_neg()
        } else {
            Ok(off)
        }
    }

    /// The output frames that carry a plan sample (Decision 8), ascending and distinct: frame
    /// `0`, then `⌊10k × rate⌋` for `k = 1, 2, …` while it is below `N − 1` (every 10 s of
    /// output, exact), then `N − 1`. The one definition: the host's `prepare` (Task 7b) samples
    /// these frames and the worker requires exactly them.
    pub fn sample_frames(&self) -> Vec<u64> {
        let last = self.frames.saturating_sub(1);
        let mut out = vec![0];
        // `rate` is positive (checked by `of`); 10k × num / den in i128 never overflows for
        // any `u64` frame count reachable here.
        let (num, den) = (i128::from(self.rate.num()), i128::from(self.rate.den()));
        for k in 1i128.. {
            let n = (10 * k * num).div_euclid(den);
            match u64::try_from(n) {
                Ok(n) if n < last => {
                    // Below 0.1 fps two k may share a frame.
                    if n > *out.last().expect("frame 0") {
                        out.push(n);
                    }
                }
                _ => break,
            }
        }
        if last > 0 {
            out.push(last);
        }
        out
    }

    /// The report's `avOffsetSamples`: [`start_offset`](Self::start_offset) as a number,
    /// computed in `i128` (`|first·d − n·48000| / d`), so it never overflows.
    pub fn av_offset_samples(&self) -> f64 {
        let d = i128::from(self.from.den());
        let off = (i128::from(self.first_sample) * d
            - i128::from(self.from.num()) * i128::from(RENDER_AUDIO_RATE))
        .abs();
        off as f64 / d as f64
    }
}

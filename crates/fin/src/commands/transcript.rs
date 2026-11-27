//! `fin transcript show|cut|keep` (plan 8C Decisions 22, 23; Tasks 20a, 20b). A transcript is
//! read from the server's analysis cache through [`crate::transcripts::fetch`] (every page,
//! validated); with none cached, `analysis.run` makes one first and it is read by its ref
//! ([`crate::commands::analysis_run::transcript`]: fin's bounded wait, `WAIT_TIMEOUT` naming the job past
//! it, `MODELS_FETCHING` while the models download). `show --no-wait` answers the run's
//! `making` answer (its `job`) instead of waiting; a paper edit always waits.
//!
//! - `show <clip | asset>`: the words with their global `w:<n>` index, text and source times
//!   (and, for a clip, timeline times), the analyzer and models in the header, at most
//!   [`PAGE_WORDS`] per answer (`next` names the rest). A clip shows the words whose midpoint lies
//!   in its source range; `--range w:a..w:b` or `--from`/`--to` (timeline time for a clip, source
//!   time for an asset) narrow it. Word text is plugin output: it passes the path scrubber
//!   (fc §6.3 M2) before it is printed.
//! - `cut|keep <clip> (w:a..w:b | --quote "…")… [--no-fillers]`: a paper edit,
//!   `compose::paper_edit`, in one transaction (`item.split` and rippled `item.delete`s). A
//!   quote is matched in the words the clip shows, of the clip's own transcript. Nothing to
//!   remove answers `{kind: noop}` and commits nothing (owner question 8 (a)).

use clap::{Args, Subcommand};
use fin_core::analysis::{
    Transcript, WordRange, check_range, clip_span, find_quote, parse_words, words_within,
};
use fin_core::compose::{PaperMode, paper_edit};
use fin_core::events::class::ScrubCtx;
use fin_core::events::scrub::scrub;
use fin_core::{CoreError, Item, ItemBody, Project, Rational};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Builder;
use super::builder::rename_json;
use crate::addr;
use crate::backend::Backend;
use crate::commands::analysis_run::{Got, Wait};
use crate::output::usage;
use crate::transcripts::Fetched;

/// The most words one `fin transcript show` prints (Decision 23; fc §6.3's page cap).
pub const PAGE_WORDS: u32 = 2000;

#[derive(Debug, Clone, Subcommand, Serialize)]
#[serde(untagged)]
pub enum TranscriptCmd {
    Show(ShowArgs),
    Cut(PaperArgs),
    Keep(PaperArgs),
}

/// A clip's or an asset's transcript, 2,000 words at a time.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShowArgs {
    /// A clip (its shown words, with timeline times) or an asset (every word).
    #[arg(value_name = "clip|asset")]
    pub of: String,
    /// Only these words (`w:a..w:b`).
    #[arg(long, value_name = "w:a..w:b", conflicts_with_all = ["from", "to"])]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<String>,
    /// Words whose midpoint is at or after this time (a clip's on the timeline).
    #[arg(long, value_name = "time")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Words whose midpoint is before this time.
    #[arg(long, value_name = "time")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// With no cached transcript, answer the analysis started (`state: making`, its `job`)
    /// instead of waiting for it.
    #[arg(long = "no-wait")]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_wait: bool,
}

/// Remove (`cut`) or keep (`keep`) words of a clip by its transcript, in one transaction.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PaperArgs {
    #[arg(value_name = "clip")]
    pub clip: String,
    /// Word ranges (`w:a..w:b`, `w:a`), 0-based and inclusive.
    #[arg(value_name = "w:a..w:b")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ranges: Vec<String>,
    /// Words by their text: matched once in the words the clip shows.
    #[arg(long = "quote", value_name = "text", allow_hyphen_values = true)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quote: Vec<String>,
    /// Also remove every filler word ("um") the clip shows.
    #[arg(long)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_fillers: bool,
}

impl TranscriptCmd {
    /// A paper edit (`cut`, `keep`): a composable write; `show` is a read.
    pub fn is_edit(&self) -> bool {
        !matches!(self, TranscriptCmd::Show(_))
    }
}

pub fn name(cmd: &TranscriptCmd) -> &'static str {
    match cmd {
        TranscriptCmd::Show(_) => "transcript.show",
        TranscriptCmd::Cut(_) => "transcript.cut",
        TranscriptCmd::Keep(_) => "transcript.keep",
    }
}

/// A lone dry run's miss (it never starts an analysis, 8C Task 20b re-check 2): the server's
/// `ARTIFACT_NOT_FOUND`, its fix naming the run that makes the transcript.
pub(crate) fn dry_miss(e: CoreError) -> CoreError {
    if e.code != "ARTIFACT_NOT_FOUND" {
        return e;
    }
    let rerun = super::bounded::rerun();
    let real: Vec<&str> = rerun.split(' ').filter(|w| *w != "--dry-run").collect();
    e.with_fix(format!(
        "a dry run never starts an analysis: fin {} analyzes the clip's asset first (or fin \
         analysis run --clip <clip>), then dry-run it again",
        real.join(" ")
    ))
}

/// The asset clip `clip` shows (`INVALID_OP` for another kind, as `clip_span` answers).
fn clip_asset(item: &Item) -> Result<&str, CoreError> {
    clip_span(item)?;
    match &item.body {
        ItemBody::Clip { asset, .. } => Ok(asset),
        _ => unreachable!("clip_span accepts clips only"),
    }
}

/// The transcript of clip `clip`'s asset on the builder's branch (`clip` a working id); `start`:
/// made first when none is cached (`fin transcript cut|keep`, waiting: they have no
/// `--no-wait`), else only read (`fin caption import --from-transcript`).
pub(crate) fn clip_transcript(
    b: &Builder<'_>,
    clip: &str,
    start: bool,
) -> Result<Fetched, CoreError> {
    let (_, _, item) = addr::item(&b.work, clip)?;
    let asset = clip_asset(item)?;
    if !start {
        let branch = b.branch();
        return crate::transcripts::fetch(
            b.backend,
            crate::transcripts::TranscriptOf::Asset { asset, branch },
        );
    }
    let wait = Wait::Bounded {
        no_wait_flag: false,
    };
    match crate::commands::analysis_run::transcript(b.backend, asset, b.branch(), wait)? {
        Got::Read(f) => Ok(*f),
        Got::Making(_) => unreachable!("a waiting read answers the transcript or fails"),
    }
}

/// `cut` or `keep` (module docs): the transcript made first when none is cached.
pub fn plan(b: &mut Builder<'_>, cmd: &TranscriptCmd, suffix: &str) -> Result<Value, CoreError> {
    plan_from(b, cmd, suffix, true)
}

/// [`plan`]; `start`: an analysis is started on a miss, else the transcript is only read
/// (`fin apply`'s paper edits, D4).
pub(crate) fn plan_from(
    b: &mut Builder<'_>,
    cmd: &TranscriptCmd,
    suffix: &str,
    start: bool,
) -> Result<Value, CoreError> {
    let (a, mode) = match cmd {
        TranscriptCmd::Cut(a) => (a, PaperMode::Cut),
        TranscriptCmd::Keep(a) => (a, PaperMode::Keep),
        TranscriptCmd::Show(_) => unreachable!("show is a read"),
    };
    let named = !a.ranges.is_empty() || !a.quote.is_empty();
    if !named && !(mode == PaperMode::Cut && a.no_fillers) {
        return Err(usage(
            format!("transcript {} names no words", name(cmd)),
            json!({ "clip": a.clip }),
            "name ranges (w:3..w:9) or --quote \"…\" (cut also takes --no-fillers alone)",
        ));
    }
    let clip = b.id(&a.clip);
    let fetched = clip_transcript(b, &clip, start)?;
    let t = &fetched.transcript;
    let (_, _, item) = addr::item(&b.work, &clip)?;
    let window = clip_span(item)?;
    let mut ranges = Vec::with_capacity(a.ranges.len() + a.quote.len());
    for r in &a.ranges {
        ranges.push(parse_words(r)?);
    }
    for q in &a.quote {
        ranges.push(find_quote(t, Some(window), q)?);
    }
    let composed = paper_edit(
        &b.work,
        &clip,
        t,
        &fetched.artifact,
        &ranges,
        mode,
        a.no_fillers,
    )?;
    let names = b.push_composed(composed.ops, suffix)?;
    let mut echo = composed.echo;
    rename_json(&mut echo, &names);
    Ok(paper_out(&echo, &a.clip, &fetched.artifact.to_string()))
}

/// fin-core's `WordEcho` (`{words: [a, b], text, sourceMs, timeline?}`) under the output
/// conventions' keys (`out::Words`: `fromWord`, `toWord`, `span`).
pub(crate) fn words_out(e: &Value) -> Value {
    let mut out = json!({ "fromWord": e["words"][0], "toWord": e["words"][1], "text": e["text"],
                          "sourceMs": e["sourceMs"] });
    if !e["timeline"].is_null() {
        out["span"] = e["timeline"].clone();
    }
    out
}

/// `paper_edit`'s echo (`{clip, mode, ranges, removed, leftBehind, outcome?}`) as
/// `out::PaperEdit`; `leftBehind` only when the edit left a caption track behind (#728 O4).
pub(crate) fn paper_out(echo: &Value, clip: &str, artifact: &str) -> Value {
    let each = |k: &str, f: &dyn Fn(&Value) -> Value| -> Vec<Value> {
        echo[k]
            .as_array()
            .map_or_else(Vec::new, |a| a.iter().map(f).collect())
    };
    let cut = |p: &Value| json!({ "fromWord": p["words"][0], "toWord": p["words"][1], "span": p["timeline"] });
    let mut out = json!({ "clip": clip, "mode": echo["mode"], "ranges": each("ranges", &words_out),
                          "cuts": each("removed", &cut), "artifact": artifact });
    if echo["leftBehind"].as_array().is_some_and(|a| !a.is_empty()) {
        out["leftBehind"] = echo["leftBehind"].clone();
    }
    if echo["outcome"] == "noop" {
        out["outcome"] = json!("noop");
    }
    out
}

/// The path scrubber's context (fc §6.3 M2): home and temp directories and absolute paths; no
/// user or host name (a spoken name is a word, not a leak of this machine).
fn scrub_ctx() -> ScrubCtx {
    ScrubCtx {
        home: crate::paths::home().map(|h| h.display().to_string()),
        server_data: None,
        tmp: Some(std::env::temp_dir().display().to_string()),
        user: None,
        host: None,
    }
}

/// Source time `s` (seconds) on the timeline of clip `item`: `start + (s − sourceIn) / speed`,
/// held inside the clip (as fin-core's `echo` holds a word an edge cuts).
fn at_on_timeline(item: &Item, s: Rational) -> Result<Rational, CoreError> {
    let ItemBody::Clip {
        source_in, speed, ..
    } = &item.body
    else {
        unreachable!("a clip");
    };
    let end = item.start.checked_add(item.duration)?;
    let at = (item.start).checked_add(s.checked_sub(*source_in)?.checked_div(*speed)?)?;
    Ok(at.clamp(item.start, end))
}

/// Source time `ms` on the timeline of clip `item` ([`at_on_timeline`]).
fn on_timeline(item: &Item, ms: u64) -> Result<Rational, CoreError> {
    at_on_timeline(
        item,
        Rational::new(i64::try_from(ms).unwrap_or(i64::MAX), 1000)?,
    )
}

/// The words of `t` shown: a clip's (by midpoint in its range) or all, narrowed by `a`.
fn shown(
    t: &Transcript,
    item: Option<&Item>,
    a: &ShowArgs,
    rate: Rational,
) -> Result<Option<WordRange>, CoreError> {
    let window = item.map(clip_span).transpose()?;
    let all = match window {
        Some(w) => words_within(t, w),
        None => (!t.words.is_empty()).then(|| WordRange {
            first: 0,
            last: t.words.len() as u32 - 1,
        }),
    };
    if let Some(r) = &a.range {
        let r = parse_words(r)?;
        check_range(t, window, r)?;
        return Ok(Some(r));
    }
    let (Some(all), true) = (all, a.from.is_some() || a.to.is_some()) else {
        return Ok(all);
    };
    let bound = |field: &str, v: &Option<String>| {
        v.as_deref()
            .map(|s| addr::time_at(rate, field, s))
            .transpose()
    };
    let (from, to) = (bound("from", &a.from)?, bound("to", &a.to)?);
    let mut picked = (all.first..=all.last).filter(|&k| {
        let w = &t.words[k as usize];
        let mid = Rational::new(
            i64::try_from(w.start_ms + w.end_ms).unwrap_or(i64::MAX),
            2000,
        );
        let at = match (item, mid) {
            (Some(it), Ok(m)) => at_on_timeline(it, m).ok(),
            (_, m) => m.ok(),
        };
        at.is_some_and(|x| from.is_none_or(|f| x >= f) && to.is_none_or(|e| x < e))
    });
    let first = picked.next();
    let last = picked.next_back().or(first);
    Ok(first
        .zip(last)
        .map(|(first, last)| WordRange { first, last }))
}

/// `fin transcript show` (module docs).
pub fn show(
    backend: &dyn Backend,
    globals: &super::Globals,
    a: &ShowArgs,
) -> Result<Value, CoreError> {
    let branch = super::target_branch(backend, globals)?;
    let snap = backend.snapshot(&branch)?;
    let project: &Project = &snap.project;
    let (item, asset, rate) = match addr::item(project, &a.of) {
        Ok((tl, _, it)) => (Some(it), clip_asset(it)?.to_string(), tl.rate),
        Err(_) if project.assets.contains_key(&a.of) => (None, a.of.clone(), project.rate),
        Err(e) => return Err(e),
    };
    let wait = if a.no_wait {
        Wait::No
    } else {
        Wait::Bounded { no_wait_flag: true }
    };
    let fetched = match crate::commands::analysis_run::transcript(backend, &asset, &branch, wait)? {
        Got::Read(f) => f,
        // The analysis started (or the models it downloads first): nothing is shown yet.
        Got::Making(answer) => return Ok(answer),
    };
    let t = &fetched.transcript;
    let range = shown(t, item, a, rate)?;
    let ctx = scrub_ctx();
    let mut words = Vec::new();
    let mut next = Value::Null;
    if let Some(r) = range {
        let end = r.last.min(r.first.saturating_add(PAGE_WORDS - 1));
        for k in r.first..=end {
            let w = &t.words[k as usize];
            let mut row = json!({ "w": k, "text": scrub(&w.text, &ctx),
                                  "sourceMs": [w.start_ms, w.end_ms] });
            if let Some(it) = item {
                row["span"] = json!([on_timeline(it, w.start_ms)?, on_timeline(it, w.end_ms)?]);
            }
            if w.filler {
                row["filler"] = json!(true);
            }
            words.push(row);
        }
        if end < r.last {
            next = json!(
                WordRange {
                    first: end + 1,
                    last: r.last
                }
                .to_string()
            );
        }
    }
    let shown = range.map(|r| r.to_string());
    Ok(json!({
        "state": "ready",
        "rev": snap.rev,
        "artifact": fetched.artifact.to_string(),
        "analyzer": fetched.head["analyzer"],
        "analyzerVersion": fetched.head["analyzerVersion"],
        "language": t.language,
        "madeWith": t.models,
        "clip": item.map(|it| it.id.clone()),
        "asset": asset,
        "wordCount": t.words.len(),
        "shown": shown,
        "lines": words,
        "next": next,
    }))
}

/// The declared outputs (arch D54, #325).
#[path = "transcript_out.rs"]
pub mod out;

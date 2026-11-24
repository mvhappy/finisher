//! The state predicates of Decision 7: each check of a task is evaluated over the final
//! snapshot, the word table or an injected input (Decision 16), and passes or fails with a
//! reason a person can act on. Checks only read: the snapshot is borrowed, never edited.
//!
//! Three outcomes, kept apart:
//! - **pass** and **fail** ([`CheckResult::pass`]) judge the session's work;
//! - a **task error** ([`CheckError`]) is a defect of the task itself (an ambiguous quote with
//!   no `occurrence`, a quote the word table does not hold, an unknown kind or selector, an
//!   empty range). It is never a fail: the task must be fixed.
//!
//! A predicate whose input is missing fails and names the input. Shared conventions:
//! - **The scored timeline** is the project's first (main) timeline unless the predicate names
//!   one, by id, by name, or as [`ADDED`] (`@added`: the one timeline the final snapshot holds
//!   and the setup snapshot did not; it needs `setup.json` and fails unless exactly one timeline
//!   was added, so a task can score a timeline the session created without knowing its id).
//!   Tracks are named by id or by name on that timeline.
//! - **Tolerances are inclusive.** Times in predicates are microseconds; frames are the scored
//!   timeline's.
//!
//! The predicates live here (timelines and items), `checks_text.rs` (captions, text, gain,
//! overflow, undo), `checks_words.rs` and `checks_diff.rs` (`unchangedExcept` and `matchesReplay`,
//! with the audio comparison of `unchangedExcept`'s `range` in `checks_audio.rs`).

use std::cell::OnceCell;
use std::fmt;

use fin_core::{Project, Rational, Timeline, Track, TransitionKind, frame_duration};

use crate::checks_inputs::Inputs;
use crate::task::{Check, CheckResult, CmpOp, EvalTask, Pred, Prf, TimeRange};
use crate::words::{Coverage, Reference, us, word_keep_f1};

#[path = "checks_audio.rs"]
mod audio;
#[path = "checks_diff.rs"]
mod diff;
#[path = "checks_text.rs"]
mod text;
#[path = "checks_words.rs"]
mod words;

/// The timeline selector naming the one timeline added since setup.
pub const ADDED: &str = "@added";

/// A defect of the task, not of the session's work: the check `check` cannot be judged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckError {
    pub check: String,
    pub message: String,
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "check {}: {}", self.check, self.message)
    }
}

impl std::error::Error for CheckError {}

/// A judged predicate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Verdict {
    pub pass: bool,
    pub reason: String,
}

/// A predicate's result before it is named: a verdict, or why the task is wrong (the message).
pub(crate) type Outcome = Result<Verdict, String>;

pub(crate) fn pass(reason: impl Into<String>) -> Outcome {
    Ok(Verdict {
        pass: true,
        reason: reason.into(),
    })
}

pub(crate) fn fail(reason: impl Into<String>) -> Outcome {
    Ok(Verdict {
        pass: false,
        reason: reason.into(),
    })
}

/// A verdict from a condition.
pub(crate) fn verdict(ok: bool, reason: impl Into<String>) -> Outcome {
    Ok(Verdict {
        pass: ok,
        reason: reason.into(),
    })
}

/// What scoring the state of one run yields: every check's result, whether all required ones
/// passed, and word keep F1 when the task has a reference and the run a word table.
#[derive(Debug, Clone, PartialEq)]
pub struct StateScore {
    pub checks: Vec<CheckResult>,
    pub success: bool,
    pub word_f1: Option<Prf>,
    /// Why there is no `word_f1` although a reference was given (no word table, or the
    /// timeline's audio could not be evaluated).
    pub word_f1_error: Option<String>,
}

/// Scores the state of one run of `task`: all its checks ([`evaluate`]) and, with a
/// `reference`, word keep F1 of the main timeline.
pub fn score_state(
    task: &EvalTask,
    inputs: &Inputs<'_>,
    reference: Option<&Reference>,
) -> Result<StateScore, CheckError> {
    let checks = evaluate(&task.checks, inputs)?;
    let success = checks.iter().all(|c| c.pass || !c.required);
    let (word_f1, word_f1_error) = match (reference, inputs.words) {
        (None, _) => (None, None),
        (Some(_), None) => (None, Some("no word table (words.json) was given".into())),
        (Some(r), Some(w)) => match word_keep_f1(inputs.snapshot, None, w, r) {
            Ok(prf) => (Some(prf), None),
            Err(e) => (None, Some(e)),
        },
    };
    Ok(StateScore {
        checks,
        success,
        word_f1,
        word_f1_error,
    })
}

/// Evaluates every check in order. The first task error stops it.
pub fn evaluate(checks: &[Check], inputs: &Inputs<'_>) -> Result<Vec<CheckResult>, CheckError> {
    let cx = Cx::new(*inputs);
    checks
        .iter()
        .map(|c| {
            let v = cx.judge(&c.pred).map_err(|message| CheckError {
                check: c.id.clone(),
                message,
            })?;
            Ok(CheckResult {
                id: c.id.clone(),
                required: c.required,
                pass: v.pass,
                reason: v.reason,
            })
        })
        .collect()
}

/// Evaluates one predicate.
pub fn check(pred: &Pred, inputs: &Inputs<'_>) -> Result<(bool, String), String> {
    let v = Cx::new(*inputs).judge(pred)?;
    Ok((v.pass, v.reason))
}

/// The evaluation context: the inputs, and the main timeline's word coverage, computed once.
pub(crate) struct Cx<'a> {
    pub inputs: Inputs<'a>,
    coverage: OnceCell<Result<Coverage, String>>,
}

impl<'a> Cx<'a> {
    fn new(inputs: Inputs<'a>) -> Self {
        Cx {
            inputs,
            coverage: OnceCell::new(),
        }
    }

    pub fn project(&self) -> &'a Project {
        self.inputs.snapshot
    }

    /// The timeline `sel` names (id, name or [`ADDED`]), or the main one; `Err` is the fail
    /// reason.
    pub fn timeline(&self, sel: Option<&str>) -> Result<&'a Timeline, String> {
        let p = self.project();
        match sel {
            None => p
                .timelines
                .first()
                .ok_or_else(|| "the project has no timeline".into()),
            Some(ADDED) => {
                let Some(setup) = self.inputs.setup else {
                    return Err(format!(
                        "timeline {ADDED} needs the setup snapshot (setup.json), which was not given"
                    ));
                };
                let had = |id: &str| setup.snapshot.timelines.iter().any(|t| t.id == id);
                let new: Vec<&Timeline> = p.timelines.iter().filter(|t| !had(&t.id)).collect();
                match new.as_slice() {
                    [one] => Ok(one),
                    [] => Err("no timeline was added since setup".into()),
                    many => Err(format!(
                        "{} timelines were added since setup ({}); {ADDED} needs exactly one",
                        many.len(),
                        many.iter()
                            .map(|t| t.id.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )),
                }
            }
            Some(s) => p
                .timelines
                .iter()
                .find(|t| t.id == s)
                .or_else(|| p.timelines.iter().find(|t| t.name == s))
                .ok_or_else(|| format!("no timeline {s:?}")),
        }
    }

    /// The coverage of the main timeline.
    pub fn coverage(&self) -> Result<&Coverage, String> {
        self.coverage
            .get_or_init(|| {
                let tl = self.timeline(None)?;
                Coverage::of_timeline(self.project(), tl)
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    fn judge(&self, pred: &Pred) -> Outcome {
        match pred {
            Pred::ItemCount {
                kind,
                timeline,
                track,
                op,
                n,
            } => self.item_count(kind, timeline.as_deref(), track.as_deref(), *op, *n),
            Pred::ItemAt {
                kind,
                track,
                range,
                tol_frames,
            } => self.item_at(kind, track.as_deref(), *range, *tol_frames),
            Pred::Duration {
                timeline,
                target_us,
                tol_us,
            } => self.duration(timeline.as_deref(), *target_us, *tol_us),
            Pred::TimelineFormat {
                timeline,
                width,
                height,
            } => self.timeline_format(timeline.as_deref(), *width, *height),
            Pred::TransitionAll {
                track,
                kind,
                duration_frames,
            } => self.transition_all(track.as_deref(), kind, *duration_frames),
            Pred::CaptionCoverage { range, min } => self.caption_coverage(*range, *min),
            Pred::CaptionText { range, text } => self.caption_text(*range, text),
            Pred::TextEquals { selector, text } => self.text_equals(selector, text),
            Pred::GainBelow { track, range, db } => self.gain_below(track, *range, *db),
            Pred::WordsKept { quote, occurrence } => self.words_quote(quote, *occurrence, true),
            Pred::WordsDropped { quote, occurrence } => self.words_quote(quote, *occurrence, false),
            Pred::NoFiller => self.no_filler(),
            Pred::SpeakerKept {
                speaker,
                min_kept,
                max_others,
            } => self.speaker_kept(speaker, *min_kept, *max_others),
            Pred::NoOverflow { range } => self.no_overflow(range.as_ref()),
            Pred::UnchangedExcept { kinds, range } => self.unchanged_except(kinds, range.as_ref()),
            Pred::OnlyUndone { label } => self.only_undone(label),
            Pred::MatchesReplay { without } => self.matches_replay(without),
        }
    }
}

// ---- shared helpers ----

/// The item kinds a predicate may name.
pub(crate) const ITEM_KINDS: [&str; 7] = [
    "clip",
    "caption",
    "graphic",
    "image",
    "adjustment",
    "nested",
    "generator",
];

/// `Err` (a task error) unless `kind` is an item kind (or, with `transition`, that too).
pub(crate) fn known_kind(kind: &str, transition: bool) -> Result<(), String> {
    if ITEM_KINDS.contains(&kind) || (transition && kind == "transition") {
        return Ok(());
    }
    let mut kinds = ITEM_KINDS.join(", ");
    if transition {
        kinds.push_str(", transition");
    }
    Err(format!("unknown item kind {kind:?} (one of {kinds})"))
}

/// The track `sel` names on `tl`, by id or by name.
pub(crate) fn find_track<'t>(tl: &'t Timeline, sel: &str) -> Option<&'t Track> {
    tl.tracks
        .iter()
        .find(|t| t.id == sel)
        .or_else(|| tl.tracks.iter().find(|t| t.name == sel))
}

/// `[start, end)` of a predicate range as seconds; `Err` (a task error) unless it ends after it
/// starts.
pub(crate) fn range_s(r: TimeRange) -> Result<(Rational, Rational), String> {
    if r.end_us <= r.start_us {
        return Err(format!(
            "range {} must end after it starts",
            fmt_range(us(r.start_us), us(r.end_us))
        ));
    }
    Ok((us(r.start_us), us(r.end_us)))
}

/// Seconds for a reason, to the millisecond.
pub(crate) fn fmt_s(t: Rational) -> String {
    format!("{:.3}s", t.to_f64())
}

pub(crate) fn fmt_range(a: Rational, b: Rational) -> String {
    format!("{}–{}", fmt_s(a), fmt_s(b))
}

pub(crate) fn core(e: fin_core::CoreError) -> String {
    format!("{}: {:?}", e.code, e.message)
}

/// The frame length of `tl`; a bad rate is a fail reason.
pub(crate) fn frame(tl: &Timeline) -> Result<Rational, String> {
    frame_duration(tl.rate).map_err(core)
}

// ---- over the snapshot's timelines ----

impl Cx<'_> {
    fn item_count(
        &self,
        kind: &str,
        timeline: Option<&str>,
        track: Option<&str>,
        op: CmpOp,
        n: u32,
    ) -> Outcome {
        known_kind(kind, true)?;
        let tl = match self.timeline(timeline) {
            Ok(t) => t,
            Err(why) => return fail(why),
        };
        let tracks: Vec<&Track> = match track {
            Some(sel) => match find_track(tl, sel) {
                Some(t) => vec![t],
                None => return fail(format!("no track {sel:?} on timeline {}", tl.id)),
            },
            None => tl.tracks.iter().collect(),
        };
        let count = tracks
            .iter()
            .map(|t| {
                if kind == "transition" {
                    t.transitions.len()
                } else {
                    t.items.iter().filter(|i| i.kind_name() == kind).count()
                }
            })
            .sum::<usize>() as u64;
        let n = u64::from(n);
        let (ok, sym) = match op {
            CmpOp::Eq => (count == n, "="),
            CmpOp::Ne => (count != n, "≠"),
            CmpOp::Lt => (count < n, "<"),
            CmpOp::Le => (count <= n, "≤"),
            CmpOp::Gt => (count > n, ">"),
            CmpOp::Ge => (count >= n, "≥"),
        };
        let place = track.map_or_else(|| format!("timeline {}", tl.id), |t| format!("track {t:?}"));
        verdict(
            ok,
            format!("{count} {kind} item(s) on {place}, want {sym} {n}"),
        )
    }

    fn item_at(&self, kind: &str, track: Option<&str>, range: TimeRange, tol: u32) -> Outcome {
        known_kind(kind, false)?;
        let (a, b) = range_s(range)?;
        let tl = match self.timeline(None) {
            Ok(t) => t,
            Err(why) => return fail(why),
        };
        let fd = match frame(tl) {
            Ok(f) => f,
            Err(why) => return fail(why),
        };
        let tracks: Vec<&Track> = match track {
            Some(sel) => match find_track(tl, sel) {
                Some(t) => vec![t],
                None => return fail(format!("no track {sel:?} on timeline {}", tl.id)),
            },
            None => tl.tracks.iter().collect(),
        };
        let want = fmt_range(a, b);
        // The candidate whose worse edge is nearest, in frames.
        let mut best: Option<(f64, String)> = None;
        for t in tracks {
            for item in t.items.iter().filter(|i| i.kind_name() == kind) {
                let end = item.end().map_err(core)?;
                let off = |x: Rational, y: Rational| -> Result<f64, String> {
                    Ok(x.checked_sub(y)
                        .map_err(core)?
                        .checked_div(fd)
                        .map_err(core)?
                        .to_f64())
                };
                let (ds, de) = (off(item.start, a)?, off(end, b)?);
                let worst = ds.abs().max(de.abs());
                let at = format!(
                    "{} {} at {} on {} (start {ds:+.2} f, end {de:+.2} f)",
                    kind,
                    item.id,
                    fmt_range(item.start, end),
                    t.id
                );
                if worst <= f64::from(tol) {
                    return pass(format!("{at}, within {tol} frame(s) of {want}"));
                }
                if best.as_ref().is_none_or(|(w, _)| worst < *w) {
                    best = Some((worst, at));
                }
            }
        }
        fail(match best {
            Some((_, at)) => format!("no {kind} within {tol} frame(s) of {want}; nearest: {at}"),
            None => format!("no {kind} item on the timeline (want one at {want})"),
        })
    }

    fn duration(&self, timeline: Option<&str>, target_us: i64, tol_us: i64) -> Outcome {
        if tol_us < 0 {
            return Err(format!("tolUs {tol_us} is negative"));
        }
        let tl = match self.timeline(timeline) {
            Ok(t) => t,
            Err(why) => return fail(why),
        };
        let end = crate::words::timeline_end(tl)?.unwrap_or_default();
        let diff = end.checked_sub(us(target_us)).map_err(core)?;
        let ok = diff.max(diff.checked_neg().map_err(core)?) <= us(tol_us);
        verdict(
            ok,
            format!(
                "timeline {} lasts {}, want {} ± {}",
                tl.id,
                fmt_s(end),
                fmt_s(us(target_us)),
                fmt_s(us(tol_us))
            ),
        )
    }

    fn timeline_format(&self, timeline: Option<&str>, width: u32, height: u32) -> Outcome {
        let tl = match self.timeline(timeline) {
            Ok(t) => t,
            Err(why) => return fail(why),
        };
        let r = tl.resolution;
        verdict(
            r.width == width && r.height == height,
            format!(
                "timeline {} is {}×{}, want {width}×{height}",
                tl.id, r.width, r.height
            ),
        )
    }

    fn transition_all(&self, track: Option<&str>, kind: &str, frames: u32) -> Outcome {
        // fin-core puts a crossfade on audio tracks only and a dissolve on video tracks only.
        let (want_kind, carrier) = match kind {
            "crossfade" => (TransitionKind::Crossfade, fin_core::TrackKind::Audio),
            "dissolve" => (TransitionKind::Dissolve, fin_core::TrackKind::Video),
            other => {
                return Err(format!(
                    "unknown transition kind {other:?} (crossfade or dissolve)"
                ));
            }
        };
        let tl = match self.timeline(None) {
            Ok(t) => t,
            Err(why) => return fail(why),
        };
        let fd = match frame(tl) {
            Ok(f) => f,
            Err(why) => return fail(why),
        };
        let tracks: Vec<&Track> = match track {
            Some(sel) => match find_track(tl, sel) {
                Some(t) => vec![t],
                None => return fail(format!("no track {sel:?} on timeline {}", tl.id)),
            },
            None => tl.tracks.iter().filter(|t| t.kind == carrier).collect(),
        };
        let mut cuts = 0usize;
        let mut wrong: Vec<String> = Vec::new();
        for t in tracks {
            for pair in t.items.windows(2) {
                let (x, y) = (&pair[0], &pair[1]);
                if x.end().map_err(core)? != y.start {
                    continue;
                }
                cuts += 1;
                let at = format!("cut {}|{} at {} on {}", x.id, y.id, fmt_s(y.start), t.id);
                let Some(tr) = t
                    .transitions
                    .iter()
                    .find(|tr| tr.between == [x.id.clone(), y.id.clone()])
                else {
                    wrong.push(format!("{at}: no transition"));
                    continue;
                };
                let got = tr.duration.checked_div(fd).map_err(core)?.to_f64();
                if tr.kind != want_kind || got.round() != f64::from(frames) {
                    // A built-in as before (`Dissolve`); any other kind by its name.
                    let kind = tr
                        .kind
                        .builtin()
                        .map_or_else(|| tr.kind.to_string(), |k| format!("{k:?}"));
                    wrong.push(format!("{at}: {kind} of {got:.2} frames"));
                }
            }
        }
        if cuts == 0 {
            return fail("no cut to check: no two items touch");
        }
        if wrong.is_empty() {
            return pass(format!(
                "all {cuts} cut(s) carry a {kind} of {frames} frames"
            ));
        }
        let total = wrong.len();
        wrong.truncate(5);
        fail(format!(
            "{total} of {cuts} cut(s) lack a {kind} of {frames} frames: {}",
            wrong.join("; ")
        ))
    }
}

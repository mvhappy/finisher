//! The data of an eval: `task.json` v1 ([`EvalTask`], plan Decision 1), the closed set of state
//! predicates a task may name ([`Pred`], Decision 7) and what scoring a run yields ([`Score`],
//! Decision 9). Unknown keys are refused everywhere a task file can hold one, so a typo in a
//! task is an error and not a check that silently never runs.

use std::collections::BTreeMap;
use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The one `task.json` version this harness reads.
pub const TASK_VERSION: u32 = 1;

/// Why a `task.json` was refused.
#[derive(Debug)]
pub enum TaskError {
    /// Not valid JSON, an unknown key or variant, or a missing or mistyped field.
    Parse(serde_json::Error),
    /// Well-formed, but breaking a rule of the format.
    Invalid(String),
}

impl fmt::Display for TaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TaskError::Parse(e) => write!(f, "{e}"),
            TaskError::Invalid(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for TaskError {}

/// What a task exercises; the report groups by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum TaskKind {
    Speech,
    Structure,
    Recovery,
}

/// How a card that still opens in an unattended run is answered (Decision 14). Budget cards are
/// always denied, whatever this says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ApprovalPolicy {
    #[default]
    Deny,
    AllowRules,
}

/// A fixture a task uses: the manifest item `ref` (`evals/fixtures.json`), imported as `as`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FixtureUse {
    /// The fixture's id in `evals/fixtures.json`.
    #[serde(rename = "ref")]
    pub r#ref: String,
    /// The file name it carries in the task's project.
    #[serde(rename = "as")]
    pub r#as: String,
}

/// The session budget a task asks for; the runner clamps it (Decision 17). Absent fields take
/// the server's defaults. Mirrors the agent contract's `BudgetSpec`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskBudget {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub money_micros: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_calls_per_run: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls_per_run: Option<u64>,
}

/// Where a task's word table comes from (Decision 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WordSourceKind {
    /// A fixture's own manual words layer (AMI).
    Fixture,
    /// The project's transcript at the task's pinned recipe (8C).
    Transcript,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WordSource {
    pub source: WordSourceKind,
    /// The fixture holding the words, when `source` is `fixture`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixture: Option<String>,
}

/// A half-open range of microseconds on the scored timeline (or, for word predicates, on the
/// source).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TimeRange {
    pub start_us: i64,
    pub end_us: i64,
}

/// How `itemCount` compares the count with `n`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

fn default_duration_tol_us() -> i64 {
    500_000
}

/// The state predicates (Decision 7): a closed set, each a pass or a fail with a reason. A new
/// one is added in `checks.rs` with its tests, never in a task file; naming one that is not here
/// is a parse error.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Pred {
    // Over the final snapshot. A `timeline` is the main one when absent, else an id, a name, or
    // `@added`: the one timeline the final snapshot has and the setup snapshot had not (it needs
    // `setup.json`, and fails unless exactly one was added).
    /// The number of items of `kind` (or of transitions, with `transition`) on `timeline`, on
    /// `track` when given, compares with `n`.
    ItemCount {
        kind: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeline: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        track: Option<String>,
        op: CmpOp,
        n: u32,
    },
    /// An item of `kind` sits at `range`, each end within `tol_frames` frames.
    ItemAt {
        kind: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        track: Option<String>,
        range: TimeRange,
        tol_frames: u32,
    },
    /// The timeline's duration is `target_us` within `tol_us` (inclusive; default 0.5 s).
    Duration {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeline: Option<String>,
        target_us: i64,
        #[serde(default = "default_duration_tol_us")]
        tol_us: i64,
    },
    /// The timeline's frame size.
    TimelineFormat {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeline: Option<String>,
        width: u32,
        height: u32,
    },
    /// Every cut on the track (absent: on every track that can carry `kind`, audio for
    /// `crossfade` and video for `dissolve`) carries a transition of `kind`, `duration_frames`
    /// long (to the nearest frame).
    TransitionAll {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        track: Option<String>,
        kind: String,
        duration_frames: u32,
    },
    /// The caption blocks cover at least `min` (a fraction) of `range`, overlap counted once.
    CaptionCoverage { range: TimeRange, min: f64 },
    /// The caption blocks in `range`, in order and joined by one space, equal `text` after
    /// whitespace normalisation.
    CaptionText { range: TimeRange, text: String },
    /// The text of the item `selector` names equals `text`.
    TextEquals { selector: String, text: String },
    /// The audio gain on `track` inside `range` is below `db` (a parameter, not a measurement).
    GainBelow {
        track: String,
        range: TimeRange,
        db: f64,
    },
    // Over the word table.
    /// The words of `quote` (its `occurrence`-th match, from 1; required when the quote is
    /// ambiguous) are kept.
    WordsKept {
        quote: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        occurrence: Option<u32>,
    },
    /// The words of `quote` are dropped.
    WordsDropped {
        quote: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        occurrence: Option<u32>,
    },
    /// No filler word is kept.
    NoFiller,
    /// At least `min_kept` (a fraction) of `speaker`'s words are kept, and at most `max_others`
    /// of every other speaker's.
    SpeakerKept {
        speaker: String,
        min_kept: f64,
        max_others: f64,
    },
    // Over injected inputs (Decision 16).
    /// Every caption block was measured and none overflows; an unmeasured block fails.
    NoOverflow {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        range: Option<TimeRange>,
    },
    /// Nothing differs from the project after setup but changes of `kinds`: item kinds
    /// (`clip`, `graphic`, ...), `gain`, `effect`, `transition`, `track`, `timelineAdded`,
    /// `timeline`, `marker`, `asset`, `style`, `font`, `bin` or `project` (`checks_diff.rs`).
    /// With `range` (on the main timeline; `gain` must be listed), a `gain` change counts only
    /// where it is heard inside the range: the main timeline's audio outside it must be as after
    /// setup, and a track's gain or another timeline's gain counts as outside any range.
    UnchangedExcept {
        kinds: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        range: Option<TimeRange>,
    },
    /// The only transaction the session undid is the one labelled `label`. Unused by any task:
    /// `fin undo` takes back only the session's own latest edits, so no session can undo a
    /// setup edit; `matchesReplay` scores the state instead.
    OnlyUndone { label: String },
    /// The final snapshot shows no change from the setup replayed without the line labelled
    /// `without` (`replays.json`, which the runner builds on a scratch project): none of
    /// `unchangedExcept`'s change kinds, split pieces merged, whatever edits got it there.
    MatchesReplay { without: String },
}

/// One scored statement about the final state. `required` checks decide `success`; the others
/// are reported only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub id: String,
    pub required: bool,
    pub pred: Pred,
}

/// `task.json` v1 (Decision 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvalTask {
    /// The format version; only 1 is read.
    pub v: u32,
    pub id: String,
    pub title: String,
    pub kind: TaskKind,
    /// One sentence naming the failure mode the task exists to catch; the report prints it beside
    /// a failure. Required and not blank.
    pub catches: String,
    pub brief: String,
    pub fixtures: Vec<FixtureUse>,
    /// `fin` argv lines run on a fresh project before the session; each must exit 0.
    pub setup: Vec<Vec<String>>,
    pub mode: String,
    pub role: String,
    pub budget: TaskBudget,
    #[serde(default)]
    pub approvals: ApprovalPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<WordSource>,
    pub checks: Vec<Check>,
    /// A `reference.json` beside the task (mechanical source-time ranges only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// What must exist for the task to run (`"8C"`); unmet needs skip it, never fail it.
    #[serde(default)]
    pub needs: Vec<String>,
    /// Font catalog entries (`crates/fin-fonts/catalog/catalog.json` ids) whose pinned files the
    /// runner copies from the fixture cache into the eval server's font cache before it starts,
    /// so the task's captions are measured (the server never fetches a font). A file missing
    /// from the fixture cache skips the task, as a missing fixture does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fonts: Vec<String>,
    /// The scripted solution: `fin` argv lines the `fake` harness runs (Decision 3).
    pub oracle: Vec<Vec<String>>,
}

impl EvalTask {
    /// Parses and validates a `task.json`.
    pub fn from_json(text: &str) -> Result<Self, TaskError> {
        let task: EvalTask = serde_json::from_str(text).map_err(TaskError::Parse)?;
        task.validate()?;
        Ok(task)
    }

    /// The rules serde cannot say: the version, `catches` not being blank, and a check list
    /// that can decide `success` (not empty, one check `required` at least, ids unique), and
    /// each `matchesReplay` label carried by exactly one setup line.
    pub fn validate(&self) -> Result<(), TaskError> {
        if self.v != TASK_VERSION {
            return Err(TaskError::Invalid(format!(
                "unsupported task version {} (this harness reads version {TASK_VERSION})",
                self.v
            )));
        }
        if self.catches.trim().is_empty() {
            return Err(TaskError::Invalid(
                "`catches` must name the failure mode the task exists to catch (one non-blank sentence)"
                    .into(),
            ));
        }
        if self.checks.is_empty() {
            return Err(TaskError::Invalid(
                "`checks` is empty: a task needs at least one required check".into(),
            ));
        }
        if !self.checks.iter().any(|c| c.required) {
            return Err(TaskError::Invalid(
                "no check is `required: true`, so success could never fail".into(),
            ));
        }
        let mut fonts = std::collections::BTreeSet::new();
        for f in &self.fonts {
            let plain = !f.is_empty()
                && f.len() <= 64
                && f.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
            if !plain {
                return Err(TaskError::Invalid(format!(
                    "font {f:?} is not a catalog entry id ([a-z0-9-], at most 64)"
                )));
            }
            if !fonts.insert(f.as_str()) {
                return Err(TaskError::Invalid(format!("font {f:?} is named twice")));
            }
        }
        let mut labels: std::collections::BTreeMap<&str, usize> = Default::default();
        for l in self
            .setup
            .iter()
            .filter(|l| l.first().is_some_and(|f| f == "--label"))
            .filter_map(|l| l.get(1))
        {
            *labels.entry(l.as_str()).or_default() += 1;
        }
        let mut seen = std::collections::BTreeSet::new();
        for c in &self.checks {
            if let Pred::MatchesReplay { without } = &c.pred {
                match labels.get(without.as_str()).copied().unwrap_or(0) {
                    1 => {}
                    0 => {
                        return Err(TaskError::Invalid(format!(
                            "check {:?}: no setup line carries `--label {without}`, so there is nothing to replay without",
                            c.id
                        )));
                    }
                    n => {
                        return Err(TaskError::Invalid(format!(
                            "check {:?}: {n} setup lines carry `--label {without}`; a replay leaves out exactly one",
                            c.id
                        )));
                    }
                }
            }
            if !seen.insert(c.id.as_str()) {
                return Err(TaskError::Invalid(format!(
                    "check id {:?} is used twice; check ids must be unique",
                    c.id
                )));
            }
        }
        Ok(())
    }
}

/// One check's verdict, with the reason a failure is printed with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckResult {
    pub id: String,
    pub required: bool,
    pub pass: bool,
    pub reason: String,
}

/// Word keep precision, recall and F1 (Decision 8).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Prf {
    pub precision: f64,
    pub recall: f64,
    pub f1: f64,
}

/// Process metrics read from the run record (Decision 9); counts and codes, never content.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Process {
    /// Every required check passed (the same value as [`Score::success`]).
    pub success: bool,
    pub model_calls: u64,
    pub tool_calls: u64,
    /// `fin` error codes the session met, with their counts.
    pub fin_errors: BTreeMap<String, u64>,
    /// The same `fin` command run right after a failed one.
    pub retries: u64,
    /// The session's own undo or revert outcomes.
    pub undos: u64,
    pub tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_basis: Option<String>,
    pub wall_ms: u64,
    pub approvals_asked: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
    /// The session or its last run was stopped by a per-session cap (`process::BUDGET_STOP_CODES`).
    pub budget_stop: bool,
    /// A plan or rate limit stopped the session (`process::plan_limit`): the result is `infra`
    /// and the subscription guard stops that CLI. Written only when set.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plan_limit: bool,
}

/// Whether a result counts: `infra` (the provider, the server or the setup failed, Decision 10)
/// and `skipped` (unmet needs) are never task failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ResultStatus {
    Ok,
    Infra,
    Skipped,
}

/// The result of scoring one run of one task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Score {
    pub task: String,
    pub checks: Vec<CheckResult>,
    /// Every required check passed.
    pub success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word_f1: Option<Prf>,
    pub process: Process,
    pub status: ResultStatus,
}

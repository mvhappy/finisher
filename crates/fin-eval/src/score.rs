//! `fin-eval score`: one run's files in, one [`Score`] out (plan 7H Task 5).
//!
//! The runner (`packages/eval`) writes the task, the final snapshot, the injected inputs
//! (Decision 16) and the run record beside each other and calls the binary. A result the
//! record marks `infra` is not scored (the agent did not get to edit), so it needs no
//! snapshot. A task error (a check that is itself wrong, an unreadable file) is an `Err`, not
//! a failed score.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use fin_core::Project;
use serde::de::DeserializeOwned;

use crate::checks::score_state;
use crate::checks_inputs::{HistoryInput, Inputs, LayoutsInput, ReplaysInput, SetupInput};
use crate::process::{RunRecord, process, status};
use crate::task::{CheckResult, EvalTask, ResultStatus, Score};
use crate::words::{Reference, WordTable};

/// The files of one run. Only `task` and `record` are always needed; `snapshot` is needed
/// unless the record is infra.
#[derive(Debug, Default, Clone)]
pub struct ScoreFiles {
    pub task: PathBuf,
    pub snapshot: Option<PathBuf>,
    pub setup: Option<PathBuf>,
    pub words: Option<PathBuf>,
    pub layouts: Option<PathBuf>,
    pub history: Option<PathBuf>,
    pub replays: Option<PathBuf>,
    pub record: PathBuf,
    pub reference: Option<PathBuf>,
}

/// Why a run could not be scored (never the agent's fault), by what is wrong.
#[derive(Debug)]
pub enum ScoreError {
    /// The task or one of its checks is wrong (exit 1).
    Task(String),
    /// The command line is incomplete (exit 2).
    Usage(String),
    /// An input file is missing, unreadable or malformed (exit 3).
    Input(String),
}

impl ScoreError {
    /// The exit code `fin-eval` ends with: 1 task, 2 usage, 3 input.
    pub fn exit_code(&self) -> u8 {
        match self {
            ScoreError::Task(_) => 1,
            ScoreError::Usage(_) => 2,
            ScoreError::Input(_) => 3,
        }
    }
}

impl fmt::Display for ScoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (ScoreError::Task(m) | ScoreError::Usage(m) | ScoreError::Input(m)) = self;
        f.write_str(m)
    }
}

impl std::error::Error for ScoreError {}

fn read(path: &Path) -> Result<String, ScoreError> {
    fs::read_to_string(path).map_err(|e| ScoreError::Input(format!("{}: {e}", path.display())))
}

fn json<T: DeserializeOwned>(path: &Path) -> Result<T, ScoreError> {
    serde_json::from_str(&read(path)?)
        .map_err(|e| ScoreError::Input(format!("{}: {e}", path.display())))
}

fn json_opt<T: DeserializeOwned>(path: &Option<PathBuf>) -> Result<Option<T>, ScoreError> {
    path.as_deref().map(json).transpose()
}

/// Scores the run the files describe.
pub fn score_files(files: &ScoreFiles) -> Result<Score, ScoreError> {
    let task = EvalTask::from_json(&read(&files.task)?)
        .map_err(|e| ScoreError::Task(format!("{}: {e}", files.task.display())))?;
    let record = RunRecord::from_json(&read(&files.record)?)
        .map_err(|e| ScoreError::Input(format!("{}: {e}", files.record.display())))?;
    if status(&record) == ResultStatus::Infra {
        return Ok(Score {
            task: task.id,
            checks: Vec::new(),
            success: false,
            word_f1: None,
            process: process(&record, false),
            status: ResultStatus::Infra,
        });
    }
    let Some(snapshot_path) = &files.snapshot else {
        return Err(ScoreError::Usage(
            "--snapshot is required unless the record is infra".into(),
        ));
    };
    let snapshot: Project = json(snapshot_path)?;
    let setup: Option<SetupInput> = json_opt(&files.setup)?;
    let words: Option<WordTable> = json_opt(&files.words)?;
    let layouts: Option<LayoutsInput> = json_opt(&files.layouts)?;
    let history: Option<HistoryInput> = json_opt(&files.history)?;
    let replays: Option<ReplaysInput> = json_opt(&files.replays)?;
    let reference: Option<Reference> = json_opt(&files.reference)?;
    let inputs = Inputs {
        snapshot: &snapshot,
        setup: setup.as_ref(),
        words: words.as_deref(),
        layouts: layouts.as_ref(),
        history: history.as_ref(),
        replays: replays.as_ref(),
    };
    let state = score_state(&task, &inputs, reference.as_ref())
        .map_err(|e| ScoreError::Task(e.to_string()))?;
    let mut checks = state.checks;
    // The score has no field for "the reference could not be applied"; an optional failed check
    // carries it to the report without touching `success`.
    if let Some(reason) = state.word_f1_error {
        checks.push(CheckResult {
            id: "word-f1".into(),
            required: false,
            pass: false,
            reason,
        });
    }
    Ok(Score {
        task: task.id,
        checks,
        success: state.success,
        word_f1: state.word_f1,
        process: process(&record, state.success),
        status: ResultStatus::Ok,
    })
}

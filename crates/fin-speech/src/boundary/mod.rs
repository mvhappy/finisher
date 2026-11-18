//! The learned boundary correction (plan 8C Task 9, Decisions 24–25; arch §27.4 S6b): the
//! features of a word's raw CTC start or end ([`features`]), the gradient-boosted tree evaluator
//! that turns them into a millisecond offset ([`gbt`]), and the start and end rules that decide
//! which offset a word's boundary takes ([`rules`]).
//!
//! **Flow.** Task 8's [`crate::ctc::align_chunk`] gives each aligned word a raw span (its first
//! letter frame's start to its last letter frame's end). For each boundary, [`features::extract`]
//! reads the CTC blank probabilities around it, the band energies of the chunk's log-mel frames
//! and their steepest edge, the pauses to the neighbouring words, the letters at the boundary
//! and the word's length, as [`features::FEATURE_COUNT`] named `f32` values. A boundary model
//! ([`gbt::Model`], `boundary-start-v1.bin` and, if Task 25 selects it, `boundary-end-v1.bin`)
//! sums its trees' leaves over those values into an offset; [`rules::apply`] adds it (or not,
//! per [`rules::EndRule`]) and keeps the word inside its chunk and never inverted.
//!
//! **Training (Task 24).** The models are trained against exactly these features: the training
//! tool dumps them through [`features::extract`] (so the `f32` values it learns from are the
//! ones this crate computes), and the converted file names [`features::FEATURE_SET_HASH`], which
//! [`gbt::Model::parse`] checks. A change to any feature's definition renames the set (a new
//! `v<n>` in [`features::FEATURE_SET_TAG`]) so an old model is refused, not mis-read.
//!
//! **Determinism (A0).** Features sum in `f64` in a fixed order (bins, then frames) and round to
//! `f32` once; the evaluator compares `f32` with `f32` and sums leaves in `f64` in tree storage
//! order; offsets round half away from zero (`libm::round`). Times are integer ms.

pub mod features;
pub mod gbt;
pub mod rules;

/// Which end of a word a feature vector, a model or a rule is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Boundary {
    /// The word's start: its first letter frame's start.
    Start,
    /// The word's end: its last letter frame's end.
    End,
}

impl Boundary {
    /// The byte a boundary model file stores for its target (Decision 25).
    pub fn code(self) -> u8 {
        match self {
            Boundary::Start => 0,
            Boundary::End => 1,
        }
    }

    /// The boundary a model file's target byte names.
    pub fn from_code(code: u8) -> Option<Boundary> {
        match code {
            0 => Some(Boundary::Start),
            1 => Some(Boundary::End),
            _ => None,
        }
    }
}

/// `ANALYSIS_FAILED {stage: "boundary"}`.
fn failed(message: impl Into<String>) -> fin_core::CoreError {
    fin_core::CoreError::new("ANALYSIS_FAILED", format!("boundary: {}", message.into()))
        .with_detail("stage", "boundary")
}

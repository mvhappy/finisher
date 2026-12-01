//! The eval harness's scorers (sub-project 7H; plan Decisions 1, 7, 9).
//!
//! A dev crate: never shipped, linking `fin-core` only (`scripts/check-crate-deps.mjs`). It reads
//! a `fin_core::Project` and scores it, and never edits one. Its types are the source of the
//! TypeScript the runner (`packages/eval`) uses: `examples/export_eval_schema.rs` prints their JSON
//! Schema and `packages/eval/scripts/generate.mjs` turns it into `src/generated/eval-types.ts`.

pub mod checks;
pub mod checks_inputs;
pub mod process;
pub mod score;
pub mod task;
pub mod words;

pub use task::{EvalTask, Score, TaskError};

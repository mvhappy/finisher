# arch-343-read-beneath-clippy (#343, dup #344)

Goal: integration clippy `--workspace --all-targets -D warnings` clean again (fin-node
read_beneath dead code in the lib-test build).
Status: cause: `read_beneath` was the one napi export not re-exported from `lib.rs`; napi-derive
  registers nothing under cfg(test), so the lib-test lint saw it unused. Fixed by the
  `pub use read_beneath::{ReadBeneathTask, read_beneath}` its siblings have. No unit test: the
  crate's lib has `test = false` (napi symbols resolve only in Node).
Next step: Codex review, land.
Blockers/questions: none.
Last verification: `cargo clippy -p fin-node --all-targets -- -D warnings` failed before
  (read_beneath never used), clean after; `cargo clippy --workspace --all-targets -- -D
  warnings` clean (2026-11-20).

# sp8c-e20b-run — 8C Task 20b

## Goal
`fin transcript show|cut|keep` start an analysis on a miss; `show --no-wait` prints the job; `fin analysis run`; `MODELS_FETCHING` (exit 5). Plan mode may transcribe but never downloads models (owner, 2026-11-27).

## Status
Done: the review of 840ad0350, the re-check of 554a4f03a and the owner's plan-mode decision are all fixed in the branch. Merged with home/sp4c-edit-breadth at 3bd14d153. Awaiting review and landing.

## Next step
Owner review.

## Blockers/questions
- Base failures, not this branch's (no diff in those crates), left to their lanes:
  - `catalogue_details` `detail_keys_cover_the_catalogue`: `HISTORY_REWOUND.setAside` is not in fin-core's DETAIL_KEYS.
  - fin-errors `job_codes` `every_code_a_job_can_end_with_declares_the_relayed_keys`: INVALID_ARGUMENT (fin-compositor surface.rs).
  - `fin-fix-strings`: the base's two known items only.

## Last verification (2026-11-27, at the head after the owner's plan-mode decision)
- `FIN_REQUIRE_SERVER=1 cargo test -p fin --no-fail-fast`: 951 passed; 1 failed, the base's detail_keys.
- finisherd vitest from the repo root (23 files): 342 passed; 1 failed, fin-fix-strings (base). The files: those importing registry.json, agent-jobs-modes, analysis-run*, analysis-models*.
- pass: finisherd `tsc -p tsconfig.json`.
- pass: `cargo clippy --workspace --all-targets -- -D warnings`.
- pass: `node scripts/gates.mjs` (all 59).
- `cargo test -p fin-errors`: 13 passed; 1 failed, job_codes INVALID_ARGUMENT (base). raised.rs passes.

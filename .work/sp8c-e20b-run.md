# sp8c-e20b-run — 8C Task 20b

## Goal
`fin transcript show|cut|keep` start an analysis on a miss (`analysis.run`, then read by ref); `show --no-wait` prints the job; `fin analysis run`; `MODELS_FETCHING` (owner decision 2026-11-27, exit 5).

## Status
Done, with the review of 840ad0350 fixed (B1, B2, O1–O3); merged with home/sp4c-edit-breadth at ca7a9f8e1; plan's 20b note updated. Awaiting review and landing.

## Next step
Owner review.

## Blockers/questions
- `catalogue_details` `detail_keys_cover_the_catalogue` fails: `HISTORY_REWOUND.setAside` (base commit 54e30f9a2, another lane) is not in fin-core's DETAIL_KEYS. Not this branch's change; left to its lane.

## Last verification (2026-11-27, head after the merge with ca7a9f8e1)
- `FIN_REQUIRE_SERVER=1 cargo test -p fin --no-fail-fast`: 948 passed; 1 failed, `detail_keys_cover_the_catalogue` (from the base, see above).
- finisherd vitest from the repo root (14 files that read registry.json, incl. agent-command-of and fin-fix-strings): 267 passed, 1 failed. The failure is fin-fix-strings, showing only the base's 2 known items (fin analysis analyzers, fin library lookup) and nothing from this branch.
- pass: finisherd `tsc -p tsconfig.json`.
- pass: `cargo clippy --workspace --all-targets -- -D warnings`.
- pass: `node scripts/gates.mjs` (all 59).
- pass: `cargo test -p fin-errors`, `raised.rs` included (it now passes on this merge).

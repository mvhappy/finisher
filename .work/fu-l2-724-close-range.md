# fu-l2-724-close-range

Goal: #724 — `track.closeRange` (+ internal `track.openRange`), schema 10 → 11 (breaking), rebase
and seen-rev rules per lane C, and `paper_edit` closing ranges instead of the stand-in clip.

Status: builder review and lane C review fixed; integration (sp4c-edit-breadth) merged in,
oracle ported onto #726's ripple module. Awaiting lane C re-check. Not merged.

Next step: lane C re-check. At landing, move the skew client pin to the landing merge's first
parent (`node scripts/check-skew-pin.mjs --mainline`), and re-check integration's
REAL_SCHEMA_VERSION (10 at the merge; if it moved, take the next number). #746 also touches
seen_judge.rs and the oracle: whichever lands second re-merges.

Blockers/questions: none.

Last verification (post-merge 0af1432c5): cargo test fin-core, fin-store, fin-plugin-api,
fin-wasm, fin (test-hooks, server tests run) pass; clippy -D warnings, fmt, skew pin/features
checks pass; gates run before push.

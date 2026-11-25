# fu-723a-cut

## Goal
#723 cause A (mixed 145, 152, 184; put-back 103): a write placed at a cut whose transition
another author removed before the base passed. `seen_reads::At::cut` reads the transition at
the cut; a differing cut is `MOVED_SINCE_SEEN`, `since.changes` naming his transition
changes on the track. Stacked on `fu-723b-readback` (B); `fu-723c-own-frame` (C) is on it.

## Status
- Judge: `At::cut`, `seen_pos::geometry(.., cut)`; spec sp4 §4.3 note amended.
- Tests in `tests/seen_oracle/cases_723.rs`: the four seeds, the reason and changes, the
  after-base `REMOVED` control, another cut passes, a re-parameterised transition stays
  `CHANGED_SINCE_SEEN`, the linked-move history and its control.
- No pinned reason in fin, fin-wasm or finisherd meets a transition (searched).

## Next step
Review; merge after `fu-723b-readback`.

## Blockers/questions
- Owner to confirm the §4.3 amendment (design judge ruled it; owner asked to confirm only).

## Last verification
- Sweep, release, seeds 1-200 at 4096 cases, four runners: fails only placement 57, 198
  (cause C); the four A seeds cleared, none added.
- `cargo test -p fin-core`, `cargo test -p fin-store --test seen_rev`, clippy `-D warnings`
  on fin-core and `node scripts/gates.mjs` (56 of 56) pass, 2026-11-25.

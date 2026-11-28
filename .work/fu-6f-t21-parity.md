# fu-6f-t21-parity — 6F Task 21, browser parity suites (#809)

## Goal
T1, T0 and sampling-rule parity in the browser (`harness t1 sampling`); handed back for review, not merged.

## Status
- Review round 1 fixed (B1, S1, optional 1–3); re-check nits fixed; integration merged again; As-built note under Task 21 updated.

## Next step
- Land into integration (re-check passed).

## Blockers/questions
- none

## Last verification
- After the second merge of integration: `harness t1 sampling` 15 passed (3 shells, `sampling_skip_fails_where_required` included); `cargo test -p fin-compositor --test corpus_layers` 2 passed; `node scripts/gates.mjs` all 59 passed.
- The mise `node` shim drops `~/.cargo/bin` from PATH on this host: run builds with `PATH=$HOME/.cargo/bin:$PATH`.

# xcut-t7-media-kinds

## Goal
Arch-registries plan Task 7 (#230): one descriptor per media job kind, generated kind tables.

## Status
- Step 1 pins committed (fin-node kinds_pin with/without test-hooks, fin-core job_kinds_pin).
- fin-media -> fin-jobs edge refused by check-crate-deps (fin-wasm, fin-audio): fallback design.

## Next step
- Step 2: emitter tests (scripts/registries/media-kinds.test.mjs).

## Blockers/questions
- None.

## Last verification
- cargo test -p fin-core --test events job_kinds_pin; cargo test -p fin-node [--features test-hooks] --test kinds_pin: pass.

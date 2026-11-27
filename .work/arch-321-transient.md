# arch-321-transient

## Goal
Arch D50 client-additions plan Task 6, the Rust half (#321): transient overlays for drags in
the WASM core (`setTransient`/`clearTransient`), drawn by frames and audio, never sent.

## Status
- Core, bindings, tests, spec note and plan ticks committed; review findings (independent Opus
  review of the first commit) fixed in the follow-up commit; awaiting merge into integration.

## Next step
- Merge into the integration branch (not done here).

## Blockers/questions
- The TypeScript half (`packages/preview/src/session/pending.ts`) is deferred to Task 5, which
  creates that file.

## Last verification
- `cargo test -p fin-wasm`, `cargo clippy -p fin-wasm --all-targets -- -D warnings`,
  `cargo fmt --check`, `node scripts/build-wasm.mjs`, `node crates/fin-wasm/tests/node/t0.mjs`,
  `cargo test -p fin-errors`, `pnpm gates`: all pass after the review fixes.

# ts14-napi-copy

## Goal
build:test skips napi's hashing copy of an unchanged addon: same cargo build napi runs, copy only on size/mtime change (stamp), unique temp names (also copy-workers.mjs).

## Status
- Implemented: packages/fin-node/scripts/addon-copy.mjs, build-test.mjs, copy-workers.mjs, .gitignore; unit tests scripts/fin-node-addon-copy.test.mjs.
- napi 3.10.9 (DEBUG=napi:*) ran `cargo build --features test-hooks --target x86_64-unknown-linux-gnu --release --manifest-path ../../crates/fin-node/Cargo.toml`, "Set envs" empty (no typedef: napi-derive lacks type-def; no linker for gnu hosts). The new path runs exactly that.
- Warm tree, old/new interleaved 3x: 0 crates compiled both directions.

## Next step
Owed, to run on a non-merge-queue machine (builds paused on pc-worker by owner decision):
- Warm build:test 3x each, old vs new, interleaved, with load (partial numbers below are from a loaded host, not final).
- Single-file vitest 2x each, old vs new (apps/finisherd/test/agent-codex-known-safe.test.ts); old = HEAD~ build-test.mjs.
- After-side run after a fin-core comment edit (then revert): addon must be copied, stamp updated.
- node --test scripts/land-check-rerun.test.mjs; node scripts/gates.mjs.

## Blockers/questions
- macOS and Windows names are mapped from napi's code, never run.

## Last verification
- node --test scripts/fin-node-addon-copy.test.mjs: 7 pass.
- Partial, load ~20 on 14 cores: build:test old 6.9/8.4/8.3 s, new (with copy, after old) 0.82/1.22/1.24 s, new (no copy) 0.78/0.76/0.72 s; 0 compiled every run.
- One warm-up vitest run (new path, cold fresh-bins) passed 3/3.

# sp6b2-c (6B-2 Batch C: Tasks 9 and 10)

Goal: Task 9 (libvpx VP9 decode on Linux), then Task 10 (Linux probe rows and codecPlugin guidance).
Plan: docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md (revision 4).

Status: Task 9 done (7e079c39). Task 10 committed UNVERIFIED (a0550e38). Stopped 09:10 CET on 11-19 before any step below started (host reassigned); nothing run since.
Next step 1: pnpm --filter @finisher/core-types generate (Batch::B6b2 removed); commit the regenerated TS. Heavy commands: flock -o, half cores, --no-fail-fast, $HOME/.cargo/bin first in PATH.
Next step 2: cargo test -p fin-codecs --features testing --test probe; -p fin-media --test caps_v2 --test export_choose; -p fin-workers (caps unit test, media_diag).
Next step 3: cargo fmt --check, clippy (fin-vpx-sys fin-codecs fin-media fin-workers, --all-targets -D warnings), node scripts/gates.mjs, pnpm test:gates, typecheck; follow-up fix commit.
Not run here: crates/fin/tests/cli_look_online.rs (FIN_GPU=software FIN_REQUIRE_GPU=1) and finisherd media-look/media-proxy vitest (--maxWorkers=$H); edited to codecPlugin, need a real run.
Blockers/questions: none. aarch64 libvpx config generated with a host-gcc stand-in; not built or tested.
Last verification: Task 9: fin-codecs/fin-vpx-sys tests, clippy, gates 42/42, TSan (no libvpx report). Task 10: proxy-lib.test.mjs 7/7 only.
Note: integration has check-eval-fixtures.mjs refusing committed media (the VP9 vectors); owner decides, not this branch.

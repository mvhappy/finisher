# sp6b2-c (6B-2 Batch C: Tasks 9 and 10)

Goal: Task 9 (libvpx VP9 decode on Linux), then Task 10 (Linux probe rows and codecPlugin guidance).
Plan: docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md (revision 4).

Status: Task 9 done (7e079c39). Task 10 committed UNVERIFIED (paused for the 22:30 window; heavy slots busy since 19:10).
Next step 1: pnpm --filter @finisher/core-types generate (Batch::B6b2 removed); commit the regenerated TS.
Next step 2: cargo test -p fin-codecs --features testing --test probe; -p fin-media --test caps_v2 --test export_choose; -p fin-workers (caps unit test, media_diag).
Next step 3: cargo fmt --check, clippy (fin-vpx-sys fin-codecs fin-media fin-workers, --all-targets -D warnings), node scripts/gates.mjs, pnpm test:gates, typecheck; follow-up fix commit.
Not run here: crates/fin/tests/cli_look_online.rs and finisherd media-look live expectations (edited to codecPlugin; need a real run).
Blockers/questions: none. aarch64 libvpx config generated with a host-gcc stand-in; not built or tested.
Last verification: Task 9: fin-codecs/fin-vpx-sys tests, clippy, gates 42/42, TSan (no libvpx report). Task 10: proxy-lib.test.mjs 7/7 only.

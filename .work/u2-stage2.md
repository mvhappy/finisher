# u2-stage2

Goal: U2 stage 2 (#215): per-branch logs, the orphan rule, subtree scope, branch authority, one format 4, privacy.
Plan: docs/superpowers/plans/2026-11-25-u2-stage2-branch-logs.md. Spec: sp4 §4.9 as amended 2026-11-25.

Status: model-owner review applied. Merged with integration at 3be417280 (sp4c-edit-breadth 32550bb40, #777 fix included); conflicts in rebase/seen.rs (#760 own copies + branch records as frames), import/report.rs and status/mod.rs (DISCONNECTED, #762, a project reason above the subtree ones), generated files via regen. Two follow-up test commits after the merge.
Next step: P3b runs on this head, Linux and Windows (each: own CARGO_TARGET_DIR outside the checkout, `df -h` first, `pnpm install && pnpm --filter @finisher/fin-node build && pnpm --filter @finisher/fin-node build:test`):
- `FIN_REQUIRE_SERVER=1 cargo test -p fin-core -p fin-store -p fin -p fin-store-xhost`; `cargo test --workspace --no-fail-fast`; `cargo clippy --workspace --all-targets -- -D warnings`; `pnpm gates`.
- No full `pnpm test` and no `pnpm e2e` there (macOS covers those). Never run gates or another cargo build concurrently with the tests in one target dir (it rebuilds `fin` without test-hooks).
- Classify each failure against the macOS list below: stage-2-caused goes to lane E (fixed here); base: comment on its existing issue (`gt issue list -S`); no new issues for this branch.
Then lane E lands `merge: u2-stage2 (#215) into sp4c-edit-breadth` after re-merging integration.
Blockers/questions: owner: the §4.8 NAS history row cannot run (no NAS share mounted on worker1 or the PC): run it elsewhere, or land without it?
Last verification (macOS, at ecdf27e7a):
- cargo build --workspace ok; clippy --workspace --all-targets -D warnings clean; pnpm gates 57/57; check-generated-types ok.
- `FIN_REQUIRE_SERVER=1 cargo test -p fin-core -p fin-store -p fin -p fin-store-xhost`: 3747 passed, 2 failed, both base (they fail on integration too): fin client a_held_answer_outlives_the_ordinary_read_timeout (#779); fin-store folder_io_gate no_new_direct_folder_io (#762 split reconnect into try_reconnect, the gate's ALLOWED still names reconnect; no issue).
- pnpm e2e: all scenarios PASS (paper edit SKIP by design).
- pnpm test: 7889 passed, 3 failed, base (files identical to integration): agent-jobs-modes plan_session jobs.get INVALID_REQUEST (#775 closed, still fails); media-pcm worker_death_retry timeout under load (#84); fin-node library.test libraryCanonicalRoot on darwin (a lower-case temp dir name equals its key; no issue).
- At the disconnect fix: `cargo test -p fin-store` 1250 passed, 0 failed (new `a_disconnected_status_lists_every_branch_as_read_only_disconnected`; folder_io_gate ALLOWED now names `try_reconnect`); clippy fin-store -D warnings clean.

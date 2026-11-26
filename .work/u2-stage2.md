# u2-stage2

Goal: U2 stage 2 (#215): per-branch logs, the orphan rule, subtree scope, branch authority, one format 4, privacy.
Plan: docs/superpowers/plans/2026-11-25-u2-stage2-branch-logs.md. Spec: sp4 §4.9 as amended 2026-11-25.

Status: merged with integration at 39833c6ad (sp4c-edit-breadth bbc438184; earlier merges 23786f854, adaca8238). Merge fixes: BranchReadOnly derives Deserialize and denies unknown keys, log atHead/sourceAt typed as stored LogPos (#740); the migrations test keeps (13, 13) under #637's message; one try_reconnect pair in folder_io_gate; commands/mod.rs back to 600 lines.
Next step: P3b reruns on this head, Linux and Windows (each: own CARGO_TARGET_DIR outside the checkout, `df -h` first, `pnpm install && pnpm --filter @finisher/fin-node build && pnpm --filter @finisher/fin-node build:test`):
- `FIN_REQUIRE_SERVER=1 cargo test -p fin-core -p fin-store -p fin -p fin-store-xhost`; `cargo test --workspace --no-fail-fast`; `cargo clippy --workspace --all-targets -- -D warnings`; `pnpm gates`.
- No full `pnpm test` and no `pnpm e2e` there (macOS covers those). Never run gates or another cargo build concurrently with the tests in one target dir (it rebuilds `fin` without test-hooks).
- Classify each failure against the macOS list below: stage-2-caused goes to lane E (fixed here); base: comment on its existing issue (`gt issue list -S`); no new issues for this branch.
Then lane E lands `merge: u2-stage2 (#215) into sp4c-edit-breadth` after re-merging integration.
Blockers/questions: owner: the §4.8 NAS history row cannot run (no NAS share mounted on worker1 or the PC): run it elsewhere, or land without it?
Last verification (macOS, at 39833c6ad):
- fin-node build and build:test ok; cargo build --workspace ok; clippy --workspace --all-targets -D warnings clean; pnpm gates 57/57; check-generated-types ok.
- `FIN_REQUIRE_SERVER=1 cargo test -p fin-core -p fin-store -p fin -p fin-store-xhost`: 3755 passed, 0 failed.
- pnpm e2e: every scenario PASS (paper edit SKIP by design) except render, base: e2e/render.mjs compares the H.264 report's `video.encoder`, renamed `encoderName` by #771 (no open issue).
- pnpm test: 8017 passed, 1 failed, base flake: agent-path-worker "a pool: a job stuck on a dead mount..." (#530 closed; fails 2 of 3 runs alone; stage 2 touches no path-worker code; no open issue). At bb2ef0858 the full run passed it (8018 passed, 0 failed).

# u2-stage2

Goal: U2 stage 2 (#215): per-branch logs, the orphan rule, subtree scope, branch authority, one format 4, privacy.
Plan: docs/superpowers/plans/2026-11-25-u2-stage2-branch-logs.md. Spec: sp4 §4.9 as amended 2026-11-25.

Status: ready to land from macOS (Batch C review findings fixed; sp4c-edit-breadth merged in up to ea2f3e53c).
Next step: P3b's Linux and Windows full sets and the §4.8 NAS history row (below); then lane E merges `merge: u2-stage2 (#215) into sp4c-edit-breadth` after re-merging integration.
Blockers/questions:
- Fable judge (acting model owner, 2026-11-25) reviewing Task 1's record fields (branch parent/appender, branchSet transfer and foreign-archive fields, merge sourceAt) and the seen-rev window change.
- Same judge: should `meta serverIds` (own_hashes) exclude ids from a copy renewal (otherDirectory/otherMachine/sharedId)?
Owed on Linux and on Windows (each: own CARGO_TARGET_DIR outside the checkout, `df -h` first, then `pnpm install && pnpm --filter @finisher/fin-node build && pnpm --filter @finisher/fin-node build:test`):
- `cargo test --workspace --no-fail-fast`; `FIN_REQUIRE_SERVER=1 cargo test -p fin`; `pnpm test`; `pnpm gates`; `pnpm e2e`.
- Classify each failure against the macOS list below. A failure stage 2 caused: report it to lane E (fixed in this branch). A base failure: comment on its existing issue (search `gt issue list -S`); do not file new issues for this branch (it has used its two).
Owed on the NAS (§4.8 history row, one host pair, per-branch logs): build `xhost` per tests/storage-xhost/README.md, mount the SMB share on both hosts, set XHOST_* per the README, then `node tests/storage-xhost/run.mjs history` (5 rounds) and `node tests/storage-xhost/run.mjs history --storage local` (control); raw runs in archive/, the result as one line in sp4 §4.8 (or reported to lane E).
Last verification (macOS, at the merge of ea2f3e53c):
- cargo build --workspace ok; `FIN_REQUIRE_SERVER=1 cargo test -p fin-core -p fin-store -p fin -p fin-store-xhost` ok (3690 tests).
- clippy --workspace --all-targets -D warnings clean; pnpm gates 57/57; check-generated-types ok.
- pnpm e2e: all pass except history step 14 (base, #773).
- pnpm test, all base: core-types generated.test, agent-jobs-modes x1, presence-wire x6 (#775); plugins-commands ops_carry_the_plugins_model_schema (fixed on integration by 4de6fbb8b); under load (avg 18-27): media-proxy x3, media-look-proxy x1 (encoder stopped, #84), workspace-watch quiet_period (once, passes alone).

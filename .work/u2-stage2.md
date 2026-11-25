# u2-stage2

Goal: U2 stage 2 (#215): per-branch logs, the orphan rule, subtree scope, branch authority, one format 4, privacy.
Plan: docs/superpowers/plans/2026-11-25-u2-stage2-branch-logs.md. Spec: sp4 §4.9 as amended 2026-11-25.

Status: ready to land from macOS. Batch C review findings fixed (571a6eb2d, 62d0fb0f3); sp4c-edit-breadth merged in up to ea2f3e53c (#774's clippy fix included).
Next step: the Linux and Windows full sets, then merge `merge: u2-stage2 (#215) into sp4c-edit-breadth`.
Blockers/questions:
- Owner decision pending: a server data copied from another server keeps the original id in `meta serverIds`, so `own_hashes` treats the original's segments as its own (import `exported`, origin local, compaction cleanup); should ids from a copy renewal (otherDirectory/otherMachine/sharedId) be excluded?
- Coordinate Task 1's record fields and the seen-rev window change with lane C (model owner) before merging the stage.
- Not done: the §4.8 `history` row on a NAS host pair (needs the NAS).
Owed on Linux and on Windows (each: own CARGO_TARGET_DIR outside the checkout, `df -h` first, then `pnpm install && pnpm --filter @finisher/fin-node build && pnpm --filter @finisher/fin-node build:test`):
- `cargo test --workspace --no-fail-fast`; `FIN_REQUIRE_SERVER=1 cargo test -p fin`; `pnpm test`; `pnpm gates`; `pnpm e2e`.
- Classify each failure against the macOS list below; a new one: check it on `home/sp4c-edit-breadth`, file a Gitea issue if untracked.
Last verification (macOS, at the merge of ea2f3e53c):
- cargo build --workspace ok; `FIN_REQUIRE_SERVER=1 cargo test -p fin-core -p fin-store -p fin -p fin-store-xhost` ok (3690 tests).
- clippy --workspace --all-targets -D warnings clean; pnpm gates 57/57; check-generated-types ok.
- pnpm e2e: plugin-code, subagents pass; history fails at step 14, base (#773).
- pnpm test, all base: core-types generated.test, agent-jobs-modes x1, presence-wire x6 (#775); plugins-commands ops_carry_the_plugins_model_schema (expects /rebuild/ for a newer schema; untracked, reported); under load (avg 18-27): media-proxy x3, media-look-proxy x1 (encoder stopped, #84), workspace-watch quiet_period (passes alone).

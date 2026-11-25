# u2-stage2

Goal: U2 stage 2 (#215): per-branch logs, the orphan rule, subtree scope, branch authority, one format 4, privacy.
Plan: docs/superpowers/plans/2026-11-25-u2-stage2-branch-logs.md (Batch A = Tasks 0, 1 and the flip; B = 5-9 as amended; C = 10-11). Spec: sp4 §4.9 as amended 2026-11-25.

Status: Batches A, B and C built; spec §4.9 marked as built. sp4c-edit-breadth 99a97dcdd merged in (3d61f10c4); the base has moved on since (55 commits, among them #683's a91915174).
Next step: a fresh review of Batch C (Tasks 10-11) and of the merge's resolutions (below), then the Linux and Windows full sets, then merge `merge: u2-stage2 (#215) into sp4c-edit-breadth`.
Merge resolutions to review:
- Write guard order: subtree, REMOTE_OWNER, lease, branch guard, CATCHING_UP (#578), partial; branch create refuses a scoped, catching-up or partial parent (fork source).
- `fin log` shows a link's `at` ({seq, hash}) as `atHead`: `at` is a string in other fin outputs (#571 one type per key). The record keeps `at`.
- `fin server reset-id` is the registry feature module `registry/server.rs` (ord 955).
- Rebuild ports: earlier server ids noted in `rebuild/build.rs`; `authority::ensure` in `Store::reconnect`.
Blockers/questions:
- Owner decision pending: a server data copied from another server keeps the original id in `meta serverIds`, so `own_hashes` treats the original's segments as its own (import `exported`, origin local, compaction cleanup); should ids from a copy renewal (otherDirectory/otherMachine/sharedId) be excluded?
- Coordinate Task 1's record fields and the seen-rev window change with lane C (model owner) before merging the stage.
- fin server reset-id: finisherd's checkMoved treats renewed "reset" like the other renewals (marks the environment moved when other ids ran it); confirm that is wanted.
- Not done: the §4.8 `history` row on a NAS host pair (needs the NAS).
Owed on Linux and on Windows (each: own CARGO_TARGET_DIR outside the checkout, `df -h` first, then `pnpm install && pnpm --filter @finisher/fin-node build && pnpm --filter @finisher/fin-node build:test`):
- `cargo test --workspace --no-fail-fast`; `FIN_REQUIRE_SERVER=1 cargo test -p fin`; `pnpm test`; `pnpm gates`; `pnpm e2e`.
- Classify each failure against the macOS list below; a new one: check it on `home/sp4c-edit-breadth`, file a Gitea issue if untracked.
Last verification (macOS, at the merge plus f9c289adb):
- cargo build --workspace ok; `FIN_REQUIRE_SERVER=1 cargo test -p fin-core -p fin-store -p fin -p fin-store-xhost` ok (3675 tests, after the two test fixes).
- clippy -D warnings: clean but two base findings (#774: fin-vpx-sys, fin-wasm).
- pnpm gates 57/57; check-generated-types ok.
- pnpm e2e: plugin-code, subagents pass; history fails at step 14, the same on the base alone (#773).
- pnpm test: 9 failures, all base: plugin-sdk index.test (#683, fixed on the newer base); core-types generated.test, agent-jobs-modes x1, presence-wire x6 (#775).

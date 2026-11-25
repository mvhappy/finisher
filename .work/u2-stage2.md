# u2-stage2

Goal: U2 stage 2 (#215): per-branch logs, the orphan rule, subtree scope, branch authority, one format 4, privacy.
Plan: docs/superpowers/plans/2026-11-25-u2-stage2-branch-logs.md (Batch A = Tasks 0, 1 and the flip; B = 5-9 as amended; C = 10-11). Spec: sp4 §4.9 as amended 2026-11-25.

Status: Batches A, B and C built; spec §4.9 marked as built. The macOS full set ran (below).
Next step: a fresh review of Batch C (Tasks 10-11), then the Linux and Windows full sets, then merge `merge: u2-stage2 (#215) into sp4c-edit-breadth`.
Blockers/questions:
- Owner decision pending: a server data copied from another server keeps the original id in `meta serverIds`, so `own_hashes` treats the original's segments as its own (import `exported`, origin local, compaction cleanup); should ids from a copy renewal (otherDirectory/otherMachine/sharedId) be excluded?
- Coordinate Task 1's record fields and the seen-rev window change with lane C (model owner) before merging the stage.
- fin server reset-id: finisherd's checkMoved treats renewed "reset" like the other renewals (marks the environment moved when other ids ran it); confirm that is wanted.
- Not done: the §4.8 `history` row on a NAS host pair (needs the NAS).
- The base is 411 commits past this branch's merge base (65d2add6e); merging it in brings the fixes for the base failures below.
Owed on Linux and on Windows (each: own CARGO_TARGET_DIR outside the checkout, `df -h` first, then `pnpm install && pnpm --filter @finisher/fin-node build && pnpm --filter @finisher/fin-node build:test`):
- `cargo test --workspace --no-fail-fast`; `FIN_REQUIRE_SERVER=1 cargo test -p fin`; `pnpm test`; `pnpm gates`; `pnpm e2e` (plugin-code and subagents need d89a6e751 from the base).
- Classify each failure against the macOS list below; a new one: check it on `home/sp4c-edit-breadth`, file a Gitea issue if untracked.
Last verification (macOS, at 239a3dad2):
- cargo test --workspace: green but cli_online offline_rebuild (stale fin-node addon); after rebuilding fin-node, `FIN_REQUIRE_SERVER=1 cargo test -p fin` ok; fin-store + fin-core re-run at the end ok.
- pnpm gates: 56/56 (after the walk.rs/recover.rs splits).
- pnpm e2e: every scenario passes but plugin-code, subagents (base: `start` moved by #690; fixed on the base by d89a6e751).
- pnpm test: 16 failures, all base: fin-node history.test x2 (#700); agent-carve x3, agent-console x3, agent-subagents x1, eval record.test budget card (#713, #737 item 4); hooks-session size cap, strip-types (#713); workspace-watch x2 (#699); plugin-sdk index.test (#683); fin-node render-prepare (#701, fixed on the base by 0ee2ab566).

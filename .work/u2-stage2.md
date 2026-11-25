# u2-stage2

Goal: U2 stage 2 (#215): per-branch logs, the orphan rule, subtree scope, branch authority, one format 4, privacy.
Plan: docs/superpowers/plans/2026-11-25-u2-stage2-branch-logs.md. Spec: sp4 §4.9 as amended 2026-11-25.

Status: model-owner review (Fable, lane C, approve with changes) applied: LogPos keeps unknown members; branch/branchSet records are seen-rev frames; a copy-class server-id renewal starts a new device (server-id.copied); sp12 open item on undone merges and foreign archives. sp4c-edit-breadth merged in up to c0ac92675.
Next step: P3b's Linux and Windows full sets and the §4.8 NAS history row (below) on this head; then lane E lands `merge: u2-stage2 (#215) into sp4c-edit-breadth` after re-merging integration.
Blockers/questions: none for this branch. Integration's #777 (ENGINE_BUSY sweepMattes at create/open) fails every server-backed test until fixed there.
Owed on Linux and on Windows (each: own CARGO_TARGET_DIR outside the checkout, `df -h` first, then `pnpm install && pnpm --filter @finisher/fin-node build && pnpm --filter @finisher/fin-node build:test`):
- `cargo test --workspace --no-fail-fast`; `FIN_REQUIRE_SERVER=1 cargo test -p fin`; `pnpm test`; `pnpm gates`; `pnpm e2e`.
- Classify each failure against the macOS list below. A failure stage 2 caused: report it to lane E (fixed in this branch). A base failure: comment on its existing issue (search `gt issue list -S`); do not file new issues for this branch (it has used its two).
Owed on the NAS (§4.8 history row, one host pair, per-branch logs): build `xhost` per tests/storage-xhost/README.md, mount the SMB share on both hosts, set XHOST_* per the README, then `node tests/storage-xhost/run.mjs history` (5 rounds) and `node tests/storage-xhost/run.mjs history --storage local` (control); raw runs in archive/, the result as one line in sp4 §4.8 (or reported to lane E).
Last verification (macOS, at the merge of c0ac92675):
- cargo build --workspace ok; clippy --workspace --all-targets -D warnings clean; pnpm gates 57/57; check-generated-types ok.
- `FIN_REQUIRE_SERVER=1 cargo test -p fin-core -p fin-store -p fin -p fin-store-xhost`: fin-core, fin-store, fin-store-xhost green; `fin` online tests fail 253, all base #777 (ENGINE_BUSY sweepMattes, or PROJECT_NOT_FOUND after a create refused so). Before the merge the three crates were green (3691).
- pnpm e2e: stops at the storage project create, base #777.
- pnpm test: 433 failed, base: #777 (nearly all), agent-jobs-modes x1 (#775), media-pcm same_key_dedupes WORKER_HUNG under load (#84).

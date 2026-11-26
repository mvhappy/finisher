# U2 stage 2: per-branch logs, the orphan rule, subtree scope, branch authority, one format 4 (#215) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.**

*Written 2026-11-25 (CET) against integration `sp4c-edit-breadth` at `8f8a84380` (schema 10, seen-rev D41 built, the `SegmentStore` seam of arch D55 built). Issue: Gitea #215 (SYNC-1). Design: sub-project 4 spec `docs/specs/2026-11-04-sub-project-4-core-breadth-design.md` §4.9.2 (per-branch logs, the format-4 fields, one format, seen-rev, generations, sessions, sync positions, shallow pull, privacy), §4.9.4 (exported revs, branch authority), §4.9.5 (stage 2's row and wire effect), §4.9.6 (stage 2's tests and done), §4.9.7 (owner checks 1 and 4), §3.6.2 and §3.7 marks; as amended by the owner's review of 2026-11-25 (merge `24634fdb8`). Related: #326 (arch D55; its Tasks 6–8 wait for this stage's merge), #216 (stage 3).*

**Status.** §4.9 approved by the owner (2026-11-25) with changes, written into the spec by merge `24634fdb8`; this revision folds them in. Ready to build. The plan names line numbers at `8f8a84380`; re-check them when each task starts.

**Scope.** One issue, twelve tasks (0–11) in three review batches, on one branch `u2-stage2` cut from `sp4c-edit-breadth`, with its `.work/u2-stage2.md` handoff (§4.9.6: each stage is its own branch, a fresh review, and the full set on Linux, macOS and Windows before it merges).

| Task | What | Batch |
|---|---|---|
| 0 | The `u2s1` fixture: a folder written by today's build, before anything changes | A |
| 1 | fin-core: one record format 4; `branch` gains `parent`, `appender`; `branchSet` the transfer and foreign-archive fields; `merge` gains `sourceAt`; the index fold reads format 4 on the branch's own log and format 2 on the parent's (old folders) | A |
| 2 | fin-store write side: create and `branchSet` on the branch's own log; every segment written 4/4; `READER_VERSION` 4; `fin try`'s retry (in the flip) | A |
| 3 | fin-store export: the first segment's `branchRecord`, parents-first export (in the flip) | A |
| 4 | fin-store import: classify by the directory's own first segment; wait for the parent's `forkSeq` (in the flip) | A |
| 5 | The orphan rule replaces the cascade (`ORPHANED`); generations; sessions (Decision 33 on per-branch logs and the cascade's fork-point join went into the flip) | B |
| 6 | Subtree scope for `CHAIN_FORK` and branch conflict copies; `branches[].readOnly`; read-only precedence | B |
| 7 | Branch authority: effective appender, transfers (`TRANSFERRED`), foreign archives, `replicaOf`, `REMOTE_OWNER` | B |
| 8 | Privacy: the device hash in `writerId`, packs, snapshots, manifests and `recovered-*` names; own-records test across renewals | B |
| 9 | `ORPHANED` in verify; recovery of orphans (derived state, verify, compaction, rebuild and recovery on per-branch logs went into the flip) | B |
| 10 | Project file 3/3 (`replicaOf`), database 13/13 (`m0013`), `OLD_LAYOUT`, re-blessed fixtures and contracts; `fin server reset-id` | C |
| 11 | Properties, e2e, spec "as built", the full set on three OSes | C |

**Decided, not reopened here.** §4.9's decisions (owner, 2026-11-16 and 2026-11-18): every device tags; per-branch logs; the orphan rule; subtree scope; format **4** for everything stage 2 writes, later evolution by arch D39 schema floors only (owner review 2026-11-25, decision C; 3 is `drop`'s); branch authority, privacy and exported-revs transport as §4.9.2/§4.9.4 now read (owner review 2026-11-25); no upcaster, no conversion: older folders open read-only `OLD_LAYOUT` (U2-c (a), Owner check 3); stage 2's migration is **`m0013`**, version only (owner, 2026-11-23, #298 D1 question 2); stage 2 is written against `&dyn SegmentStore` (arch D55, #326 built).

**Out of scope.** Per-branch leases, the shared beat and `leases/` (stage 3, #216). The `LeaseAuthority` trait (arch D55 Tasks 6–7, after this merges). Any conversion of old folders. Changing `SCHEMA_VERSION` or `MIN_READER_SCHEMA` (stage 2 changes the folder's format, not the model schema: §4.9.5's wire-effect paragraph). Sub-project 12's takeover and handover commands, push checks, writing `replicaOf` and archive-after-merge. Stage 3's lease-file privacy (beat, probe, lease record), `relayFor` and the lifted single writer (§4.9.7 check 1). Shallow pull (§4.9.2: not supported, kept).

**Global constraints.**
- `AGENTS.md`: non-test source ≤ 600 lines, tests ≤ 1500; primitive ops only in `fin-core`; generated TS never hand-written (`pnpm regen`; `pnpm regen --merge` during a conflicted merge); no host names or absolute paths in tracked files.
- Files at or near the cap that this stage grows, each task naming its split: `derived.rs` 598, `recover/mod.rs` 546, `export/mod.rs` 538, `project_file.rs` 529, `migrations/mod.rs` 493, `fin-core/src/branch/mod.rs` 480, `segment.rs` 473, `import/mod.rs` 468, `import/rewind.rs` 464. Tests: `branch_collide.rs` 1218, `branches.rs` 1076.
- **One implementer at a time, tasks in order.** Several tasks touch the same files (`write.rs`: Tasks 2, 5, 6, 7; `export/prepare.rs` and `compact/pack.rs`: Tasks 2, 3, 8; `import/orphaned.rs` and `import/quarantine.rs`: Tasks 5, 7); the tasks run in sequence on the one stage branch, never in parallel.
- **Splits for the other growing files:** `project_file.rs` (529; Tasks 7, 10): the version and `replicaOf` fields move to `project_file/fields.rs` before Task 7 adds to it; `status/mod.rs` (458; Task 6): branch status to `status/branches.rs`; `write.rs` (428; Tasks 2, 5–7): the refusals (archived, orphaned, scope, `REMOTE_OWNER`) to `write/refuse.rs` once it passes 550.
- Every new folder access goes through `SegmentStore` (`folder/mod.rs:150`); `tests/folder_io_gate.rs` stays green.
- One `CARGO_TARGET_DIR` per worktree, outside the checkout.

---

## Where stage 2 meets the code today

Line numbers at `8f8a84380`, under `crates/fin-store/src/` unless stated.

**Versions.**
- `fin-core/src/record/mod.rs:24,28` `RECORD_FORMAT 2`, `MIN_READER 2`; `record_format(kind)` `:33` gives `Drop` (3,3), everything else (2,2). Pinned by `fin-core/tests/record.rs:644-647`.
- `segment.rs:27-36` `FORMAT_VERSION 2`, `MIN_READER_VERSION 2`, `DROP_VERSION 3`, `READER_VERSION 3`, private `EDIT_ONLY_VERSION 1`; `version_for` `:154`, `version_for_branch` `:171` (a non-main segment is ≥ 2 because it carries `branchRecord`); decode checks `:226-257`. Stampers: `export/prepare.rs:74,149`, `compact/pack.rs:222`.
- `project_file.rs:52,54` `FORMAT_VERSION 2`/`MIN_READER_VERSION 2`; written `:163-164`; `is_newer` `:181`, `is_old` `:188`; flags at `open.rs:260-261`, `collect.rs:39-40`; combined in `status/mod.rs:320-345`, `newer.rs:33-80`; a rebuild refuses `OLD_LAYOUT` at `rebuild/store.rs:70`.
- `migrations/mod.rs:60` `DB_VERSION 12`; `STEPS` ends `breaking(11, Some(8), m0012_schema9::run)` `:107`; `m0003_version.rs` is the model of a frozen version-only step; version pins `:425-452`.

**Branch records on the parent's log.**
- `branch/create.rs` `plan_create_with` `:285-370` appends `Link::Branch{branch_id, name, fork_seq, fork_hash, epoch, recovers}` through `metadata_draft(ctx, &parent, …)` (`:247-277`, `:359-361`) and moves the parent's head; the branch's head is `fork_seq`; fork snapshot `insert_snapshot_marked(id, fork_seq)` `:362`. A deduped retry binds its scope to `existing.tx.branch`, the parent (`:116-122`, `:160`).
- `plan_set` `:372-435` writes `branchSet` on the parent (`:432`), checks `expect_head` against the branch's head (`:387`).
- `fin-core/src/branch/mod.rs:250-360`: the index fold wants the `branch` record on a known branch (the parent), `fork_seq < seq` (`:275`), `forkHash` exactly when `forkSeq > 0` (`:281`); `BranchSet` requires `info.parent == branch` (`:346`). Store wrapper `branch/index.rs:100`; `hash_on` `:128`, `bad_fork` `:155`; `created_seq` `:15,40`.
- Archived: `write.rs:263-285` `writable()` → `BRANCH_ARCHIVED`; `plan_set` uses only `ctx.guarded`. Recovery refuses an archived parent `recover/run.rs:165-172`.

**Import and the cascade.**
- Worklist `import/pass.rs:1-10,38` (`parents_first`, `fin-core/src/branch/mod.rs:471`); fold `import/branches.rs:37`; waiting `import/aside.rs:81,96` (`Named::Unknown`) → `unknown_branches` (`import/mod.rs:362`, `report.rs:48`, `status/mod.rs:182,278`).
- §3.6.2 step 6a (d) and the cascade: `import/rewind.rs:33-39,172,194-208` (`branchBase.<b>`), `import/cascade.rs` (SQL on `created_seq`, `:102,113,143`), the diverged-tail cascade `import/apply.rs:130,182-183`, the `ID_COLLISION` subtree in `import/branches.rs`, `import/records.rs:69`.
- Quarantine reasons `import/quarantine.rs:50-61`; `current` follows verdicts through `upsert` `:76-95` and `flag_current` `:101-122`; `aside.rs:33 REASONS`; `verify/branches.rs:23 ASIDE`.

**Read-only scope.** `ReadOnlyReason` `import/report.rs:103-109` (one `report.fork`, `:29`); set project-wide `import/mod.rs:421-438`; `Store::read_only` `status/mod.rs:320`; export stops on any reason `export/mod.rs:324`, `export/restore.rs:123`. Per branch: `BranchStatus` `status/mod.rs:112-127` (no read-only). Contracts: `packages/contracts/src/generated/schemas.ts:73` `BranchStatusSchema`, from `crates/fin-store/examples/export_schema.rs` → `schema/fin-core.schema.json` → `packages/core-types/scripts/generate.mjs` (`scripts/regen.mjs`, checked by `scripts/check-generated-types.mjs`).

**Other readers of branch records on the parent.** `derived.rs:57` `compute` (parents first, `:318` `Link::Branch`), `merged_branches` `:201`; `verify/branches.rs`; `compact/supersede.rs:285` `first_branch_record`; `recover/{groups,rows,run,marks}.rs` (`--create` through `plan_create_with`, `recover/run.rs:293`, `recover/rows.rs:293`; `branchSet` via `no_op_record(&parent, …)` `rows.rs:354`; groups `recover/groups.rs:148,174`); `export/rows.rs:25-45` (parents-first justified by the parent's record). Not affected: history, pick and undo filter on `is_content`/`has_ops` (`fin-core/src/record/mod.rs:60-80`); `fin-core/src/history/merged.rs:50-70` already reads a child's rows as seq > `fork_seq`.

**Seen-rev (arch D41).** `branch/seen.rs`, `seen_window.rs` have no kind filter, so today other agents' `branch`/`branchSet` records on `main` count in `SEEN_WINDOW_MAX` and show as seen notices. Stage 2 removes them from `main`; no seen-rev code changes, but its tests that count `main`'s records after a `branch new` are re-blessed (Task 11).

---

## Task 0: the `u2s1` fixture, from today's build

**Files:** `crates/fin-store/tests/fixtures/u2s1/` (new), `crates/fin-store/tests/fixtures_u2s1.rs` (new), the fixture's writer (an example or test-only helper beside the existing fixture writers).

- [ ] Before any other task, with the unchanged code: write a folder with `main`, a branch, a grandchild, a renamed and an archived branch, a `drop` and an import-made quarantine row; commit the folder and its `expected.json` (the state `snapshot.get`, `branch_index`, `verify` give). Task 10 needs this layout's bytes and only the pre-stage-2 build writes them.
- [ ] Its test opens it writable and matches `expected.json` now; Task 10 turns it into the `OLD_LAYOUT` test.

## Task 1: one record format 4, the new fields, the index fold on the branch's own log (fin-core)

**Files:** `crates/fin-core/src/record/mod.rs` (351), `crates/fin-core/src/record/link.rs` (`Link::Branch` `:66-75`, `Link::Merge` `:37-41`, the link mapping `:216`, `:343`, `:388`), `crates/fin-core/src/branch/mod.rs` (480: if it passes 600, move the fold to `branch/fold.rs`), `crates/fin-core/tests/record.rs`, the fold tests. **Coordinate with lane C (model owner) before merging:** the record fields below are record-format, not model-schema, changes, but lane C owns the record types.

- [ ] **Failing tests.**
  - **One format** (§4.9.2, decision C): every record written is format 4 (`RECORD_FORMAT` 4, `MIN_READER` 4, `record_format(kind)` (4,4) for every kind; `record.rs:644-647` re-blessed); decode still reads 1–3 (old folders).
  - **Fields** (§4.9.2): a format-4 `branch` record requires `parent` and `appender` (64 lowercase hex); a format-4 `merge` requires `sourceAt {seq, hash}`; a `branchSet` takes optional `appender`, `from` (required with `appender`; on `main` with no earlier transfer the literal `"home"`) and `at {seq, hash}` (required with `appender` and on a foreign archive). Decode refuses a format-4 `branch` without `parent` or `appender`, a transfer without `from` or `at`, and a format-4 `merge` without `sourceAt` (§4.9.6). Format-2 records keep decoding without them. The fold accepts a `branch` record that is the **first record of its own branch** (`seq = forkSeq + 1`, `parentHash = forkHash`, `forkHash` absent exactly when `forkSeq = 0`), and refuses one on another branch's log; a `branchSet` is accepted only on the branch it names (`info.branch == branch`), not on its parent. A `branchSet` on an archived branch is accepted; a content record is not (fold-level only; the store's refusal is Task 2).
  - **Old folders keep the old rule, told by the record's shape** (records do not store their format; it is only in the segment header, and a 4/4 pack of a compacted old folder can hold format-2 records). A `branch` record **with** `parent` and `appender` is placed by the new rule (first record of its own branch); one **without** them is placed by today's rule (on the parent's log, `fork_seq < seq`). A `branchSet` with an `at` or `appender` field, or on the branch it names, is new-style; one on the named branch's parent is old-style. A new-shaped `branch` record on a parent's log, or an old-shaped one as a child's first record, is refused (`MALFORMED`). §4.9.5 keeps reads, verify, `tx.get` and the recovery listing working on `OLD_LAYOUT` folders, which still hold parent-log records.
- [ ] **Implement.** `record_format` gains the two kinds. The fold (`Branches::absorb`, `fin-core/src/branch/mod.rs:250`) dispatches on the record's shape as above; no format is passed in. Parents-first order (`parents_first` `:471`) is unchanged: it orders by the fork relation, not by which log holds the record.
- [ ] **Done:** `cargo test -p fin-core`, clippy. **Tasks 1 and 2 land as one commit** (Task 1's failing tests first, then both implementations): `Link::Branch`'s new required fields and `RECORD_FORMAT` 4 break fin-store until Task 2 writes them, so the branch is never left with fin-store red.

## The flip: Tasks 2–4 and the per-branch-log parts of Tasks 5 and 9, one commit

*Owner decision (plan owner, 2026-11-25), replacing the Batch A order above.* The write side cannot move alone: the first attempt at Task 2 alone left 139 fin-store tests red (followers learn a branch only from the parent's log; `derived::compute` and verify read branch records from parents' logs; Decision 33's collisions, the cascade, recovery, rebuild and compaction assume parent-log records). So Batch A's remaining work is **one commit, the flip**: `branch` and `branchSet` records move to the child's own log end to end, with everything `cargo test -p fin-core -p fin-store` and the `fin` RPC-fixture tests need to stay green in that commit:
- Task 2 (write side), Task 3 (export), Task 4 (import classification and waiting; old layout kept by shape);
- from Task 9: `derived::compute` and verify folding branch records from each branch's own log (old-layout folders by shape), recovery's `--create`, groups and rows on the child's log, rebuild seeding, compaction keyed to the branch's own first record;
- from Task 5: Decision 33 on two first records of one branch id (`branch_collide` re-blessed);
- the cascade kept, its join rewritten to the fork point (Task 5 replaces it with the orphan rule later);
- every test whose value moves re-blessed in that commit, with the reason.

The task sections below keep their test lists; the flip's commit message says what moved.

## Task 2: create and `branchSet` on the branch's own log; one segment format (fin-store write side) — in the flip

**Files:** `src/branch/create.rs` (435), `src/write.rs` (428), `src/commit.rs` (`same_scope`), `src/history_ops/merge.rs` (`sourceAt`), `src/compact/pack.rs` (`:222`, the pack version), `src/export/prepare.rs` (`:74,149`), `src/import/cascade.rs` (the join only), `crates/fin/src/commands/try_cmd.rs`, `apps/finisherd/src/history.ts` (if the generation check needs it), `src/segment.rs` (473: if it passes 600, move the version table to `segment/version.rs`), `tests/branches.rs` (1076: new cases go to `tests/branch_logs.rs`), `tests/format_v4.rs` (new; beside `format_v2.rs`, `format_v3.rs`).

- [ ] **Failing tests** (`tests/branch_logs.rs`, `tests/format_v4.rs`):
  - create writes the child's first record at `forkSeq + 1` with `parentHash = forkHash`; the parent's head and generation do not move; the child's head is `forkSeq + 1` and its first edit lands at `forkSeq + 2` (§4.9.6 "create records the child's first record and leaves the parent's head alone");
  - rename, archive and restore write `branchSet` on the branch's own log; an archived branch takes its own `branchSet` and refuses content with `BRANCH_ARCHIVED` (§4.9.6);
  - a deduped create retry (same txId) answers the same branch: the retry's scope is checked against the **child's parent** from `branch_index`, since `existing.tx.branch` is now the child (`create.rs:116-122`, `:160`);
  - **one format:** every segment and pack written is 4/4, `main` included (`version_for`/`version_for_branch` return 4; `EDIT_ONLY_VERSION` and `DROP_VERSION` stay for decoding only); decoding a 4/4 file under `READER_VERSION 3` is `NEWER_FORMAT`; a format-4 record in a file below 4 is corrupt (as `drop` below 3 is, `segment.rs:226-244`);
  - **re-blessed here, because one format changes them:** `format_v3.rs:91,157` (`segment_with_drop_is_v3`, `segment_without_drop_keeps_version`) and the version tests of `format_v2.rs` become decode-only tests over planted bytes (old files still decode at 1–3); the RPC fixtures whose values move with the record's placement (`branch-create.response.ndjson`: `tx.branch` the child, `record.rev`, the branch head `forkSeq + 1`; `main`'s rev in `history-*` and `project-status` after a `branch new`), the seen-rev tests that count `main`'s records after a `branch new`, and the e2e scenarios that read revs after a `branch new` (`scripts/e2e/history.mjs`, `history-extra.mjs`, `auth.mjs`, `diagnostics.mjs`). **Rule for every task:** a test whose value a task changes is re-blessed in that task, with the reason in its commit; no task leaves a known-red test for a later one;
  - a create writes `parent` and `appender` (this server's `device_hash(projectId, serverId)`, `devices/mod.rs:62`); a merge writes `sourceAt` (the source head it merged: the request's `sourceUpTo` resolved, `history_ops/merge.rs:133`).
  - **the create's order:** the child's `branch_index` row (head `forkSeq`) and its fork snapshot at `forkSeq` are staged in the transaction **before** the first record is appended, so `metadata_draft(ctx, &child, …)` finds the child's head (today `ctx.head` of an unknown branch is `BRANCH_NOT_FOUND`: the row appears only in `append`, and the snapshot is inserted after it, `create.rs:359-362`, `write.rs:128-160`); a dry run stages and rolls back the same way;
  - **a fork below the head with partial state:** the child is marked partial, and its first record (metadata, no content) is still appended: the `branch` record is exempt from `append_placed`'s partial refusal (`write.rs:~195`), the child's content writes stay refused while partial. One test each: a fork at the head, a fork below the head of a partial parent;
  - **`created_seq`** keeps meaning "the seq of the branch's `branch` record", now `forkSeq + 1` on the child. The cascade's join `t.branch = b.parent AND t.seq = b.created_seq` (`import/cascade.rs:101-102`) is rewritten in this task to the fork point, `t.branch = b.parent AND t.seq = b.fork_seq` (with `fork_hash` compared), which is the trigger Task 5's orphan rule uses; `tests/cascade.rs` stays green through Batch A;
  - **`fin try --idem-key` retries:** `retried_parent` (`crates/fin/src/commands/try_cmd.rs:159-173`) reads the parent as the committed `branch` record's `tx.branch`; with the record on the child that is the try itself. It reads the parent from `branch_index` (the created branch's `parent`) instead; test: a retried `fin try` with the same key forks from the first attempt's parent. finisherd's `publishResult` routes each record by `tx.branch` with `generations[tx.branch]` (`apps/finisherd/src/history.ts:136`): check the store's answer carries the child's generation, with a test of the `branch.create` publish.
- [ ] **Implement.** `plan_create_with` stages the child (index row, fork snapshot), then appends `Link::Branch` through `metadata_draft(ctx, &child, …)` as the child's first record; the parent is read for `forkSeq`/`forkHash` and for `refuse_partial`, never written. `key_reused` (`create.rs:221,227`) compares against the child's parent. `plan_set` writes on the branch itself; `expect_head` still compares against the branch's head. `READER_VERSION` 4. Re-bless `create_branch_appends_branch_record_on_parent` and `rename_and_archive_are_branch_set_on_parent` into their own-log versions (each re-bless names the reason in its commit).
- [ ] **Done:** `cargo test -p fin-store --test branches --test branch_logs --test format_v2 --test format_v3 --test format_v4`.

## Task 3: export: the first segment names its own first record — in the flip

**Files:** `src/export/prepare.rs` (256), `src/export/rows.rs` (218), `src/compact/pack.rs` (`branchRecord` equality `:112,202`), `tests/branch_follow.rs` (947).

- [ ] **Failing tests.** A child's first exported segment carries `branchRecord` naming the `branch` record it holds (seq `forkSeq + 1`), has no `prev`, and its first record's `parentHash` is `forkHash` (re-bless `export_branch_first_segment_has_no_prev_and_parent_is_fork_hash`); a `main` export after `branch new` holds no `branch` record; packing keeps `branchRecord` equality.
- [ ] **Implement.** `prepare.rs:30-47,93,113,166` takes the header from the child's own first record; the parents-first rule in `export/rows.rs:25-45` stays (a child's first record refers to `forkHash` on its parent, which must be in the folder first), its comment re-justified by the fork reference instead of the parent's `branch` record.

## Task 4: import classifies a directory by its own first segment and waits for the parent's `forkSeq` — in the flip

**Files:** `src/import/{pass,branches,aside,records}.rs`, `src/import/mod.rs` (468), `src/branch/index.rs` (`hash_on`, `bad_fork`), `tests/branch_follow.rs`.

- [ ] **Failing tests** (§4.9.6 "import classifies a directory by its own first segment and waits for the parent's `forkSeq`"):
  - a follower learns a branch from the directory's own first segment (re-bless `follower_learns_branch_from_parent_record`);
  - a child directory waits (`unknownBranches`) while its parent is unknown, and while the parent's resolved chain has not reached `forkSeq`; it is applied, in any arrival order, once both hold (re-bless `child_segments_before_branch_record_wait`);
  - a grandchild waits on its parent the same way, parents first;
  - **old layout still imports:** in an old folder (`u2s1`, the 4B and 4C fixtures) a child's first segment carries `branchRecord` naming a record on the parent's log (`segment.rs:171`); it is classified as today (by the shape rule of Task 1), so those folders import and verify unchanged.
- [ ] **Implement.** The worklist (`pass.rs`) seeds non-`main` directories from their first segment's `branchRecord`; `leftovers` (`aside.rs:81,96`) adds "parent's chain short of `forkSeq`" to the reasons a directory waits. `hash_on`/`bad_fork` read the fork from the child's first record.

## Task 5: the orphan rule replaces the cascade

*After the flip:* what is left is the orphan rule replacing the cascade (with generations and sessions). Decision 33 on two first records of one branch id, and the cascade's join on the fork point, landed in the flip.

**Files:** `src/import/cascade.rs` (202, replaced by `src/import/orphaned.rs`: `fin_store::orphans` is the crashed-create sweep, so the name differs), `src/import/rewind.rs` (464), `src/import/apply.rs` (315), `src/import/branches.rs`, `src/import/quarantine.rs`, `src/import/aside.rs`, `src/verify/branches.rs`; tests `tests/cascade.rs` → `tests/orphan.rs`, `tests/integration_rewind.rs`, `tests/branch_collide.rs` (1218: new cases to `tests/orphan_collide.rs`).

- [ ] **Failing tests** (§4.9.2 "The orphan rule", §4.9.6):
  - a child is orphaned when its parent's resolved chain holds a record at `forkSeq` other than `forkHash`, or when the `forkHash` record is a current quarantine row; every exported record of the child is quarantined `ORPHANED` with detail `fork <hash12> at seq N set aside` (origin by §3.6.2 step 6a rule 1), its unexported records `DIVERGED_TAIL`; descendants follow, parents first;
  - **every arrival order:** the exhaustive three-segment arrival test of §3.12 (`every_arrival_order_ends_in_the_same_state`, `cascade_converges_in_every_arrival_order`) extended to a parent rewind under a child and a grandchild; every follower ends with the same quarantine set and reasons, including one that never applied the child;
  - an orphan comes back when the parent's line does (a lying pack; a winner set aside later): `ORPHANED` rows' `current` follows the verdicts like `SUPERSEDED`;
  - a child whose fork point lies beyond an unsettled `CHAIN_FORK` on its parent is `pending`, not orphaned;
  - the stale-epoch, diverged-tail, id-collision and malformed-ancestor triggers each orphan a child (one case each);
  - **generations** (§4.9.2): orphaning records one generation for the child and each descendant from `forkSeq + 1`, coming back records exactly one more; a stale `sourceGeneration` merge from the orphaned child is refused;
  - **sessions** (§4.9.2): an op-stream subscriber on the child ends `HISTORY_REWOUND`; a write on the orphaned child is `BRANCH_NOT_FOUND` with `details.reason: orphaned` and the `fin project recover` fix; after it comes back, writes work again once the writer re-reads;
  - a `recovered-*` branch made from the orphan stays beside it when the orphan comes back (nothing merges or removes it);
  - Decision 33 (a `br<n>` made twice) still holds: two first records for one branch id are held by `(epoch desc, txHash asc)`, the loser inert with its subtree `ID_COLLISION` (re-bless `reused_id_converges_in_every_arrival_order`, `same_id_on_different_parents_converges_in_every_order`, `winner_record_later_superseded_gives_the_id_back`, `branch_set_after_a_lost_collision_is_inert`).
- [ ] **Implement.** `ORPHANED` joins the reasons (`quarantine.rs:50-61`, `aside.rs:33`, `verify/branches.rs:23`) as a verdict-following reason in `upsert`/`flag_current`. The verdict is a function of the parent's resolution and the set of segments only (no arrival-order state): computed after each pass from `branch_index` and the parent's resolved chain at `forkSeq`. The step 6a (d) path (`rewind.rs:33-39,172,194-208`, `branchBase.<b>`) and `cascade::lost_children` go; `apply.rs:130,182-183`'s diverged-tail cascade becomes the orphan verdict. Recovery still offers orphans as `recovered-*` (Task 9). The write refusal on an orphaned child and its `details.reason` are in `write.rs`; finisherd needs no change for streams (`engine-events.ts` already ends them on `Rewound`).

## Task 6: subtree scope for `CHAIN_FORK` and branch conflict copies; `branches[].readOnly`

**Files:** `src/import/report.rs` (156), `src/import/mod.rs:421-438`, `src/status/mod.rs` (458), `src/newer.rs`, `src/write.rs`, `src/export/mod.rs` (538: the per-branch stop goes to `export/scope.rs`), `src/copies.rs`, `crates/fin-store/examples/export_schema.rs`; generated `schema/fin-core.schema.json`, `packages/contracts/src/generated/*` and `packages/core-types` (by `pnpm regen` only); `crates/fin` status output; tests `tests/branch_scope.rs` (new), `crates/fin/tests/fixtures/rpc/project-status.*`.

- [ ] **Failing tests** (§4.9.2 "Fork and conflict-copy scope", §4.9.6 "`CHAIN_FORK` and a conflict copy on `br…` leave `main` and the siblings writable and exporting"):
  - a `CHAIN_FORK` on `br…` makes that branch and its descendants read-only; `main` and sibling branches commit and export;
  - a conflict copy maps to a branch when its name, without the provider's marker, is one of that branch's files (a segment, a snapshot, the branch directory, its compaction manifest); it scopes like a fork;
  - any other conflict copy (a Finisher file under a name not its own) keeps project-wide `CONFLICT_COPY`; copies of per-device files (claims, claim sets) are listed only;
  - `NEWER_FORMAT`, `OLD_LAYOUT` and `IMPORT_ERROR` stay per project;
  - `project.status` lists `branches[].readOnly` (reason, and the branch whose fork or copy caused it) for exactly the affected subtree; `fin status` shows it;
  - precedence (§3.7 amendment, §4.9.3): a write's reason is the project's, else its subtree's, else `REMOTE_OWNER` (Task 7), else the lease's;
  - lease files keep project-wide `CONFLICT_COPY` (§4.9.2 fix 5: only `SegmentStore` files scope);
  - a branch turning read-only by subtree sends a project event naming it, and its op-stream subscribers keep running (§4.9.2 "Live sessions").
- [ ] **Implement.** `ReadOnlyReason` gains a per-branch form; `report.fork` becomes per branch; `Store::read_only(branch)` answers per branch and the project-wide answer is the project reasons only; `write.rs` checks the branch's scope; export skips scoped branches and continues for the rest. Contracts: `BranchStatus.readOnly` optional (additive), regenerated with `pnpm regen`. The manual recovery of §4.5 then moves only that branch's files (Task 9).

## Task 7: branch authority (§4.9.4)

**Files:** `src/branch/authority.rs` (new: effective appender, transfer and foreign-archive validity), `src/branch/index.rs` (`branches.parent`, `branches.appender`), `src/import/orphaned.rs` and `src/import/quarantine.rs` (`TRANSFERRED`), `src/write.rs` (`REMOTE_OWNER`), `src/project_file.rs` (`replicaOf` read), `src/devices/*` (claimed hashes, claim-set failure); tests `tests/branch_authority.rs` (new), `tests/props_devices.rs`.

- [ ] **Failing tests** (§4.9.4 "Branch authority", §4.9.6):
  - a branch's effective appender is its `branch` record's `appender`, else its latest valid transfer; a folder appends only when that hash is claimed in its `devices/`; otherwise the write is `PROJECT_READ_ONLY` reason `REMOTE_OWNER` with the fork-a-child fix;
  - `main`: a folder without `replicaOf` is home and appends; one with `replicaOf` refuses `main` with `REMOTE_OWNER`; a copied home folder stays writable; a transfer of `main` (`from: "home"`) moves it, and any other `from` on an untransferred `main` is `MALFORMED`;
  - transfers: at one seq a valid transfer beats a non-transfer sibling; among transfers the lowest `txHash` wins; a lower-seq transfer beats a higher one; a wrong `from` is `MALFORMED`; the old appender's later records are `TRANSFERRED` (unexported `DIVERGED_TAIL`), children forked from them `ORPHANED`, all recoverable; the order is Decision 33, then transfers, then the epoch rule, and a transfer sibling is never `CHAIN_FORK`; every arrival order converges (with `props_devices`);
  - foreign archive: `branchSet {archived, at}` on the writer's log is effective while `B`'s head is `at.hash` and the writer's chain holds a merge of `B` whose `sourceAt` is `at`; a later record on `B` voids it; without the merge it is inert; renaming or restoring a foreign branch is `REMOTE_OWNER`;
  - a merge whose source records later turn `TRANSFERRED` stays; `merged` is re-derived;
  - a claim set that fails to decode leaves the folder's branches `REMOTE_OWNER` (fail closed);
  - the appender's own `branchSet` beats a foreign archive (an archive and a later restore by the appender: restored);
  - a foreign archive counts in its writer's log's seen window, not in `B`'s (§4.9.2);
  - a transfer whose parent record is set aside (a rewound or orphaned line) falls with it, and the next valid transfer or the `branch` record's `appender` governs.
- [ ] **Implement.** Resolution is a pure function of the record set (like the orphan rule), run in the import pass between Decision 33 and step 6. Stage 2 has no command that writes a transfer: tests write the records directly (sub-project 12 builds the commands, §4.9.4 "Build split").

## Task 8: privacy, the device hash in folder bytes and names (§4.9.2 "Privacy")

**Files:** `src/export/prepare.rs:82,155`, `src/snapfile.rs:40`, `src/compact/{pack,snapshot,manifest}.rs` (`pack.rs:52,228,398`, `snapshot.rs:164`, `manifest.rs:5,29`), `src/import/records.rs:296,317-318`, `src/import/rewind.rs:44,322-353`, `src/history.rs:148-181`, `src/compact/cleanup.rs:339,354`, `src/export/restore.rs:234-236`, `src/tick.rs:433`, `src/recover/naming.rs:40,70,78-89`, `src/status/warnings.rs:381-414`; tests `tests/privacy.rs` (new).

- [ ] **Failing tests:**
  - no raw server id in any `SegmentStore` file (segments, snapshots, packs, manifests) or branch name after a session of commits, branches, compaction and a recovery (a byte scan for the server id); lease files are stage 3's;
  - `writerId` is `device_hash(projectId, serverId)`; import marks this server's segments `exported` by hash, including segments written before a server-id renewal (`meta serverIds` → their hashes): a deliberate widening from today's current-id test;
  - rewind's own-records rule, compaction cleanup, export restore and `meta segmentWriters` use hashes; status's rewind warnings name hashes (first 8);
  - `recovered-<dev8>-<YYYYMMDD-HHMMSS>` takes the device hash's first 8 hex.
- [ ] **Implement** one helper (`devices::own_hashes(project, meta)`) the readers share.

## Task 9: derived state, verify, compaction and recovery on per-branch logs

*After the flip:* what is left is `ORPHANED` in verify's aside reasons and the recovery of orphans. `derived::compute` and verify on per-branch logs (old layouts by shape), rebuild seeding, compaction and recovery's `--create`, groups and rows on the child's log landed in the flip.

**Files:** `src/derived.rs` (598: split first, e.g. `derived/branches.rs`), `src/verify/branches.rs` (315), `src/verify/folder.rs:156-165`, `src/compact/view.rs:230`, `src/branch/lineage.rs:529` (`branchRecord`/`fork_hash` readers), `src/compact/supersede.rs` (437), `src/rebuild/*`, `src/recover/{mod,run,rows,groups,marks,naming}.rs` (`recover/mod.rs` 546: new code to `recover/branch_logs.rs`); tests `tests/branch_collide.rs` (`compaction_never_packs_across_branch_records`, `rebuild_seeds_below_the_first_branch_record`), `tests/recover*.rs`, `tests/rebuild*.rs`.

- [ ] **Failing tests:**
  - a rebuild from the folder alone restores every branch, names, archive state and fork points (§4.9.6), including a branch whose parent was compacted past `forkSeq`;
  - `verify` checks `branch_index` against the per-branch logs, and lists `ORPHANED` among the aside reasons; `verify` on the 4B fixture and on `u2s1` (parent-log records, format 2) still passes;
  - compaction never packs a branch's first record with records of another branch, and never drops the parent's record at `forkSeq` while a child's `forkHash` names it (the rule `compact/supersede.rs:285` `first_branch_record` keyed to fork points instead of the parent's `branch` record);
  - `fin project recover --create` writes the recovered branch's `branch` record as the child's first record (§4.5, §4.9.6), and a recovered `branchSet` on the recovered branch's own log; the archived-parent refusal (`recover/run.rs:165-172`) still holds;
  - recovery groups (`recover/groups.rs:148,174`) read a branch's rows from its own log.
- [ ] **Implement** in that order: split `derived.rs`; `derived::compute` folds each branch's first record from its own log, parents first; then verify, compaction, recovery.

## Task 10: project file 3/3, database 13/13, `OLD_LAYOUT`, re-blessed fixtures; `fin server reset-id`

**Files:** `src/project_file.rs` (529), `src/server_id.rs` (`reset`), `crates/fin/src/commands/server.rs` (new), `src/migrations/m0013_branch_logs.rs` (new), `src/migrations/mod.rs`, `tests/old_layout.rs`, `tests/fixtures_v9.rs`, `tests/fixture_4b.rs`, `crates/fin/tests/fixtures/rpc/{branch-create,branch-set,branch-list,project-status,project-recover*,history-*}.*`.

- [ ] **Failing tests:**
  - new projects write `finisher.project.json` 3/3 (`FORMAT_VERSION` 2 → 3, `new_projects_write_format_2` → `_3`), with `replicaOf` optional and read (Task 7; sub-project 12 writes it); a folder at 2 opens read-only `OLD_LAYOUT` with reads, verify, `tx.get` and `recover --import`'s listing working (§4.9.5); a folder above 3 is `NEWER_FORMAT` and never takes the lease;
  - **`fin server reset-id`** (§4.9.7 check 4): marks the server id for renewal at the next open (`renewed_reason` `reset`, as `server_id::mark_shared` does with `sharedId`); the next open has a new id and device hash; a command in its own feature module (`crates/fin/src/commands/server.rs`, new, registered with one `pub mod server;` line and its dispatch arm in the hand-written `crates/fin/src/commands/mod.rs`, as the other groups are; no generated index edited), offline, refusing while this server data's finisherd runs;
  - the `u2s1` fixture (Task 0: project file 2, made by today's code) opens `OLD_LAYOUT` with its state intact (Task 0's test turned into the `OLD_LAYOUT` test);
  - each old fixture (SP2, 4A, 4B, 4C) keeps its one `OLD_LAYOUT` test with the identical state (`old_fixtures_open_old_layout_with_their_v9_goldens`): unchanged, since those folders already open `OLD_LAYOUT`;
  - `DB_VERSION` 13, `MIN_READER_VERSION` 13 (`migrations/mod.rs:425-452`); `m0013` is a frozen version-only step modelled on `m0003_version.rs`, registered `breaking(12, None, m0013_branch_logs::run)`; a 13 database refuses an older reader with `DB_TOO_NEW`.
- [ ] **Implement**, then re-bless what the versions change (`project-status.*` and any fixture or golden that prints the project file's or database's version); the placement re-blesses were Task 2's.

## Task 11: properties, e2e, spec as built, the full set

**Files:** `tests/props_replay.rs`, `tests/props_devices.rs`, seen-rev tests that count `main`'s records after a `branch new`; `scripts/e2e/history.mjs`, `history-extra.mjs`, `auth.mjs`, `diagnostics.mjs` (revs read after `branch new`); sub-project 4 spec §3.4, §3.6, §3.6.2, §3.7, §3.8, §4.1, §4.5, §4.6, §4.9.2 and §4.9.6 ("as built" marks); arch spec rows that cite branch records on the parent (search `branch record`).

- [ ] `props_replay` with branches on their own logs (§4.6), asserting §4.9.6's "Done": no `branch` or `branchSet` record on any log but its own branch's, over every generated history; `props_devices` extended to per-branch logs (§4.6 item 7).
- [ ] e2e history scenarios re-run on the finished stage (their rev re-blesses were Task 2's); anything still moving is re-blessed with its reason.
- [ ] The §4.8 `history` row re-run on one NAS host pair (needs the NAS; recorded in §4.8, raw runs in `archive/`).
- [ ] Spec: each section in §4.9.6 stage 2's list marked as built; §4.9's state line updated.
- [ ] **The full set** on Linux, macOS and Windows: `cargo test --workspace`, `pnpm test`, `pnpm gates`, `pnpm e2e` (§4.9.6). Then a fresh review, then merge `merge: u2-stage2 (#215) into sp4c-edit-breadth`; arch D55 Tasks 6–7 start from that merge.

---

## Batches and review

- **Batch A (Tasks 0, 1 and the flip): where the records live.** Task 0 (fixture), Task 1 (fin-core format 4) and the flip (Tasks 2–4 with the per-branch-log parts of Tasks 5 and 9, one commit; see "The flip"): create, `branchSet`, export, import, derived state, verify, recovery and Decision 33 on per-branch logs, with the cascade still in place (`created_seq` stays the `branch` record's seq; the cascade's trigger is the fork point, so `tests/cascade.rs` stays green until Task 5 replaces it). Review: a fresh reviewer.
- *Amended (plan owner, 2026-11-25):* Batch B's Tasks 5 and 9 keep only what the flip left: the orphan rule replacing the cascade (generations, sessions), `ORPHANED` in verify, the recovery of orphans.
- **Batch B (Tasks 5–9): what happens when a line is set aside, and who may append.** The orphan rule, scope, authority, privacy, derived state. Review, fresh; the arrival-order tests are the review's focus.
- **Batch C (Tasks 10–11): versions and the full set.** The record and segment formats (4) and `READER_VERSION` 4 come with Task 1–2, where the records move; the project-file and database versions (which make today's folders `OLD_LAYOUT`) come last, in Task 10, so Batches A and B test against today's folders and Task 10 re-blesses in one place.

## Dependencies

- **Waits for:** nothing (§4.9 approved 2026-11-25, merge `24634fdb8`). **Coordinates with:** lane C (model owner) on Task 1's record fields and the seen-rev window change (§4.9.2 "Seen-rev").
- **Does not wait for:** stage 3 (#216); arch D55 Tasks 6–8 (they wait for this).
- **Blocks:** arch D55 Tasks 6–7 (`tick.rs`, `export/{mod,policy}.rs`, `status/mod.rs`, `newer.rs`), then Task 8; stage 3 (#216).

## Collisions (open branches at `8f8a84380`)

| Branch | Files | Sequence |
|---|---|---|
| `fu-571-output-pass` | `status/mod.rs`, `verify/mod.rs`, `rebuild/mod.rs`, `fixtures/4c/expected.json` | land it first, or rebase Task 6/7 over it |
| `md1-363-matte-sweep` | `compact/mod.rs`, `tick.rs`, `lib.rs` | independent of this stage's files; rebase if `lib.rs` moves |
| `md1-226-land` (stale, 11-23) | `export/mod.rs`, `write.rs`, `tests/props_devices.rs` | check whether it still lands; if so, before Task 6 |
| `md1-238-size-classes` | `examples/export_schema.rs` | Task 6 regenerates after it, with `pnpm regen` |

No open branch touches `branch/`, `import/`, `segment.rs`, `derived.rs`, `recover/` or `fin-core/src/branch`.

## Reminders for the owner (decided; listed because they reach users)

1. **Folders made before this stage turn read-only.** Every project made by today's build (project file 2) opens `OLD_LAYOUT` once stage 2 merges, dogfood projects included. Decided: no conversion (U2-c (a), §4.9.5, Owner check 3).
2. **A create's answer names the new branch as its log.** `CommittedTx.branch` names the log a record is on; for `branch.create` and `branchSet` that is now the branch itself (§4.9.5 wire effect). `fin try`'s retry (Task 2) is the one known reader that took it as the parent.
3. **Branch authority is enforced locally from stage 2** (`REMOTE_OWNER`), but nothing can transfer a branch until sub-project 12's commands: a folder made by a pull (`replicaOf`) cannot write `main` or another device's branch until then, by design.

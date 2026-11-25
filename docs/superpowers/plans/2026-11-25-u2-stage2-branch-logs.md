# U2 stage 2: per-branch logs, the orphan rule, subtree scope, format 4 (#215) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.**

*Written 2026-11-25 (CET) against integration `sp4c-edit-breadth` at `8f8a84380` (schema 10, seen-rev D41 built, the `SegmentStore` seam of arch D55 built). Issue: Gitea #215 (SYNC-1). Design: sub-project 4 spec `docs/specs/2026-11-04-sub-project-4-core-breadth-design.md` §4.9.2 (per-branch logs), §4.9.5 (stage 2's row), §4.9.6 (stage 2's tests and done), §4.9.7 (owner check). Related: #326 (arch D55; its Tasks 6–8 wait for this stage's merge), #216 (stage 3).*

**Status.** Plan only. No store code is written until the owner approves §4.9 (a Fable judge is reviewing it, 2026-11-25). The plan names line numbers at `8f8a84380`; re-check them when the stage starts.

**Scope.** One issue, ten tasks (0–9) in three review batches, on one branch `u2-stage2` cut from `sp4c-edit-breadth`, with its `.work/u2-stage2.md` handoff (§4.9.6: each stage is its own branch, a fresh review, and the full set on Linux, macOS and Windows before it merges).

| Task | What | Batch |
|---|---|---|
| 0 | The `u2s1` fixture: a folder written by today's build, before anything changes | A |
| 1 | fin-core: record format 4 for `branch`/`branchSet`; the index fold reads them on the branch's own log (format 4) and on the parent's (format 2, old folders) | A |
| 2 | fin-store write side: create and `branchSet` write on the branch's own log; segment 4/4, `READER_VERSION` 4 | A |
| 3 | fin-store export: the first segment's `branchRecord`, parents-first export | A |
| 4 | fin-store import: classify by the directory's own first segment; wait for the parent's `forkSeq` | A |
| 5 | The orphan rule replaces the cascade (`ORPHANED`) | B |
| 6 | Subtree scope for `CHAIN_FORK` and branch conflict copies; `branches[].readOnly` | B |
| 7 | Derived state, verify, compaction and recovery on per-branch logs | B |
| 8 | Project file 3/3, database 13/13 (`m0013`), `OLD_LAYOUT`, re-blessed fixtures and contracts | C |
| 9 | Properties, e2e, spec "as built", the full set on three OSes | C |

**Decided, not reopened here.** §4.9's decisions (owner, 2026-11-16 and 2026-11-18): every device tags; per-branch logs; the orphan rule; subtree scope; format **4** (3 is `drop`'s); no upcaster, no conversion: older folders open read-only `OLD_LAYOUT` (U2-c (a), Owner check 3); stage 2's migration is **`m0013`**, version only (owner, 2026-11-23, #298 D1 question 2); stage 2 is written against `&dyn SegmentStore` (arch D55, #326 built).

**Out of scope.** Per-branch leases, the shared beat and `leases/` (stage 3, #216). The `LeaseAuthority` trait (arch D55 Tasks 6–7, after this merges). Any conversion of old folders. Changing `SCHEMA_VERSION` (stage 2 changes the record *format* of two kinds, not the model schema: §4.9.5's row has no schema step).

**Global constraints.**
- `AGENTS.md`: non-test source ≤ 600 lines, tests ≤ 1500; primitive ops only in `fin-core`; generated TS never hand-written (`pnpm regen`; `pnpm regen --merge` during a conflicted merge); no host names or absolute paths in tracked files.
- Files at or near the cap that this stage grows, each task naming its split: `derived.rs` 598, `recover/mod.rs` 546, `export/mod.rs` 538, `project_file.rs` 529, `migrations/mod.rs` 493, `fin-core/src/branch/mod.rs` 480, `segment.rs` 473, `import/mod.rs` 468, `import/rewind.rs` 464. Tests: `branch_collide.rs` 1218, `branches.rs` 1076.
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

**Seen-rev (arch D41).** `branch/seen.rs`, `seen_window.rs` have no kind filter, so today other agents' `branch`/`branchSet` records on `main` count in `SEEN_WINDOW_MAX` and show as seen notices. Stage 2 removes them from `main`; no seen-rev code changes, but its tests that count `main`'s records after a `branch new` are re-blessed (Task 9).

---

## Task 0: the `u2s1` fixture, from today's build

**Files:** `crates/fin-store/tests/fixtures/u2s1/` (new), `crates/fin-store/tests/fixtures_u2s1.rs` (new), the fixture's writer (an example or test-only helper beside the existing fixture writers).

- [ ] Before any other task, with the unchanged code: write a folder with `main`, a branch, a grandchild, a renamed and an archived branch, a `drop` and an import-made quarantine row; commit the folder and its `expected.json` (the state `snapshot.get`, `branch_index`, `verify` give). Task 8 needs this layout's bytes and only the pre-stage-2 build writes them.
- [ ] Its test opens it writable and matches `expected.json` now; Task 8 turns it into the `OLD_LAYOUT` test.

## Task 1: record format 4; the index fold on the branch's own log (fin-core)

**Files:** `crates/fin-core/src/record/mod.rs`, `crates/fin-core/src/branch/mod.rs` (480: if it passes 600, move the fold to `branch/fold.rs`), `crates/fin-core/tests/record.rs`, `crates/fin-core/tests/branch_index.rs` (or the existing fold tests).

- [ ] **Failing tests.** `record_format(Branch)` and `record_format(BranchSet)` are (4,4) (`record.rs:644-647` extended); `RECORD_FORMAT`/`MIN_READER` stay 2 for every other kind and `Drop` stays (3,3). The fold accepts a `branch` record that is the **first record of its own branch** (`seq = forkSeq + 1`, `parentHash = forkHash`, `forkHash` absent exactly when `forkSeq = 0`), and refuses one on another branch's log; a `branchSet` is accepted only on the branch it names (`info.branch == branch`), not on its parent. A `branchSet` on an archived branch is accepted; a content record is not (fold-level only; the store's refusal is Task 2).
  - **Old folders keep the old rule.** A `branch`/`branchSet` record at record format 2 (every folder written before this stage: the 4B and 4C fixtures, `u2s1`, every project made by today's build) is folded with today's rule (on the parent's log, `fork_seq < seq`, `branchSet` on the parent); one at format 4 with the new rule; a format-2 branch record on a child's own log, or a format-4 one on a parent's, is refused (`MALFORMED`). §4.9.5 keeps reads, verify, `tx.get` and the recovery listing working on `OLD_LAYOUT` folders, which still hold parent-log records.
- [ ] **Implement.** `record_format` gains the two kinds. The fold dispatches on the record's format: format 4 wants the first record of the child, format 2 today's placement. Parents-first order (`parents_first` `:471`) is unchanged: it orders by the fork relation, not by which log holds the record.
- [ ] **Done:** `cargo test -p fin-core`, clippy.

## Task 2: create and `branchSet` on the branch's own log; segment versions (fin-store write side)

**Files:** `src/branch/create.rs` (435), `src/write.rs` (428), `src/commit.rs` (`same_scope`), `src/import/cascade.rs` (the join only), `crates/fin/src/commands/try_cmd.rs`, `apps/finisherd/src/history.ts` (if the generation check needs it), `src/segment.rs` (473: if it passes 600, move the version table to `segment/version.rs`), `tests/branches.rs` (1076: new cases go to `tests/branch_logs.rs`), `tests/format_v4.rs` (new; beside `format_v2.rs`, `format_v3.rs`).

- [ ] **Failing tests** (`tests/branch_logs.rs`, `tests/format_v4.rs`):
  - create writes the child's first record at `forkSeq + 1` with `parentHash = forkHash`; the parent's head and generation do not move; the child's head is `forkSeq + 1` and its first edit lands at `forkSeq + 2` (§4.9.6 "create records the child's first record and leaves the parent's head alone");
  - rename, archive and restore write `branchSet` on the branch's own log; an archived branch takes its own `branchSet` and refuses content with `BRANCH_ARCHIVED` (§4.9.6);
  - a deduped create retry (same txId) answers the same branch: the retry's scope is checked against the **child's parent** from `branch_index`, since `existing.tx.branch` is now the child (`create.rs:116-122`, `:160`);
  - `version_for`: a segment holding a `branch` or `branchSet` record is 4/4; one holding a `drop` is 3/3 (4/4 if it holds both); other non-`main` segments 2/2; `main` without either as today; decoding a 4/4 file under `READER_VERSION 3` is `NEWER_FORMAT`; a `branch` record in a file below 4 is corrupt (as `drop` below 3 is, `segment.rs:226-244`).
  - **the create's order:** the child's `branch_index` row (head `forkSeq`) and its fork snapshot at `forkSeq` are staged in the transaction **before** the first record is appended, so `metadata_draft(ctx, &child, …)` finds the child's head (today `ctx.head` of an unknown branch is `BRANCH_NOT_FOUND`: the row appears only in `append`, and the snapshot is inserted after it, `create.rs:359-362`, `write.rs:128-160`); a dry run stages and rolls back the same way;
  - **a fork below the head with partial state:** the child is marked partial, and its first record (metadata, no content) is still appended: the `branch` record is exempt from `append_placed`'s partial refusal (`write.rs:~195`), the child's content writes stay refused while partial. One test each: a fork at the head, a fork below the head of a partial parent;
  - **`created_seq`** keeps meaning "the seq of the branch's `branch` record", now `forkSeq + 1` on the child. The cascade's join `t.branch = b.parent AND t.seq = b.created_seq` (`import/cascade.rs:101-102`) is rewritten in this task to the fork point, `t.branch = b.parent AND t.seq = b.fork_seq` (with `fork_hash` compared), which is the trigger Task 5's orphan rule uses; `tests/cascade.rs` stays green through Batch A;
  - **`fin try --idem-key` retries:** `retried_parent` (`crates/fin/src/commands/try_cmd.rs:159-173`) reads the parent as the committed `branch` record's `tx.branch`; with the record on the child that is the try itself. It reads the parent from `branch_index` (the created branch's `parent`) instead; test: a retried `fin try` with the same key forks from the first attempt's parent. finisherd's `publishResult` routes each record by `tx.branch` with `generations[tx.branch]` (`apps/finisherd/src/history.ts:136`): check the store's answer carries the child's generation, with a test of the `branch.create` publish.
- [ ] **Implement.** `plan_create_with` stages the child (index row, fork snapshot), then appends `Link::Branch` through `metadata_draft(ctx, &child, …)` as the child's first record; the parent is read for `forkSeq`/`forkHash` and for `refuse_partial`, never written. `key_reused` (`create.rs:221,227`) compares against the child's parent. `plan_set` writes on the branch itself; `expect_head` still compares against the branch's head. `READER_VERSION` 4. Re-bless `create_branch_appends_branch_record_on_parent` and `rename_and_archive_are_branch_set_on_parent` into their own-log versions (each re-bless names the reason in its commit).
- [ ] **Done:** `cargo test -p fin-store --test branches --test branch_logs --test format_v2 --test format_v3 --test format_v4`.

## Task 3: export: the first segment names its own first record

**Files:** `src/export/prepare.rs` (256), `src/export/rows.rs` (218), `src/compact/pack.rs` (`branchRecord` equality `:112,202`), `tests/branch_follow.rs` (947).

- [ ] **Failing tests.** A child's first exported segment carries `branchRecord` naming the `branch` record it holds (seq `forkSeq + 1`), has no `prev`, and its first record's `parentHash` is `forkHash` (re-bless `export_branch_first_segment_has_no_prev_and_parent_is_fork_hash`); a `main` export after `branch new` holds no `branch` record; packing keeps `branchRecord` equality.
- [ ] **Implement.** `prepare.rs:30-47,93,113,166` takes the header from the child's own first record; the parents-first rule in `export/rows.rs:25-45` stays (a child's first record refers to `forkHash` on its parent, which must be in the folder first), its comment re-justified by the fork reference instead of the parent's `branch` record.

## Task 4: import classifies a directory by its own first segment and waits for the parent's `forkSeq`

**Files:** `src/import/{pass,branches,aside,records}.rs`, `src/import/mod.rs` (468), `src/branch/index.rs` (`hash_on`, `bad_fork`), `tests/branch_follow.rs`.

- [ ] **Failing tests** (§4.9.6 "import classifies a directory by its own first segment and waits for the parent's `forkSeq`"):
  - a follower learns a branch from the directory's own first segment (re-bless `follower_learns_branch_from_parent_record`);
  - a child directory waits (`unknownBranches`) while its parent is unknown, and while the parent's resolved chain has not reached `forkSeq`; it is applied, in any arrival order, once both hold (re-bless `child_segments_before_branch_record_wait`);
  - a grandchild waits on its parent the same way, parents first.
- [ ] **Implement.** The worklist (`pass.rs`) seeds non-`main` directories from their first segment's `branchRecord`; `leftovers` (`aside.rs:81,96`) adds "parent's chain short of `forkSeq`" to the reasons a directory waits. `hash_on`/`bad_fork` read the fork from the child's first record.

## Task 5: the orphan rule replaces the cascade

**Files:** `src/import/cascade.rs` (202, replaced by `src/import/orphan.rs`), `src/import/rewind.rs` (464), `src/import/apply.rs` (315), `src/import/branches.rs`, `src/import/quarantine.rs`, `src/import/aside.rs`, `src/verify/branches.rs`; tests `tests/cascade.rs` → `tests/orphan.rs`, `tests/integration_rewind.rs`, `tests/branch_collide.rs` (1218: new cases to `tests/orphan_collide.rs`).

- [ ] **Failing tests** (§4.9.2 "The orphan rule", §4.9.6):
  - a child is orphaned when its parent's resolved chain holds a record at `forkSeq` other than `forkHash`, or when the `forkHash` record is a current quarantine row; every exported record of the child is quarantined `ORPHANED` with detail `fork <hash12> at seq N set aside` (origin by §3.6.2 step 6a rule 1), its unexported records `DIVERGED_TAIL`; descendants follow, parents first;
  - **every arrival order:** the exhaustive three-segment arrival test of §3.12 (`every_arrival_order_ends_in_the_same_state`, `cascade_converges_in_every_arrival_order`) extended to a parent rewind under a child and a grandchild; every follower ends with the same quarantine set and reasons, including one that never applied the child;
  - an orphan comes back when the parent's line does (a lying pack; a winner set aside later): `ORPHANED` rows' `current` follows the verdicts like `SUPERSEDED`;
  - a child whose fork point lies beyond an unsettled `CHAIN_FORK` on its parent is `pending`, not orphaned;
  - the stale-epoch, diverged-tail, id-collision and malformed-ancestor triggers each orphan a child (one case each);
  - Decision 33 (a `br<n>` made twice) still holds: two first records for one branch id are held by `(epoch desc, txHash asc)`, the loser inert with its subtree `ID_COLLISION` (re-bless `reused_id_converges_in_every_arrival_order`, `same_id_on_different_parents_converges_in_every_order`, `winner_record_later_superseded_gives_the_id_back`, `branch_set_after_a_lost_collision_is_inert`).
- [ ] **Implement.** `ORPHANED` joins the reasons (`quarantine.rs:50-61`, `aside.rs:33`, `verify/branches.rs:23`) as a verdict-following reason in `upsert`/`flag_current`. The verdict is a function of the parent's resolution and the set of segments only (no arrival-order state): computed after each pass from `branch_index` and the parent's resolved chain at `forkSeq`. The step 6a (d) path (`rewind.rs:33-39,172,194-208`, `branchBase.<b>`) and `cascade::lost_children` go; `apply.rs:130,182-183`'s diverged-tail cascade becomes the orphan verdict. Recovery still offers orphans as `recovered-*` (Task 7).

## Task 6: subtree scope for `CHAIN_FORK` and branch conflict copies; `branches[].readOnly`

**Files:** `src/import/report.rs` (156), `src/import/mod.rs:421-438`, `src/status/mod.rs` (458), `src/newer.rs`, `src/write.rs`, `src/export/mod.rs` (538: the per-branch stop goes to `export/scope.rs`), `src/copies.rs`, `crates/fin-store/examples/export_schema.rs`; generated `schema/fin-core.schema.json`, `packages/contracts/src/generated/*` and `packages/core-types` (by `pnpm regen` only); `crates/fin` status output; tests `tests/branch_scope.rs` (new), `crates/fin/tests/fixtures/rpc/project-status.*`.

- [ ] **Failing tests** (§4.9.2 "Fork and conflict-copy scope", §4.9.6 "`CHAIN_FORK` and a conflict copy on `br…` leave `main` and the siblings writable and exporting"):
  - a `CHAIN_FORK` on `br…` makes that branch and its descendants read-only; `main` and sibling branches commit and export;
  - a conflict copy maps to a branch when its name, without the provider's marker, is one of that branch's files (a segment, a snapshot, the branch directory, its compaction manifest); it scopes like a fork;
  - any other conflict copy (a Finisher file under a name not its own) keeps project-wide `CONFLICT_COPY`; copies of per-device files (claims, claim sets) are listed only;
  - `NEWER_FORMAT`, `OLD_LAYOUT` and `IMPORT_ERROR` stay per project;
  - `project.status` lists `branches[].readOnly` (reason, and the branch whose fork or copy caused it) for exactly the affected subtree; `fin status` shows it.
- [ ] **Implement.** `ReadOnlyReason` gains a per-branch form; `report.fork` becomes per branch; `Store::read_only(branch)` answers per branch and the project-wide answer is the project reasons only; `write.rs` checks the branch's scope; export skips scoped branches and continues for the rest. Contracts: `BranchStatus.readOnly` optional (additive), regenerated with `pnpm regen`. The manual recovery of §4.5 then moves only that branch's files (Task 7).

## Task 7: derived state, verify, compaction and recovery on per-branch logs

**Files:** `src/derived.rs` (598: split first, e.g. `derived/branches.rs`), `src/verify/branches.rs` (315), `src/verify/folder.rs:156-165`, `src/compact/view.rs:230`, `src/branch/lineage.rs:529` (`branchRecord`/`fork_hash` readers), `src/compact/supersede.rs` (437), `src/rebuild/*`, `src/recover/{mod,run,rows,groups,marks,naming}.rs` (`recover/mod.rs` 546: new code to `recover/branch_logs.rs`); tests `tests/branch_collide.rs` (`compaction_never_packs_across_branch_records`, `rebuild_seeds_below_the_first_branch_record`), `tests/recover*.rs`, `tests/rebuild*.rs`.

- [ ] **Failing tests:**
  - a rebuild from the folder alone restores every branch, names, archive state and fork points (§4.9.6), including a branch whose parent was compacted past `forkSeq`;
  - `verify` checks `branch_index` against the per-branch logs, and lists `ORPHANED` among the aside reasons; `verify` on the 4B fixture and on `u2s1` (parent-log records, format 2) still passes;
  - compaction never packs a branch's first record with records of another branch, and never drops the parent's record at `forkSeq` while a child's `forkHash` names it (the rule `compact/supersede.rs:285` `first_branch_record` keyed to fork points instead of the parent's `branch` record);
  - `fin project recover --create` writes the recovered branch's `branch` record as the child's first record (§4.5, §4.9.6), and a recovered `branchSet` on the recovered branch's own log; the archived-parent refusal (`recover/run.rs:165-172`) still holds;
  - recovery groups (`recover/groups.rs:148,174`) read a branch's rows from its own log.
- [ ] **Implement** in that order: split `derived.rs`; `derived::compute` folds each branch's first record from its own log, parents first; then verify, compaction, recovery.

## Task 8: project file 3/3, database 13/13, `OLD_LAYOUT`, re-blessed fixtures

**Files:** `src/project_file.rs` (529), `src/migrations/m0013_branch_logs.rs` (new), `src/migrations/mod.rs`, `tests/old_layout.rs`, `tests/fixtures_v9.rs`, `tests/fixture_4b.rs`, `crates/fin/tests/fixtures/rpc/{branch-create,branch-set,branch-list,project-status,project-recover*,history-*}.*`.

- [ ] **Failing tests:**
  - new projects write `finisher.project.json` 3/3 (`new_projects_write_format_2` → `_3`); a folder at 2 opens read-only `OLD_LAYOUT` with reads, verify, `tx.get` and `recover --import`'s listing working (§4.9.5); a folder above 3 is `NEWER_FORMAT` and never takes the lease;
  - the `u2s1` fixture (Task 0: project file 2, made by today's code) opens `OLD_LAYOUT` with its state intact (Task 0's test turned into the `OLD_LAYOUT` test);
  - each old fixture (SP2, 4A, 4B, 4C) keeps its one `OLD_LAYOUT` test with the identical state (`old_fixtures_open_old_layout_with_their_v9_goldens`): unchanged, since those folders already open `OLD_LAYOUT`;
  - `DB_VERSION` 13, `MIN_READER_VERSION` 13 (`migrations/mod.rs:425-452`); `m0013` is a frozen version-only step modelled on `m0003_version.rs`, registered `breaking(12, None, m0013_branch_logs::run)`; a 13 database refuses an older reader with `DB_TOO_NEW`.
- [ ] **Implement**, then re-bless the RPC fixtures whose values change (`branch-create.response.ndjson`: `tx.branch` becomes the child, `record.rev` and the branch head `forkSeq + 1`; `main`'s rev in `history-*` and `project-status` after a `branch new`), each with its reason in the commit.

## Task 9: properties, e2e, spec as built, the full set

**Files:** `tests/props_replay.rs`, `tests/props_devices.rs`, seen-rev tests that count `main`'s records after a `branch new`; `scripts/e2e/history.mjs`, `history-extra.mjs`, `auth.mjs`, `diagnostics.mjs` (revs read after `branch new`); sub-project 4 spec §3.4, §3.6, §3.6.2, §3.7, §3.8, §4.1, §4.5, §4.6, §4.9.2 and §4.9.6 ("as built" marks); arch spec rows that cite branch records on the parent (search `branch record`).

- [ ] `props_replay` with branches on their own logs (§4.6), asserting §4.9.6's "Done": no `branch` or `branchSet` record on any log but its own branch's, over every generated history; `props_devices` extended to per-branch logs (§4.6 item 7).
- [ ] e2e history scenarios re-run; any rev that moved because `main` no longer holds `branch` records is re-blessed with the reason.
- [ ] The §4.8 `history` row re-run on one NAS host pair (needs the NAS; recorded in §4.8, raw runs in `archive/`).
- [ ] Spec: each section in §4.9.6 stage 2's list marked as built; §4.9's state line updated.
- [ ] **The full set** on Linux, macOS and Windows: `cargo test --workspace`, `pnpm test`, `pnpm gates`, `pnpm e2e` (§4.9.6). Then a fresh review, then merge `merge: u2-stage2 (#215) into sp4c-edit-breadth`; arch D55 Tasks 6–7 start from that merge.

---

## Batches and review

- **Batch A (Tasks 0–4): where the records live.** Mergeable into the stage branch on its own: create, `branchSet`, export and import on per-branch logs, with the cascade still in place. The cascade's SQL keys on `created_seq` (`import/cascade.rs:102,113,143`); Task 2 decides what `created_seq` holds once the record is the child's first (the parent's `forkSeq` or the child's `forkSeq + 1`) and keeps the cascade tests green until Task 5 replaces it. Review: a fresh reviewer.
- **Batch B (Tasks 5–7): what happens when a parent's line is set aside.** The orphan rule, scope, derived state. Review, fresh; the arrival-order tests are the review's focus.
- **Batch C (Tasks 8–9): versions and the full set.** The record and segment formats (4) and `READER_VERSION` 4 come with Task 1–2, where the records move; the project-file and database versions (which make today's folders `OLD_LAYOUT`) come last, in Task 8, so Batches A and B test against today's folders and Task 8 re-blesses in one place.

## Dependencies

- **Waits for:** the owner's approval of §4.9 (Fable judge reviewing, 2026-11-25).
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

1. **Folders made before this stage turn read-only.** Every project made by today's build (project file 2) opens `OLD_LAYOUT` once stage 2 merges, dogfood projects included. Decided: no conversion (U2-c (a), §4.9.5, Owner check 3). If dogfood projects should survive, the "re-export history into a new project" command is extra scope to ask for before the merge.
2. **A create's answer names the new branch as its log.** `CommittedTx.branch` names the log a record is on; for `branch.create` and `branchSet` that is now the branch itself. `fin try`'s retry (Task 2) is the one known reader that took it as the parent; any external script doing the same changes too.

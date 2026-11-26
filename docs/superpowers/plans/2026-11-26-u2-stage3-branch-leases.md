# U2 stage 3: per-branch leases with one beat per server, the §3.13 lease fault suite per branch, the lifted single writer (#216) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.**

*Written 2026-11-26 (CET) against integration `sp4c-edit-breadth` at `c6587f94e` (schema 10, stage 2 built and merged: per-branch logs, subtree scope, `read_only_for`, `REMOTE_OWNER`, project file 3/3, database 13/13; arch D55 Tasks 6–8 merged: `LeaseAuthority`, `Store` given its authority, the in-memory proof). Revised the same day after the Fable judge's rulings on D1 and D2 and the Opus plan review. Issue: Gitea #216 (closed as planned work; this plan is its record). Design: sub-project 4 spec `docs/specs/2026-11-04-sub-project-4-core-breadth-design.md` §4.9.3 (per-branch leases, the shared beat, the scheduler thread per project, the shared fence pass, acquisition on demand, multi-branch writes, idle release, bindings, the per-branch ordering rule, per-branch read-only, status and takeover), §4.9.4 (`relayFor`; `REMOTE_OWNER` built in stage 2), §4.9.5 (stage 3's row), §4.9.6 (stage 3's tests, cross-host suite, done), §4.9.7 checks 1 and 5, §4.9.2 "Privacy" (stage 3's part) and "Fork and conflict-copy scope", §3.5, §3.6 "The ordering rule", §3.13. Builds on arch D55 (plan `2026-11-23-arch-store-seam.md`, Tasks 6–8 built notes).*

**Status.** Ready for the owner. D1 and D2 are decided (Fable judge, 2026-11-26; "Design points" below; the spec carries both). One conditional remains inside Task 10: whether (a″) is built is decided by measurement, by a rule fixed here. Line numbers are at `c6587f94e`; re-check them when each task starts.

**Scope.** One issue, sixteen tasks (0–14 and 5a) in four review batches, on one branch `u2-stage3` cut from `sp4c-edit-breadth`, with its `.work/u2-stage3.md` handoff (§4.9.6: each stage is its own branch and a fresh review). Task 5a was added in review so the task numbers the rulings cite stay valid.

| Task | What | Batch |
|---|---|---|
| 0 | The `u2s2` fixture; the write-latency and lock-time baseline (the (a″) gate's harness) | A |
| 1 | `leases/` layout and codecs: record v4 (`run`, `stampServerMs`, `relayFor`), beat v1, per-branch claims, device-hash names | A |
| 2 | `LeaseScope::Branch`; the per-branch contender (beside today's project lease, which the store keeps) | A |
| 3 | The beat and the scheduler thread per project: `beat.lock`, `SERVER_ID_SHARED` by `run`, one self-fence deadline, the restart shortcut after the copy-class renewal | A |
| 4 | The shared fence pass (`LeaseAuthority` method), one listing per pass, per-branch loss by evidence | A |
| 5 | Idle release and the activity signal; the release retry moves into the authority | A |
| 5a | **The switch:** the store takes `main` through `leases/`; every reader of the old lease files moves with it (rewind, scan, xhost, finisherd/fin-node tests, e2e) | A |
| 6 | The store holds a lease per branch: acquisition on demand, multi-branch writes all or nothing, per-branch epochs, fencing over the set | B |
| 7 | The ordering rule per branch, D2's inline pass and `CATCHING_UP {branch, retryAfterMs}`; export and compaction per branch | B |
| 8 | Read-only per branch in the store: lease reasons per branch, precedence, `LEASE_HELD` details (no wire change) | B |
| 9 | `relayFor` (§4.9.4) | B |
| 10 | The lifted single writer: (a′) per-branch `commitLock` and the phased write; (a″) only if the gate passes | C |
| 11 | Bindings: `Store::bind(branch)`, fin-node, finisherd's writer sessions (after Task 10) | C |
| 12 | Interfaces: the wire change (`leases`, `beat`, `takeover --branch`), contracts, fin-node, finisherd, `fin`, regenerated types and `fin-outputs.json` | D |
| 13 | Project file 4/4, database 14/14 (`m0014` `lease_branches` and its floor), `OLD_LAYOUT` for stage-2 folders, re-blessed fixtures | D |
| 14 | Properties, the whole-folder privacy scan, the cross-host harness per branch, spec as built, owed rows | D |

**Decided, not reopened here.** §4.9's decisions (owner, 2026-11-16, 2026-11-18, review 2026-11-25): U2-b (c), on-demand per-branch leases with one heartbeat per server; one scheduler thread per open project, never one per lease (§4.9.7 check 5); the layout and record/beat shapes of §4.9.3; §3.5's mechanism (claims, epochs, self-fence, release, takeover, restart shortcut, storage-kind parameters) carried over per branch; the device hash in beat and probe names, in the record's and beat's `serverId` and in the record's `holder` (§4.9.2 "Privacy"; the beat has no `holder`); `relayFor` is the effective appender's hash when it is not claimed locally, and a lease takeover writes no transfer (§4.9.4); lift the single SQLite writer per server inside stage 3 (§4.9.7 check 1), designed as D1 below; D2 below; `LEASE_HELD` is a `PROJECT_READ_ONLY` reason, not an error code; no conversion of older folders: stage-2 folders open `OLD_LAYOUT` (U2-c (a)); stage 3's migration is **`m0014`** `lease_branches(branch, epoch)`, database 14/14 (owner, 2026-11-23; table shape: judge, 2026-11-26); *(renumbered 2026-11-26: #639's present marks took `m0014`, so stage 3's step is `m0015`, database 15/15; Task 13 uses those numbers)* stage 3 is written inside `FolderLeaseAuthority` and against `fin_store::lease::authority` (arch D55, #326 built). `Holder` is `#[non_exhaustive]` so `relayFor` joins it without breaking callers; the authority owns the release retry (Task 6 built notes).

**Out of scope.** Sub-project 12's push and pull, `fin branch takeover`/handover and the transfer records they write, writing `replicaOf`: stage 3 builds `relayFor`'s record field, its acquisition entry point and its refusal, and only a test hook acquires a relay lease until then (Task 9). Shallow pull. Changing `SCHEMA_VERSION`/`MIN_READER_SCHEMA` (stage 3 has no record or op change, §4.9.5). Any conversion of stage-2 folders. Sub-project 7's multi-branch applies (Task 6 builds the all-or-nothing path they will use; recovery's `--create` is today's only caller). A process-wide scheduler thread (check 5 rejected it). A client's declaration that it edits a branch (§4.9.3 "Bound sessions": not built in stage 3; needs its own design).

**Global constraints.**
- `AGENTS.md`: non-test source ≤ 600 lines, tests ≤ 1500; primitive ops only in `fin-core`; generated TS never hand-written (`pnpm regen`; `pnpm regen --merge` during a conflicted merge); a new RPC, error code or command in its feature module, never a generated index; no host names, user names or absolute paths in tracked files; signal only processes you started.
- **Files at or over the cap that this stage grows, each split before it grows** (the task that first grows it does the split, in its own `refactor:` commit): `lease/clock.rs` 600, `lease/acquire/mod.rs` 598, `lease/mod.rs` 594 (`Params` and `LeaseState` to `lease/params.rs`, `lease/state.rs`), `lib.rs` 591 (Task 10 moves the field groups into `store/` submodules), `tick.rs` 587 (the lease control to `tick/leases.rs`), `write.rs` 561 (the refusals to `write/refuse.rs`; Task 10's phases to `write/phase.rs`), `export/mod.rs` 557, `import/mod.rs` 550 (the read-only error builders to `import/errors.rs`). Tests: `tests/lease.rs` 1450 (new per-branch cases go to `tests/lease_branch.rs`), `tests/folder_io_gate.rs` 1147.
- **Every new folder access** is the lease's own (`lease/**`, table B of the seam plan) or goes through `SegmentStore`; `tests/folder_io_gate.rs` stays green and its `Lease` class stays limited to `lease/**`.
- **The lease regression set (stage 2's trap: a task that changes what an existing suite reads must move that suite in the same task).** Every task's **Done** runs, besides its own tests:
  - `cargo test -p fin-store --test lease --test lease_release --test lease_seam --test lease_swap --test lease_sync --test newer_lease --test integration_lease --test integration_rewind --test integration --test locked --test privacy --test scan --test codec --test collect --test compact --test compact_unlocked --test folder_seam --test folder_io_gate --test branch_authority --test reserved_links_maint --test old_layout` (every fin-store suite that names a lease file, plus `locked` and `old_layout`), and
  - `cargo check -p fin-store-xhost --all-targets` (the harness reads lease files and hooks: `verify.rs:33-47`, `main.rs:252`, `node.rs:162,430,478`).
  A suite in this set changes only in the task that changes what it reads, and that task names it.
- **Verification (owner rule for this stage):** each task runs the targeted tests it names, the regression set, `cargo clippy` on the touched crates and `pnpm gates`; no `cargo test --workspace`, `pnpm test` or `pnpm e2e` except where the owner asks (Task 14 names where §4.9.6 asks for the full set; running it is the owner's call at the merge). TS suites run through the root vitest (`pnpm vitest run <files>`); fin-node's TS tests need `pnpm --filter @finisher/fin-node build:test` first.
- **One implementer at a time, tasks in order**, throughout. `lease/**` (Tasks 1–5a), `tick.rs`/`export/policy.rs`/`write.rs`/`status/mod.rs` (Tasks 6–9) are shared; **Tasks 10 and 11 are sequential** (both edit fin-node `engine.rs` and finisherd `projects.ts`); Task 12 follows 11 for the same reason.
- One `CARGO_TARGET_DIR` per worktree, outside the checkout; `df -h` before a full build (clean first under 25 GB).

---

## Where stage 3 meets the code today

Line numbers at `c6587f94e`, under `crates/fin-store/src/` unless stated.

**The seam (arch D55, built).** `lease/authority.rs` (354): `LeaseScope { Project }` `:34-38` (doc `:33` names `Branch(String)`); `Holder { server_id, description }` `#[non_exhaustive]` `:45-50` (doc `:43` names `relayFor`), `Holder::new` `:53`; `Observed { record_present }` `:62-66`; `LeaseAuthority { contender(scope, who), observe(scope) }` `:69-77` (module doc `:18-20`: stage 3 adds `Branch`, one shared-fence method, idle release inside the authority); `LeaseContender { try_acquire(floor), takeover(confirm, floor) }` `:84-97`, the floor `FnMut() -> Result<u64, LeaseLost>`; `HeldLease { epoch, check, quick_check, check_recent, state, previous, release(self: Box), fence, as_any }` `:100-135` (`release`'s doc `:121-126`: the retry moves into the authority); `LeaseFence { check, quick_check, is }` `:139-144`; `FolderLeaseAuthority { dot, params, lock }` `:147-153`, its `contender` matches `Project` only `:167-170`, `observe` is `dot.join(record::FILE).exists()` `:185`. Test lease `FixedLease`/`FixedFence` `:250-350`. In-memory double `tests/seam_support/mem_lease.rs` (one record, CAS, no beat).

**The lease files (all project-wide today).** `lease.json`: `record::FILE` `record.rs:21`, hard-coded again at `acquire/publish.rs:144`; codec `record.rs` (208): `RECORD_SIZE 512` `:17`, `MAGIC "finisher-lease"` `:18`, `VERSION 1` `:19`, `LeaseRecord {magic, version, server_id, epoch, heartbeat, holder, probe_server_ms, released}` `:24-45`. Claims `claim.rs` (245): `lease.claim-{epoch:08}` `:21-22`, parsed `:27`, contents the raw server id `:193`, `owner` `:203`, `highest_segment_epoch` (all branches) `:235-238`. Probe `clock.rs:264-266` `lease.probe-{server_id}`. `holder` is `describe_holder` (host name and version) `lease/mod.rs:222-224`; `valid_server_id` (1–64 of `[a-z0-9]`, a 64-hex hash fits) `:214`.

**Other readers of the lease files** (each moves in Task 5a). `import/rewind.rs:80-93` `lease_top(dot)`: the highest epoch of `lease.json` and any `lease.claim-*`, rewind condition (c) (`:28-31`, `:200-203`), read before the pass's transaction (`import/mod.rs:331-346`). `scan/mod.rs:4-17`: own lease files directly in `.finisher/` are skipped, any other directory is not scanned (so `leases/` would be invisible); `conflict_names.rs:32-41` `is_lease_name`, `:137` `is_probe_copy`. fin-store-xhost: `verify.rs:33-47` (`lease_files` reads `lease.json`, claims, probes), `main.rs:252` (deletes `lease.*`), `node.rs:162,430,478` (`heartbeats()`, `failed_heartbeats()`, `fail_heartbeats` hooks). finisherd: `apps/finisherd/test/projects.test.ts:351` (reads `lease.json`), `test/storage.test.ts:139,148,160` (removes `lease.json`, expects `LEASE_LOST`/`LEASE_HELD`). fin-node: `packages/fin-node/test/storage.test.ts:507` (removes `lease.json`; `status.lease` at `:136-149,289,497-511`). e2e: `scripts/e2e/history-extra.mjs:80` (deletes `lease.*`), `review.mjs:182` (reads `.finisher/lease.json`), `storage.mjs:83-89`, `diagnostics.mjs:247`, `auth.mjs:135`.

**The heartbeat is per lease.** `Lease::start` spawns `"fin-lease-heartbeat"` per lease `lease/mod.rs:356-358`; `heartbeat.rs` (214): poll 250 ms `:75-78`, next beat `last_ok + heartbeat` `:68,90`, retry 1 s (`RETRY_AFTER` `mod.rs:104`); `beat` `:117-214` = re-probe `:128-130`, `verify` `:134` and `no_newer_claim` `:135` (`fence.rs` 131), stop/deadline `:140,143`, link check `:152-158`, `write_in_place` `:159`, read-back `:175-199`, claims and deadline again `:201,204`, `registry::wrote` `:205`. Counters: `Status.heartbeats` `mod.rs:286`, `failed` `:292`, the record's `heartbeat` `heartbeat.rs:145`. `Drop for Lease` stops and unregisters `mod.rs:491-496`. `Params::for_kind` `mod.rs:143` (sync 120/60/300 s `:146-148`; else 10/5/45 s `:152-154`; `self_fence`, `min_unchanged`, `auto_takeover`, `poll` `:157-168`). Release `release.rs` (143) `:44,53`, called from `export::close` `export/mod.rs:194-209`. Registry `registry.rs` (195): process-global, `Key(path, server id, folder identity)` `:44`, `Entry {epoch, live, last}` `:47-51`, `last_epoch` `:126`. Restart shortcut `server_lock.rs` (68): `ServerLock {path, shortcut}` `:27-31`, `same_host` (by `describe_holder`'s host prefix) `:64`; built in `open.rs:310-321` as `<server-data>/projects/<id>/lease.lock`.

**The store holds one lease.** `export/policy.rs` (292): `StoreLease(Option<Box<dyn HeldLease>>)` `:73-74` (`not_held` `:78` with today's reason "this server does not hold the lease", `check_recent` `:100`, `fence` `:116`, `real` `:122-129`); `Fence(Option<Arc<dyn LeaseFence>>)` `:135-136`, `is_current` `:156`. `ExportState.lease` `export/mod.rs:180`. `tick.rs` (587): docs for the ordering rule `:65-86`; `DIR_CACHE_WINDOW` 10 s `:103`, `MACOS_DIR_CACHE_WINDOW` 65 s `:114`, `poll_every` `:135-141`; `Gate { Open, Pending {wait_until} }` `:156-163` (one gate); `LeaseCtl {params, holder, contender, seen, gate, check_error, last_poll, fixed, authority}` `:167-182`; `takeover` `:281-306`; `contender()` builds `LeaseScope::Project` `:363-374`; `try_acquire` `:386-407`; `acquired` (wait conditions, gate, `io_gen`) `:410-428`; `folder_has_other_writes` `:433-447`; `recheck_result` `:450-456`; `release_lost` `:460-468`; `after_pass` (the gate opens) `:473-500`; `lease_state` `:514-519`; `set_lease_for_test` `:559-563`. `tick/phased.rs` (401): `run` `:208-270`, `recheck_fence` `:306-311`, `lease_steps` `:316-339`. `newer.rs` (89) drops the lease `:54-56`; `devices/twin.rs:71-80` `drop_shared` likewise.

**The write path.** `write.rs` (561): `TRUSTS_CHECK` 1 s `:38`; `WriteCtx {epoch: Option<u64>, …, scopes, authority, deferred}` `:68-107`; `guarded` order `:123-138` (subtree → `REMOTE_OWNER` → deferred lease → guard → `CATCHING_UP` (seed, #578) → partial); `Store::write(&mut self, first_tx_id, dry_run, f)` `:393-398`: dedupe `:402`, twin `:413`, project read-only `:416`, `lease_read_only` deferred when branch reasons are possible `:419-429`, `ensure_namespace` `:432`, `check_recent(TRUSTS_CHECK)` before the database lock `:438`, IMMEDIATE `:451-453`, dedupe again `:454`, epoch applied `:462-464`, deferred error `:490-494`, `quick_check` at the same epoch `:516-526`, commit `:542`. One epoch per write, project-wide.

**Read-only and errors.** `status/mod.rs` (510): `BranchStatus.read_only: Option<BranchReadOnly>` `:136` (`scope.rs:37`); `ProjectStatus.lease: LeaseState` `:174`, `lease_check` `:176`; `Store::read_only` `:334-340` (project → `main`'s subtree → lease), `read_only_for(branch)` `:346-350`, `branch_read_only` `:354-373`, `lease_read_only` "stage 2: per project" `:428-442`; `stable()` drops `HeldElsewhere` ages `:503-510`. `LeaseState {Held, HeldElsewhere{holder, epoch, ageServerMs}, Stale, Lost}` `lease/mod.rs:173-193`; `LeaseLost {reason, transient}` `:196-202`. `ReadOnlyReason` `import/report.rs:120-134` (codes `:139-147`, fixes `:154-175`). Builders `import/mod.rs`: `read_only_error` `{reason, projectId}` `:212-221` (no branch: `LEASE_HELD` comes out here), `catching_up_error` `{reason, projectId, branch, seedBranch, seedRebuildFailed?}` `:226-253`, `lease_lost_error` `{reason, projectId, cause}` `:256-271`. `REMOTE_OWNER`: `branch/authority.rs` (403) `refusal` `:290-310`, `Authority {home, claims, own}` `:66-71`, `may_append` `:74-84`, `foreign` `:87-94`, `effective` (meta row `authority:<branch>`) `:98-104`. `LEASE_TAKEOVER_REFUSED` details `lease/refusal.rs` (37). Error codes `crates/fin-errors/src/codes/store.rs:54-56` (only `LEASE_LOST`, `LEASE_TAKEOVER_REFUSED`, `PROJECT_READ_ONLY` are codes).

**Export and compaction fences.** `export_with` `export/mod.rs:224-320`: `begin` `:250` (`:323-336`), one `fence.check()` `:256`, per-branch loop `:276-311`, subtree skip `:366-372`; `plan_step` takes `lease.fence()` `:429`; `export/step.rs` (253) `fence.check()` `:68,128-129` (`a.epoch <= e`); `planned_segment_name` `:546`. Compaction: `compact/mod.rs` `Fence {Held, Lost}` `:207-210`, `fence_at` `:214-222`; `compact/planned.rs` (85) captures `lease.fence()` `:23`, `check(min_epoch)` `:39-44`, `held` `:48-57`; callers in `cleanup.rs`, `pack.rs`, `claim_sets.rs`, `phased.rs`, `finish.rs`, `snapshot.rs`, `supersede.rs`.

**Open and create.** `open.rs` (425): `Backends {folder, authority}` (`folder/mod.rs:246-252`); `authority_for` `:136-153`; `Store::new` `:310-324`; `start` `:371-401` (`try_acquire` `:385`, then `import_pass` `:389`). `create.rs` (368): `start(None)` `:287`; `CREATOR_LEASE_WAIT` 10 s `:61`; `wait_for_creator_lease` polls `observe(&LeaseScope::Project)` `:351,359-368`. The copy-class renewal (`otherDirectory`, `otherMachine`, `sharedId`; §4.9.2 "As built", `server_id::copied`) runs when the server data opens.

**The single writer, three layers deep.**
- *fin-store:* `Store` (`lib.rs:248-319`) has one `rusqlite::Connection` `:249`, `RefCell` caches (`heads` `:281`, more at `:292,296,298`), ~79 `&mut self` and ~72 `&self` methods; its doc `:247` says "Not `Sync`; callers serialise access (one writer per project)". Planning (normalise, rebase, apply, diff, id minting from `id_counters`, `counters.rs`) all runs inside the IMMEDIATE transaction (`commit.rs` `commit_in` `:143`). Id counters only go up; gaps are allowed (`counters.rs:15-16`).
- *fin-node:* one `Engine` per project, `Inner.state: Mutex<State>` with `State::Open(Box<Store>)` (`crates/fin-node/src/engine.rs:17-27,45`); every short call (a read included) locks it (`with_store` `:92`); the maintenance thread takes it per tick step (`maintenance.rs:294-320`; the tick is already phased: folder I/O outside the store, `tick/phased.rs` `StoreAccess`); long calls take the store out (`worker.rs`, `Busy`).
- *finisherd:* `OpenProject.commitLock: Semaphore(1)` per project (`apps/finisherd/src/open-project.ts:17`, `projects.ts:105`), taken for commits and history ops (`projects.ts:70,165,423,443,495`).

**Writer sessions (for bindings).** No `bind` exists anywhere. Sub-project 7 sessions start in `openSession` (`apps/finisherd/src/agent/credentials.ts:449-500`, root branch at `~:477,491`), called from `AgentRuntime.start` (`agent/runtime.ts:227`, RPC `agent.session.start` `agent/rpc.ts:128`); they end in `runtime.ts:451-478` (`end`, `#endIn`, `delete`), live statuses `agent/session.ts:22`. finisherd's idle close: `projects.ts:173-189` (`DEFAULT_IDLE_CLOSE_MS` 10 min `:31`).

**Status, takeover, contracts, `fin`.** fin-node `status()` `engine.rs:358-362`, `takeover(confirm)` long call `:417-427`; store `Store::takeover(&mut self, confirm)` `tick.rs:276-281`. finisherd `project-rpc.ts` (82) `project.status` `:58`, `project.takeover` `:60`; registry `projects.ts:462-463`; lease changes publish only as `status` events (`engine-events.ts:28-30`). Contracts: `ProjectTakeoverPayload {projectId, confirm, challenge}` hand-written `packages/contracts/src/rpc/project.schemas.ts:101-106`; `Rpc.make("project.takeover")` `src/rpc/project.ts:56` (scope `project.admin`, `project.confirm` with `confirm` `:96,99`); `LeaseStateSchema` and `ProjectStatusSchema.lease` generated (`src/generated/schemas.ts:774-790,1217,1240`) from `crates/fin-store/examples/export_schema.rs` (157); `packages/contracts/src/index.test.ts:129` (a status with `lease`); `packages/contracts/fin-outputs.json` (`projectStatus` with `lease`/`leaseCheck`, ~`:55789-56066`), regenerated by `pnpm regen`'s "command registry" step (`node scripts/check-registry.mjs --write`, gated by `REGISTRY_DRIFT`). `fin`: `TakeoverArgs {confirm}` `crates/fin/src/commands/project.rs:59-68`, dispatch `:295-297`; `fin status` `commands/view.rs:44,294` (`lease`); fixtures `crates/fin/tests/fixtures/rpc/project-{status,takeover}.{request,response}.ndjson` (`tests/rpc_contract.rs:276,282`).

**Versions.** `migrations/mod.rs`: `DB_VERSION 13` `:65`, last step `breaking(12, None, m0013_branch_logs::run)` `:114`. `project_file/fields.rs`: `FORMAT_VERSION 3` `:13`, `MIN_READER_VERSION 3` `:15`.

**Cross-host harness.** `crates/fin-store-xhost` (`main.rs` 313, `node.rs` 566, `history.rs` 264, `verify.rs`): holder/contender/follower take the project lease; `tests/storage-xhost/run.mjs` (406) scenarios `race`, `race-stale`, `stall`, `stall-short`, `stall-check`, `stall-sigstop`, `skew`, `follow`, `history`, …; README `:39-116` (nodes by `XHOST_*` variables). No per-branch scenario exists.

---

## Task 0: the `u2s2` fixture and the baseline

**Files:** `crates/fin-store/tests/fixtures/u2s2/` (new), `tests/fixtures_u2s2.rs` (new, the fixture writer beside `u2s1`'s); `tests/writer_bench.rs` (new: the benchmark, an ignored test committed so Task 10.3 runs the same harness on any machine; built instead of an `archive/` script), `commit.rs` (a test-hooks probe marking planning's start and end).

- [x] With the unchanged code: write a folder with `main`, two branches (one archived), a foreign-appender branch (through `append_link_for_test`), an `ORPHANED` row and a released `lease.json`; commit it with its `expected.json`. Its test opens it writable now; Task 13 turns it into the `OLD_LAYOUT` test (only today's build writes project file 3).
- [x] **The benchmark** (its numbers go into Task 10's design note): N writers (N = 1, 4, 8) each committing to its own branch through finisherd's commit path on one server, on local disk (and one network share if mounted). Per commit, p50/p95/max of: the wait for and time under finisherd's `commitLock`; the wait for and time under fin-node's engine mutex; lease acquisition (zero today: the project lease is held; measured from Task 6 on); the fence; the import pass a write waits for (from Task 7 on); the wait for the IMMEDIATE transaction and the time inside it, split into planning (normalise, dedupe, rebase, apply, diff, id minting) and append (inserts, derived, settle, commit). Reads (`snapshot.get`) run beside the writers; their wait is recorded too.
- [ ] **The (a″) gate is measured with this harness** (Task 10): at N = 8 on local disk, p95 wait for the writer transaction > 100 ms **and** planning ≥ half the transaction time. Today's numbers are the baseline; the gate is evaluated on Task 10's (a′) build (step 10.3), because before (a′) a write's wait for the transaction also contains other writes' folder I/O.
- [x] **Done:** `cargo test -p fin-store --test fixtures_u2s2` and the lease regression set.

**Built notes (Task 0).**
- *Fixture `u2s2`:* A (epoch 1) writes `main`, `feature` (renamed `feature-renamed`) with a grandchild `sub`, `old` (archived), a drop on `main`, `handed` transferred to a device no server has (`REMOTE_OWNER` on every opener); stale A's `late` on `main` and its fork `lost` reach follower F before B's (epoch 2) `won`: F holds one `SUPERSEDED` and two `ORPHANED` rows. B closes after F's last poll, so `lease.json` is released at epoch 2 (with `lease.claim-00000002` and probe files). Scrub and leak check as `u2s1`'s, plus the lease record's `holder` rewritten through the codec (README). Today the test opens it writable at epoch 3 and commits.
- *The benchmark* (`tests/writer_bench.rs`, module docs for the knobs): `cargo test --release -p fin-store --features test-hooks --test writer_bench -- --ignored --nocapture`. It runs the store in-process with today's three layers modelled: `commitLock` as a FIFO lock (finisherd's `Semaphore(1)` serves waiters in order; a plain mutex let one writer re-take it for ~500 ms), the engine as `Mutex<Store>` shared with a reader (`snapshot` every 5 ms) and the phased tick (every 500 ms, no backup or compaction). Not measured here: the finisherd/fin-node call overhead and the import pass a write waits for (none before Task 7). "Wait for txn" is request → planning's start (the `commitLock` and engine waits, the dedupe, the fence and `BEGIN IMMEDIATE`).
- *Baseline (2026-11-26, at `0e35e7e34` plus this task; Apple M4 Mac, 10 cores, 24 GB; APFS; the run's `FIN_BENCH_DIR` was not recorded, so the disk (the internal SSD's temp dir by default, or the external USB SSD) is not certain; release build; 200 commits per writer, one insert each, 200 items on `main`):*

  | N | commits/s | p95 wait for txn (ms) | plan share |
  |---:|---:|---:|---:|
  | 1 | 2335 | 0.04 | 26% |
  | 2 | 2705 | 0.47 | 26% |
  | 3 | 2560 | 1.07 | 27% |
  | 4 | 2622 | 1.33 | 27% |
  | 5 | 2594 | 1.77 | 27% |
  | 6 | 2336 | 3.46 | 29% |
  | 7 | 2497 | 3.61 | 27% |
  | 8 | 2584 | 3.75 | 27% |

  At N = 8 (ms, p50/p95/max): `commitLock` wait 2.57/3.70/7.48, under it 0.35/0.45/4.90; engine wait 0.00/0.03/0.80, under it 0.35/0.44/4.88; pre-txn (dedupe, fence, `BEGIN`) 0.03/0.04/0.05; planning 0.09/0.10/0.12; append 0.22/0.31/4.74; txn 0.32/0.40/4.84; read's engine wait 0.18/0.42/3.15; tick step under the engine 0.00/0.52/0.73; lease acquisition per write 0 (held; the open held it after ~60 ms). At N = 4: wait for txn 1.13/1.33/3.14, txn 0.32/0.41/1.96. At N = 1 a read waited up to 78 ms once: the engine mutex is unfair and one tight writer re-takes it.
  Reading: today every write is serial behind `commitLock`, so the wait grows with N (≈ (N − 1) × the time under the lock), while the transaction itself stays ~0.3–0.4 ms with planning about a quarter of it. Far below the gate on this disk (3.75 ms ≪ 100 ms; 27% < 50%); 10.3 re-measures on (a′).

## Task 1: `leases/` layout and codecs, device-hash names

**Files:** `lease/record.rs` (208), `lease/beat.rs` (new: the beat codec), `lease/claim.rs` (245), `lease/clock.rs` (600: the probe-name helper moves to `lease/names.rs`, new, before anything is added), `lease/names.rs` (new: every lease file name, one place), `lease/acquire/publish.rs` (`:144`'s hard-coded name goes through `names`); tests `tests/lease_files.rs` (new).

- [x] **Failing tests:**
  - record v4 round-trips `{magic, version: 4, serverId, run, epoch, holder, stampServerMs, released?}` in 512 bytes with the §3.5 framing (CRC, padding); `relayFor` is an optional field of the v4 record (§4.9.4: reserved in stage 3's record version); decode refuses a v4 record without `run` or `stampServerMs`; v1 (`lease.json`) stays readable (today's store uses it until Task 5a; afterwards only the `OLD_LAYOUT`/`NEWER_FORMAT` paths read it);
  - beat v1 round-trips `{magic: "finisher-beat", version: 1, serverId, run, beat, probeServerMs}` in 512 bytes, same framing; it has no `holder`;
  - names: `leases/<branch>.json`, `leases/<branch>.claim-<epoch:08>`, `leases/<deviceHash>.beat`, `lease.probe-<deviceHash>`; a branch id and a device hash never collide as a name (branch ids carry their `_<tag>`/`main` shape, hashes are 64 hex: a test over both grammars);
  - **privacy:** `serverId` in the record, beat and claim contents is `device_hash(projectId, serverId)`; `holder` in the record is the device hash too; no raw server id in any byte the new codecs write (a byte scan).
- [x] **Implement** the codecs and names only; nothing writes `leases/` yet.
- [x] **When the hashed comparison starts.** `fence.rs` (`verify`, `no_newer_claim`) and the claim `owner` check compare a file's `serverId` with this server's. The per-branch paths (Task 2's contender, Task 3's beat read-back, Task 4's fence pass) compare against `device_hash(projectId, serverId)` from the start; the project-scope path keeps comparing the raw id until Task 5a removes it, so no task has a mixed reader. A unit test here pins `names::own_id(project, server)` as the one function both use.
- [x] **Done:** `cargo test -p fin-store --test lease_files`, `--lib lease::`, and the lease regression set (unchanged: nothing reads the new files yet).

**Built notes (Task 1).**
- *Names* (`lease/names.rs`): file names within their directory (`branch_record("main")` is `main.json`, in `LEASES_DIR`); `Claims {Project, Branch(b)}` names and parses both claim kinds, and `claim::claim_next_in`/`owner_in` take it (`claim_next`/`owner` are the project wrappers; `list`, `remove`, `remove_below` stay project-only for Task 2). `parse_leases_entry` classifies a `leases/` name as `Record`/`Claim`/`Beat` or nothing; the branch grammar is fin-core's (`br01` is an id, as there). `names::own_id` is pinned to `devices::device_hash` by value in a unit test.
- *Codecs:* v4 is `BranchRecord` with `encode_branch`/`decode_branch` beside v1's `encode`/`decode` (each reads only its version); the framing is shared (`record::frame`, `unframe`). Both v4 decoders and the beat's refuse a `serverId`, `holder` or `relayFor` that is not a 64-hex device hash, and a `run` outside the server-id grammar, so a raw id cannot round-trip.
- *Gate:* `tests/folder_io_gate.rs` allows the claim read under its new function name (`owner_in`); no new direct I/O.

## Task 2: `LeaseScope::Branch` and the per-branch contender

**Files:** `lease/authority.rs` (354: `LeaseScope::Branch(String)`; `FolderLeaseAuthority` dispatches on scope), `lease/acquire/mod.rs` (598: split first — the staleness evidence to `acquire/evidence.rs`), `lease/acquire/take.rs` (252), `lease/acquire/own_lost.rs`, `lease/claim.rs` (per-branch claims, the per-branch segment floor), `lease/registry.rs` (`Key` gains the branch), `lease/previous.rs`; tests `tests/lease_branch.rs` (new).

- [x] **Failing tests** (§4.9.6 "contender unit tests per branch", on a temp folder with `FakeClock`):
  - **free:** no record, no claims → acquired at `base + 1`, `base` = max(the branch's record, its claims, the epochs of `segments/<b>/` names, the last epoch this process held for `b`; Task 13 adds the database's `lease_branches` row);
  - **held:** record `(S, run r, e)`, S's beat names `r` and is fresh → `HeldElsewhere {holder, epoch}`;
  - **stale by beat:** S's beat unchanged and older than 45 s (300 s sync) over two rounds ≥ 5 s apart and seen identical for 25 s → taken on local/network storage; `Stale` and only `--confirm` on sync;
  - **dead run:** S's beat fresh but naming another run → held until the beat has shown the new run for self-fence + beat (25 s), then taken; on sync still `--confirm`;
  - **missing beat:** judged by the record's `stampServerMs` like a claim beside a missing record (§3.5);
  - **released:** free on local/network; on sync only its releaser re-takes without `--confirm`;
  - claims of two branches never compete (concurrent takes of `a` and `b` both succeed at their own `base + 1`); one branch's damaged record leaves the other's acquisition unaffected;
  - `LeaseScope::Project` is unchanged (the store still uses it until Task 5a).
- [x] **Implement.** The contender reads `leases/<b>.json`, the branch's claims and the beat of the server the record names. Its floor callback is per branch (`highest_segment_epoch` over `segments/<b>/` only, through `SegmentStore`, with Task 7's fallible floor rules). The store is not touched.
- [x] **Done:** `cargo test -p fin-store --test lease_branch`, `--lib lease::authority`, and the lease regression set.

**Built notes (Task 2).**
- *Split first:* `acquire/evidence.rs` holds the evidence and a free `judge` over it, shared by both contenders; it adds `judge_dead_run` (the same record and new run seen for `min_unchanged`, monotonic only).
- *The contender* is `lease/branch/` (`BranchContender`, `BranchLease`), beside `acquire/`, not a generalised `Contender`: the project path is untouched but for the registry and record-read refactors below. Ids are `names::own_id`; the probe is `lease.probe-<hash>`; `run` is `branch::process_run()` (`with_run` for tests and harnesses). The contender creates `leases/` (never `.finisher/`). Beat bytes that are not one valid beat of the record's server (torn by a crash mid-rewrite, damaged, another server's) are fingerprinted raw (`Fingerprint::BadBeat`) and judged by the record's `stampServerMs` like a missing beat, so they count only while unchanged for `min_unchanged` (a beat mid-rewrite changes them and starts the evidence over): a dead holder's torn beat never blocks the branch for good, and sync still needs `--confirm`. Only a failed read makes the round not count (its refusal reason follows the kept evidence: `STALE_UNCONFIRMED` once stale). A record whose `serverId` is not a device hash is damaged (`decode_branch`): taken only by a confirmed takeover.
- *Authority:* `LeaseScope::Branch(String)`; `FolderLeaseAuthority::for_project(id)` gives it the project id the device hash needs; without it, or for a name that is not a branch id, the branch contender refuses (`Lost`/`UNAVAILABLE`) and writes nothing. `observe(Branch(b))` is `leases/<b>.json` existing.
- *Held lease (until Tasks 3–5):* not renewed, so it self-fences at acquisition + 2×TTL and others judge it by its `stampServerMs`; `check` is the project's two looks over the branch's own files; `check_recent` always checks fully; `release` writes `released` once, no retry.
- *Shared pieces:* `claim::{list_in, remove_in, remove_below_in}`, `claim::highest_branch_segment_epoch` (the contender's own floor when asked without one; fallible by Task 7's rule: a listing that fails refuses the claim, `Lost`/`UNAVAILABLE`) and `SegmentStore::highest_branch_segment_epoch` (the store's, for Task 6); `record::Seen<R>` with `read_as`/`read_branch_settled`; `registry::Key` gains the branch and its entry keeps the server id only (`registry::wrote` went: `lookup` compared nothing else). Our own record under another run is judged like anyone's until Task 3's shortcut.
- *Temps:* a branch take sweeps only temps in `leases/` older than stale-after in server time (`publish::remove_old_temps`): `leases/` is every branch's, and sweeping all of them deleted another branch's publish in flight.
- *Gate:* `tests/folder_io_gate.rs` lists the branch module's own lease I/O (class `Lease`) and the renamed claim functions.

## Task 3: the beat and the scheduler thread per open project

**Files:** `lease/scheduler.rs` (new: the one thread, the deadline), `lease/beat.rs`, `lease/heartbeat.rs` (214: the beat step beside today's per-lease loop, which stays for the project lease until Task 5a), `lease/server_lock.rs` (68: `beat.lock` beside `lease.lock`; `same_host` goes in Task 5a), `lease/mod.rs` (594: split `Params`/`LeaseState` out first), `open.rs:310-321`; tests `tests/lease_beat.rs` (new).

- [x] **Failing tests:**
  - **one scheduler thread for N held leases** (§4.9.6): with 1, 3 and 10 held branch leases (through the authority, not the store), the process has exactly one `fin-lease-beat` thread per open project (counted through a test hook, not by OS thread listing); two open projects have two;
  - the thread beats every 5 s (60 s sync): re-probe if due, the shared fence pass (Task 4; here a stub that passes), the in-memory deadline, rewrite the beat with `beat + 1` and read it back, then the due idle releases (Task 5);
  - **`SERVER_ID_SHARED` from a beat with a foreign run** (§4.9.6): a read-back naming another `run` loses every lease of the project and raises today's twin state (`devices/twin.rs`);
  - **one self-fence deadline** = the last beat that passed every step + 2×TTL, for all held leases at once; a beat stalled past it fences them all;
  - `beat.lock` (`<server-data>/projects/<id>/beat.lock`) is held by one process for its life; a second process of the same server data does not beat (follows); a new `run` in the beat file proves the previous process gone;
  - **the restart shortcut per branch** (§4.9.3, §4.9.6): a record naming our server with another `run` and a free `beat.lock` → re-taken at once at a fresh epoch when the branch has unexported rows, released at open otherwise;
  - **the shortcut only after the copy-class renewal** (judge, 2026-11-26): a server data directory copied to another machine (`otherMachine`; also `otherDirectory`, `sharedId`) opens, the renewal mints a new id first, and the record naming the old id is **not** re-taken by the shortcut (it is judged like any other server's record, by the beat); a test that runs the shortcut with the renewal skipped (a test hook) shows the double holder this ordering prevents.
- [x] **Implement.** For branch leases, a lease is an entry in the scheduler's table, not a thread; `Drop` of a `HeldLease` removes its entry (letting go, as today). The restart shortcut is `beat.lock` free + our (hashed) server id + a different `run`, evaluated after the renewal (the open path asserts the order). The store's project lease keeps its thread until Task 5a.
- [x] **Done:** `cargo test -p fin-store --test lease_beat --test lease_branch`, and the lease regression set.

**Built notes (Task 3).**
- *No split:* `lease/mod.rs` was 540 lines (`Params` had moved to `lease/params.rs` earlier) and grows by two lines; `LeaseState` stays.
- *The table* (`lease/scheduler.rs`): one per folder, device hash and run (a process-global map of weak handles), so two authorities of one server in a process share it. A `BranchLease` is an entry; dropping, releasing or losing it removes the entry. The thread starts with the first entry and beats only while the table is not empty (an idle table has no deadline; the acquisition that refills it restarts the deadline at its stamp). The first beat comes at once. The beat counter goes on from our beat file (any run). Once the deadline passes or a twin is found the table is fenced for good: its thread ends and drops `beat.lock`, and the next acquisition makes a new table. The authority keeps the table it joined for its life (`with_beat_lock`), so `beat.lock` is held while the project is open, once a branch attempt was made.
- *Twins:* a read-back under another run marks the id shared (`server_id::mark_shared`, the `server-data` path comes with `BeatLock`), so every store open under it refuses writes as today and the next open renews it (`sharedId`).
- *`BeatLock`:* `BeatLock::after_renewal(server_data, data_dir, &ServerIdentity, local)` is the only public constructor (plus the test hook `skipping_renewal_for_test`), and `ServerIdentity` is now `#[non_exhaustive]`, so outside the crate only `server_identity` (which runs the renewal) makes one: that is how the open path asserts the order. The shortcut serves only a holder whose id is the identity's. `open.rs` gives the store's authority its project id and `beat.lock`; the store still takes only the project lease (Task 5a).
- *The shortcut* is a verdict in the branch contender (our hash, another run, not released, `beat.lock` ours and `shortcut`) → re-taken at a fresh epoch through a claim. "Released at open otherwise" is `FolderLeaseAuthority::restart(who, unexported)` (`lease/branch/restart.rs`): each of our records of another run is attempted once, kept when the branch has unexported rows, else released, so the release is the re-take's record marked released (a release needs a lease). Task 5a/6 calls it from the open path.
- *Fence pass and idle releases* are steps 2 and 5 of the beat with nothing in them yet (Tasks 4, 5); each lease's own check still does its looks.
- *Gate:* `tests/folder_io_gate.rs` lists the scheduler's beat write/read-back and the restart listing (class `Lease`).

## Task 4: the shared fence pass

**Files:** `lease/authority.rs` (the new method), `lease/fence.rs` (131), `lease/scheduler.rs`, `lease/handle.rs` (55), `tests/seam_support/mem_lease.rs` (the double implements it); tests `tests/lease_fence_pass.rs` (new).

- [ ] **Failing tests:**
  - **one listing per fence pass whatever N** (§4.9.6): a counting hook on the folder authority sees one uncached listing of `leases/` and N record reads per pass for N = 1, 5, 20;
  - for each held `(b, e)`: the record must still name `(S, run, e)` and no claim of `b` above `e` may be younger than 45 s; a branch failing it is lost by evidence **alone** (the others stay held and keep their epochs);
  - not evidence, only a failed pass for that branch: a failed or torn read (10 re-reads 20 ms apart, §3.5), a listing error (`LEASE_CHECK` for every held branch);
  - a fence on `(b, e)` trusts a pass that passed within 1 s (§3.5's window) and covered `b`; older → one pass runs (outside the database lock), not one per branch;
  - the in-memory double passes the same tests through the traits.
- [ ] **Implement.** `LeaseAuthority::fence_pass(&self, held: &[(LeaseScope, u64)]) -> FencePass` (per-branch verdicts, the listing's server time); the scheduler stores the last pass; `HeldLease::check_recent` reads it. Each held lease's `check` is "a pass that covers me, fresh"; `quick_check` stays in memory.
- [ ] **Done:** `cargo test -p fin-store --test lease_fence_pass --test lease_beat`, and the lease regression set (`lease_seam` covers the double).

## Task 5: idle release, the activity signal, the release retry

**Files:** `lease/authority.rs` (`HeldLease` activity/binding signal), `lease/release.rs` (143), `lease/scheduler.rs`; tests `tests/lease_idle.rs` (new).

- [ ] **Failing tests** (§4.9.6 "idle release after its window and never while bound or unexported"):
  - a held lease with no commit, no unexported row, no write in flight and no binding for 6 beats (30 s; 10 beats, 10 min, on sync) is released by the release write (§3.5 "Release on a clean close", per branch);
  - any of the four resets the window; a binding keeps the lease for as long as it lives; a bound lease is still lost by evidence or the self-fence, and re-acquired at the next write;
  - **a lease with a pending gate is not idle-released** (D2; the gate itself is Task 7's, here an activity flag the store will set);
  - a release whose write failed is retried at the next beat, and until it lands the lease reads as held (§4.9.3 step 5); the retry is the authority's (`HeldLease::release`'s doc), not the store's;
  - re-taking one's own released record needs no directory-cache wait (§4.9.3, checked in Task 7's gate test too).
- [ ] **Implement.** `HeldLease` gains an activity signal (a trait object the store implements, or counters the store sets: the implementer's choice); it must keep the authority free of database access.
- [ ] **Done:** `cargo test -p fin-store --test lease_idle`, and the lease regression set.

## Task 5a: the switch — the store takes `main` through `leases/`

*Added in review (stage 2's trap): one task changes the files the store writes, and every reader of the old files moves in it.*

**Files:** `tick.rs` (`contender()` builds `LeaseScope::Branch("main")`), `open.rs` (`beat.lock`, the scheduler per open project), `create.rs` (`wait_for_creator_lease` observes `Branch("main")` and the creator's beat), `lease/mod.rs`, `lease/heartbeat.rs`, `lease/server_lock.rs` (the per-lease thread, `lease.lock` and `same_host` go; the project scope stays only as an observer of `lease.json` for `OLD_LAYOUT`/`NEWER_FORMAT` and older binaries), `lease/fence.rs` (hashed ids only), `import/rewind.rs` (`lease_top` per branch), `import/mod.rs`/`import/pass.rs` (the per-branch tops passed to `eligible`), `scan/mod.rs`, `conflict_names.rs`, `scope.rs` (the mapping); fin-store-xhost `verify.rs`, `main.rs`, `node.rs`; `apps/finisherd/test/projects.test.ts`, `apps/finisherd/test/storage.test.ts`; `packages/fin-node/test/storage.test.ts`; `scripts/e2e/history-extra.mjs`, `review.mjs`, `storage.mjs`, `diagnostics.mjs`, `auth.mjs` (file reads only; `status.lease` stays); tests `tests/lease_switch.rs` (new), `tests/scan.rs`, `tests/integration_rewind.rs`, and every regression-set suite that names a lease file.

- [ ] **Failing tests:**
  - a new project writes `leases/main.json` (record v4), `leases/main.claim-*` and `leases/<deviceHash>.beat`, and **no** `lease.json`, `lease.claim-*` or `lease.lock`; a held lease's liveness for another server comes from the beat; xhost's heartbeat counters read the beat's counter;
  - **rewind condition (c) per branch** (`import/rewind.rs:80-93`): a takeover rewind on `main` in a folder that has `leases/` is accepted when `leases/main.json` or a `leases/main.claim-*` is at or above the winner's epoch (today `lease_top` reads `lease.json` → `None` → every takeover rewind is refused); on branch `b` only `b`'s record and claims back it (a higher epoch in `a`'s claims does not); the tops are read per branch before the pass's transaction (folder I/O, as today);
  - **scan and conflict copies** (`scan/mod.rs:4-17`, `conflict_names.rs:32-41,137`; spec §4.9.2 "Fork and conflict-copy scope"): `leases/` is scanned; a sync client's copy of `leases/<b>.json` or of a `leases/<b>.claim-*` maps to branch `b`'s `CONFLICT_COPY` (only `b`'s subtree read-only); a copy of a `leases/<hash>.beat` or of a `lease.probe-<hash>` is listed only (never read-only); any other foreign file in `leases/` keeps the project-wide `CONFLICT_COPY`; the old root names stay recognised for `OLD_LAYOUT` folders;
  - the moved readers: finisherd `projects.test.ts:351` reads `leases/main.json`; `storage.test.ts:139,148,160` removes `leases/main.json` and still expects `LEASE_LOST` on the holder and `LEASE_HELD` on the other; fin-node `storage.test.ts:507` likewise; `status.lease` is unchanged (it is `main`'s state until Task 12); xhost `verify.rs` reports `leases/` (records, claims, beats) and probes, `main.rs:252` deletes `leases/` and `lease.probe-*`, `node.rs:162,430,478` read and stall the beat; e2e `history-extra.mjs:80` deletes `leases/`, `review.mjs:182` reads `leases/main.json` (not run: owner rule).
- [ ] **Implement.** Every existing store behaviour is kept for `main` (one branch held; the others still write under `main`'s lease until Task 6: a write's epoch is `main`'s). The fence and claim checks compare hashed ids only.
- [ ] **Done:** `cargo test -p fin-store --test lease_switch`, the lease regression set (the suites above updated in this task), `cargo build -p fin-store-xhost`, `pnpm --filter @finisher/fin-node build:test && pnpm vitest run packages/fin-node/test/storage.test.ts packages/fin-node/test/history.test.ts apps/finisherd/test/projects.test.ts apps/finisherd/test/storage.test.ts`.

## Task 6: the store holds a lease per branch

**Files:** `export/policy.rs` (292: `StoreLease` → `StoreLeases`, a map `branch → Box<dyn HeldLease>`; `Fence` per branch), `tick.rs` (587: the lease control to `tick/leases.rs` first), `tick/phased.rs` (`lease_steps`), `write.rs` (561: refusals to `write/refuse.rs` first), `newer.rs`, `devices/twin.rs`, `open.rs` (`start`: no acquisition at open; the restart shortcut's re-takes), `create.rs`, `recover/run.rs` (the multi-branch caller); tests `tests/lease_store_branch.rs` (new), `tests/integration_lease.rs` (526), `tests/locked.rs`.

- [ ] **Failing tests:**
  - **acquisition on demand** (§4.9.3): a commit to a branch this server does not hold acquires it first, synchronously, outside the database lock; reads never acquire; opening a project acquires nothing except the restart shortcut's re-takes;
  - **a new branch** gets its lease at create (its id is fresh in the creator's namespace: no record, no claims); its `branch` record's `epoch` is that first lease epoch (Decision 33's holder rule unchanged);
  - **multi-branch writes all or nothing** (§4.9.6): recovery's `--create` names its branch set before its transaction and acquires in id order; one refused lease releases those this write acquired and refuses the write `PROJECT_READ_ONLY`, reason `LEASE_HELD`, listing every branch it could not get; at commit the in-memory check covers every `(branch, epoch)` of the set, and **a lost lease in the set rolls the whole write back** (`PROJECT_READ_ONLY`, reason `LEASE_LOST`, `details.branch`);
  - **a merge takes only its target's lease** (§4.9.3 last line): merging branch `p` (held elsewhere) into `main` acquires `main` only and reads `p`; the same for a pick or revert from a branch held elsewhere;
  - each `txs` row's `epoch` is its own branch's epoch; a segment's `epoch` is its branch's lease epoch (§4.9.5 "Segments");
  - **two stores (two server data directories) on one folder commit to different branches with no `LEASE_HELD` between them**, and the same branch from both gives the second `PROJECT_READ_ONLY`, reason `LEASE_HELD`, `details {branch, holder}`;
  - a twin (`SERVER_ID_SHARED`) or a newer project file drops every branch's lease (`newer.rs:54-56`, `twin.rs:71-80`, today's "let go");
  - `takeover` (store level) takes one named branch (`main` by default).
- [ ] **Implement.** The acquisition is single-flight per branch inside the store's lease control (two writes to one unheld branch make one acquisition). Until Task 7 an acquisition opens the branch's gate as today's project gate does.
- [ ] **Done:** `cargo test -p fin-store --test lease_store_branch --test recover`, and the lease regression set (`integration_lease`, `locked`, `lease_seam`, `folder_seam` in it).

## Task 7: the ordering rule per branch, D2's inline pass; export and compaction per branch

**Files:** `tick/leases.rs` (`Gate` per branch; `acquired` per branch), `tick.rs` (`after_pass`), `import/*` (a pass filtered to a branch set; per-branch "resolved, nothing waiting, fork point included"), `write/refuse.rs` (`CATCHING_UP {branch, retryAfterMs}`, `branches`), `export/mod.rs` (557: the per-branch fence and skip to `export/scope.rs`), `export/step.rs`, `compact/planned.rs` (85), `compact/mod.rs` (`fence_at` per branch); tests `tests/ordering_branch.rs` (new), `tests/write_catching_up.rs` (new), `tests/tick_unlocked.rs`, `tests/compact_unlocked.rs`.

- [ ] **Failing tests: the rule** (§4.9.3 "The ordering rule is per branch"):
  - after acquiring `b`, commits and exports **on `b`** are blocked `CATCHING_UP` (`details.branch`) until a pass that started at the new epoch has resolved `b` with nothing waiting, its fork point included; other held branches keep committing;
  - the directory-cache wait (10 s; 65 s on a macOS share) applies only when `b`'s replaced record, a claim of `b` or a segment of `b` belongs to another server; re-taking our own released record and a brand-new branch need none;
  - the sync gate looks at `segments/<b>/` only (`SYNC_ARRIVING` on another branch's directory does not block `b`);
  - an export round runs one fresh pass and writes every branch that pass still holds; a branch lost in it is skipped, the others export; a segment's fence is its branch's;
  - each compaction write and delete runs its own pass and checks the branch it touches;
  - `REMOTE_OWNER` branches keep exporting and compacting their committed records (stage 2's rule), under the lease this server holds for them, if any (Task 9 for relays);
  - #578's per-branch seed `CATCHING_UP` and the lease's `CATCHING_UP` on one branch give one refusal with both causes in `details` (precedence unchanged).
- [ ] **Failing tests: D2 (a)** (the write that just acquired `b`):
  - with no directory-cache wait due, the write runs the ordinary import pass **filtered to `b` and its ancestor chain** (fork points included) inline, under `b`'s branch lock, before the fence, outside the database lock, serialised with the tick's pass; then commits (no `CATCHING_UP`);
  - a tick pass that **started after** the acquisition and is running or done is used instead (no second pass);
  - the bound: one uncached listing per chain directory; if it finds a segment of `b` not yet imported, or the sync gate is closed for `segments/<b>/`, the write refuses `CATCHING_UP` `details {branch, retryAfterMs}` and the next tick finishes the work;
  - when the directory-cache wait applies: refused `CATCHING_UP`, `retryAfterMs` = the remaining wait, and a retry after it commits;
  - a pending gate's `wait_until` survives an idle release and re-acquisition in the same process (re-acquiring does not restart or skip the wait); a lease with a pending gate is not idle-released (Task 5's flag, set here);
  - **multi-branch:** one filtered pass for the whole set; any branch needing the wait refuses the whole write, `details {branches, retryAfterMs}` with the largest `retryAfterMs`; the leases acquired stay held;
  - a brand-new branch needs no pass (nothing can exist under a fresh id).
- [ ] **Implement.** `Gate` becomes a map; `acquired` computes the wait from the branch's own `Previous`; `folder_has_other_writes` becomes per branch. The filtered pass is the ordinary pass with a branch filter (no second import path). #43 (NFS attribute cache beyond 10 s) is stated as a limit in the rule's doc, not fixed.
- [ ] **Done:** `cargo test -p fin-store --test ordering_branch --test write_catching_up --test tick_unlocked`, and the lease regression set.

## Task 8: read-only per branch in the store

**Files:** `status/mod.rs` (510: lease status to `status/leases.rs`), `import/report.rs` (180), `import/mod.rs` (550: error builders to `import/errors.rs` first), `write/refuse.rs`; tests `tests/branch_scope.rs` (extend), `tests/lease_status.rs` (new).

**Wire decision (review blocker 1):** `status.lease` stays on the wire as `main`'s lease state until Task 12; this task adds no field to `ProjectStatus`'s wire form, changes no generated type and re-blesses no fixture. The per-branch states live in the store (`Store::lease_states()`) for Task 12 to publish. So `fin` `view.rs:44,294`, `contracts/src/index.test.ts:129`, `fin-outputs.json` and the RPC fixtures all move in Task 12.

- [ ] **Failing tests:**
  - the lease reasons (`LEASE_HELD`, `LEASE_LOST`, `CATCHING_UP`) are per branch: `read_only_for(b)` answers `b`'s; `Store::read_only` (project) never carries a lease reason any more;
  - precedence (§4.9.3): project reason, else subtree, else `REMOTE_OWNER`, else the branch's lease reason;
  - `LEASE_HELD` is `PROJECT_READ_ONLY` with `details {reason: "LEASE_HELD", projectId, branch, holder}` (holder as the record names it: the device hash, plus the claimed device's name where `devices/` names it); multi-branch refusals list `branches: [...]`;
  - `branches[].readOnly` carries lease reasons; `status.lease` is `main`'s state; `Store::lease_states()` lists every branch this server holds or has observed held elsewhere, and the beat's `{ageServerMs, check}`;
  - `stable()` ignores ages, so a beat alone sends no status event.
- [ ] **Implement.** The `lease_read_only` comment "stage 2: per project" (`status/mod.rs:428`) goes with the per-project path.
- [ ] **Done:** `cargo test -p fin-store --test lease_status --test branch_scope`, and the lease regression set.

## Task 9: `relayFor` (§4.9.4)

**Files:** `lease/authority.rs` (`Holder::relay_for: Option<String>`, `Holder::relaying`), `lease/record.rs` (the field, Task 1), `branch/authority.rs` (403: the effective appender feeds the holder), `write/refuse.rs`, `status/leases.rs`; tests `tests/relay.rs` (new).

- [ ] **Failing tests:**
  - a lease acquired for a branch whose effective appender (`branch/authority.rs` `effective`) is not claimed in this folder's `devices/` carries `relayFor: <that hash>` in its record; one whose appender is claimed carries none;
  - local writes to a relayed branch are `PROJECT_READ_ONLY` reason `REMOTE_OWNER`, `fix` `fin branch new --from <b>` (stage 2's refusal; the relay adds nothing to precedence);
  - a relay lease exports and compacts the branch's imported records like any held lease;
  - a transfer that makes the appender local (through `append_link_for_test`) drops `relayFor` at the next acquisition, not by rewriting the record in place;
  - a lease takeover never writes a transfer (§4.9.4 "Leases are not authority").
- [ ] **Implement.** A relay lease is acquired only through `Store::acquire_relay_for_test(branch)` (test hooks) until sub-project 12's push imports branches; nothing in stage 3 acquires one in production.
- [ ] **Done:** `cargo test -p fin-store --test relay`, and the lease regression set (`branch_authority` in it).

## Task 10: the lifted single writer (§4.9.7 check 1; D1 decided)

*Runs after Task 9 and before Task 11 (they share fin-node `engine.rs` and finisherd `projects.ts`).*

**Files (a′):** finisherd `open-project.ts` (`commitLock` → per-branch locks), `projects.ts` (each call site `:70,165,423,443,495` names its branch set); fin-node `engine.rs` (485: the write phases), `maintenance.rs` (unchanged order, asserted), `tasks.rs`; fin-store `write.rs` → `write/phase.rs` (new: the folder phase: acquisition, D2's pass, fence, reachable without `&mut Store` through an `Arc` handle, as `tick/phased.rs` `StoreAccess` does), `lib.rs` (591: field groups to `store/` first, only if it grows); tests `tests/writer_phases.rs` (new), `crates/fin-node/tests/writer_phases.rs` (new), `apps/finisherd/test/projects.test.ts`.
**Files (a″, only if the gate passes):** `counters.rs` (in-memory allocator over `id_counters`), `db/*` (a small read-connection pool, no new dependency), `write/plan.rs` (new), `heads.rs`; tests `tests/writer_plan.rs` (new).

- [ ] **10.1 Failing tests (a′):**
  - **locks per branch:** two finisherd clients committing to two branches both get their branch lock at once; two on one branch are serial, and the second's `baseRev` rebase sees the first; a multi-branch op takes its set in id order; an op with no branch (if the call-site audit finds one) takes the project lock that per-branch holders share, first in lock order;
  - **the phases:** a write whose folder phase is blocked by a hook (inside acquisition, inside D2's pass, inside the fence) holds neither fin-node's engine mutex nor the store; meanwhile a write on another branch commits, a read (`snapshot.get`, `history.*`, `project.status`) returns, and the tick runs a step;
  - **one transaction:** the second phase takes the store for one IMMEDIATE transaction (plan and append; ids minted inside as today); a hook inside the transaction shows reads and other writes waiting on it and on nothing else;
  - **lock order:** branch locks → engine mutex/writer; the tick never takes a branch lock (asserted by a lock-order checker in debug builds or by a stress test with N writers on M branches, the tick and reads, under a timeout: no deadlock, no missed commit);
  - **leases between the phases:** a lease lost after the folder phase is caught by the in-memory check inside the transaction and rolls the write back (`LEASE_LOST`, `details.branch`), as Task 6 tests at commit;
  - every existing `write_tests.rs`, `integration_*` and fin-node test passes unchanged.
- [ ] **10.2 Implement (a′).** finisherd's lock per branch; fin-node's write call runs the folder phase without the engine mutex, then takes it for the transaction; the store exposes the folder phase through a handle. Reads never wait for folder I/O; they may wait for a transaction.
- [ ] **10.3 The (a″) gate.** Re-run Task 0's benchmark on (a′) (N = 1, 4, 8; local disk). Record in the design note: acquisition time, time under each lock (branch lock, engine mutex, transaction), p95 wait for the writer transaction, planning's share of the transaction. **Build (a″) only if, at N = 8, p95 wait for the writer transaction > 100 ms and planning ≥ half the transaction time.** Otherwise record the limit (below) and skip 10.4–10.5. The run must be representative: set and record `FIN_BENCH_DIR` (the disk); `FIN_BENCH_ITEMS` in the thousands; at least one mix with multi-op txs and rebasing writes (Task 0's one-insert-at-head txs never rebase, which biases planning's share low); and either measure the finisherd/fin-node overhead held under `commitLock` and the engine (`JSON.stringify`, the napi call, encode, the journal write, `publishResult`/`onCommitted`) once through finisherd, or record a bound for it (the wait grows by about (N − 1) × that overhead).
- [ ] **10.4 Failing tests (a″, if built):**
  - **different branches overlap in planning:** two writers on two branches, each blocked by a hook inside planning on a pooled read connection, both reach the hook at once;
  - **ids:** two concurrent writes on two branches never mint the same id; a rolled-back write leaves a gap and the counter never goes down (`counters.rs:15-16`); a dry run's planned ids still come from the namespace its claim would take (§4.9.7 stage-1 question 10);
  - **re-plan:** a head that moved under a plan (an import pass or a recovery applied between plan and append) re-plans; at most two re-plans, and the third plans inside the writer transaction (a test that moves the head three times sees the write succeed, planned in the transaction); it never appends over a moved head;
  - the maintenance tick's import apply still excludes appends.
- [ ] **10.5 Implement (a″, if built):** plan on a pooled read connection in a read transaction; reserve ids from the in-memory allocator under a short mutex (gaps allowed); in the writer transaction re-check heads, generations and the dedupe, raise the counters to what was used, append, commit.
- [ ] **Done (a″ not built):** `cargo test -p fin-store --test writer_phases --lib write`, `cargo test -p fin-node`, `pnpm --filter @finisher/fin-node build:test && pnpm vitest run apps/finisherd/test/projects.test.ts apps/finisherd/test/storage.test.ts packages/fin-node/test/storage.test.ts`, the lease regression set, `pnpm gates`; Task 0's and 10.3's numbers in the design note; **the limit recorded** in §4.9.7 check 1 (Task 14): "writes to different branches on one server overlap in their folder phases and serialise only for their database transactions, planning included; measured at N = 8 (p95 wait W ms, planning P% of the transaction), below the gate".
- [ ] **Done (a″ built):** the above plus `cargo test -p fin-store --test writer_plan`, and the design note records the gate's numbers and the re-plan counts seen in the benchmark.

## Task 11: bindings (`Store::bind(branch)`)

*After Task 10 (same files).*

**Files:** fin-store `binding.rs` (new: the guard; feeds Task 5's activity), fin-node `engine.rs` (napi `bind(branch) -> Binding` with `release()`; dropped on GC), finisherd `agent/credentials.ts` (`openSession` binds the root), `agent/runtime.ts` (end, delete, interrupt release it), `projects.ts` (a bound project is not idle-closed while bound: `idle()` `:173-174`); tests `tests/binding.rs` (new), `apps/finisherd/test/agent-session.test.ts`, `agent-runtime.test.ts`.

- [ ] **Failing tests** (§4.9.6 "finisherd bindings for sessions"):
  - a live sub-project 7 writer session holds a binding on its root branch from `openSession` to `end`/`delete`; several writer sessions on one branch (arch D42) keep it while any is bound;
  - a bound branch's lease is not idle-released (Task 5) and its project is not idle-closed;
  - an interrupted or crashed session's binding is released (finisherd restart: none survives);
  - the store never acquires a lease for a binding alone; the binding only keeps one.
- [ ] **Implement.** Session bindings only. A client's declaration that it edits a branch (§4.9.3) is not built in stage 3 (spec marked; it needs its own design).
- [ ] **Done:** `cargo test -p fin-store --test binding`, `cargo test -p fin-node`, `pnpm --filter @finisher/fin-node build:test && pnpm vitest run apps/finisherd/test/agent-session.test.ts apps/finisherd/test/agent-runtime.test.ts apps/finisherd/test/agent-credentials.test.ts apps/finisherd/test/projects.test.ts`, the lease regression set.

## Task 12: interfaces — the wire change, contracts, fin-node, finisherd, `fin`

**Files:** fin-store `wire.rs` (468: `ProjectStatusView` gets `leases`, `beat`; `lease` and `leaseCheck` go), `crates/fin-store/examples/export_schema.rs`; `packages/contracts/src/rpc/project.schemas.ts` (`ProjectTakeoverPayload.branch` optional, default `main`), `src/rpc/project.ts` (scopes unchanged), `src/index.test.ts:129`; generated `schemas.ts`, `core-types`, `packages/contracts/fin-outputs.json` (by `pnpm regen` only); fin-node `engine.rs` `takeover(confirm, branch)`, `tasks.rs`; finisherd `project-rpc.ts`, `projects.ts:463`, `project-registry-shape.ts`, `engine-events.ts`; `fin` `commands/project.rs` (`TakeoverArgs.branch: Option<String>`, `--branch <ref>`), `commands/view.rs:44,294` (`leases`, `beat`), `commands/project_out.rs`; fixtures `crates/fin/tests/fixtures/rpc/project-{status,takeover}.*`; tests reading `status.lease`: `packages/fin-node/test/storage.test.ts` (`:136-149,289,497-511`), `apps/finisherd/test/storage.test.ts`; e2e `scripts/e2e/storage.mjs:83-89`, `diagnostics.mjs:247`, `auth.mjs:135`, `history-extra.mjs:84`.

- [ ] **Failing tests:** contract round-trips of `leases`, `beat` and `takeover {branch}` (`index.test.ts:129` moves to `leases`); `fin project takeover --branch <ref>` resolves names (`BRANCH_AMBIGUOUS` as elsewhere) and calls with the id; `fin status` shows a table of held/elsewhere leases and the beat; the RPC fixtures re-blessed (status: `leases` instead of `lease`; takeover: `branch`); fin-node's and finisherd's storage tests read `leases.main`; the e2e scripts' lease reads updated in the same commit (not run: owner rule).
- [ ] **Implement.** No new error code (`LEASE_HELD` stays a reason). Status events: one `status` event per change of `leases` (ages ignored). **Regeneration, in order:** `cargo run -p fin-store --example export_schema`, then `pnpm regen` (core types and schemas, then its "command registry" step rewrites `fin-outputs.json` through `node scripts/check-registry.mjs --write`); commit the generated files with the change; `pnpm gates` checks both (`REGISTRY_DRIFT` included).
- [ ] **Done:** `cargo test -p fin --test rpc_contract`, `cargo test -p fin-node`, `pnpm vitest run packages/contracts`, `pnpm --filter @finisher/fin-node build:test && pnpm vitest run packages/fin-node/test/storage.test.ts packages/fin-node/test/history.test.ts apps/finisherd/test/storage.test.ts apps/finisherd/test/projects.test.ts apps/finisherd/test/project-list.test.ts`, the lease regression set, `pnpm gates`.

## Task 13: project file 4/4, database 14/14, `OLD_LAYOUT` for stage-2 folders

**Files:** `project_file/fields.rs` (`FORMAT_VERSION` 3 → 4, `MIN_READER_VERSION` 4), `migrations/m0014_branch_leases.rs` (new), `migrations/mod.rs` (`breaking(13, None, m0014_branch_leases::run)`), `tick/leases.rs` (the floor reads and writes `lease_branches`), `write/phase.rs` (the epoch row in the write's transaction), `tests/fixtures_u2s2.rs`, `tests/old_layout.rs`, `tests/lease_floor.rs` (new), fixtures that print the versions.

- [ ] **Failing tests:**
  - new projects write project file 4/4 and create `leases/` lazily (the lease never creates `.finisher/`, §3.5); a folder at 3 opens read-only `OLD_LAYOUT` with reads, verify, `tx.get` and the recovery listing working, and **never writes `leases/` or the root `lease.json`**; a folder above 4 is `NEWER_FORMAT` and never leases (§4.9.5);
  - a stage-2 binary meets project file 4 as `NEWER_FORMAT` and never takes the root `lease.json` (already true: `newer.rs`; one test over the bytes);
  - `m0014` creates `lease_branches(branch TEXT PRIMARY KEY, epoch INTEGER NOT NULL)` (no `run`, no `released`: the folder record is the authority), `DB_VERSION` 14, `MIN_READER_VERSION` 14; a 14 database refuses an older reader `DB_TOO_NEW`;
  - **the floor across restarts** (§4.9.3 "Acquiring", review blocker 3): acquire `b` at `e`, commit, release; a new process (empty registry) on a folder where `b`'s record, claims and segments above `e − 1` are gone (deleted by hand, or not yet synced) acquires `b` above `e`; the row is raised (never lowered) in the first write transaction at each new epoch, and in a small transaction of its own for an acquisition that is not followed by a write (restart shortcut, takeover);
  - `u2s2` (Task 0) opens `OLD_LAYOUT` with `expected.json` intact; each older fixture keeps its one `OLD_LAYOUT` test unchanged.
- [ ] **Implement**, then re-bless what the versions change. Re-check `fu-l2-724-close-range`'s numbering first (Collisions).
- [ ] **Done:** `cargo test -p fin-store --test fixtures_u2s2 --test lease_floor --lib migrations`, `cargo test -p fin --test rpc_contract`, the lease regression set (`old_layout` in it).

## Task 14: properties, privacy scan, the cross-host harness, spec as built

**Files:** `tests/props_devices.rs` (403), `tests/privacy.rs` (389), `crates/fin-store-xhost/src/{main,node}.rs` (`--branch <b>` on holder/contender/follower; `node.rs` 566: the branch plumbing to `branch_node.rs`, new), `tests/storage-xhost/run.mjs` (406: new scenarios to `scenarios-branch.mjs`, new), `analyse.mjs` (per-branch double-holder check), README; spec §3.4, §3.5, §3.6, §3.7, §3.10, §3.12, §3.13, §4.9.3, §4.9.5, §4.9.6, §4.9.7 check 1; arch spec §6.5, §6.7.

- [ ] **`props_devices`** with two or more servers holding different branches of one folder at once (§4.6 item 7, §4.9.6): generated interleavings of acquire, commit, export, idle release, a lost lease and a stalled beat; no branch ever has two holders at one epoch; every follower converges.
- [ ] **Privacy:** no raw server id in **any** folder byte or name, lease files included (a whole-folder scan after a session with branches, idle releases, a takeover and compaction; stage 2 deferred it here, §4.9.2).
- [ ] **Harness per branch:** xhost `--branch`; scenarios `branch-race` (§3.13 item 2's races on one branch), `branch-race-stale`, `branch-stall` / `-short` / `-check` / `-sigstop`, `branch-skew`, `branch-follow`, `branch-deleted` (item 18: a branch's record deleted under its holder), and `branch-two` (two servers commit to different branches at once: 0 `LEASE_HELD` between them, §4.9.6). Each runs with `--storage local` as the control; `analyse` reports per branch: double holder, unsafe takeover, stale write applied, id reuse, acknowledged write lost.
- [ ] **Run locally now** (owner rule: targeted): `cargo test -p fin-store --test props_devices --test privacy`; `cargo build --release -p fin-store-xhost`; every new scenario once with `--storage local --nodes a,b` on one machine.
- [ ] **Owed rows (need the NAS share mounted on host pairs; none is today).** Record each in §3.13 as owed with its command; raw runs go to `archive/`. Per pair (Linux cifs ↔ Windows 11, Linux cifs ↔ macOS smbfs, macOS smbfs ↔ Windows 11), with `XHOST_A_CMD`/`XHOST_B_CMD`, `XHOST_*_BIN` and `XHOST_*_SHARE` set for the two hosts as the README says:
  ```sh
  node tests/storage-xhost/run.mjs branch-race --nodes a,b --rounds 100        # item 2, races
  node tests/storage-xhost/run.mjs branch-race-stale --nodes a,b --rounds 5    # item 2, stopped holder
  node tests/storage-xhost/run.mjs branch-stall --nodes a,b                    # item 2, stall, writes in flight
  node tests/storage-xhost/run.mjs branch-stall-check --nodes a,b              # item 2, stall inside a fence pass
  node tests/storage-xhost/run.mjs branch-skew --nodes a,b --skew-ms -60000    # items 2 and 5
  node tests/storage-xhost/run.mjs branch-follow --nodes a,b                   # item 2, follow latency
  node tests/storage-xhost/run.mjs branch-race --nodes a,b --rounds 200 --b-delay-ms 200   # item 7 (b = the Windows node)
  node tests/storage-xhost/run.mjs branch-deleted --nodes a,b                  # item 18
  node tests/storage-xhost/run.mjs branch-two --nodes a,b                      # two branches at once
  node tests/storage-xhost/run.mjs history --nodes a,b                         # stage 2's owed §4.8 row
  ```
  Item 4 (mtime source of the probe, now `lease.probe-<deviceHash>`) is re-read from the `branch-skew` and `branch-race` logs (the probe's server times are logged). The advisory rows on one sync folder (iCloud Drive): `branch-race --rounds 20` and `branch-stall` with `XHOST_A_SHARE`/`XHOST_B_SHARE` pointing at one iCloud Drive directory on two Macs signed in to one account (the harness has only `--storage share|local`; the sync kind is detected from the path) (also owed: no second device today). **Done for the cross-host part:** every row 0 critical (§4.9.6).
- [ ] **Spec as built:** each section in §4.9.6 stage 3's list marked; §4.9.3's layout note updated; §4.9.7 check 1 records what Task 10 built ((a′) alone with the recorded limit, or (a′) and (a″)) and its numbers; §3.13 records the local runs and the owed rows.
- [ ] **The full set** (§4.9.6: `cargo test --workspace`, `pnpm test`, `pnpm gates`, `pnpm e2e` on Linux, macOS and Windows) runs where and when the owner asks, before the merge `merge: u2-stage3 (#216) into sp4c-edit-breadth`.

---

## Design points (decided)

**D1. The lifted single writer (Task 10). Decided (Fable judge, 2026-11-26).** SQLite (WAL) admits one write transaction per database at a time and stage 3 keeps one database per project, so "writes to different branches no longer wait for each other" means a write never waits for another branch's write outside the database: not for its lease acquisition, its fence or its other folder I/O, nor for a per-project queue. It waits only for database transactions, other writes' and the tick's import apply (no folder I/O inside). One exception: the first write after a lease is acquired runs D2's inline import pass, which is serialised with the tick's pass (§4.9.3). Three locks serialise writes today, not one: the store's `&mut self`, fin-node's engine mutex, finisherd's `commitLock`; the lift narrows all three (`commitLock` to a branch, the other two to the transaction) (spec §4.9.7 check 1, *Design (2026-11-26)*).
- **(a′) Built in stage 3.** finisherd's `commitLock` is per branch (sets in id order). A write is phased like the tick: under its branch locks and without the store or engine mutex it acquires leases, runs D2's pass and the fence; it then takes the store for one transaction (plan and append, ids minted inside as today). Lock order: branch locks → engine mutex/writer; the tick never takes branch locks. Reads never wait for folder I/O; they may wait for a transaction.
- **(a″) Built only if measured worth it.** The read pool, the in-memory id allocator (gaps allowed) and re-plan are built in stage 3 only if the benchmark at N = 8 writers on local disk shows p95 wait for the writer transaction > 100 ms **and** planning ≥ half the transaction time; otherwise a recorded limit. If built: at most two re-plans; the third plans inside the writer transaction. The benchmark also measures acquisition time and time under each lock (Task 0's harness, evaluated on (a′): Task 10.3).
- *Rejected:* one database per branch (dedupe, id counters and claims are project-wide; an import pass is one transaction over every branch; `derived` crosses branches); SQLite `BEGIN CONCURRENT` (not in the releases `rusqlite` bundles; a SQLite fork to maintain).

**D2. A write on a branch whose lease it just acquired (Tasks 5, 7). Decided: (a) (Fable judge, 2026-11-26).** The inline pass is the ordinary import pass filtered to `b` and its ancestor chain (fork point included), serialised with the tick's pass; a tick pass that started after the acquisition is used instead. It runs under the branch lock, before the fence, outside the database lock. Bound: one uncached listing per chain directory; if it finds a segment of `b` not yet imported, or the sync gate is closed for `segments/<b>/`, the write refuses `CATCHING_UP` `details {branch, retryAfterMs}` and the tick finishes. When the directory-cache wait applies: refuse, `retryAfterMs` = the remaining wait. A pending gate's `wait_until` survives release and re-acquisition in the process, and a lease with a pending gate is not idle-released. Multi-branch: one pass for the set; any branch needing the wait refuses the whole write, listing `branches` and the largest `retryAfterMs`; acquired leases stay held. (Spec §4.9.3 "The ordering rule is per branch" carries the last two groups.) No dependency on #762: a writer that does not retry meets a refusal with `retryAfterMs` only when a wait is genuinely due.

## Batches and review

- **Batch A (Tasks 0–5a): the lease module per branch, then the switch.** Tasks 1–5 add the per-branch machinery beside the store's project lease and change nothing the store writes; Task 5a moves the store to `leases/main.json` and every reader with it. Review: fresh; focus on the contender's liveness rules, the scheduler's deadline, the shortcut's ordering after the renewal and 5a's reader list.
- **Batch B (Tasks 6–9): the store per branch.** Acquisition on demand, multi-branch writes, the ordering rule and D2, read-only, `relayFor`. Review: fresh; focus on the all-or-nothing path, the gate per branch, D2's bound and precedence.
- **Batch C (Tasks 10–11, in sequence): the writer and bindings.** Review: fresh, with a concurrency focus (lock order, the phases, and if built, re-plan and ids).
- **Batch D (Tasks 12–14): interfaces, versions, harness, spec.** Versions last so Batches A–C test against today's folders (stage 2's order).

## Dependencies

- **Waits for:** nothing: D1 and D2 are decided; stage 2 and arch D55 Tasks 6–8 are merged.
- **Coordinates with:** #55 (`fu-55-lease-torn-own`, below); lane C only if (a″)'s id allocator is built and touches the minting rule's meaning (it should not).
- **Does not wait for:** sub-project 12 (push, takeover commands); sub-project 7's multi-branch applies; #762 (D2 (a) needs no client retry).
- **Blocks:** sub-project 12's push (it needs relay leases); arch §6.5's per-branch leases claim.

## Collisions (open branches on `home` at `c6587f94e`)

| Branch | Files | Sequence |
|---|---|---|
| `fu-55-lease-torn-own` (#55, ready for review) | `lease/acquire/{mod,missing,publish,take}.rs`, `lease/{claim,fence,heartbeat,hooks,mod,record}.rs`, `tests/lease.rs`, `tests/lease_torn.rs`, `tests/folder_io_gate.rs`, spec §3.5 | **land it first**; Tasks 1–5a rewrite the same files. Its torn-own-record rewrite carries over to the per-branch record (Task 2 adds `lease_torn` to the regression set and keeps it green on `leases/<b>.json` from Task 5a) |
| `fu-l2-724-close-range` (#724, awaiting lane C) | `migrations/{mod,m0013_close_range}.rs`, `project_file.rs` (a path stage 2 moved to `project_file/`), many fixtures | it still numbers its step `m0013`/13, which stage 2 took: at its landing it becomes `m0014`/14, which collides with stage 3's. **Whoever lands second renumbers** (likely stage 3 → `m0015`/15); Task 13 re-checks at its start |
| `fu-52-copy-unmounted-original` | `lib.rs` (+3), `tests/folder_io_gate.rs` | independent; one-line rebase of `lib.rs` before Task 10 splits it |
| `fu-720-accept`, `fu-720-fix` | `packages/contracts/errors.json`, generated `errors.ts`, fin-node `tx_input.rs`, `tasks.rs` | Task 12 regenerates after them with `pnpm regen`; Task 10's fin-node change rebases over `tasks.rs` |

Related open issues, taken in this branch where its code touches them: #55 (above); #43 (Linux NFS directory attribute cache exceeds the 10 s wait: Task 7 states the limit, does not fix it); #762 (writers not retrying after `CATCHING_UP`: no longer a dependency, D2).

## Points for the owner

1. **Stage-2 folders turn read-only** (`OLD_LAYOUT`) when this merges, dogfood projects included (decided, U2-c (a)).
2. **No production code acquires a relay lease in stage 3.** `relayFor` needs branches imported from another folder, which only sub-project 12's push makes; stage 3 builds the field, its refusal and a test-hook acquisition.
3. **Idle release and latency.** On local disk a branch untouched for 30 s is released; the next write re-acquires (a claim, a record write, D2's filtered pass). Agents between turns often exceed 30 s, so their sessions bind (Task 11); the spec's 6 beats are kept. Task 0's benchmark reports what a re-acquisition costs.
4. **The (a″) gate is evaluated on (a′), not on today's code** (Task 0, Task 10.3): before (a′) a write's wait for the transaction includes other writes' folder I/O, so today's numbers would always pass the gate. Today's numbers are kept as the baseline that shows what (a′) bought.
5. **Verification.** Per the owner's rule each task runs targeted tests, the lease regression set and gates; §4.9.6 asks for the full set on three OSes before the merge, and all cross-host rows are owed until a NAS share is mounted on a host pair (Task 14 lists the commands).

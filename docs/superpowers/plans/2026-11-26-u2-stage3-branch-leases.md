# U2 stage 3: per-branch leases with one beat per server, the §3.13 lease fault suite per branch, the lifted single writer (#216) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.**

*Written 2026-11-26 (CET) against integration `sp4c-edit-breadth` at `c6587f94e` (schema 10, stage 2 built and merged: per-branch logs, subtree scope, `read_only_for`, `REMOTE_OWNER`, project file 3/3, database 13/13; arch D55 Tasks 6–8 merged: `LeaseAuthority`, `Store` given its authority, the in-memory proof). Issue: Gitea #216 (closed as planned work; this plan is its record). Design: sub-project 4 spec `docs/specs/2026-11-04-sub-project-4-core-breadth-design.md` §4.9.3 (per-branch leases, the shared beat, the scheduler thread per project, the shared fence pass, acquisition on demand, multi-branch writes, idle release, bindings, the per-branch ordering rule, per-branch read-only, status and takeover), §4.9.4 (`relayFor`; `REMOTE_OWNER` built in stage 2), §4.9.5 (stage 3's row), §4.9.6 (stage 3's tests, cross-host suite, done), §4.9.7 checks 1 and 5, §4.9.2 "Privacy" (stage 3's part), §3.5, §3.6 "The ordering rule", §3.13. Builds on arch D55 (plan `2026-11-23-arch-store-seam.md`, Tasks 6–8 built notes).*

**Status.** Draft for the owner. Two design points need a decision before the tasks that depend on them start: **D1** (the lifted single writer, Task 10; proposed for a Fable judge) and **D2** (what a write does when its branch's lease was just acquired and the ordering rule blocks it, Task 6). The rest follows the spec. Line numbers are at `c6587f94e`; re-check them when each task starts.

**Scope.** One issue, fifteen tasks (0–14) in four review batches, on one branch `u2-stage3` cut from `sp4c-edit-breadth`, with its `.work/u2-stage3.md` handoff (§4.9.6: each stage is its own branch and a fresh review).

| Task | What | Batch |
|---|---|---|
| 0 | The `u2s2` fixture (a folder today's build writes) and the write-latency baseline for D1 | A |
| 1 | `leases/` layout and codecs: record v4 (`run`, `stampServerMs`, `relayFor`), beat v1, per-branch claims, device-hash names | A |
| 2 | `LeaseScope::Branch`; the per-branch contender: liveness from the beat, restart by `run`, missing beat, released | A |
| 3 | The beat and the scheduler thread per project: `beat.lock`, `SERVER_ID_SHARED` by `run`, one self-fence deadline | A |
| 4 | The shared fence pass (`LeaseAuthority` method), one listing per pass, per-branch loss by evidence | A |
| 5 | Idle release and the activity signal; the release retry moves into the authority | A |
| 6 | The store holds a lease per branch: acquisition on demand, multi-branch writes all or nothing, per-branch epochs, fencing over the set | B |
| 7 | The ordering rule per branch (`CATCHING_UP` with `details.branch`, the directory-cache wait's conditions, the sync gate on `segments/<b>/`); export and compaction per branch | B |
| 8 | Read-only per branch: lease reasons per branch, precedence, `LEASE_HELD` details, `status.leases` and `beat` | B |
| 9 | `relayFor` (§4.9.4) | B |
| 10 | The lifted single writer per server (§4.9.7 check 1; **D1**) | C |
| 11 | Bindings: `Store::bind(branch)`, fin-node, finisherd's writer sessions | C |
| 12 | Interfaces: contracts, fin-node, finisherd and `fin` (`takeover --branch`, `fin status`), regenerated types | D |
| 13 | Project file 4/4, database 14/14 (`m0014`), `OLD_LAYOUT` for stage-2 folders, re-blessed fixtures | D |
| 14 | Properties, the whole-folder privacy scan, the cross-host harness per branch, spec as built, owed rows | D |

**Decided, not reopened here.** §4.9's decisions (owner, 2026-11-16, 2026-11-18, review 2026-11-25): U2-b (c), on-demand per-branch leases with one heartbeat per server; one scheduler thread per open project, never one per lease (§4.9.7 check 5); the layout and record/beat shapes of §4.9.3; §3.5's mechanism (claims, epochs, self-fence, release, takeover, restart shortcut, storage-kind parameters) carried over per branch; the device hash in beat and probe names and in the record's and beat's `serverId`/`holder` (§4.9.2 "Privacy"); `relayFor` is the effective appender's hash when it is not claimed locally, and a lease takeover writes no transfer (§4.9.4); lift the single SQLite writer per server inside stage 3 (§4.9.7 check 1; the *design* is this plan's, D1); no conversion of older folders: stage-2 folders open `OLD_LAYOUT` (U2-c (a)); stage 3's migration is **`m0014`**, database 14/14 (owner, 2026-11-23); stage 3 is written inside `FolderLeaseAuthority` and against `fin_store::lease::authority` (arch D55, #326 built). `Holder` is `#[non_exhaustive]` so `relayFor` joins it without breaking callers; the authority owns the release retry (Task 6 built notes).

**Out of scope.** Sub-project 12's push and pull, `fin branch takeover`/handover and the transfer records they write, writing `replicaOf`: stage 3 builds `relayFor`'s record field, its acquisition entry point and its refusal, and only a test hook acquires a relay lease until then (Task 9). Shallow pull. Changing `SCHEMA_VERSION`/`MIN_READER_SCHEMA` (stage 3 has no record or op change, §4.9.5). Any conversion of stage-2 folders. Sub-project 7's multi-branch applies (Task 6 builds the all-or-nothing path they will use; recovery's `--create` is today's only caller). A process-wide scheduler thread (check 5 rejected it).

**Global constraints.**
- `AGENTS.md`: non-test source ≤ 600 lines, tests ≤ 1500; primitive ops only in `fin-core`; generated TS never hand-written (`pnpm regen`; `pnpm regen --merge` during a conflicted merge); a new RPC, error code or command in its feature module, never a generated index; no host names, user names or absolute paths in tracked files; signal only processes you started.
- **Files at or over the cap that this stage grows, each split before it grows** (the task that first grows it does the split, in its own `refactor:` commit): `lease/clock.rs` 600, `lease/acquire/mod.rs` 598, `lease/mod.rs` 594 (`Params` and `LeaseState` to `lease/params.rs`, `lease/state.rs`), `lib.rs` 591 (Task 10 moves the field groups into `store/` submodules), `tick.rs` 587 (the lease control to `tick/leases.rs`), `write.rs` 561 (the refusals to `write/refuse.rs`, the planning half to `write/plan.rs` in Task 10), `export/mod.rs` 557, `import/mod.rs` 550 (the read-only error builders to `import/errors.rs`). Tests: `tests/lease.rs` 1450 (new per-branch cases go to `tests/lease_branch.rs`), `tests/folder_io_gate.rs` 1147.
- **Every new folder access** is the lease's own (`lease/**`, table B of the seam plan) or goes through `SegmentStore`; `tests/folder_io_gate.rs` stays green and its `Lease` class stays limited to `lease/**`.
- **Verification (owner rule for this stage):** each task runs the targeted package tests it names, `cargo clippy` on the touched crates and `pnpm gates`; no `cargo test --workspace`, `pnpm test` or `pnpm e2e` except where the owner asks (Task 14 names where §4.9.6 asks for the full set; running it is the owner's call at the merge).
- **One implementer at a time for Batches A and B, tasks in order.** `lease/**` (Tasks 1–5), `tick.rs`/`export/policy.rs`/`write.rs`/`status/mod.rs` (Tasks 6–9) are shared; within a batch the tasks run in sequence on the stage branch. Batch C's Task 11 (finisherd, fin-node bindings) may run beside Task 10 only after Task 10's fin-node surface (D1) is fixed; until then, in sequence.
- One `CARGO_TARGET_DIR` per worktree, outside the checkout; `df -h` before a full build (clean first under 25 GB).

---

## Where stage 3 meets the code today

Line numbers at `c6587f94e`, under `crates/fin-store/src/` unless stated.

**The seam (arch D55, built).** `lease/authority.rs` (354): `LeaseScope { Project }` `:34-38` (doc `:33` names `Branch(String)`); `Holder { server_id, description }` `#[non_exhaustive]` `:45-50` (doc `:43` names `relayFor`), `Holder::new` `:53`; `Observed { record_present }` `:62-66`; `LeaseAuthority { contender(scope, who), observe(scope) }` `:69-77` (module doc `:18-20`: stage 3 adds `Branch`, one shared-fence method, idle release inside the authority); `LeaseContender { try_acquire(floor), takeover(confirm, floor) }` `:84-97`, the floor `FnMut() -> Result<u64, LeaseLost>`; `HeldLease { epoch, check, quick_check, check_recent, state, previous, release(self: Box), fence, as_any }` `:100-135` (`release`'s doc `:121-126`: the retry moves into the authority); `LeaseFence { check, quick_check, is }` `:139-144`; `FolderLeaseAuthority { dot, params, lock }` `:147-153`, its `contender` matches `Project` only `:167-170`, `observe` is `dot.join(record::FILE).exists()` `:185`. Test lease `FixedLease`/`FixedFence` `:250-350`. In-memory double `tests/seam_support/mem_lease.rs` (one record, CAS, no beat).

**The lease files (all project-wide today).** `lease.json`: `record::FILE` `record.rs:21`, hard-coded again at `acquire/publish.rs:144`; codec `record.rs` (208): `RECORD_SIZE 512` `:17`, `MAGIC "finisher-lease"` `:18`, `VERSION 1` `:19`, `LeaseRecord {magic, version, server_id, epoch, heartbeat, holder, probe_server_ms, released}` `:24-45`. Claims `claim.rs` (245): `lease.claim-{epoch:08}` `:21-22`, parsed `:27`, contents the raw server id `:193`, `owner` `:203`, `highest_segment_epoch` (all branches) `:235-238`. Probe `clock.rs:264-266` `lease.probe-{server_id}`. `holder` is `describe_holder` (host name and version) `lease/mod.rs:222-224`; `valid_server_id` (1–64 of `[a-z0-9]`, a 64-hex hash fits) `:214`.

**The heartbeat is per lease.** `Lease::start` spawns `"fin-lease-heartbeat"` per lease `lease/mod.rs:356-358`; `heartbeat.rs` (214): poll 250 ms `:75-78`, next beat `last_ok + heartbeat` `:68,90`, retry 1 s (`RETRY_AFTER` `mod.rs:104`); `beat` `:117-214` = re-probe `:128-130`, `verify` `:134` and `no_newer_claim` `:135` (`fence.rs` 131), stop/deadline `:140,143`, link check `:152-158`, `write_in_place` `:159`, read-back `:175-199`, claims and deadline again `:201,204`, `registry::wrote` `:205`. Counters: `Status.heartbeats` `mod.rs:286`, `failed` `:292`, the record's `heartbeat` `heartbeat.rs:145`. `Drop for Lease` stops and unregisters `mod.rs:491-496`. `Params::for_kind` `mod.rs:143` (sync 120/60/300 s `:146-148`; else 10/5/45 s `:152-154`; `self_fence`, `min_unchanged`, `auto_takeover`, `poll` `:157-168`). Release `release.rs` (143) `:44,53`, called from `export::close` `export/mod.rs:194-209`. Registry `registry.rs` (195): process-global, `Key(path, server id, folder identity)` `:44`, `Entry {epoch, live, last}` `:47-51`, `last_epoch` `:126`. Restart shortcut `server_lock.rs` (68): `ServerLock {path, shortcut}` `:27-31`, `same_host` (by `describe_holder`'s host prefix) `:64`; built in `open.rs:310-321` as `<server-data>/projects/<id>/lease.lock`.

**The store holds one lease.** `export/policy.rs` (292): `StoreLease(Option<Box<dyn HeldLease>>)` `:73-74` (`not_held` `:78` with today's reason "this server does not hold the lease", `check_recent` `:100`, `fence` `:116`, `real` `:122-129`); `Fence(Option<Arc<dyn LeaseFence>>)` `:135-136`, `is_current` `:156`. `ExportState.lease` `export/mod.rs:180`. `tick.rs` (587): docs for the ordering rule `:65-86`; `DIR_CACHE_WINDOW` 10 s `:103`, `MACOS_DIR_CACHE_WINDOW` 65 s `:114`, `poll_every` `:135-141`; `Gate { Open, Pending {wait_until} }` `:156-163` (one gate); `LeaseCtl {params, holder, contender, seen, gate, check_error, last_poll, fixed, authority}` `:167-182`; `takeover` `:281-306`; `contender()` builds `LeaseScope::Project` `:363-374`; `try_acquire` `:386-407`; `acquired` (wait conditions, gate, `io_gen`) `:410-428`; `folder_has_other_writes` `:433-447`; `recheck_result` `:450-456`; `release_lost` `:460-468`; `after_pass` (the gate opens) `:473-500`; `lease_state` `:514-519`; `set_lease_for_test` `:559-563`. `tick/phased.rs` (401): `run` `:208-270`, `recheck_fence` `:306-311`, `lease_steps` `:316-339`. `newer.rs` (89) drops the lease `:54-56`; `devices/twin.rs:71-80` `drop_shared` likewise.

**The write path.** `write.rs` (561): `TRUSTS_CHECK` 1 s `:38`; `WriteCtx {epoch: Option<u64>, …, scopes, authority, deferred}` `:68-107`; `guarded` order `:123-138` (subtree → `REMOTE_OWNER` → deferred lease → guard → `CATCHING_UP` (seed, #578) → partial); `Store::write(&mut self, first_tx_id, dry_run, f)` `:393-398`: dedupe `:402`, twin `:413`, project read-only `:416`, `lease_read_only` deferred when branch reasons are possible `:419-429`, `ensure_namespace` `:432`, `check_recent(TRUSTS_CHECK)` before the database lock `:438`, IMMEDIATE `:451-453`, dedupe again `:454`, epoch applied `:462-464`, deferred error `:490-494`, `quick_check` at the same epoch `:516-526`, commit `:542`. One epoch per write, project-wide.

**Read-only and errors.** `status/mod.rs` (510): `BranchStatus.read_only: Option<BranchReadOnly>` `:136` (`scope.rs:37`); `ProjectStatus.lease: LeaseState` `:174`, `lease_check` `:176`; `Store::read_only` `:334-340` (project → `main`'s subtree → lease), `read_only_for(branch)` `:346-350`, `branch_read_only` `:354-373`, `lease_read_only` "stage 2: per project" `:428-442`; `stable()` drops `HeldElsewhere` ages `:503-510`. `LeaseState {Held, HeldElsewhere{holder, epoch, ageServerMs}, Stale, Lost}` `lease/mod.rs:173-193`; `LeaseLost {reason, transient}` `:196-202`. `ReadOnlyReason` `import/report.rs:120-134` (codes `:139-147`, fixes `:154-175`). Builders `import/mod.rs`: `read_only_error` `{reason, projectId}` `:212-221` (no branch: `LEASE_HELD` comes out here), `catching_up_error` `{reason, projectId, branch, seedBranch, seedRebuildFailed?}` `:226-253`, `lease_lost_error` `{reason, projectId, cause}` `:256-271`. `REMOTE_OWNER`: `branch/authority.rs` (403) `refusal` `:290-310`, `Authority {home, claims, own}` `:66-71`, `may_append` `:74-84`, `foreign` `:87-94`, `effective` (meta row `authority:<branch>`) `:98-104`. `LEASE_TAKEOVER_REFUSED` details `lease/refusal.rs` (37). Error codes `crates/fin-errors/src/codes/store.rs:54-56` (only `LEASE_LOST`, `LEASE_TAKEOVER_REFUSED`, `PROJECT_READ_ONLY` are codes).

**Export and compaction fences.** `export_with` `export/mod.rs:224-320`: `begin` `:250` (`:323-336`), one `fence.check()` `:256`, per-branch loop `:276-311`, subtree skip `:366-372`; `plan_step` takes `lease.fence()` `:429`; `export/step.rs` (253) `fence.check()` `:68,128-129` (`a.epoch <= e`); `planned_segment_name` `:546`. Compaction: `compact/mod.rs` `Fence {Held, Lost}` `:207-210`, `fence_at` `:214-222`; `compact/planned.rs` (85) captures `lease.fence()` `:23`, `check(min_epoch)` `:39-44`, `held` `:48-57`; callers in `cleanup.rs`, `pack.rs`, `claim_sets.rs`, `phased.rs`, `finish.rs`, `snapshot.rs`, `supersede.rs`.

**Open and create.** `open.rs` (425): `Backends {folder, authority}` (`folder/mod.rs:246-252`); `authority_for` `:136-153`; `Store::new` `:310-324`; `start` `:371-401` (`try_acquire` `:385`, then `import_pass` `:389`). `create.rs` (368): `start(None)` `:287`; `CREATOR_LEASE_WAIT` 10 s `:61`; `wait_for_creator_lease` polls `observe(&LeaseScope::Project)` `:351,359-368`.

**The single writer, three layers deep.**
- *fin-store:* `Store` (`lib.rs:248-319`) has one `rusqlite::Connection` `:249`, `RefCell` caches (`heads` `:281`, more at `:292,296,298`), ~79 `&mut self` and ~72 `&self` methods; its doc `:247` says "Not `Sync`; callers serialise access (one writer per project)". Planning (normalise, rebase, apply, diff, id minting from `id_counters`, `counters.rs`) all runs inside the IMMEDIATE transaction (`commit.rs` `commit_in` `:143`). Id counters only go up; gaps are allowed (`counters.rs:15-16`).
- *fin-node:* one `Engine` per project, `Inner.state: Mutex<State>` with `State::Open(Box<Store>)` (`crates/fin-node/src/engine.rs:17-27,45`); every short call (a read included) locks it (`with_store` `:92`); the maintenance thread takes it per tick step (`maintenance.rs:294-320`); long calls take the store out (`worker.rs`, `Busy`).
- *finisherd:* `OpenProject.commitLock: Semaphore(1)` per project (`apps/finisherd/src/open-project.ts:17`, `projects.ts:105`), taken for commits and history ops (`projects.ts:70,165,423,443,495`).

**Writer sessions (for bindings).** No `bind` exists anywhere. Sub-project 7 sessions start in `openSession` (`apps/finisherd/src/agent/credentials.ts:449-500`, root branch at `~:477,491`), called from `AgentRuntime.start` (`agent/runtime.ts:227`, RPC `agent.session.start` `agent/rpc.ts:128`); they end in `runtime.ts:451-478` (`end`, `#endIn`, `delete`), live statuses `agent/session.ts:22`. finisherd's idle close: `projects.ts:173-189` (`DEFAULT_IDLE_CLOSE_MS` 10 min `:31`).

**Status, takeover, contracts, `fin`.** fin-node `status()` `engine.rs:358-362`, `takeover(confirm)` long call `:417-427`; store `Store::takeover(&mut self, confirm)` `tick.rs:276-281`. finisherd `project-rpc.ts` (82) `project.status` `:58`, `project.takeover` `:60`; registry `projects.ts:462-463`; lease changes publish only as `status` events (`engine-events.ts:28-30`). Contracts: `ProjectTakeoverPayload {projectId, confirm, challenge}` hand-written `packages/contracts/src/rpc/project.schemas.ts:101-106`; `Rpc.make("project.takeover")` `src/rpc/project.ts:56` (scope `project.admin`, `project.confirm` with `confirm` `:96,99`); `LeaseStateSchema` and `ProjectStatusSchema.lease` generated (`src/generated/schemas.ts:774-790,1217,1240`) from `crates/fin-store/examples/export_schema.rs` (157). `fin`: `TakeoverArgs {confirm}` `crates/fin/src/commands/project.rs:59-68`, dispatch `:295-297`; `fin status` `commands/view.rs:44,294`; fixtures `crates/fin/tests/fixtures/rpc/project-{status,takeover}.{request,response}.ndjson` (`tests/rpc_contract.rs:276,282`). e2e that read the lease: `scripts/e2e/storage.mjs:83-89`, `diagnostics.mjs:247`, `auth.mjs:135`, `history-extra.mjs:62,80,84` (deletes `lease.*`), `review.mjs:182` (reads `.finisher/lease.json`).

**Versions.** `migrations/mod.rs`: `DB_VERSION 13` `:65`, last step `breaking(12, None, m0013_branch_logs::run)` `:114`. `project_file/fields.rs`: `FORMAT_VERSION 3` `:13`, `MIN_READER_VERSION 3` `:15`.

**Cross-host harness.** `crates/fin-store-xhost` (`main.rs` 313, `node.rs` 566, `history.rs` 264): holder/contender/follower take the project lease; `tests/storage-xhost/run.mjs` (406) scenarios `race`, `race-stale`, `stall`, `stall-short`, `stall-check`, `stall-sigstop`, `skew`, `follow`, `history`, …; README `:39-116` (nodes by `XHOST_*` variables). No per-branch scenario exists.

---

## Task 0: the `u2s2` fixture and the write-latency baseline

**Files:** `crates/fin-store/tests/fixtures/u2s2/` (new), `tests/fixtures_u2s2.rs` (new), the fixture writer beside `u2s1`'s; `archive/u2s3-writer/` (git-ignored: the benchmark and its raw numbers).

- [ ] With the unchanged code: write a folder with `main`, two branches (one archived), a foreign-appender branch (through `append_link_for_test`), an `ORPHANED` row and a released `lease.json`; commit it with its `expected.json`. Its test opens it writable now; Task 13 turns it into the `OLD_LAYOUT` test (only today's build writes project file 3).
- [ ] **Baseline for D1** (not committed; numbers go into Task 10's design note): N writers (N = 1, 4, 8) each committing to its own branch through fin-node on one server, local disk and one network share if mounted; per commit, the time spent in the engine mutex wait, finisherd's `commitLock` wait, the fence, planning (normalise, rebase, apply, diff) and the append (inserts, derived, settle, commit). This decides how much D1 can buy.
- [ ] **Done:** `cargo test -p fin-store --test fixtures_u2s2`.

## Task 1: `leases/` layout and codecs, device-hash names

**Files:** `lease/record.rs` (208), `lease/beat.rs` (new: the beat codec), `lease/claim.rs` (245), `lease/clock.rs` (600: the probe-name helper moves to `lease/names.rs`, new, before anything is added), `lease/names.rs` (new: every lease file name, one place), `lease/acquire/publish.rs` (`:144`'s hard-coded name goes through `names`); tests `tests/lease_files.rs` (new).

- [ ] **Failing tests:**
  - record v4 round-trips `{magic, version: 4, serverId, run, epoch, holder, stampServerMs, released?}` in 512 bytes with the §3.5 framing (CRC, padding); `relayFor` is an optional field of the v4 record (§4.9.4: reserved in stage 3's record version); decode refuses a v4 record without `run` or `stampServerMs`, and reads v1 (`lease.json`) only for the `OLD_LAYOUT`/`NEWER_FORMAT` paths that already read it;
  - beat v1 round-trips `{magic: "finisher-beat", version: 1, serverId, run, beat, probeServerMs}` in 512 bytes, same framing;
  - names: `leases/<branch>.json`, `leases/<branch>.claim-<epoch:08>`, `leases/<deviceHash>.beat`, `lease.probe-<deviceHash>`; a branch id and a device hash never collide as a name (branch ids carry their `_<tag>`/`main` shape, hashes are 64 hex: a test over both grammars);
  - **privacy:** `serverId` in the record, beat and claim contents is `device_hash(projectId, serverId)`; `holder` in the record is the device hash too (see "Points for the owner" 3: the host name leaves the folder); no raw server id in any byte this task writes (a byte scan).
- [ ] **Implement** the codecs and names only; nothing writes `leases/` yet.
- [ ] **Done:** `cargo test -p fin-store --test lease_files`, `--lib lease::`.

## Task 2: `LeaseScope::Branch` and the per-branch contender

**Files:** `lease/authority.rs` (354: `LeaseScope::Branch(String)`; `FolderLeaseAuthority` dispatches on scope), `lease/acquire/mod.rs` (598: split first — the staleness evidence to `acquire/evidence.rs`), `lease/acquire/take.rs` (252), `lease/acquire/own_lost.rs`, `lease/claim.rs` (per-branch claims, the per-branch segment floor), `lease/registry.rs` (`Key` gains the branch), `lease/previous.rs`; tests `tests/lease_branch.rs` (new).

- [ ] **Failing tests** (§4.9.6 "contender unit tests per branch", on a temp folder with `FakeClock`):
  - **free:** no record, no claims → acquired at `base + 1`, `base` = max(the branch's record, its claims, the epochs of `segments/<b>/` names, the last epoch this process held for `b`);
  - **held:** record `(S, run r, e)`, S's beat names `r` and is fresh → `HeldElsewhere {holder, epoch}`;
  - **stale by beat:** S's beat unchanged and older than 45 s (300 s sync) over two rounds ≥ 5 s apart and seen identical for 25 s → taken on local/network storage; `Stale` and only `--confirm` on sync;
  - **dead run:** S's beat fresh but naming another run → held until the beat has shown the new run for self-fence + beat (25 s), then taken; on sync still `--confirm`;
  - **missing beat:** judged by the record's `stampServerMs` like a claim beside a missing record (§3.5);
  - **released:** free on local/network; on sync only its releaser re-takes without `--confirm`;
  - claims of two branches never compete (concurrent takes of `a` and `b` both succeed at their own `base + 1`); one branch's damaged record leaves the other's acquisition unaffected;
  - `LeaseScope::Project` keeps today's behaviour on `OLD_LAYOUT`/`NEWER_FORMAT` reads (no acquisition there; only observation).
- [ ] **Implement.** The contender reads `leases/<b>.json`, the branch's claims and the beat of the server the record names. Its floor callback is per branch (`highest_segment_epoch` over `segments/<b>/` only, through `SegmentStore`, with Task 7's fallible floor rules).
- [ ] **Done:** `cargo test -p fin-store --test lease_branch --test lease_seam`, `--lib lease::authority`.

## Task 3: the beat and the scheduler thread per open project

**Files:** `lease/scheduler.rs` (new: the one thread, the deadline), `lease/beat.rs`, `lease/heartbeat.rs` (214: the per-lease thread goes; what is left is the beat step), `lease/server_lock.rs` (68: `beat.lock` replaces `lease.lock`; `same_host` goes), `lease/mod.rs` (594: split `Params`/`LeaseState` out first), `open.rs:310-321`; tests `tests/lease_beat.rs` (new).

- [ ] **Failing tests:**
  - **one scheduler thread for N held leases** (§4.9.6): with 1, 3 and 10 held branches, the process has exactly one `fin-lease-beat` thread per open project (counted through a test hook, not by OS thread listing); two open projects have two;
  - the thread beats every 5 s (60 s sync): re-probe if due, the shared fence pass (Task 4; here a stub that passes), the in-memory deadline, rewrite the beat with `beat + 1` and read it back, then the due idle releases (Task 5);
  - **`SERVER_ID_SHARED` from a beat with a foreign run** (§4.9.6): a read-back naming another `run` loses every lease of the project and raises today's twin state (`devices/twin.rs`);
  - **one self-fence deadline** = the last beat that passed every step + 2×TTL, for all held leases at once; a beat stalled past it fences them all;
  - `beat.lock` (`<server-data>/projects/<id>/beat.lock`) is held by one process for its life; a second process of the same server data does not beat (follows); a new `run` in the beat file proves the previous process gone;
  - the restart shortcut per branch (§4.9.3, §4.9.6): a record naming our server with another `run` and a free `beat.lock` → re-taken at once at a fresh epoch when the branch has unexported rows, released at open otherwise.
- [ ] **Implement.** A `Lease` no longer owns a thread: held leases are entries in the scheduler's table; `Drop` of a `HeldLease` removes its entry (letting go, as today). The restart shortcut stops comparing host names (the record's `holder` is a hash now): it is `beat.lock` free + our server id + a different `run`.
- [ ] **Done:** `cargo test -p fin-store --test lease_beat --test lease_branch --test lease_release`.

## Task 4: the shared fence pass

**Files:** `lease/authority.rs` (the new method), `lease/fence.rs` (131), `lease/scheduler.rs`, `lease/handle.rs` (55), `tests/seam_support/mem_lease.rs` (the double implements it); tests `tests/lease_fence_pass.rs` (new).

- [ ] **Failing tests:**
  - **one listing per fence pass whatever N** (§4.9.6): a counting hook on the folder authority sees one uncached listing of `leases/` and N record reads per pass for N = 1, 5, 20;
  - for each held `(b, e)`: the record must still name `(S, run, e)` and no claim of `b` above `e` may be younger than 45 s; a branch failing it is lost by evidence **alone** (the others stay held and keep their epochs);
  - not evidence, only a failed pass for that branch: a failed or torn read (10 re-reads 20 ms apart, §3.5), a listing error (`LEASE_CHECK` for every held branch);
  - a fence on `(b, e)` trusts a pass that passed within 1 s (§3.5's window) and covered `b`; older → one pass runs (outside the database lock), not one per branch;
  - the in-memory double passes the same tests through the traits.
- [ ] **Implement.** `LeaseAuthority::fence_pass(&self, held: &[(LeaseScope, u64)]) -> FencePass` (per-branch verdicts, the listing's server time); the scheduler stores the last pass; `HeldLease::check_recent` reads it. Each held lease's `check` is "a pass that covers me, fresh"; `quick_check` stays in memory.
- [ ] **Done:** `cargo test -p fin-store --test lease_fence_pass --test lease_seam --test lease_beat`.

## Task 5: idle release, the activity signal, the release retry

**Files:** `lease/authority.rs` (`HeldLease::note_activity`/`bind` signal), `lease/release.rs` (143), `lease/scheduler.rs`; tests `tests/lease_idle.rs` (new).

- [ ] **Failing tests** (§4.9.6 "idle release after its window and never while bound or unexported"):
  - a held lease with no commit, no unexported row, no write in flight and no binding for 6 beats (30 s; 10 beats, 10 min, on sync) is released by the release write (§3.5 "Release on a clean close", per branch);
  - any of the four resets the window; a binding keeps the lease for as long as it lives; a bound lease is still lost by evidence or the self-fence, and re-acquired at the next write;
  - a release whose write failed is retried at the next beat, and until it lands the lease reads as held (§4.9.3 step 5); the retry is the authority's (`HeldLease::release`'s doc), not the store's;
  - re-taking one's own released record needs no directory-cache wait (§4.9.3, checked in Task 7's gate test too).
- [ ] **Implement.** `HeldLease` gains `fn activity(&self) -> &dyn LeaseActivity` (or the authority takes an `Arc<dyn LeaseActivity>` per branch at acquisition): the store reports commits, unexported counts, writes in flight and bindings; the scheduler decides. The design choice (a trait object the store implements vs counters the store sets) is the implementer's; it must keep the authority free of database access.
- [ ] **Done:** `cargo test -p fin-store --test lease_idle --test lease_release --test lease_seam`.

## Task 6: the store holds a lease per branch

**Files:** `export/policy.rs` (292: `StoreLease` → `StoreLeases`, a map `branch → Box<dyn HeldLease>`; `Fence` per branch), `tick.rs` (587: the lease control to `tick/leases.rs` first), `tick/phased.rs` (`lease_steps`), `write.rs` (561: refusals to `write/refuse.rs` first), `newer.rs`, `devices/twin.rs`, `open.rs` (`start`: no acquisition at open; the restart shortcut's re-takes), `create.rs` (`wait_for_creator_lease` observes the beat, not `lease.json`: see the note), `recover/run.rs` (the multi-branch caller); tests `tests/lease_store_branch.rs` (new), `tests/integration_lease.rs` (526), `tests/locked.rs`.

- [ ] **Failing tests:**
  - **acquisition on demand** (§4.9.3): a commit to a branch this server does not hold acquires it first, synchronously, outside the database lock; reads never acquire; opening a project acquires nothing except the restart shortcut's re-takes;
  - **a new branch** gets its lease at create (its id is fresh in the creator's namespace: no record, no claims); its `branch` record's `epoch` is that first lease epoch (Decision 33's holder rule unchanged);
  - **multi-branch writes all or nothing** (§4.9.6): recovery's `--create` names its branch set before its transaction and acquires in id order; one refused lease releases those this write acquired and refuses the write `PROJECT_READ_ONLY` reason `LEASE_HELD` listing every branch it could not get; at commit the in-memory check covers every `(branch, epoch)` of the set, and **a lost lease in the set rolls the whole write back** (`LEASE_LOST`, `details.branch`);
  - each `txs` row's `epoch` is its own branch's epoch; a segment's `epoch` is its branch's lease epoch (§4.9.5 "Segments");
  - **two stores (two server data directories) on one folder commit to different branches with no `LEASE_HELD` between them**, and the same branch from both gives `LEASE_HELD` to the second (`details {branch, holder}`);
  - a twin (`SERVER_ID_SHARED`) or a newer project file drops every branch's lease (`newer.rs:54-56`, `twin.rs:71-80`, today's "let go");
  - `takeover` (store level) takes one named branch (`main` by default).
- [ ] **Implement.** The creator's wait (`create.rs:359-368`) polls `observe(&LeaseScope::Branch("main"))`; the creator writes `main`'s lease at create as today. **D2 applies here** (see "Design points"): what a write does when the acquisition it just made has the branch's ordering rule pending.
- [ ] **Done:** `cargo test -p fin-store --test lease_store_branch --test integration_lease --test locked --test lease_seam --test folder_seam --test recover`.

## Task 7: the ordering rule per branch; export and compaction per branch

**Files:** `tick/leases.rs` (`Gate` per branch; `acquired` per branch), `tick.rs` (`after_pass`), `import/*` (a pass reports per-branch "resolved, nothing waiting, fork point included"), `export/mod.rs` (557: the per-branch fence and skip to `export/scope.rs`), `export/step.rs`, `compact/planned.rs` (85), `compact/mod.rs` (`fence_at` per branch); tests `tests/ordering_branch.rs` (new), `tests/tick_unlocked.rs`, `tests/compact_unlocked.rs`.

- [ ] **Failing tests** (§4.9.3 "The ordering rule is per branch"):
  - after acquiring `b`, commits and exports **on `b`** are blocked `CATCHING_UP` (`details.branch`) until a pass that started at the new epoch has resolved `b` with nothing waiting, its fork point included; other held branches keep committing;
  - the directory-cache wait (10 s; 65 s on a macOS share) applies only when `b`'s replaced record, a claim of `b` or a segment of `b` belongs to another server; re-taking our own released record and a brand-new branch need none;
  - the sync gate looks at `segments/<b>/` only (`SYNC_ARRIVING` on another branch's directory does not block `b`);
  - an export round runs one fresh pass and writes every branch that pass still holds; a branch lost in it is skipped, the others export; a segment's fence is its branch's;
  - each compaction write and delete runs its own pass and checks the branch it touches;
  - `REMOTE_OWNER` branches keep exporting and compacting their committed records (stage 2's rule), under the lease this server holds for them, if any (Task 9 for relays);
  - #578's per-branch seed `CATCHING_UP` and the lease's `CATCHING_UP` on one branch give one refusal with both causes in `details` (precedence unchanged).
- [ ] **Implement.** `Gate` becomes a map; `acquired` computes the wait from the branch's own `Previous`; `folder_has_other_writes` becomes per branch.
- [ ] **Done:** `cargo test -p fin-store --test ordering_branch --test tick_unlocked --test compact_unlocked --test integration_lease`.

## Task 8: read-only per branch; status

**Files:** `status/mod.rs` (510: lease status to `status/leases.rs`), `import/report.rs` (180), `import/mod.rs` (550: error builders to `import/errors.rs` first), `write/refuse.rs`, `wire.rs` (468: `ProjectStatusView`), `crates/fin-store/examples/export_schema.rs`; tests `tests/branch_scope.rs` (extend), `tests/lease_status.rs` (new).

- [ ] **Failing tests:**
  - the lease reasons (`LEASE_HELD`, `LEASE_LOST`, `CATCHING_UP`) are per branch: `read_only_for(b)` answers `b`'s; `Store::read_only` (project) never carries a lease reason any more;
  - precedence (§4.9.3): project reason, else subtree, else `REMOTE_OWNER`, else the branch's lease reason;
  - `LEASE_HELD` is `PROJECT_READ_ONLY` with `details {reason: "LEASE_HELD", projectId, branch, holder}` (holder as the record names it: the device hash, plus the claimed device's name where `devices/` names it); multi-branch refusals list `branches: [...]`;
  - `status.leases: {<branch>: LeaseState}` for every branch this server holds or has observed held elsewhere, and `status.beat {ageServerMs, check}`; `status.lease` is removed (contract change, Task 12); `branches[].readOnly` carries lease reasons too;
  - `stable()` ignores ages in the map, so a beat alone sends no status event.
- [ ] **Implement.** The `lease_read_only` comment "stage 2: per project" (`status/mod.rs:428`) goes with the per-project path.
- [ ] **Done:** `cargo test -p fin-store --test lease_status --test branch_scope`, `cargo run -p fin-store --example export_schema` then `pnpm regen` (generated types only).

## Task 9: `relayFor` (§4.9.4)

**Files:** `lease/authority.rs` (`Holder::relay_for: Option<String>`, `Holder::relaying`), `lease/record.rs` (the field, Task 1), `branch/authority.rs` (403: the effective appender feeds the holder), `write/refuse.rs`, `status/leases.rs`; tests `tests/relay.rs` (new).

- [ ] **Failing tests:**
  - a lease acquired for a branch whose effective appender (`branch/authority.rs` `effective`) is not claimed in this folder's `devices/` carries `relayFor: <that hash>` in its record; one whose appender is claimed carries none;
  - local writes to a relayed branch are `PROJECT_READ_ONLY` reason `REMOTE_OWNER`, `fix` `fin branch new --from <b>` (stage 2's refusal; the relay adds nothing to precedence);
  - a relay lease exports and compacts the branch's imported records like any held lease;
  - a transfer that makes the appender local (through `append_link_for_test`) drops `relayFor` at the next acquisition, not by rewriting the record in place;
  - a lease takeover never writes a transfer (§4.9.4 "Leases are not authority").
- [ ] **Implement.** A relay lease is acquired only through `Store::acquire_relay_for_test(branch)` (test hooks) until sub-project 12's push imports branches; nothing in stage 3 acquires one in production (see "Points for the owner" 5).
- [ ] **Done:** `cargo test -p fin-store --test relay --test branch_authority`.

## Task 10: the lifted single writer (§4.9.7 check 1) — **design point D1**

*Starts only after the owner (or a Fable judge, as the owner chooses) has decided D1 with Task 0's numbers.*

**Files (for the recommended design):** fin-store `lib.rs` (591: the field groups to `store/{conns,caches,state}.rs` first), `write.rs` → `write/plan.rs` (new) + `write/append.rs` (new), `commit.rs` (524), `history_ops/*`, `branch/create.rs`, `counters.rs` (an in-memory allocator over `id_counters`), `db/*` (a small read-connection pool, no new dependency), `heads.rs`, `tick/phased.rs` (`StoreAccess`); fin-node `engine.rs` (485), `maintenance.rs` (404), `worker.rs` (279), `tasks.rs` (553); finisherd `projects.ts` (507), `open-project.ts` (`commitLock` per branch); tests `tests/writer_lift.rs` (new), `crates/fin-node` tests, `apps/finisherd/src/projects.test.ts`.

- [ ] **Failing tests:**
  - **different branches overlap:** two writers on two branches, each planning under a test hook that blocks inside planning, both reach the hook at once (today the second waits for the first's whole write); the same with two finisherd clients through `tx.commit`;
  - **same branch stays serial:** two writers on one branch never interleave; the second's `baseRev` rebase sees the first;
  - **a head that moved under a plan** (an import pass or a recovery applied between plan and append) re-plans (bounded; then the write fails as a stale commit does today), never appends over it;
  - **ids:** two concurrent writes on two branches never mint the same id; a rolled-back write leaves a gap and the counter never goes down (`counters.rs:15-16`); a dry run's planned ids still come from the namespace its claim would take (§4.9.7 stage-1 question 10);
  - **the multi-branch write** (recovery) takes its branch locks in id order with its leases; no deadlock with a single-branch writer (a stress test with a timeout);
  - reads (`snapshot.get`, `history.*`) do not wait for a write's planning; the maintenance tick's import apply still excludes appends;
  - every existing `write_tests.rs`, `integration_*` and `fin-node` test passes unchanged.
- [ ] **Implement** per D1's decision.
- [ ] **Done:** `cargo test -p fin-store --test writer_lift --lib write`, `cargo test -p fin-node`, `pnpm --filter finisherd test -- projects`, `pnpm gates`.

## Task 11: bindings (`Store::bind(branch)`)

**Files:** fin-store `binding.rs` (new: the guard; feeds Task 5's activity), fin-node `engine.rs` (napi `bind(branch) -> Binding` with `release()`; dropped on GC), finisherd `agent/credentials.ts` (`openSession` binds the root), `agent/runtime.ts` (end, delete, interrupt release it), `projects.ts` (a bound project is not idle-closed while bound: `idle()` `:173-174`); a client declaration of editing a branch (`project.bind`? see the note); tests `tests/binding.rs` (new), `apps/finisherd/src/agent/*.test.ts`.

- [ ] **Failing tests** (§4.9.6 "finisherd bindings for sessions"):
  - a live sub-project 7 writer session holds a binding on its root branch from `openSession` to `end`/`delete`; several writer sessions on one branch (arch D42) keep it while any is bound;
  - a bound branch's lease is not idle-released (Task 5) and its project is not idle-closed;
  - an interrupted or crashed session's binding is released (finisherd restart: none survives);
  - the store never acquires a lease for a binding alone; the binding only keeps one.
- [ ] **Implement.** The "client that declares it edits a branch" (§4.9.3) needs an RPC; **it is not specified anywhere**: this task builds the session binding only, and names the client declaration as an owner point (6) rather than inventing a contract.
- [ ] **Done:** `cargo test -p fin-store --test binding`, `cargo test -p fin-node`, `pnpm --filter finisherd test -- agent`.

## Task 12: interfaces — contracts, fin-node, finisherd, `fin`

**Files:** `packages/contracts/src/rpc/project.schemas.ts` (`ProjectTakeoverPayload.branch` optional, default `main`), `src/rpc/project.ts` (scopes unchanged); generated `schemas.ts`, `core-types` (by `pnpm regen` only); fin-node `engine.rs` `takeover(confirm, branch)`, `tasks.rs`; finisherd `project-rpc.ts`, `projects.ts:463`, `project-registry-shape.ts`; `fin` `commands/project.rs` (`TakeoverArgs.branch: Option<String>`, `--branch <ref>`), `commands/view.rs` (`leases`, `beat`), `commands/project_out.rs`; fixtures `crates/fin/tests/fixtures/rpc/project-{status,takeover}.*`; e2e `scripts/e2e/storage.mjs`, `diagnostics.mjs`, `history-extra.mjs`, `review.mjs` (they read `lease.*` and `readOnly.reason`).

- [ ] **Failing tests:** contract round-trips of `leases`, `beat` and `takeover {branch}`; `fin project takeover --branch <ref>` resolves names (`BRANCH_AMBIGUOUS` as elsewhere) and calls with the id; `fin status` shows a table of held/elsewhere leases and the beat; the RPC fixtures re-blessed (status: `leases` instead of `lease`; takeover: `branch`); the e2e scripts' lease reads updated in the same commit (not run: owner rule; they are run where the owner asks).
- [ ] **Implement.** No new error code (`LEASE_HELD` stays a read-only reason). Status events: one `status` event per change of `leases` (ages ignored).
- [ ] **Done:** `cargo test -p fin --test rpc_contract`, `cargo test -p fin-node`, `pnpm --filter @finisher/contracts test`, `pnpm --filter finisherd test -- project`, `pnpm gates` (includes the generated-types check).

## Task 13: project file 4/4, database 14/14, `OLD_LAYOUT` for stage-2 folders

**Files:** `project_file/fields.rs` (`FORMAT_VERSION` 3 → 4, `MIN_READER_VERSION` 4), `migrations/m0014_branch_leases.rs` (new), `migrations/mod.rs` (`breaking(13, None, m0014_branch_leases::run)`), `tests/fixtures_u2s2.rs`, `tests/old_layout.rs`, fixtures that print the versions.

- [ ] **Failing tests:**
  - new projects write project file 4/4 and create `leases/` lazily (the lease never creates `.finisher/`, §3.5); a folder at 3 opens read-only `OLD_LAYOUT` with reads, verify, `tx.get` and the recovery listing working, and **never writes `leases/` or the root `lease.json`**; a folder above 4 is `NEWER_FORMAT` and never leases (§4.9.5);
  - a stage-2 binary meets project file 4 as `NEWER_FORMAT` and never takes the root `lease.json` (already true: `newer.rs`; one test over the bytes);
  - `m0014` creates the per-branch lease state table `lease_branches(branch TEXT PRIMARY KEY, epoch INTEGER NOT NULL, run TEXT NOT NULL, released INTEGER NOT NULL)` (the last epoch this server held per branch, the `base` floor across restarts and the restart shortcut's evidence), `DB_VERSION` 14, `MIN_READER_VERSION` 14; a 14 database refuses an older reader `DB_TOO_NEW`;
  - `u2s2` (Task 0) opens `OLD_LAYOUT` with `expected.json` intact; each older fixture keeps its one `OLD_LAYOUT` test unchanged.
- [ ] **Implement**, then re-bless what the versions change.
- [ ] **Done:** `cargo test -p fin-store --test fixtures_u2s2 --test old_layout --lib migrations`, `cargo test -p fin --test rpc_contract`.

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
- [ ] **Spec as built:** each section in §4.9.6 stage 3's list marked; §4.9.3's layout note updated; §4.9.7 check 1 records D1's decision and its cost; §3.13 records the local runs and the owed rows.
- [ ] **The full set** (§4.9.6: `cargo test --workspace`, `pnpm test`, `pnpm gates`, `pnpm e2e` on Linux, macOS and Windows) runs where and when the owner asks, before the merge `merge: u2-stage3 (#216) into sp4c-edit-breadth`.

---

## Design points

**D1. The lifted single writer (Task 10). Proposed for a Fable judge.** The spec's sentence "writes to different branches on one server no longer wait for each other" cannot hold literally: SQLite (WAL) admits one write transaction per database at a time, and stage 3 keeps one database per project. What can move is everything a write does *before* its append. And the serialisation is three layers deep (fin-node's engine mutex, finisherd's `commitLock`, the store's `&mut self`), so lifting only the store's buys nothing.
- **(a) Recommended: per-branch planning, one short append.** finisherd's `commitLock` becomes one semaphore per branch (a multi-branch write takes its set in id order); fin-node's `State::Open(Box<Store>)` becomes a shared `Store` (`Sync`): short calls share it, long calls (open, verify, rebuild, compact, takeover, close) still take it exclusively (an `RwLock`); inside the store, a write takes its branch locks (id order, the same set as its leases), runs the fence (outside any lock, as today), **plans** on a pooled read connection in a read transaction (normalise, dedupe, rebase, apply, diff; ids from an in-memory allocator over `id_counters`, reserved under a short mutex), then takes the one writer connection, opens IMMEDIATE, re-checks its branches' heads and generations and the dedupe, raises the counters to what it used, appends (inserts, derived, settle), re-checks the leases in memory, commits. A head that moved (an import pass or recovery) re-plans. The maintenance tick's import apply takes the writer connection only.
  - *Costs:* the largest change in the stage (the store's ~79 `&mut self` methods, its `RefCell` caches, fin-node's engine and maintenance access, finisherd's lock): estimate 3–4 agent-days of the stage's 5–7, and the main review risk (lock order: branch locks → writer connection; the tick never takes branch locks). Different-branch writes still queue for the append (milliseconds of inserts, but `derived` and seen-window updates run there too); Task 0 measures how much of a write is planning, which is what (a) parallelises. Rolled-back plans leave id gaps (allowed). A dry run's ids remain a prediction, as today across time.
- **(b) Keep the store single-threaded; lift only fin-node's and finisherd's locks** (reads no longer wait for writes; writes still serialise end to end). Cheap (≈1 agent-day), but does not meet check 1's decision.
- **(c) One database per branch.** Rejected: dedupe by `txId`, id counters and claims are project-wide, an import pass is one transaction over every branch (§3.6), and `derived` state crosses branches.
- **(d) SQLite `BEGIN CONCURRENT`.** Rejected: it is on a SQLite branch, not in the releases `rusqlite`'s bundled build ships; it would mean maintaining a SQLite fork.
- **Ask of the judge:** is (a)'s gain (by Task 0's numbers) worth its cost and risk now, or is (b) plus a recorded limit the better stage 3, with (a) as its own later step? If (a): confirm the id-allocation rule (in-memory reservation, gaps allowed) and the re-plan bound.

**D2. A write on a branch whose lease it just acquired (Task 6).** §4.9.3 blocks commits on `b` (`CATCHING_UP`) until a pass that *started after* the acquisition resolved `b`. With acquisition on demand inside a write, the first write after an idle release (30 s on local disk) always meets it. #762 records that writers do not retry after `CATCHING_UP`. (a) *Recommended:* when no directory-cache wait applies (our own released record, a brand-new branch, no other writer of `b`), the write runs one pass scoped to `segments/<b>/` inline, outside the database lock, then proceeds; when the wait applies, it refuses `CATCHING_UP` with `details {branch, retryAfterMs}`. A brand-new branch needs no pass (nothing can exist under a fresh id). (b) Always refuse and let clients retry (needs #762 first). (c) Wait synchronously up to the directory-cache window (blocks an RPC up to 65 s).

## Batches and review

- **Batch A (Tasks 0–5): the lease module per branch**, with no change to what the store does: one project still takes `main` only (through `LeaseScope::Branch("main")` after Task 2) so the existing suites prove nothing else moved. Review: fresh; focus on the contender's liveness rules and the scheduler's deadline.
- **Batch B (Tasks 6–9): the store per branch.** Acquisition on demand, multi-branch writes, the ordering rule, read-only, `relayFor`. Review: fresh; focus on the all-or-nothing path, the gate per branch and precedence. D2 decided before Task 6.
- **Batch C (Tasks 10–11): the writer and bindings.** D1 decided (judge) before Task 10. Review: fresh, with a concurrency focus (lock order, re-plan, ids).
- **Batch D (Tasks 12–14): interfaces, versions, harness, spec.** Versions last so Batches A–C test against today's folders (stage 2's order).

## Dependencies

- **Waits for:** the owner's call on D1 (before Task 10) and D2 (before Task 6). Nothing else: stage 2 and arch D55 Tasks 6–8 are merged.
- **Coordinates with:** #55 (`fu-55-lease-torn-own`, below); lane C only if D1's id allocator touches the minting rule's meaning (it should not).
- **Does not wait for:** sub-project 12 (push, takeover commands); sub-project 7's multi-branch applies.
- **Blocks:** sub-project 12's push (it needs relay leases); arch §6.5's per-branch leases claim.

## Collisions (open branches on `home` at `c6587f94e`)

| Branch | Files | Sequence |
|---|---|---|
| `fu-55-lease-torn-own` (#55, ready for review) | `lease/acquire/{mod,missing,publish,take}.rs`, `lease/{claim,fence,heartbeat,hooks,mod,record}.rs`, `tests/lease.rs`, `tests/lease_torn.rs`, `tests/folder_io_gate.rs`, spec §3.5 | **land it first**; Tasks 1–4 rewrite the same files. Its torn-own-record rewrite carries over to the per-branch record (Task 2 keeps `lease_torn.rs` green on `leases/<b>.json`) |
| `fu-l2-724-close-range` (#724, awaiting lane C) | `migrations/{mod,m0013_close_range}.rs`, `project_file.rs` (a path stage 2 moved to `project_file/`), many fixtures | it still numbers its step `m0013`/13, which stage 2 took: at its landing it becomes `m0014`/14, which collides with stage 3's. **Whoever lands second renumbers** (likely stage 3 → `m0015`/15); Task 13 re-checks at its start |
| `fu-52-copy-unmounted-original` | `lib.rs` (+3), `tests/folder_io_gate.rs` | independent; one-line rebase of `lib.rs` before Task 10 splits it |
| `fu-720-accept`, `fu-720-fix` | `packages/contracts/errors.json`, generated `errors.ts`, fin-node `tx_input.rs`, `tasks.rs` | Task 12 regenerates after them with `pnpm regen`; Task 10's fin-node change rebases over `tasks.rs` |

Related open issues, taken in this branch where its code touches them: #55 (above); #43 (Linux NFS directory attribute cache exceeds the 10 s wait: Task 7 moves the wait per branch and should state the NFS limit, not fix it); #762 (writers not retrying after `CATCHING_UP`: D2).

## Points for the owner

1. **`LEASE_HELD` is not an error code.** §4.9.3 and §4.9.5 write "refused with `LEASE_HELD`" and "`LEASE_HELD.details.branch`"; in the code `LEASE_HELD` is a `ReadOnlyReason` (`details.reason` of `PROJECT_READ_ONLY`). The plan keeps it a reason and adds `branch` and `holder` to `PROJECT_READ_ONLY`'s details (Task 8), so no new error code.
2. **The single writer is three locks, not one** (D1): the store's `&mut self`, fin-node's engine mutex (which serialises reads too) and finisherd's `commitLock`. §4.9.7 check 1 names only the store's.
3. **The record's `holder` becomes a hash** (§4.9.2 "Privacy"): `holder` was the host name and version "for people", and the restart shortcut compared host names (`server_lock.rs:64`). Stage 3 replaces the comparison by `beat.lock` + `run` (Task 3); status shows a held-elsewhere lease by the device hash and, where `devices/` names that device, its name. Also: §4.9.2 says the beat has a `holder` field; §4.9.3's beat body has none. The plan follows §4.9.3 (no `holder` in the beat).
4. **Stage-2 folders turn read-only** (`OLD_LAYOUT`) when this merges, dogfood projects included (decided, U2-c (a)).
5. **No production code acquires a relay lease in stage 3.** `relayFor` needs branches imported from another folder, which only sub-project 12's push makes; stage 3 builds the field, its refusal and a test-hook acquisition.
6. **"A client that declares it edits a branch"** (§4.9.3 "Bound sessions") has no RPC or contract anywhere; Task 11 builds the session binding only. A declared-edit RPC (`project.bind`?) needs its own design line.
7. **Idle release and latency.** On local disk a branch untouched for 30 s is released; the next write re-acquires (a claim, a record write, maybe a pass: D2). Agents between turns often exceed 30 s, so their sessions should bind (Task 11) or the window be longer; the spec's 6 beats are kept.
8. **Verification.** Per the owner's rule each task runs targeted tests and gates only; §4.9.6 asks for the full set on three OSes before the merge, and all cross-host rows are owed until a NAS share is mounted on a host pair (Task 14 lists the commands).

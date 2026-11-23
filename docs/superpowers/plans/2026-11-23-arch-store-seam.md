# Architecture decisions: the storage seam, `SegmentStore` and `LeaseAuthority` (arch D55) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.**

*Written 2026-11-23 (CET) for the owner's architecture decision of 2026-11-19 (arch D55; two of the seams a cell binds, arch D38). Issue: Gitea #326; related #215 (U2 stage 2) and #216 (U2 stage 3), whose comments of 2026-11-19 place the two traits in those stages. Read for it: arch spec `docs/specs/2026-11-01-finisher-architecture-design.md` rows D38, D55, §5 (seam table), §6.7, §7; sub-project 4 spec §3 (the D55 amendment), §3.4, §3.5, §3.6, §3.9, §4.9.2, §4.9.3, §4.9.6 ("Storage seam"), §6; the module docs of `crates/fin-store/src/{fsio.rs, lease/mod.rs, tick.rs, export/mod.rs}`. The sibling seam plan is `2026-11-23-arch-job-inputs.md` (arch D38, #327).*

**Scope.** One issue, eight tasks in three review batches. Every task is a refactor with **no behaviour change**: no stored byte, file name, wire shape, error code, message, timing constant or retry count changes.

| Task | Issue | Arch row | Branch | Kind |
|---|---|---|---|---|
| 1 | #326 | D55 | `arch-326-folder-gate` | design record + a ratchet test |
| 2 | #326 | D55 | `arch-326-folder-gate` | code (new trait and local implementation, unused) |
| 3 | #326, #215 | D55 | `arch-326-segment-store` | code (the write side moves) |
| 4 | #326, #215 | D55 | `arch-326-segment-store` | code (the read side moves) |
| 5 | #326, #215 | D55 | `arch-326-segment-store` | code (`Store` holds the trait object) + specs |
| 6 | #326, #216 | D55 | `arch-326-lease-authority` | code (trait, local implementation, the enums go) |
| 7 | #326, #216 | D55 | `arch-326-lease-authority` | code (`Store` holds the authority) + specs |
| 8 | #326 | D55 | `arch-326-seam-proof` | test (a second, test-only implementation) |

Branches are cut from the integration branch `sp4c-edit-breadth` unless "Sequencing with U2" says otherwise.

**Decided, not reopened here.** The two traits, the local filesystem as the only shipped implementation, introduced during U2 stages 2–3, no behaviour change (D55). Lease v3's rules (sub-project 4 §3.5) and stage 3's per-branch design (§4.9.3).

**Out of scope.** Per-branch logs, format 4, the orphan rule (stage 2, #215) and per-branch leases, the shared beat (stage 3, #216): this plan only gives them the seam to be written against. The media blob store seam (arch §5 row 3: `fsio/place.rs`, assets in the project folder). Any object-storage or lease-service implementation (private, `finisher-cloud`). The per-project SQLite database and everything else in server data.

**Global constraints.** `AGENTS.md` (non-test source files ≤ 600 lines: `lease/clock.rs` is at 600, `lib.rs` 600, `derived.rs` 598, `lease/acquire/mod.rs` 594, `lease/mod.rs` 578, `fsio.rs` 578, `tick.rs` 576: a task that adds a line to one of them names the split). No new dependency. `test-hooks` code stays behind its feature (`scripts/check-test-hooks.mjs`). `crates/fin-store-xhost` must keep building: it calls `fin_store::lease::{LeaseState, HangPoint, MonoClock, SystemClock, record}`, `fin_store::scan` and `fin_store::fsio::sync_file` (`crates/fin-store-xhost/src/{node,verify,emit,history,ops,main}.rs`).

---

## Where `fin-store` touches the project folder today

`Store` holds `project_dir: PathBuf` (`crates/fin-store/src/lib.rs:239`) and every module builds paths from it (`.join(".finisher")` 25 times in `src/`) and calls `std::fs` or `crate::fsio` itself. Non-test call sites, by what they touch (line numbers at `sp4c-edit-breadth` `d0ff82958`):

**A. Project-folder I/O that moves behind `SegmentStore`**

| Module | Calls |
|---|---|
| `export/step.rs` | `create_dir_all` `:70`; `fsio::write_once` `:120`; `fsio::read_uncached` `:201`; the test fault's temp file `:108` |
| `export/restore.rs` | `is_dir` `:332`; `create_dir_all` `:336`; `write_once` `:343`; `read_uncached` `:344` |
| `export/prepare.rs` | `read_dir` `:219`; `read_uncached` `:226` |
| `export/mod.rs` | `read_dir` of `segments/`, `snapshots/` `:112` |
| `export/policy.rs` | `TempSweep::sweep`: `read_dir` `:211`, `remove_file` `:230` |
| `compact/mod.rs` | `create_dir_all` `:227`; `write_once` `:229`; `read_uncached` `:233` (`fsio_write`) |
| `compact/manifest.rs` | `read_uncached` `:121`; `read_dir` `:134` |
| `compact/state.rs` | `read_dir` + `is_placeholder` `:175–181` |
| `compact/pack.rs` | `read_uncached` `:331` |
| `compact/claim_sets.rs` | `fs::read` `:41`, `:90`; `write_once` `:60`; `sync_dir` `:111` |
| `compact/cleanup.rs`, `compact/finish.rs` | `sync_dir` (`cleanup.rs:187`, `:309`; `finish.rs:95`, `:111`); `remove_file` `finish.rs:163` |
| `devices/claims.rs` | `fs::read` `:65`, `:90`; `read_dir` `:74`; `create_dir_all` `:119`; `write_once` `:122` |
| `project_file.rs` | `fs::read` under `fsio::hydrating` `:304–308`; `is_dir` `:219`, `:240`, `:315`; `remove_file` `:254`; `write` `:369` (through `paths::write_atomic`, `paths.rs:64–76`) |
| `collect.rs` | the project file rewritten: `File::create`, `sync_file`, `rename`, `sync_dir` `:72–94` |
| `create.rs` | `write_once` of the project file `:117`; `symlink_metadata` `:198`; `exists`/`create_dir_all` `:201–202`; `remove_dir` `:143` |
| `scan/mod.rs` | the walk: `read_dir` `:336`, `is_dir` checks `:222–281`, `refresh_listing` (the SMB listing probe) `:314–322`, `stat_now` `:429–433` |
| `scan/file.rs` | `read_uncached` `:27`; `is_placeholder` `:84`; `file_identity` `:333` |
| `import/read.rs`, `import/mod.rs` | `is_dir` of `.finisher` (`read.rs:132`, `mod.rs:263`) |
| `import/hydrate.rs` | `symlink_metadata` `:72`; a read-through `:90` |
| `rebuild/seeds.rs` | `read_dir` `:27`; `symlink_metadata` `:34`; `fs::read` under `hydrating` `:42` |
| `recover/import_dir.rs`, `recover/naming.rs` | `read_dir` `:25`; `File::open` `:43`; `fs::read` `naming.rs:58` (a directory the user names, read with the same primitives) |
| `status/mod.rs` | `read_dir` `:215`; `segments/` `:270` |
| `reserved.rs` | link checks from `.finisher` down: `symlink_metadata` `:55`, `:89`; `read_dir` `:78` |
| `orphans.rs` | whether the folder is still there: `symlink_metadata` `:157–165` |
| `open.rs` | `create_dir_all(.finisher)` `:286` |
| `lease/claim.rs` | `highest_segment_epoch`: `read_dir` of the segment directories `:235–238` (segment data read from the lease module) |

**B. The lease's own files, which move behind `LeaseAuthority`** (`.finisher/lease.json`, `lease.claim-<epoch>`, `lease.probe-<serverId>`): `lease/acquire/publish.rs:40–126` (stage, hard link or no-replace rename, exclusive create, temp sweep), `lease/acquire/take.rs:116–199` and `lease/release.rs:64–73` and `lease/heartbeat.rs:159` (`fsio::write_in_place`), `lease/record.rs:132–185` (`read_uncached_once`), `lease/claim.rs:48–227` (list, exclusive create, remove, `modified_on_server`), `lease/clock.rs:291`, `:355–366` (the probe file and its server mtime), `lease/registry.rs:43` (`canonicalize`).

**C. Stays as it is (not the project folder, or the local implementation's own)**: the database and server data (`create.rs:141`, `:216`, `:294–297`; `rebuild/files.rs`; `rebuild/mod.rs:219–235`; `rebuild/check.rs:32`; `rebuild/store.rs:45–119`; `open.rs:175`; `dblock.rs`; `migrations/mod.rs`; `backup.rs`; `server_id.rs`; `identity.rs`; `lease/server_lock.rs`; `orphans.rs:46–153`, the marker under `<server-data>/projects/<id>/`); classifying the folder (`storage_kind/*`, `locality.rs`, `copies.rs:40–196`); `fsio.rs`, `fsio/{placeholder,transient}.rs` (the primitives the local implementation is made of); `fsio/place.rs` (asset placement, called from `fin-node` `asset_place.rs:85` and `media/matte_job.rs:238`: the media blob store seam).

**The lease as a closed enum.** `pub(crate) enum StoreLease { NotHeld, Lease(Lease), Fixed {epoch, held} }` (`export/policy.rs:71`) and its off-store twin `enum Fence { NotHeld, Lease(LeaseFence), Fixed {..} }` (`:140`); `Fixed` exists only under `test-hooks`. Matched on in `tick.rs:411`, `:444–448`, `:499–504`, `:518`, `:536`; `tick/phased.rs:267`, `:280`; `newer.rs:54–61`; `rebuild/mod.rs:402`; `export/mod.rs:174`, `:190`; `compact/planned.rs:30`, `:42`; read through `check_recent`/`quick_check` in `write.rs:284`, `:333`. Acquisition is the concrete `Contender` (`tick.rs:166`, `:353–363`, `:383`, `:291`), built from the folder path.

---

## Sequencing with U2 (S1 store and sync) and schema 9 (A1)

**Open design point: when the traits land relative to stage 2 and stage 3's own work.** (a) *Recommended:* each trait is the **first batch of its stage, on today's layout**, merged before that stage's feature tasks are cut: `SegmentStore` (batch A) before stage 2 changes what is written, `LeaseAuthority` (batch B) before stage 3 changes what a lease covers. The existing suite then proves "no behaviour change" against unchanged formats, and stages 2 and 3 are written against the traits instead of being refactored afterwards. (b) After each stage: the stage's new code is written against `&Path` and moved a second time, and "no behaviour change" has to be shown on code a week old. (c) Both traits now, before stage 2: the lease trait would be cut around a one-lease-per-project shape that stage 3 replaces within weeks; nothing is gained over (a) because stage 2 does not need it.

**Decided (design review, 2026-11-23):** (a). It is what D55 and sub-project 4 §4.9.6 ask ("introduced during U2 stages 2–3"; "which stage introduces which trait, in the stage 2 and 3 plans"): `SegmentStore` in stage 2, `LeaseAuthority` in stage 3, each first.

| Task | Can start | Why |
|---|---|---|
| 1, 2 | **now** | new files, one `pub mod` line in `lib.rs`, spec notes; nothing else moves |
| 3, 4, 5 | **now if stage 2 (#215) has no code yet on S1's branch; otherwise as stage 2's first batch on S1's branch** | they edit `export/*`, `scan/*`, `import/*`, `compact/*`, `recover/*`, `create.rs`, `open.rs`, which stage 2 rewrites (the import worklist, `branchRecord` classification, export order, recovery's `--create`). One of the two must be based on the other; batch A first is the cheap order |
| 6, 7 | **after stage 2 merges, before stage 3 (#216) writes code** | they edit `tick.rs`, `tick/phased.rs`, `export/{mod,policy}.rs`, `status/mod.rs`, `newer.rs`, which stage 2 also edits (subtree read-only scope, per-branch export); stage 3 rewrites `lease/*` and must be written against the trait |
| 8 | after Task 7 | needs both traits |

**Schema 9 (A1, `arch-d40-schema9`)** edits `fin-store` in `snapfile.rs`, `migrations/{mod.rs, m0012…}`, `db/records.rs` and the store's commit path for the new ops (its plan Tasks 2–4 and 8). None of those files is in tables A or B above. Batch A and schema 9 can run in parallel; the only shared file is `lib.rs` (600 lines, at the limit: Task 2 adds `pub mod folder;` and Task 6 adds nothing; whichever lands second resolves one line).

**S1's branch is not visible** among the remote branches of 2026-11-23 (no `u2-s2*` or `s1-*` ref; stage 1 merged as `9415e2ac0`). Before cutting `arch-326-segment-store`, ask S1's owner whether stage 2 has started; the answer picks the base, nothing else in this plan changes.

---

## Review batch A: `SegmentStore` (stage 2's first batch)

### Task 1: record the design; a ratchet on direct folder I/O (#326)

**Branch.** `arch-326-folder-gate`.

**Problem.** Nothing tells a reviewer that a new `fs::read_dir` in `import/` bypasses the seam; table A was made by hand.

**Files.** New `crates/fin-store/tests/folder_io_gate.rs`; specs (Step 1.3).

**Steps.**
- [ ] **1.1 Failing test** `no_new_direct_folder_io`: reads every `src/**/*.rs` (from `CARGO_MANIFEST_DIR`), drops `#[cfg(test)]` modules and `*_tests.rs`/`tests.rs` files, and counts per file the matches of `fs::<fn>(`, `File::open|create`, `OpenOptions::new`, `.read_dir(`, `symlink_metadata`, `.exists()`, `.is_file()`, `.is_dir()`, `fsio::<fn>(`. Compares with a literal table `ALLOWED: &[(&str /*file*/, usize /*count*/, Class)]`, `Class` one of `Folder` (table A), `Lease` (B), `ServerData`, `LocalImpl` (C). First run with the table empty: it fails listing every file and count. Run: `cargo test -p fin-store --test folder_io_gate`.
- [ ] **1.2 Fill `ALLOWED`** from that output, classed per the tables above. The test passes; a count that rises, or a file that appears, fails with "folder I/O goes through `SegmentStore` (#326)"; a count that falls fails with "lower the allowance", so Tasks 3–7 shrink the table as they go. Second case `folder_and_lease_classes_are_empty_after_d55`, `#[ignore = "#326: enabled by Task 7"]`.
- [ ] **1.3 Spec.** "Design (2026-11-23, #326): …" with this plan's decided points (the boundary of tables A–C, the trait methods, the sequencing) in sub-project 4 §3 (under the D55 amendment, replacing its "Design: …" sentence), §4.9.6 "Storage seam" and §6; arch §5 (both rows: "designed, #326") and §6.7.
- [ ] **1.4 Verify.** `cargo test -p fin-store --test folder_io_gate`, `pnpm gates`.

### Task 2: the `SegmentStore` trait and `LocalFolder` (#326)

**Branch.** `arch-326-folder-gate` (same branch; lands with Task 1).

**Open design points** (recommendation first).

1. **What the trait covers.** (a) *Recommended:* table A exactly: every read, write, listing and delete of Finisher's own files under the project folder (`finisher.project.json` and `.finisher/{segments,snapshots,compaction,devices}/**`) and the listing of the folder that finds conflict copies. Not the lease's files (point 6), not server data, not assets. (b) The lease files too: their primitives (rewrite in place, exclusive create, the file server's mtime as a clock) are what an object store cannot give and a lease service does not need.
2. **How a file is named.** (a) *Recommended:* `FolderKey`, a validated relative name: UTF-8, `/`-separated, no empty, `.` or `..` segment, no `\` or NUL; constructors for the known places (`FolderKey::project_file()`, `::segments(branch)`, `::snapshots(branch)`, `::compaction()`, `::devices()`, `.child(name)`), so `.join(".finisher")` appears once, in the key module. A listed entry whose name is not UTF-8 is returned with `key: None` and its lossy display, and is treated as `scan/file.rs` treats it today. (b) `&Path` relative to the root: every caller keeps building paths, and an object store has to parse them back.
3. **The methods** (blocking, as `fin-store` is; `io::Result` so `fsio::is_transient` and the placeholder retry keep deciding):
   ```rust
   pub trait SegmentStore: Send + Sync + std::fmt::Debug {
       fn kind(&self) -> StorageKind;                                    // storage_kind's verdict
       fn describe(&self, key: &FolderKey) -> String;                    // for messages: the path today
       fn put_once(&self, key: &FolderKey, bytes: &[u8]) -> io::Result<()>;      // fsio::write_once
       fn replace(&self, key: &FolderKey, bytes: &[u8]) -> io::Result<()>;       // paths::write_atomic (the project file only)
       fn read(&self, key: &FolderKey, how: ReadHow) -> io::Result<Vec<u8>>;     // Uncached | UncachedOnce | Plain | Hydrating
       fn stat(&self, key: &FolderKey) -> io::Result<Option<Listed>>;            // no link followed
       fn list(&self, dir: &FolderKey) -> io::Result<Vec<Listed>>;               // one level
       fn remove(&self, key: &FolderKey) -> io::Result<()>;
       fn make_dir(&self, dir: &FolderKey) -> io::Result<()>;                    // create_dir_all; nothing to do in an object store
       fn sync_dir(&self, dir: &FolderKey) -> io::Result<()>;                    // fsio::sync_dir
       fn refresh_listing(&self, dir: &FolderKey) -> bool;                       // scan::refresh_listing (the SMB probe)
   }
   pub struct Listed { pub key: Option<FolderKey>, pub name: String, pub what: What /* File | Dir | Other */,
                       pub len: u64, pub modified: Option<SystemTime>, pub identity: Option<(u64, u128)>, pub placeholder: bool }
   ```
4. **Errors.** *Recommended:* `io::Error` unchanged at the trait; callers keep mapping it with `StoreError::io(&path)` using `describe`. A typed folder error would change messages.
5. **Test hooks.** *Recommended:* the path-keyed hooks (`scan::{mark_placeholder, clear_placeholders, reads, refreshes}`, `fsio::{refuse_next_direct_read, buffered_fallbacks, time_out_next_reads_for_test}`, `fsio/place.rs`'s) stay where they are and are consulted by `LocalFolder`; their public names do not move (the integration tests and `fin-store-xhost` call them).
6. **The lease's one read of segment data.** *Recommended:* `claim::highest_segment_epoch` (`lease/claim.rs:235`) leaves the lease module: `Contender` takes the value from its caller (`take.rs:74`), which reads it through `SegmentStore::list` (Task 6 point 5).
7. **`Store::project_dir()`** (`lib.rs:336`; seven callers in `fin-node`). *Recommended:* unchanged: `LocalFolder` is built from the path and `Store` keeps the path for its accessor. Removing the accessor belongs to the media blob store seam (assets live under the same folder).

**Decided (design review, 2026-11-23):** 1 (a), 2 (a), 3, 4, 5, 6 and 7 as recommended. `replace` exists because the project file is rewritten in place of itself today (`collect.rs:72–94`, `project_file.rs:369`); it is documented as "the project file only" and the gate of Task 5 checks its one caller.

**Files.** New `crates/fin-store/src/folder/mod.rs` (the trait, `Listed`, `ReadHow`), `folder/key.rs` (`FolderKey`), `folder/local.rs` (`LocalFolder {root: PathBuf, kind: StorageKind}` over `crate::fsio` and `std::fs`), `folder/conformance.rs` (`#[cfg(any(test, feature = "test-hooks"))] pub fn conformance(make: impl Fn() -> Box<dyn SegmentStore>)`); `lib.rs` (`pub mod folder;`: at 600 lines, so move the `impl std::fmt::Debug for Store` block, `:298–306`, to a new `store_debug.rs` in the same commit); `tests/folder_io_gate.rs` (`folder/local.rs` classed `LocalImpl`).

**Steps.**
- [ ] **2.1 Failing tests.** `folder/key.rs`: `key_grammar` (each refusal; the constructors give today's relative paths byte for byte, compared with `export::segments_dir`-style joins for a fixed branch id). `folder/conformance.rs`, run for `LocalFolder` on a temp directory from `folder/local.rs` tests: `put_once_never_replaces` (second put with other bytes fails `AlreadyExists` and the first bytes stay), `put_once_same_bytes_is_ok_as_write_once_is` (assert whatever `fsio::write_once` does today: read its body first and pin it), `read_missing_is_not_found`, `list_reports_files_dirs_len_and_names`, `list_missing_dir_is_not_found`, `stat_does_not_follow_a_link`, `remove_missing_is_not_found`, `replace_swaps_whole_contents`, `make_dir_is_idempotent`. Run `cargo test -p fin-store folder`: compile failure.
- [ ] **2.2 Implement.** `LocalFolder` calls the same `fsio` functions the call sites call today; no logic is copied, none is changed.
- [ ] **2.3 Verify.** `cargo test -p fin-store folder`, `cargo test -p fin-store --test folder_io_gate`, `cargo clippy -p fin-store --all-targets -- -D warnings`, `cargo build -p fin-store-xhost`, `pnpm gates`.
- [ ] **2.4 Review (Codex)** of Tasks 1–2: the trait against tables A–C (is any call site unservable by these methods?), and the gate's patterns. Commit subjects: `test(store): ratchet on direct project-folder I/O (#326)`, `feat(store): SegmentStore trait and LocalFolder, unused (#326, arch D55)`, `docs(specs): the storage-seam design (#326)`.

### Task 3: the write side goes through `SegmentStore` (#326, #215)

**Branch.** `arch-326-segment-store` (base per "Sequencing with U2").

**Problem.** Export, restore, compaction, device claims, the project file and create write the folder through `fsio` with paths they build themselves (table A, first fifteen rows).

**Files.** `export/{step,restore,prepare,mod,policy}.rs`, `compact/{mod,manifest,state,pack,claim_sets,cleanup,finish,view}.rs`, `devices/claims.rs`, `project_file.rs`, `collect.rs`, `create.rs` (its folder half only), `paths.rs` (`write_atomic` becomes `LocalFolder::replace`'s body); each takes `&dyn SegmentStore` and `FolderKey`s where it took `&Path`. `tests/folder_io_gate.rs` (allowances lowered).

**Steps.**
- [ ] **3.1 Failing test** `tests/folder_seam.rs` (new) `writes_reach_the_folder_only_through_the_trait`: a `Recording` wrapper around `LocalFolder` (in `tests/seam_support/mod.rs`, new) that logs each call; create a project, commit, `tick` to export, compact (`Store::compact(true)`), set the collect policy. Assert: for every file that appeared or changed under the project folder (a before/after walk), except `lease.*`, the log holds a `put_once` or `replace` of its key. It needs a constructor that takes the folder (Task 5's `open_with`): add `Store::open_with_folder_for_test` under `test-hooks` here, replaced in Task 5. Red: files appear with no logged call.
- [ ] **3.2 Implement** module by module, each commit building and passing `cargo test -p fin-store`: `devices/claims.rs`; `project_file.rs` + `collect.rs` + `paths.rs`; `create.rs`; `export/*`; `compact/*`. A function that took `project_dir: &Path` takes `folder: &dyn SegmentStore`; a struct that held `dir: PathBuf` (`export/step.rs`, `export/restore.rs` `Job`, `compact/pack.rs:54`, `compact/state.rs:229`) holds a `FolderKey`; messages use `describe`.
- [ ] **3.3 Verify.** `cargo test -p fin-store` (all 79 integration files), `cargo build -p fin-store-xhost`; the gate with the lowered table.

### Task 4: the read side goes through `SegmentStore` (#326, #215)

**Branch.** `arch-326-segment-store`.

**Problem.** Scan, import, rebuild's seeds, recovery, status and the link checks list and read the folder directly (table A, the rest).

**Files.** `scan/{mod,file}.rs` (`Scanner::scan`/`scan_for` and `pub fn scan(project_dir: &Path)` keep their public signatures, building a `LocalFolder` inside, because `fin-store-xhost/src/verify.rs:64` and `verify/folder.rs:36` call them; new `Scanner::scan_folder(&dyn SegmentStore)` holds the walk), `import/{read,mod,hydrate}.rs`, `rebuild/seeds.rs`, `recover/{import_dir,naming}.rs` (a user-named directory: read through a `LocalFolder` rooted there), `status/mod.rs`, `reserved.rs` (the link check becomes `LocalFolder`'s: an object store has no links; `SegmentStore` gets no method for it, `LocalFolder::check_reserved_links` is called where the folder is built), `orphans.rs:157–165`, `open.rs:286`, `verify/folder.rs`.

**Steps.**
- [ ] **4.1 Failing test** `tests/folder_seam.rs` `a_follower_reads_the_folder_only_through_the_trait`: a second store over a `Failing` wrapper (every `read`, `list` and `stat` returns `io::ErrorKind::Other` once armed) opened on an exported project: after arming, `tick` reports the import as failed with a folder error and **no** record is imported. Today the import succeeds (it bypasses the wrapper). Second case `status_and_verify_read_through_the_trait` the same way.
- [ ] **4.2 Implement**, one module per commit as in 3.2. `scan`'s `fs::Metadata` uses become `Listed` fields; `file_identity` and `is_placeholder` are computed in `LocalFolder::list`/`stat`.
- [ ] **4.3 Verify.** As 3.3, plus `cargo test -p fin-store --test scan --test import --test rebuild --test recover` named explicitly in the report.

### Task 5: `Store` holds the folder as a trait object; specs (#326)

**Branch.** `arch-326-segment-store`.

**Files.** `lib.rs` (`Store.folder: Arc<dyn SegmentStore>` beside `project_dir`), `open.rs` (`OpenOptions` gains `folder: Option<Arc<dyn SegmentStore>>`; default `LocalFolder::open(project_dir)`, which classifies the storage kind and runs the reserved-link check as `open.rs` does today), `create.rs`, `rebuild/{mod,store}.rs`, `lease/claim.rs` + `lease/acquire/take.rs` (point 6: the epoch hint passed in); `tests/folder_io_gate.rs`; specs.

**Steps.**
- [ ] **5.1 Failing test.** The gate's table with class `Folder` emptied: fails naming what is left. `tests/folder_seam.rs` switches from the test-only constructor to `OpenOptions.folder`.
- [ ] **5.2 Implement**; remove `open_with_folder_for_test`.
- [ ] **5.3 Spec.** "As built (#326, stage 2): `SegmentStore` …" in sub-project 4 §3, §4.9.6, §6; arch §5 segment-store row ("Built (#326): `fin_store::folder::SegmentStore`; `LocalFolder` is the only implementation") and §7 crate table.
- [ ] **5.4 Verify.** `cargo test --workspace`, `pnpm test`, `pnpm gates`, `pnpm e2e` on Linux; `cargo test -p fin-store` on macOS and Windows (the `fsio` paths differ per OS: `rename_noreplace`, `sync_dir`, `read_uncached`); one run of the §4.8 `history` row with `fin-store-xhost` on one NAS host pair (raw output to `archive/`, the result in the review note), because SMB behaviour is where an accidental reorder of calls would show.
- [ ] **5.5 Review (Codex)** of Tasks 3–5 as one diff: every moved call compared with its original for order, retry and fsync (the review is given table A as its checklist). Commit subjects: `refactor(store): folder writes go through SegmentStore (#326)`, `refactor(store): folder reads go through SegmentStore (#326)`, `refactor(store): Store holds its folder as a trait object (#326, arch D55)`.

---

## Review batch B: `LeaseAuthority` (stage 3's first batch)

### Task 6: the `LeaseAuthority` trait; the lease enums go (#326, #216)

**Branch.** `arch-326-lease-authority`, from the integration branch after stage 2 has merged.

**Open design points** (recommendation first).

1. **The shape.** (a) *Recommended:* three object-safe traits, following the three concrete types of today:
   ```rust
   pub trait LeaseAuthority: Send + Sync + std::fmt::Debug {
       /// A contender for `scope`; keeps its evidence of staleness between calls, as `Contender` does.
       fn contender(&self, scope: &LeaseScope, who: &Holder, base: &dyn Fn() -> u64) -> Box<dyn LeaseContender>;
   }
   pub trait LeaseContender: Send {
       fn try_acquire(&mut self) -> Result<Arc<dyn HeldLease>, LeaseState>;          // Contender::try_acquire
       fn takeover(&mut self, confirm: bool) -> Result<Arc<dyn HeldLease>, CoreError>; // Contender::takeover
   }
   pub trait HeldLease: Send + Sync + std::fmt::Debug {
       fn epoch(&self) -> u64;
       fn check(&self) -> Result<u64, LeaseLost>;                      // the full fence: authority I/O
       fn quick_check(&self) -> Result<u64, LeaseLost>;                // in memory
       fn check_recent(&self, max_age: Duration) -> Result<u64, LeaseLost>;
       fn state(&self) -> LeaseState;
       fn previous(&self) -> &Previous;
       fn release(&self) -> bool;                                      // Lease::release; dropping releases nothing
   }
   pub enum LeaseScope { Project }   // stage 3 adds Branch(String)
   ```
   (b) One trait with an associated lease type: `Store` would become generic over it, and every `fin-node` signature with it. (c) Keep `StoreLease` and add a fourth variant `Dyn(Box<dyn …>)`: the enum the decision removes stays.
2. **What replaces `StoreLease` and `Fence`.** *Recommended:* `Option<Arc<dyn HeldLease>>` in both places (`None` is `NotHeld`); `Fence::is_current` becomes `Arc::ptr_eq`; the `check`/`quick_check`/`check_recent` helpers move to two free functions in `export/policy.rs` that turn `None` into today's `LeaseLost {transient: false, reason: "this server does not hold the lease"}` (the message reaches clients in `LEASE_LOST` details: keep it byte for byte). `Fixed` becomes `FixedLease {epoch, held}` implementing `HeldLease` under `test-hooks`, with today's "the test lease is lost".
3. **The local implementation.** *Recommended:* `FolderLeaseAuthority {dot: PathBuf, server_id, params: Params, lock: Option<ServerLock>}` in `lease/authority.rs`; its contender wraps `Contender`, its held lease is `Lease` (which implements `HeldLease`). The lease module's file I/O (table B) is untouched: it is the local authority's own and does not go through `SegmentStore`.
4. **Hooks and the heartbeat.** *Recommended:* `LeaseHooks`, `HangPoint`, `ReadFault`, `Lease::fail_heartbeats` and `Store::set_lease_for_test(Lease)` (`tick.rs:548`) stay on the concrete types; `HeldLease` gets `#[cfg(any(test, feature = "test-hooks"))] fn as_local(&self) -> Option<&Lease> { None }`, overridden by `Lease`, for the tests that reach the hooks through a store.
5. **`base`.** The epoch floor `Contender` computes from the record, the claims, the segment epochs and its own last epoch (`take.rs:74`): the segment part comes from the caller as `base` (Task 2 point 6), the rest stays inside the authority.
6. **Server time.** `ServerClock` (`lease/clock.rs:264`) is used only inside `lease/` today (no caller outside it): it stays the local authority's. Stage 3's beat adds nothing to the trait for it.
7. **What stage 3 will add** (recorded so stage 3 does not re-cut the trait): `LeaseScope::Branch`; one method on `LeaseAuthority` for the shared fence pass over a set of held leases (§4.9.3 "Fencing rides on the shared beat"); idle release as a `HeldLease` policy inside the local authority. None is built here.

**Decided (design review, 2026-11-23):** 1 (a), 2, 3, 4, 5, 6 as recommended; 7 is a note for #216's plan.

**Files.** New `crates/fin-store/src/lease/authority.rs` (the traits, `LeaseScope`, `Holder`, `FolderLeaseAuthority`; `lease/mod.rs` is at 578 lines and gains only `pub mod authority;` and the re-exports), `lease/handle.rs` (`LeaseFence` is replaced by an `Arc<dyn HeldLease>` clone; the file goes if nothing is left), `lease/release.rs` (`release(&self)` behind `HeldLease`), `export/policy.rs` (the two enums removed), `export/mod.rs` (`:174`, `:190`), `tick.rs` (`:166`, `:353–411`, `:444–448`, `:499–504`, `:518`, `:536`, `:548`; at 576 lines: the `*_for_test` setters move to `tick/hooks.rs`), `tick/phased.rs` (`:267`, `:280`), `newer.rs` (`:54–61`), `rebuild/mod.rs` (`:402`), `compact/planned.rs` (`:30`, `:42`), `compact/mod.rs` (`fence_at`, `:207`), `write.rs` (`:284`, `:333`), `status/mod.rs`.

**Steps.**
- [ ] **6.1 Failing tests.** `lease/authority.rs`: `the_folder_authority_acquires_checks_and_releases` (through the traits only, on a temp folder with `FakeClock`: acquire, `check` gives the epoch, `release`, a second contender acquires at once at a higher epoch); `a_second_contender_sees_held_then_stale` (the same assertions `tests/lease.rs` makes on `Contender`, through `dyn LeaseContender`); `none_is_not_held_with_todays_reason`; `the_fixed_lease_checks_as_before`. `tests/folder_seam.rs`: `a_store_takes_its_lease_from_the_authority_it_was_given` (an authority double that counts `contender` calls and hands out `FixedLease`: the store commits at that epoch). Run `cargo test -p fin-store authority`: compile failure.
- [ ] **6.2 Implement.** Search `StoreLease::` and `Fence::` (the lists above) and replace each match by the trait call; no branch of any match changes what it does.
- [ ] **6.3 Verify.** `cargo test -p fin-store` (in particular `--test lease --test integration_lease --test lease_release --test lease_sync --test newer_lease --test locked --test tick_unlocked --test compact_unlocked`), `cargo build -p fin-store-xhost`.

### Task 7: `Store` is given its authority; specs (#326, #216)

**Branch.** `arch-326-lease-authority`.

**Files.** `open.rs` (`OpenOptions.authority: Option<Arc<dyn LeaseAuthority>>`, default `FolderLeaseAuthority` for a `LocalFolder`; a non-local folder without an authority is a programming error: `debug_assert` and `DB_ERROR`), `create.rs` (`:338–341`: the creator's wait for the lease file becomes a wait on the authority's contender), `tick.rs` (`contender()` asks the authority), `lib.rs`; `tests/folder_io_gate.rs` (class `Lease` allowed only in `lease/**`; the ignored case of Task 1 enabled); `crates/fin-store-xhost` only if a moved re-export breaks it; specs.

**Steps.**
- [ ] **7.1 Failing test.** The gate's enabled case `folder_and_lease_classes_are_empty_after_d55`: outside `folder/local.rs`, `lease/**`, `fsio*` and the `ServerData`/`LocalImpl` modules of table C, no direct folder I/O remains. It fails on `tick.rs`/`create.rs` leftovers.
- [ ] **7.2 Implement.**
- [ ] **7.3 Spec.** "As built (#326, stage 3): `LeaseAuthority` …" in sub-project 4 §3, §3.5 (one sentence: who the authority is locally), §4.9.6, §6; arch §5 lease row, §6.7 and §7; the mobile decisions §2 "Storage and sync" paragraph (its D55 note).
- [ ] **7.4 Verify.** The full set on Linux, macOS and Windows as in 5.4; the §3.13 lease fault suite items 2, 4, 5, 7 and 18 once on one NAS host pair with `fin-store-xhost` (stage 3 re-runs the whole suite per branch on all three pairs; this run only shows the refactor changed nothing), raw output in `archive/`.
- [ ] **7.5 Review (Codex)** of Tasks 6–7: every former `StoreLease`/`Fence` match arm against its replacement; the release-on-drop rule; lock ordering in `tick/phased.rs` (the fence taken out of the store is now an `Arc` clone). Commit subjects: `refactor(store): the lease behind LeaseAuthority (#326, arch D55)`, `docs(specs): the storage seam as built (#326)`.

---

## Review batch C: the seam holds a second implementation

### Task 8: an in-memory folder and authority, in tests only (#326)

**Branch.** `arch-326-seam-proof`, after Task 7.

**Problem.** A trait with one implementation is shaped by that implementation. Whether `SegmentStore` and `LeaseAuthority` can be bound by something that is not a filesystem is unknown until something else passes the same tests.

**Open design point.** (a) *Recommended:* a test-only `MemFolder` (a `Mutex<BTreeMap<FolderKey, Vec<u8>>>`, `kind()` `Local`, no placeholders, no links) and `MemLeaseAuthority` (a compare-and-swap record with epochs and an injected clock) in `crates/fin-store/tests/seam_support/`, never compiled into the crate. D55's "the local filesystem as the only implementation" is about what ships. (b) Nothing: the first real second implementation is the cell's, in a private repository, where a wrong trait shape is found late and fixed across two repositories.

**Decided (design review, 2026-11-23):** (a).

**Files.** `tests/seam_support/{mem_folder,mem_lease}.rs` (new), `tests/folder_seam.rs`.

**Steps.**
- [ ] **8.1 Failing tests.** `mem_folder_passes_the_conformance_suite` (`folder::conformance`, Task 2); `two_stores_share_a_project_through_memory`: store A (creator, holds the lease) commits and exports into a `MemFolder`; store B (a second server data directory, same `MemFolder` and `MemLeaseAuthority`) opens as a follower, imports, and reads the same head hash; A releases, B acquires at a higher epoch and commits; A imports B's record. No file exists outside the two server data directories (assert the temp "project folder" path was never created). Red until the support types exist; then any failure is a trait gap, fixed in `folder/mod.rs` or `lease/authority.rs` on this branch with the reason in the commit message.
- [ ] **8.2 Verify.** `cargo test -p fin-store --test folder_seam`, `pnpm gates`.
- [ ] **8.3 Review (Codex)**; close #326 after the merge, citing the merge commit; comment on #215 and #216 that their code is written against `fin_store::folder` and `fin_store::lease::authority`.

---

## File ownership

| Task | Creates | Edits |
|---|---|---|
| 1 | `crates/fin-store/tests/folder_io_gate.rs` | sub-project 4 spec §3, §4.9.6, §6; arch spec §5, §6.7 |
| 2 | `crates/fin-store/src/folder/{mod,key,local,conformance}.rs`, `src/store_debug.rs` | `src/lib.rs` |
| 3 | `tests/folder_seam.rs`, `tests/seam_support/mod.rs` | `src/export/{step,restore,prepare,mod,policy}.rs`, `src/compact/{mod,manifest,state,pack,claim_sets,cleanup,finish,view}.rs`, `src/devices/claims.rs`, `src/project_file.rs`, `src/collect.rs`, `src/create.rs`, `src/paths.rs` |
| 4 | — | `src/scan/{mod,file}.rs`, `src/import/{read,mod,hydrate}.rs`, `src/rebuild/seeds.rs`, `src/recover/{import_dir,naming}.rs`, `src/status/mod.rs`, `src/reserved.rs`, `src/orphans.rs`, `src/open.rs`, `src/verify/folder.rs` |
| 5 | — | `src/lib.rs`, `src/open.rs`, `src/create.rs`, `src/rebuild/{mod,store}.rs`, `src/lease/claim.rs`, `src/lease/acquire/take.rs`; specs |
| 6 | `src/lease/authority.rs` | `src/lease/{mod,handle,release}.rs`, `src/export/{policy,mod}.rs`, `src/tick.rs`, `src/tick/{phased,hooks}.rs`, `src/newer.rs`, `src/rebuild/mod.rs`, `src/compact/{planned,mod}.rs`, `src/write.rs`, `src/status/mod.rs` |
| 7 | — | `src/open.rs`, `src/create.rs`, `src/tick.rs`, `src/lib.rs`; `crates/fin-store-xhost` (if needed); specs |
| 8 | `tests/seam_support/{mem_folder,mem_lease}.rs` | `tests/folder_seam.rs`; `src/folder/mod.rs`, `src/lease/authority.rs` (only for a gap the test finds) |

No task edits `crates/fin-node`, `apps/finisherd`, `packages/contracts` or any generated type: the seam is inside `fin-store`, and `Store::open`'s defaults keep every caller as it is.

## Dependencies

- **Can start now:** Tasks 1 and 2.
- **Can start now only with S1's agreement, else first on S1's stage-2 branch:** Tasks 3–5.
- **Must wait for stage 2 (#215) to merge:** Tasks 6–7. **Must land before stage 3 (#216) writes lease code.**
- **Must wait for Task 7:** Task 8.
- **Does not wait for:** schema 9 (different files), 7G, 6F.
- **Stage 2 and stage 3 depend on this plan:** #215's code after batch A takes `&dyn SegmentStore`; #216 implements per-branch leases inside `FolderLeaseAuthority` and extends the trait per Task 6 point 7.

## Collisions

| With | Files | Sequence |
|---|---|---|
| S1 store and sync: U2 stage 2 (#215; branch not visible) | `src/import/*`, `src/scan/*`, `src/export/*`, `src/branch/create.rs`, `src/segment.rs`, `src/recover/*`, `src/rebuild/*`, `src/verify/*`, `src/status/mod.rs` | batch A first (or as stage 2's first batch); never in parallel on those files |
| S1: U2 stage 3 (#216) | `src/lease/**`, `src/tick.rs`, `src/tick/phased.rs`, `src/export/policy.rs`, `src/status/mod.rs`, `src/create.rs`, contracts and `fin` for status and takeover | batch B first; stage 3 starts from its merge |
| A1 schema 9 (`arch-d40-schema9`) | `src/lib.rs` (one line), `src/snapfile.rs`, `src/migrations/*`, `src/db/records.rs` (theirs only) | parallel; the second to land resolves `lib.rs` |
| `2026-11-23-arch-seen-rev.md` (D41: `seenRev`, footprints) | `src/write.rs`, `src/commit.rs` | Task 6 edits two lines of `write.rs` (`:284`, `:333`); land in either order, rebase the two lines |
| `2026-11-23-arch-subject.md` (D53/D44: undo per person) | `src/history_ops/undo.rs`, `src/guard.rs` | none by file |
| `2026-11-23-arch-registries.md`, `-arch-errors.md` and `-arch-fin-commands.md`, `-arch-client-gates.md` and `-arch-client-additions.md`, `-arch-vocabularies.md` | none in `fin-store`'s folder or lease modules | independent |
| `2026-11-19-arch-client-contract.md` (`project.list`, create by id; its note "defer to the cloud's segment store") | `src/create.rs`, `src/paths.rs` if it adds a default projects directory | whichever lands second rebases `create.rs`; its "where a project created by id lives" question is answered for a cell by the `SegmentStore` the cell passes in |
| P4 plugins, P3b, L2, L3, AG1, MD1, W1, M1 | none (their pushed branches show no `crates/fin-store` file against the integration branch on 2026-11-23) | independent; W1 and M1 matter only for Step 5.4/7.4's macOS and Windows runs |

## Spec corrections

- **Sub-project 4 §3, D55 amendment:** "the modules below do their folder I/O through `fsio` directly" is half the picture: about half of the call sites use `std::fs` directly, not `fsio` (`read_dir`, `symlink_metadata`, `create_dir_all`, `remove_file`; table A). Proposed wording: "…do their folder I/O through `fsio` and `std::fs` directly".
- **Sub-project 4 §3, same amendment:** "where the boundary cuts `export`, `import`, `compact`, `scan` and `lease`" omits `devices/claims.rs`, `project_file.rs`/`collect.rs`, `create.rs`, `status`, `recover`, `rebuild/seeds.rs` and `reserved.rs`, which also touch the folder. Replace the list by a reference to this plan's table A.
- **Arch §5, lease-authority row, "In code today":** "`fin-store`'s lease module is concrete" is right but the closed enum the issue names is not in the lease module: it is `StoreLease` and `Fence` in `export/policy.rs`. Add them.
- **Issue #216 text:** "One writer lease per project (`crates/fin-store/src/write.rs:254`)" now points into `Store::write`'s doc comment; the lease check is `write.rs:284` (`check_recent`) and `:333` (`quick_check`). Correct the reference in the stage 3 plan (issue text stays).
- **Sub-project 4 §4.9.6 "Storage seam":** add the decided split: "`SegmentStore` is stage 2's first batch, `LeaseAuthority` stage 3's first batch (plan `2026-11-23-arch-store-seam.md`)".

## Owner questions

None. The sequencing, the trait shapes and the test-only second implementation are decided above within D55's wording. One thing needs a person, not a decision: S1's owner says whether stage 2 has code yet, which picks the base branch of Tasks 3–5.

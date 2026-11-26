# Arch stream S: the model step to schema 9 — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use
> checkbox (`- [ ]`) syntax for tracking.

*Written 2026-11-22 (CET) for the owner's architecture decisions of 2026-11-19 (arch D39, D40).
Issues: #298 (D39), #301 (D40, asset records), #302 (D40, cache keys); related #97, #114.
Branch: `arch-d40-schema9`, stacked on U2 stage 1 (#214, `9415e2ac0`), which left
`SCHEMA_VERSION` at 8; this branch makes the one step to 9. Read for it: arch spec
`docs/specs/2026-11-01-finisher-architecture-design.md` rows D39, D40, §4 rule 5, §6.2, §6.6,
§6.7; sub-project 4 spec §2 principle 6, §3.1, §3.2, §3.11, §4.9.5, §4.9.6, §5.7; media spec
§3.1, §7.2, §9.1; control-plane spec §7.1, §7.3; mobile decisions §2; plan
`2026-11-19-arch-plugins.md` Task 3 with its "#417" note.*

**Decided, not reopened here.** Steps are additive or breaking (D39). 8 → 9 is a **breaking**
step (§4.9.5 amendment): older readers meet it as `NEWER_FORMAT` / `DB_TOO_NEW`. Asset records
hold an optional full BLAKE3, a sampled fingerprint without mtime and `(root, relative path)`
(D40). Upcasters only rewrite shapes (D5). Old-layout folders open read-only `OLD_LAYOUT` with
no conversion (§4.9.5).

**Out of scope.** Arch D47's mask lists and D48's caption pins: additive steps of their own
later (plan `2026-11-23-arch-vocabularies.md`; Task 1 point 5 says which class). D47's generator
item kind and open transition kind and params are **not** out of scope: they ride this step
(Task 8 points 9 and 10). Plugin host files (`apps/finisherd/src/plugins/`,
`crates/fin-plugin-*` beyond what compiles) and `crates/fin-sandbox`. The job-input
materialiser (D38). Bundle export and cloud upload (not built; Task 11 leaves their gate).

**Batches.** One branch, four review batches; the workspace builds and the full set passes at
the end of each. Batch 1 (Tasks 1–4, #298) changes no stored byte at schema 8. Batch 2
(Tasks 5–7) adds unused building blocks. Batch 3 (Tasks 8–12, #301) is the step. Batch 4
(Tasks 13–15, #302) moves the keys. Task 16 records it in the specs.

**File sizes.** `crates/fin-core/src/upgrade/mod.rs` (462), `ops/asset_update.rs` (596),
`crates/fin-probe/src/lib.rs` (599) and `apps/finisherd/src/library/registry.ts` (565) are at
the 600-line limit: each task that touches one names the split.

---

## Task 1 (#298, arch D39): a class on every step, and the floor a reader needs

**Problem.** `upgrade::Step {from, run}` has no class. A reader knows one number,
`SCHEMA_VERSION`: anything above it is `NEWER_FORMAT`, and every bump shipped a version-only DB
migration. Nothing in the data says whether an older reader could have kept going.

**Design points.**

1. **Where the class lives.** (a) *Recommended:* in the step tables.
   `Step {from, class: StepClass, run}` with `StepClass::{Additive, Breaking}`, one table row
   per version for records and one for snapshots (the two rows of one version carry the same
   class, tested). `pub const MIN_READER_SCHEMA: u32` is derived in a `const fn` as
   `1 + max(from of Breaking steps)`. (b) A separate list beside `CLIENT_TX_IDENTITY_FROM`
   (two places to forget). (c) In the spec only (nothing to gate).
2. **What "additive" means, as a checkable rule.** A step `n → n+1` is additive only if all
   hold; otherwise it is breaking.
   - Its record, snapshot and client-op steps are identities (`run` is `identity`, and `n` is
     in `CLIENT_TX_IDENTITY_FROM`): every value valid at `n` is valid at `n+1` with the same
     meaning.
   - Everything new is one of: a new optional field, absent at its default; a new op; a new
     member of a union or enum.
   - A new op writes only members that are new in this step or later. An op that changes a
     member older readers know (as `asset.update` did at 8) makes the step breaking: a reader
     that skips it would show wrong state.
   - Nothing existing changes meaning (D5, unchanged).
   A gate test enforces the first bullet from the tables; the other three are a review
   checklist in the module docs, since no test can see intent.
3. **Historic steps.** *Recommended:* 1 → 2 through 7 → 8 are recorded `Breaking`, as they
   shipped (each locked older binaries out). 8 → 9 is `Breaking` (Task 8), so
   `MIN_READER_SCHEMA` is 9 after this branch. The first additive step is whichever comes next.
4. **How the data tells an older reader.** The reader of version `S` cannot know the class of
   a step above `S`, so the writer says it. (a) *Recommended:* every record and snapshot
   carries the floor beside its version: `minSchemaVersion` on a record (right after
   `schemaVersion`), `minModelSchemaVersion` in a `.fsnap` header and in a DB snapshot row's
   JSON. Each is **omitted when it equals the version**, so every byte written up to and
   including schema 9 is unchanged (at 9 the floor is 9). A writer at 10-additive writes
   `schemaVersion: 10, minSchemaVersion: 9`. (b) Per-record floors computed from content
   ("versions follow content", as segments do): finer, but the writer needs a since-version per
   op and field, and a reader gains only the records that use nothing new, which (a) already
   gives through tolerance. Rejected for now; (a)'s field admits it later without a step.
5. **D47's parts.** Under point 2 a `masks` list **beside** the existing `mask` is additive;
   replacing `mask` by a list is breaking. A new item kind and an open transition kind are
   **not** additive (vocabularies plan, "Spec corrections" 1): an older reader skips a ripple or
   overwrite `item.insert`, remove, trim or move of the new kind, each of which changes items it
   knows, and Task 3 skips a whole op that fails to decode, so a new member inside a
   `track.restore` or `timeline.restore` drops the whole track. Both ride the 8 → 9 step
   (Task 8 points 9 and 10).

**Files.** `crates/fin-core/src/upgrade/steps.rs` (new: `Step`, `StepClass`, both tables,
`MIN_READER_SCHEMA`, moved out of `mod.rs`); `upgrade/mod.rs` (runner only);
`crates/fin-core/src/model/mod.rs` (re-export); `crates/fin-core/src/schema.rs`
(`x-minReaderSchema` beside `x-schemaVersion`).

**Test-first steps.**
- [ ] 1.1 Tests in `upgrade/steps.rs`: the tables cover `1..SCHEMA_VERSION` with no gap; the
  record and snapshot rows of a version agree on class; an `Additive` row's `run` is the shared
  `identity` and its `from` is in `CLIENT_TX_IDENTITY_FROM`; `MIN_READER_SCHEMA` equals the
  hand-written expectation (8 now, 9 after Task 8).
- [ ] 1.2 Move the tables, add the class, make the tests pass. No behaviour change.
- **Acceptance.** `cargo test -p fin-core upgrade` passes; no golden changes.

## Task 2 (#298, arch D39): "update needed" names both versions; skew is never damage

**Problem.** A newer record is `NEWER_FORMAT {schemaVersion, supported}`, which is right, but a
newer value that fails later is reported as damage: `REPLAY_FAILED` ("the stored history is
damaged; restore from a backup", `replay.rs`), `INVALID_FORMAT` from `decode_record` or
`upcast_snapshot`, or a quarantine reason at import.

**Design points.**

1. **Codes.** (a) *Recommended:* keep the two codes the spec names. `NEWER_FORMAT` details
   become `{kind, schemaVersion, minSchemaVersion, supported, class}` with `class`
   `"breaking"` (floor above the reader) or `"additive"` (Task 3's partial state), message
   "written by Finisher model N; this Finisher reads up to M", fix "update Finisher".
   `DB_TOO_NEW` details gain `{dbVersion, minReaderVersion, supported}`. (b) A new
   `UPDATE_NEEDED` code: every reader, exit table and fixture learns a third name for the same
   refusal.
2. **The rule that keeps skew out of the damage codes.** In `upcast_record`,
   `upcast_snapshot`, `apply_committed` and the store's import, a value whose `schemaVersion`
   is above the reader's is never `REPLAY_FAILED`, `INVALID_FORMAT` or a quarantine reason: it
   is `NEWER_FORMAT` (floor above the reader) or handled by Task 3 (floor at or below). Damage
   codes remain for values at or below the reader's version.
3. **Unknown record `kind`.** Stays `NEWER_FORMAT` (`class: "breaking"`): a record kind is
   structure of the log, and a step that adds one is breaking by Task 1's rule.

**Files.** `crates/fin-core/src/upgrade/mod.rs` (`upcast`, floor read), `record/mod.rs`
(`min_schema_version`, omitted when equal, after `schema_version`), `replay.rs`;
`crates/fin-store/src/snapfile.rs` (`min_model_schema_version`), `migrations/mod.rs`
(`too_new`), `newer.rs`, `import/records.rs`, `import/report.rs`;
`crates/fin/src/output_codes.rs` (unchanged exits, new details in the contract fixtures).

**Test-first steps.**
- [ ] 2.1 `fin-core`: a record at `SCHEMA_VERSION + 1` with no floor, and one whose floor is
  above the reader, are `NEWER_FORMAT` with both numbers and `class: "breaking"`; a record
  written at the current version encodes with no `minSchemaVersion` key (byte golden of an
  existing fixture record unchanged).
- [ ] 2.2 `fin-store`: importing a segment whose record is one version up with a floor above
  the reader stops the branch `NEWER_FORMAT`, never quarantines; a `.fsnap` likewise.
- [ ] 2.3 Implement; re-bless only the fixtures whose `details` grew.
- **Acceptance.** No test in the workspace expects a damage code for a value above the
  reader's version (grep `REPLAY_FAILED`, `INVALID_FORMAT` in tests touching newer values).

## Task 3 (#298, arch D39): readers keep what they do not know

**Problem.** A record above the reader's version stops the branch. Decoding drops unknown keys
(§3.11), so a snapshot written from a decoded value loses them. An unknown op or enum member
fails the whole decode.

**Design points.**

1. **Preservation is by bytes, not by carrying unknown members through Rust types.**
   (a) *Recommended:* stored record bytes are never re-encoded (already true: rows, segments,
   packs, export). A reader that met something it does not know writes **no state-derived
   output** past that point: no `.fsnap`, no DB snapshot row, no compaction pack snapshot. So
   nothing unknown can be lost, with no `extra` map on any model type. (b) A
   `#[serde(flatten)] extra` map on every model struct and op payload plus catch-all enum
   members: every op's apply must then forward unknown members correctly, which cannot be
   tested against members that do not exist yet, and the generated TS types gain an index
   signature everywhere. Rejected.
2. **The tolerant read.** For a record with `schemaVersion > S` and floor `≤ S`:
   - the envelope decodes with unknown keys ignored;
   - each op of `intent.ops` decodes on its own (`serde_json::Value` → `Op`). An op that does
     not decode (unknown name, unknown enum member) or does not apply is **skipped**; the rest
     apply in order. Task 1 point 2 is what makes a skip safe: a new op writes only new
     members;
   - keys that decoding ignored are found by `strict.rs`'s round trip (`check_op_fields`'s
     walk, reused in a counting mode);
   - the recorded `bindings` are trusted: ids are bound from the record, the counters are
     raised past them, and the `BINDINGS_MISMATCH` comparison is not made for such a record;
   - the result carries `Partial {seq, schemaVersion, skippedOps, ignoredKeys}` when anything
     was skipped or ignored, else the record applied in full.
3. **The partial state.** A branch whose replay returned `Partial` at any record is partial
   from that `seq`: reads, follow, `tx.get`, history and the op and patch streams keep working
   on the state the reader could build; it is read-only for writes with `NEWER_FORMAT`
   `{class: "additive", sinceSeq, schemaVersion, supported}`; status shows the reason. This is
   the "phone one release behind keeps reading" of the mobile decisions.
4. **May older code write after an additive step?** (a) *Decided (owner, 2026-11-23):* yes while the branch is
   **not partial** (it has understood every record in full), at its own schema version; a newer
   reader upcasts those records by identity. Never once partial: its validation knows nothing
   of the members it skipped (it could remove an asset a skipped mask names, and the newer
   reader's replay would then fail). (b) Never (principle 6 as first written): a fleet with
   one updated machine is locked out although nothing new was used, which is the lock-out D39
   removes. (c) Always: unsound, as above.
5. **Snapshots.** A snapshot above the reader's version with floor `≤ S` decodes leniently;
   the same round trip marks the branch partial from its `seq` when anything was dropped; one
   that does not decode is passed over for an older seed or a replay from genesis (as a missing
   snapshot is today), never an error.
6. **Stream and display readers.** `tx.get`, history and the streams serve a record's stored
   JSON, so unknown ops and members reach clients as written; TS readers already skip unknown
   members (#299). `fin` prints an op name it does not know as it is.
7. **New input stays strict.** `check_tx_fields` / `check_ops_fields` are unchanged for a
   client tx at or below the server's version; a client tx above it stays `SCHEMA_VERSION`
   naming both.

**Files.** `crates/fin-core/src/replay.rs` (`apply_committed_tolerant`, or a mode of
`apply_committed`), `crates/fin-core/src/upgrade/tolerant.rs` (new: the per-op decode and the
`Partial` type), `strict.rs` (the counting walk, shared); `crates/fin-store/src/db/records.rs`,
`import/records.rs`, `branch/` (the partial mark, derived on replay, kept in memory and in
`branches` only if a column already fits; otherwise recomputed at open), `compact/pack.rs` and
`db/mod.rs` (no snapshot from a partial state), `status/`; `crates/fin-wasm` (same path).

**Test-first steps** (synthetic future values: `schemaVersion = SCHEMA_VERSION + 1`, floor
`SCHEMA_VERSION`; no real additive step exists yet).
- [ ] 3.1 `fin-core`: a record with a known op, an unknown op and a known op with an extra key
  applies both known ops, returns `Partial {skippedOps: 1, ignoredKeys: 1}`; the same record
  with nothing unknown applies in full with no `Partial`.
- [ ] 3.2 `fin-store`: a follower imports such a segment, keeps following later records, is
  read-only `NEWER_FORMAT {class: "additive"}`, writes no snapshot at or after `sinceSeq`, and
  its export of the segment is byte-identical to the input.
- [ ] 3.3 `fin-store`: after a future-version record that uses nothing unknown, the branch is
  not partial and a local commit at `SCHEMA_VERSION` succeeds; a reader at the future version
  (the test raises the target) upcasts that record by identity.
- [ ] 3.4 A future snapshot with an unknown field: opened, branch partial from its `seq`; one
  with an unknown enum member: skipped as a seed, state rebuilt by replay.
- [ ] 3.5 Property: for random logs with injected unknown ops, the known projection equals the
  log replayed with those ops removed.
- **Acceptance.** The four tests above and the property pass; `props_*` suites unchanged.

## Task 4 (#298, arch D39): the database rule

**Problem.** `migrations::check` refuses on `user_version` above `DB_VERSION` **or**
`meta.minReaderVersion` above it, and every bump raised both. An additive model step needs no
migration at all, and an additive DB change (a new derived table) must not lock older binaries
out.

**Design points.**

1. **The rule.** *Recommended:* a migration step gets the same class.
   `Step {from, class, run}`; a `Breaking` step sets `minReaderVersion` to its target, an
   `Additive` one leaves it. `check` refuses `DB_TOO_NEW` only on `meta.minReaderVersion`
   above `DB_VERSION`; a `user_version` above `DB_VERSION` with a `minReaderVersion` at or
   below it opens (the newer tables are ones this code does not read). `MIN_READER_VERSION` is
   derived from the table like `MIN_READER_SCHEMA`.
2. **Model steps.** An additive model step adds **no** migration. A breaking model step adds a
   version-only breaking migration when it has no table change of its own (as `m0003` did), so
   an older binary fails fast with `DB_TOO_NEW` and not row by row. 8 → 9 gets `m0012`
   (Task 8).
3. **A gate.** A test fails when the number of `Additive` model steps plus real table
   migrations does not explain the migration count: a version-only migration whose model step
   is additive is refused by name.

**Files.** `crates/fin-store/src/migrations/mod.rs` (class, `check`, derived constant; 375
lines, fits).

**Test-first steps.**
- [ ] 4.1 A database with `user_version = DB_VERSION + 1` and `minReaderVersion = DB_VERSION`
  opens and is not migrated or rewritten; with `minReaderVersion = DB_VERSION + 1` it is
  `DB_TOO_NEW` naming both and is not written to.
- [ ] 4.2 Existing steps recorded `Breaking`; constants unchanged (11 / 11) until Task 8.
- **Acceptance.** `cargo test -p fin-store migrations` passes; the old-fixture `OLD_LAYOUT`
  tests are untouched.

---

## Task 5 (#301, arch D40): `fp2`, the sampled fingerprint without mtime

**Problem.** `fin_probe::fingerprint` is `fp1:` + BLAKE3 of size, mtime and three 64 KiB
samples. `apps/finisherd/src/media/asset-url.ts` computes the same in TypeScript. Workers
compare a file's fingerprint with the model's string.

**Design points.**

1. **Layout.** *Recommended:* `"fp2:" + hex(blake3(size_le_u64 || head || middle || tail))`,
   the samples exactly `fp1`'s (64 KiB at 0, at `size/2 − 32 KiB`, at the end; a file under
   192 KiB whole). Same reads as today, so the indexer's cost and `asset-url.ts`'s ranged
   reads do not change; the same bytes give the same value on every machine.
2. **Full hash format.** `blake3:<64 lowercase hex>`, the form `library.lookup` and
   `fin_library::hash` already use.
3. **Checking a file against a stored value.** A stored fingerprint is checked with the
   algorithm its tag names: `fin_probe::fingerprint_matches(expected, reader, meta)` computes
   `fp2` for `fp2:`, `fp1` for `fp1:` (legacy assets, Task 8) and compares the whole-file
   BLAKE3 for `blake3:` (Task 13 point 2). An unknown tag does not match.
4. **mtime.** Stays in `FileMeta` and in the catalog as a server-local change hint only.

**Files.** `crates/fin-probe/src/fingerprint.rs` (new: both layouts and `fingerprint_matches`,
moved out of `lib.rs`, which is at 599 lines); `Probe.fingerprint` becomes `fp2`;
`apps/finisherd/src/media/asset-url.ts` (the TS twin).

**Test-first steps.**
- [ ] 5.1 Golden vectors (generated bytes, no committed media): empty, 1 byte, 192 KiB − 1,
  192 KiB, 1 MiB; the value is independent of mtime; a Rust-made vector file read by the TS
  twin gives the same strings.
- [ ] 5.2 `fingerprint_matches` for each tag and for an unknown one.
- **Acceptance.** `cargo test -p fin-probe`; the `asset-url` vitest. Model unchanged so far:
  `Probe.fingerprint` flips to `fp2` only with Task 8 (behind one constructor until then).

## Task 6 (#301, arch D40): the location type and its path grammar

**Design points.**

1. **Shape.** *Recommended:*
   `AssetLocation {root: AssetRoot, path: String}` with
   `AssetRoot` tagged by `kind`: `{"kind":"project"}`, `{"kind":"library","id":"<id>"}`,
   `{"kind":"folder","id":"<id>"}` (a linked folder, owner decision 1, 2026-11-23) and
   `{"kind":"legacy"}` (point 3). On the asset the field is `location`.
2. **Relative path grammar** (structural, checked in `fin-core`, pure): UTF-8, `/`-separated,
   1 to 4096 bytes, no empty, `.` or `..` component, no leading `/`, no `\`, NUL or control
   character, no drive or UNC prefix. A path any server can hold, Windows' too: no `:`, none of
   `< > " | ? *` (`windowsChar`), no component ending in `.` or a space, and no device name
   (`CON`, `PRN`, `AUX`, `NUL`, `CONIN$`, `CONOUT$`, `COM0`-`9`, `LPT0`-`9`, any case, with or
   without an extension: `reservedName`; owner decision, 2026-11-24, final before 9 ships). It
   is stored as given (no Unicode normalisation: the bytes must name the file). A violation is
   `INVALID_OP {field: "location.path", reason}`; `fin-core` and finisherd read one vector table
   (`asset_location_vectors.json`).
3. **`legacy`.** The upcast form of a schema-8 `path` string, kept verbatim (absolute or
   relative, as 8 stored it). Accepted by replay and internal applies (an undo back to a
   schema-8 file), refused from clients by policy (`INVALID_OP {reason: "legacyRoot"}`). It
   resolves as schema 8 did (`media/locate.rs`, unchanged semantics).
4. **Ids.** A library or folder id is a ULID, checked by shape only; `fin-core` never resolves
   one.

**Files.** `crates/fin-core/src/model/asset_location.rs` (new; `model/asset.rs` is 236 lines
and keeps the probe structs).

**Test-first steps.**
- [ ] 6.1 Grammar table (each refusal, the longest accepted path, non-ASCII names, Windows
  forms refused); serde round trip of every root; JSON Schema names `AssetLocation`,
  `AssetRoot` as `$ref` types (no sibling doc comment on the `$ref` field, as `VideoInfo`
  notes).
- **Acceptance.** `cargo test -p fin-core asset_location`. Nothing uses the type yet.

## Task 7 (#301, arch D40): roots in server-local state

**Problem.** Records will name a root by kind and id. Absolute paths must live only on the
server: today that is the library registry (`libraries.root`), the vetted-originals record
(`vetted_originals.path`, `control.db` chain `media`) and job manifests. Media linked from
outside the project and every library has no root to name (#114: people link from anywhere).

**Design points.**

1. **The root of a file outside the project and the libraries** (owner decision 1, 2026-11-23).
   (a) *Decided (owner, 2026-11-23):* a **linked folder**: the server registers the file's parent directory
   under a new id in `control.db` (`linked_folders`, chain `media` migration 0002: `id`,
   `root`, `rootKey`, `createdAt`, `by`) and the record names
   `{root: {kind: "folder", id}, path: <file name>}`. A later file below a registered folder
   reuses the deepest one that holds it, so a shoot's tree keeps its relative structure and
   moving or remapping the folder relinks every asset under it at once. A linked folder is not
   scanned, indexed or searchable; it grants nothing by itself (reach stays the vetted-originals
   rule of 6E Task 25). (b) Register a real library for the folder: it would be indexed without
   being asked for, and `LIBRARY_OVERLAP` forbids a library around or inside it later.
   (c) Refuse files outside the project and libraries: contradicts the owner's decision of
   2026-11-18 on #114.
2. **Choosing the root at add time.** Deepest match wins, in this order on a tie: the project
   folder, a library root, a linked folder; else a new linked folder at the parent directory.
   The id is minted at `asset.probe`, held in the probe ledger entry, and the row is written
   when the commit consumes the entry (as vetted rows are); an unconsumed id is dropped.
3. **A library id in a record must mean the same library elsewhere.** Library ids are
   per-server ULIDs today. *Recommended:* `library.add` accepts an optional `id` (refused when
   taken: `LIBRARY_ID_TAKEN`), so a second machine maps the same library under the id the
   records name; `linked_folders` rows are mapped the same way
   (`media.folder.map {id, root}`). A root this server has no row for resolves to "offline:
   root not mapped" (`ASSET_ROOT_UNMAPPED {root}`), with the fingerprint lookup of 6E Batch I
   as the suggested fix. The relink UI is not this plan's.
4. **Resolution.** One resolver, built in TypeScript from the registries and handed to Rust
   with each request that needs files: `Roots {project, libraries: {id: dir}, folders:
   {id: dir}}`. `fin-node` `media/roots.rs` turns `(Roots, AssetLocation)` into the
   `(root dir, relative chain)` that `locate` walks. A library file is still read only through
   its catalogued row (5D Decision 47).

**Files.** `apps/finisherd/src/control/migrations/media/0002.ts`,
`apps/finisherd/src/media/linked-folders.ts` (new), `media/roots.ts` (new),
`media/vetted.ts` (ledger entry carries the pending folder),
`library/registry.ts` (`id?`; at 565 lines, move the row codec to `library/registry-rows.ts`
first), `library/rpc.ts`; `crates/fin-node/src/media/roots.rs` (new);
`packages/contracts` (the two RPC fields, hand-written envelope types only).

**Test-first steps.**
- [ ] 7.1 Root choice: inside the project; inside a library; outside both (new folder, then
  reuse for a sibling and for a file in a subfolder with path `sub/name`); a folder inside a
  library added later does not move existing rows.
- [ ] 7.2 An unconsumed probe leaves no row; a commit by another principal consumes nothing.
- [ ] 7.3 `library.add {id}`: accepted, duplicate refused; `media.folder.map`.
- [ ] 7.4 `roots.rs`: every root kind, an unmapped id, `legacy` passing the stored string to
  `locate` unchanged.
- **Acceptance.** vitest for `media/` and `library/`; `cargo test -p fin-node roots`. The
  model is still schema 8.

---

## Task 8 (#301, #298): the step to 9

**Problem.** `Asset {path, fingerprint}`; `asset.add` and `asset.update` carry the absolute
`path` and `fp1`. One change must flip the model, the ops, all three upcasters, the version and
the DB together.

**Design points.**

1. **Record shape.** *Recommended:* `Asset {id, kind, location, fingerprint, contentHash?,
   bin?, …probe fields}`.
   - `fingerprint`: keeps its name. A schema-9 client edit must send `fp2:` + 64 hex, or
     `blake3:` + 64 hex (Task 13 point 2); `fp1:` is accepted by replay and internal applies
     only.
   - `contentHash`: optional, `blake3:` + 64 hex, omitted when absent.
   - `path` is removed.
2. **Ops.** `AssetAdd` and `AssetUpdate` carry `location`, `fingerprint`, `contentHash?` in
   place of `path`, `fingerprint`. `asset.update`'s file parameters in its diff become
   `location`, `fingerprint`, `contentHash`; `sameContent` still compares `fingerprint`.
   `asset_update.rs` is at 596 lines: move the file-parameter helpers (`FILE`, the diff
   records, the inverse's file fields) to `ops/util/asset_file.rs` first.
3. **Filling the hash later.** (a) *Recommended:* a new primitive op
   `asset.hash {id, fingerprint, contentHash}` in its own module `ops/asset_hash.rs`: it sets
   `contentHash` on the asset whose fingerprint is `fingerprint` (else `ASSET_CHANGED`, as
   `asset.reprobe` guards), is a no-op refusal when the same hash is already there
   (`unchanged`, nothing committed, as reprobe), and its inverse restores the previous value
   (absent included). It touches one parameter, so it rebases like `asset.reprobe`.
   (b) Reuse `asset.update`: its policy checks (`sameContent`, stream and length rules) are
   about a new file, not a fact about the same one. (c) Keep the hash server-local until
   export: D40 puts it in the record.
4. **Record and snapshot steps 8 → 9** (`record_v8.rs`, `snapshot_v8.rs`, frozen, pure, on
   `serde_json::Value`, literal names):
   - snapshot: each `assets.<id>` loses `path` and gains
     `location: {"root": {"kind": "legacy"}, "path": <the string>}`; `fingerprint` is left as
     it is (`fp1:…`); no `contentHash`;
   - record: the same rewrite for every `asset.add` and `asset.update` in `intent.ops`,
     `resolved` and `inverse` (an update's internal `pins` untouched);
   - nothing else changes: ids, times, bindings as they were.
   No lookup, no path interpretation: the step cannot know the project folder, so it does not
   guess a root (D5). Stored diffs are not versioned; `upcast_diff` reads an old
   `asset.update` diff's `path` parameter name as it is, and the history log shows it
   (test 8.4).
5. **Both steps are `Breaking`**; `SCHEMA_VERSION = 9`; `MIN_READER_SCHEMA = 9`.
6. **The client-op step 8 → 9** (the hard requirement of #301, plan `arch-plugins` Task 3).
   8 is **not** added to `CLIENT_TX_IDENTITY_FROM`: a schema-8 `asset.add` no longer decodes.
   `CLIENT_OP_STEPS` gains `ClientOpStep {from: 8, run: client_ops_v8::run}`
   (`upgrade/client_ops_v8.rs`, frozen):
   - every op but `asset.add`, `asset.update` and `asset.hash` passes unchanged, so a
     plugin's ops stamped 2 to 8 keep applying;
   - *Built (review of Task 8, S1):* an `asset.hash`, new in 9, is refused
     `SCHEMA_VERSION {expected: 9, actual, opIndex, op, reason: "newInSchema9"}`, fix "send the
     transaction at schema 9"; every refusal of the step names the tx's own stamp in `actual`
     (`upcast_client_ops`), not the step's 8;
   - (a) *Recommended:* an `asset.add` or `asset.update` is refused by the step:
     `SCHEMA_VERSION {expected: 9, actual: 8, opIndex, op, reason: "assetLocation"}`, fix
     "probe the file again and send the schema-9 shape". A pure step cannot make a root or an
     `fp2` from an absolute path, and the `legacy` root it could write is refused from clients
     anyway. The SDK exports both payload types (`fin-plugin-sdk` `model.rs`,
     `public-api.json`) and `fin-plugin-api` names the ops in `contribution.rs` and
     `features.rs`, so a plugin may emit them; step 8.3 first greps the tree's plugins and
     examples for one that does, and records the refusal in the 1.x changelog
     (plugins-first-class §3.14). (b) Rewrite to `legacy` and let the host re-probe and re-root at
     commit: host logic in an upcaster's shadow, for a case with no user.
   `client_tx_upgrades(8)` is false, so `fin` and the WASM client at 8 get `SCHEMA_VERSION`
   naming both, as for any non-identity step until they adopt `upcast_client_tx`
   (sub-project 9).
7. **Database.** `m0012_schema9` (frozen, version only, `Breaking`): `user_version` 12,
   `formatVersion` / `minReaderVersion` `"12"`. The roots live in `control.db` (Task 7), so the
   project database gains no table.
8. **Folders made between U2 stage 1 and this step** (project file 2, schema 8) are not
   `OLD_LAYOUT`: they open writable with `legacy` assets, which keep resolving as before.
   No project-file bump (3 is stage 2's). Task 15 converts them.
9. **Riders (owner, 2026-11-23, D1 Q1).** `Tx.seenRev` (D41 #303, `2026-11-23-arch-seen-rev.md`
   Task 1), `Tx.stack` and a reserved `Tx.subject` (D44 #309, `2026-11-23-arch-subject.md`
   Task 6) are optional record members new in 9: omitted when absent, no value at 8 holds them,
   the step tables unchanged. A history planner's record (undo, redo, merge, pick, revert)
   carries none. The reader contract of 9 includes per-person undo stacks (`stack_key`): an
   existing record's stack is its person's, so the step is breaking for history derivation too.
   A record labelled 8 whose intent holds one of the three is `INVALID_FORMAT` (`record_v8`).
   Compatibility cases: `crates/fin-core/tests/upgrade_v9_riders.rs` (lane C). The generator
   item member and the open transition kind and params (D47 #314, `2026-11-23-arch-vocabularies.md`
   Tasks 3 and 5) join the same step: point 10.
   Generator and pack-effect params and pack transitions follow the scope rule in sub-project 4's
   Task 3 note (client policy, structural bounds in replay/internal, `notYet` → `NEWER_FORMAT`
   for newer copies).
   Undo stacks per person (D44 #309, `2026-11-23-arch-subject.md` Task 6): 9's reader derives an
   undo or redo record's stack as `stack_key(author)` (agent, mcp, plugin, policy and system
   authors keep their own stack; every other author is the owner's), or from `Tx.stack` on an
   undo/redo a rollback wrote. This changes what existing records mean to a reader (a device's
   edit now clears the redo `fin` filled), so it is part of the breaking step. Compatibility
   fixture: `crates/fin-core/tests/upgrade_v9_riders.rs` (a schema-8 log with `fin` and
   `device:d1` edits derives one owner stack).
10. **D47's members new in 9** (#314, vocabularies plan Tasks 3 and 5). Neither has a step of
   its own: no value at 8 holds them, so the step tables, `client_ops_v8.rs` and
   `m0012_schema9` are unchanged, and both steps stay `Breaking`.
   - `ItemBody::Generator {generator, params?, sourceIn?, seed?}`, id prefix `gen`: structurally
     valid everywhere; video tracks only (`TRACK_KIND_MISMATCH`, client policy); a client
     `item.insert` of one is `INVALID_OP {reason: "notYet"}` until 8H's pins. Eval gives it a
     layer with no source (`LAYER_UNAVAILABLE {reason: notYet}`); export preflight refuses it.
   - `Transition.kind` is an open kind name (`crossfade`, `dissolve`, or a qualified
     `@publisher/name:kind`; readers decode the wide grammar) and `params` is optional, omitted
     when empty: every existing transition keeps its bytes. A client `transition.set` of a pack
     kind is `notYet`; a pack transition closes as a cut at the window's midpoint with
     `LAYER_UNAVAILABLE {reason: notYet, transition}` on both sides (`RangeRefs.transitions`),
     and export preflight refuses it. `asset.remove` counts a transition whose params name the
     asset as a user (`ASSET_IN_USE`).
   - A record or snapshot labelled 8 that holds either (a generator item; a transition with
     `params` or a kind other than `crossfade` and `dissolve`) is `INVALID_FORMAT`
     (`record_v8`, `snapshot_v8`).

**Files.** `crates/fin-core/src/model/{mod,asset}.rs`, `ops/{asset_add,asset_update,
asset_hash,defs,dispatch,mod}.rs`, `ops/util/asset_file.rs`, `upgrade/{steps,record_v8,
snapshot_v8,client_ops,client_ops_v8}.rs`, `events/intent.rs` (the path token scrubs
`location.path`; a `legacy` path as today); `crates/fin-store/src/migrations/{mod,
m0012_schema9}.rs`. Point 10 (the vocabularies plan's Tasks 3 and 5 lists, as built):
`crates/fin-core/src/model/{item,common_parts,kind_name,transition_kind,timeline}.rs`, `ids.rs`,
`ops/{item_insert,item_restore,item_split,item_slip,keyframe_set,keyframe_remove,param_set,
effect_add,effect_restore,transition_set,asset_remove,defs_items}.rs`,
`ops/util/{kind_params,lookup,content,contents,prune,values}.rs`, `params/`, `eval/`,
`compose/transition.rs`, `view/lines.rs`, `history/{merge,pick}.rs`; `crates/fin-store/src/
counters.rs`; `crates/fin-compositor/src/{source,transition,placement}.rs`;
`crates/fin-media/src/export/preflight/items.rs`; `crates/fin-workers/src/media/pictures.rs`;
`crates/fin-eval/src/{checks,checks_diff}.rs`; `crates/fin/src/commands/{item,transition,echo,
schema}.rs`; `crates/fin-plugin-api/src/features.rs`, `crates/fin-plugin-sdk/{src/model.rs,
public-api.json}`; `apps/finisherd/src/media/preflight.ts`.

**Test-first steps.**
- [ ] 8.1 Goldens, frozen in and out: a schema-8 snapshot with an absolute-path asset, a
  relative-path asset and a font; a schema-8 record with `asset.add`, one with `asset.update`
  and its inverse, one with neither (byte-identical ops out).
- [ ] 8.2 Client-op goldens in `upgrade/client_ops.rs`: schema-8 ops without asset ops come out
  unchanged and stamped 9; ops stamped 2 reach 9 through the identities and this step; a
  schema-8 `asset.add` and an `asset.update` are refused with the details above;
  `the_table_and_the_identities_are_disjoint` still passes.
- [ ] 8.3 `fin-node` `plugin_calls`: a plugin tx stamped 8 (`marker.add`) applies at 9; one
  with `asset.add` is `PLUGIN_TX_INVALID` carrying the step's error.
- [ ] 8.4 Ops: `asset.add` with each root; `legacy` refused from a client and accepted in
  replay; `fp1:` likewise; `asset.update` to a new location and its undo; `asset.hash` set,
  guard, unchanged, undo; a stored schema-8 `asset.update` diff reads.
- [ ] 8.5 Store: a schema-8 database migrates to 12 and replays its schema-8 records to the
  golden state; a binary pinned at DB 11 semantics (`check` with the old constants) answers
  `DB_TOO_NEW`; a schema-8 reader's `upcast` of a schema-9 record is `NEWER_FORMAT
  {class: "breaking"}` (pinned by a test that runs `upcast` with target 8).
- [ ] 8.6 Each old folder fixture still opens `OLD_LAYOUT` with its golden state (now with
  `legacy` locations in `expected_v9.json` beside the older expectations).
- [ ] 8.7 Generator (`crates/fin-core/tests/generator_skew.rs`): a schema-8 record (embedded in
  `item.restore`, flattened in `item.insert`) or snapshot holding a generator item is
  `INVALID_FORMAT`; a schema-9 generator `item.insert` in ripple mode before two clips, its
  ripple remove, a ripple trim and a move are each `NEWER_FORMAT {class: "breaking"}` for a
  schema-8 reader, never a partial state; the pinned runner (`upcast` with target 8) beside
  test 8.5 in `upgrade/mod.rs`.
- [ ] 8.8 Transitions (`crates/fin-core/tests/transition_skew.rs`, `ops_transitions.rs`): a
  schema-8 snapshot or record (`transition.set`, `track.restore`) holding a pack kind or params
  is `INVALID_FORMAT`, and one with a built-in kind and no params upcasts; a reader at 9 keeps a
  later `track.restore` or `timeline.restore` holding an unknown pack kind (no op skipped); the
  pinned runner refuses a pack `transition.set` record as breaking (beside 8.5);
  `asset.remove` of an asset a transition param names is `ASSET_IN_USE`.
- **Acceptance.** `cargo test -p fin-core -p fin-store`; then Task 9 makes the workspace build.

## Task 9 (#301): consumers of the path

**Problem.** These read `Asset.path` or build `asset.add` from an absolute path:
`crates/fin-node/src/media/{inputs,locate,asset_job,matte_job,listen,facts,render_inputs}.rs`,
`crates/fin-workers/src/media/*` (through manifests, absolute by design: server-local),
`crates/fin/src/{commands/asset.rs,probed.rs}`, `apps/finisherd/src/{open-project.ts,probe.ts,
handlers-asset.ts,media/vetted.ts,media/pcm.ts,media/template-check.ts,media/reprobe.ts,
library/layer.ts}`, `packages/eval`, `crates/fin-eval`.

**Design points.**

1. **Resolution in `fin-node`.** `inputs::manifest_original(project_dir, stored, fingerprint)`
   becomes `manifest_original(&Roots, &AssetLocation, fingerprint)`. `locate` keeps its walk
   and its refusals with the root directory as a parameter: a `project` location is walked
   with no link followed (verified by content when the walk meets a link, as today); `folder`
   and `library` roots are walked from their directory and always verified by content;
   `legacy` takes the schema-8 path of the function unchanged. An unmapped root is a new
   refusal reason `unmapped`.
2. **`asset.probe`'s answer** (server) gains `location` and, for a file at most 256 MiB,
   `contentHash` (hashed from the probe's own handle; larger files are Task 11's). It keeps
   echoing the canonical absolute `path` on the wire for display: an RPC answer is not a
   record.
3. **`fin asset add`** builds `asset.add` from the probe's `location`, `fingerprint`,
   `contentHash`; its echo stays `{path, kind, duration?}` plus `location`. Offline
   (`--dry-run` without a server) it can root only a file inside the project folder; any other
   file is `UNAVAILABLE` with the fix "start finisherd".
   *Dropped (owner, 2026-11-26, #641):* `fin` has no offline mode apart from `fin project
   rebuild`, so `fin asset add` without a server is `SERVER_UNAVAILABLE` for every file
   (arch §8.5).
4. **Vetted originals** match a commit by `(location, fingerprint)` against the ledger; the row
   keeps the canonical absolute path (server-local).
5. **`holdLibraries`** reads the library ids from the locations and no longer matches paths
   against roots.

**Files.** As listed; new `crates/fin-node/src/media/roots.rs` is Task 7's.

**Test-first steps.**
- [ ] 9.1 `fin-node` `inputs`: an original under each root kind; `escapes`, `link`, `changed`,
  `cloudOnly` as today; `unmapped`; a `legacy` asset resolves exactly as its schema-8 fixture
  did.
- [ ] 9.2 `fin` contract fixtures for `asset add`, `asset ls`, `batch` with an add;
  the offline case.
- [ ] 9.3 finisherd: probe answers per root; a commit vets its row; `holdLibraries` holds the
  named library.
- **Acceptance.** `cargo test --workspace`, `pnpm test` build and pass except the fixtures
  Task 10 re-blesses.

## Task 10 (#301): generated types, fixtures, guides

- [ ] 10.1 Regenerate `packages/core-types` (`pnpm --filter @finisher/core-types generate`):
  `schema/fin-core.schema.json` and `src/generated/` gain `AssetLocation`, `AssetRoot`,
  `contentHash`, `asset.hash`, `SCHEMA_VERSION` 9 and `MIN_READER_SCHEMA`, and, once for all
  riders, `Tx.seenRev`, `Tx.stack`, `Tx.subject`, `ReviewEntry.stack`, the generator item and
  `KindName`, `TransitionKindName` with `params`, and `RangeRefs.transitions`. No hand-written
  model type: fix TS call sites that read `asset.path` (Task 9's list) against the generated
  types.
- [ ] 10.2 Re-bless, each commit naming its reason: the `fin` and RPC contract fixtures
  (`crates/fin/tests/fixtures/`), the eval corpus labels (relabel to 9, plan hashes
  unchanged where no asset is added), `fin-plugin-sdk` `public-api.json` (a new entry for the
  new names at the next host-API version, by `arch-plugins` Task 3's gate), the guide topics
  and op registry texts in `crates/fin/src` that describe `asset.add`.
- [ ] 10.3 `rg 'fp1:'` over `crates apps packages`: every remaining hit is a legacy-path test,
  a golden of an old shape or `fin-probe`'s `fp1` vectors.
- **Acceptance.** `pnpm gates`, `cargo test --workspace`, `pnpm test`, `pnpm e2e`.

## Task 11 (#301, #97): filling the hash, and the gate before an asset leaves

**Design points.**

1. **When.** *Recommended:* at probe for files at most 256 MiB (Task 9); for larger ones a
   background job per project asset, lowest priority of the media pool, throttled like
   `fin_library::hash` (`Throttle`), started when the asset is committed and at project open
   for assets still without one. On success the server commits `asset.hash` as the system
   author; on a fingerprint mismatch it does nothing (6E's refresh owns changed files).
2. **A changed stat with an equal `fp2`.** The server-local vetted row keeps the file's
   identity; when size or mtime moved and `fp2` did not, the job hashes again: equal to the
   record's `contentHash` means untouched; different means the file changed where the samples
   do not look (Task 13 point 2). Without a previous hash the file is taken as unchanged and
   the hash is filled (residual, recorded in the spec).
3. **The gate.** `fin_core::assets_without_hash(&Project, ids)` and the code
   `ASSET_HASH_MISSING {assets}` (exit 3, fix "wait for hashing or run
   `fin asset hash <id>`"). Bundle export and cloud upload are not built; their plans call the
   gate. `fin asset hash <id> [--wait]` asks the server to hash now.

**Files.** `apps/finisherd/src/media/hash-fill.ts` (new), `jobs/kinds/` (reuse `library.hash`'s
kind when the file is catalogued, else a `media.hash` kind over the same Rust function),
`crates/fin-core/src/model/asset.rs` (the helper), `crates/fin/src/commands/asset.rs`
(`Hash`), `output_codes.rs`.

**Test-first steps.**
- [ ] 11.1 A small file has its hash in the `asset.add`; a large one (threshold lowered by a
  test hook) gets one `asset.hash` commit; a file changed meanwhile gets none.
- [ ] 11.2 The gate lists exactly the assets without a hash.
- **Acceptance.** vitest `media/hash-fill`, `cargo test -p fin-core -p fin`.

## Task 12 (#301): the library catalog and lookup at `fp2`

**Design points.**

1. **Catalog rows.** *Recommended:* a `library` chain migration clears `fp` and marks every
   row for the probe stage; the pump refills with `fp2` at its normal pace. `mtimeNs` stays a
   change hint. (b) A second column and both kept: nothing reads `fp1` rows once projects are
   at 9, and old folders are read-only.
2. **`library.lookup`** accepts `fp2:` and `blake3:`; an `fp1:` argument answers no match (a
   `legacy` asset is relinked by Task 15 or by full hash).
3. **`fin-library`'s probe** reports `fp2` (it calls `fin-probe`).

**Files.** `apps/finisherd/src/library/{lookup,probed,locate}.ts`,
`library/catalog/core/probe-codec.ts`, the `library` chain's next migration;
`crates/fin-library/src/probe.rs`.

**Test-first steps.**
- [ ] 12.1 After the migration every row is re-probed once and carries `fp2`; a touched file
  (mtime only) keeps its `fp2`; lookup by `fp2` finds a copy in another library.
- **Acceptance.** vitest `library/`, `cargo test -p fin-library`.

---

## Task 13 (#302, arch D40): cache keys and artifact ids from content identity

**Problem.** `KeyInput.fingerprint` (`crates/fin-media/src/cache.rs`) and
`Recipe.input.fingerprint` (`crates/fin-core/src/analysis/recipe.rs`) are fed the model's
`fp1`, so `touch` moves every proxy, PCM, waveform, thumbnail and frame-feed key and every
`ar:<kind>:<hex16>` artifact id, and a copy fetched from object storage never matches.

**Design points.**

1. **Which identity a key names.** (a) *Recommended:* the asset record's `fingerprint` string,
   always. It exists from the add, never changes while the content stays, and is the same on
   every machine. Artifact ids are named by ops in committed records, so the identity must not
   switch when the hash is filled later. (b) The full hash once filled: every key and artifact
   id of an asset would move at fill time, stranding records that name the old ids. (c) The
   hash always: no key until a 100 GB file is read end to end.
2. **Content that changes where `fp2` does not look.** (a) *Recommended:* when Task 11 point 2
   finds it, the refresh commits `asset.update` whose `fingerprint` **is the full hash**
   (`blake3:…`, also its `contentHash`). The fingerprint is thus always the asset's cache
   identity: the sampled value normally, the full hash after a detected sampled collision.
   `sameContent` then compares correctly and every key moves, as it must.
   `fingerprint_matches` checks such a value by hashing the file (Task 5 point 3).
   (b) Accept stale caches for that case.
3. **No key mentions mtime, a path or a root.** A gate test builds each key and each recipe
   for two assets that differ only in location and in the file's mtime and requires equal
   keys and artifact ids.
4. **Server-local change detection** keeps using size, mtime and file id (`Expect`, the
   manifest's `OriginalFile`, the vetted row): that is how a changed file is noticed, not what
   it is called.

**Files.** `crates/fin-media/src/cache.rs` (docs; the input field keeps its wire name),
`crates/fin-media/src/jobs/{proxy,pcm,wave,thumbs,frames,preview_frames}.rs`,
`crates/fin-core/src/analysis/recipe.rs`, `crates/fin-workers/src/media/{proxy,proxy_source,
pcm,wave,thumbs,frames,probe_deep,open_cache}.rs` (compare through `fingerprint_matches`),
`crates/fin-node/src/media/{cache,analysis}/`.

**Test-first steps.**
- [ ] 13.1 The gate of point 3, over every key function and `Recipe::artifact_ref`.
- [ ] 13.2 A worker opens an original whose mtime changed and bytes did not: accepted, same
  key, cache hit; bytes changed in a sample: refused `changed`.
- [ ] 13.3 The sampled-collision case end to end with a generated file: detected, updated to a
  `blake3:` fingerprint, new keys.
- **Acceptance.** `cargo test -p fin-media -p fin-workers -p fin-node -p fin-core`.

## Task 14 (#302): what happens to entries keyed by `fp1`

**Design points.**

1. (a) *Recommended:* nothing is migrated. An `fp1` entry stays valid for the `legacy` asset
   that names it; once no asset does, it is unreferenced and the cache's own eviction
   (`cache/evict.rs`, the analysis store's) removes it under the existing caps. `RENDER_VERSION`
   and recipe versions are not bumped: the identity string differs, so no `fp2` asset can hit
   an `fp1` entry. (b) Re-key entries by reading each source again: work for folders that are
   read-only or about to be converted.
2. **Analysis artifacts named by records** of a converted asset (Task 15) are regenerated on
   demand under the new id; the old ids stay readable while their entries live.

**Files.** `crates/fin-node/src/media/cache/evict.rs` and `analysis/index.rs` only if a test
shows an unreferenced `fp1` entry is not evictable.

**Test-first steps.**
- [ ] 14.1 An index holding `fp1` and `fp2` entries: both read; with no asset naming the `fp1`
  one it is evicted first under pressure.
- **Acceptance.** `cargo test -p fin-node cache analysis`.

## Task 15 (#301): converting `legacy` assets in writable projects

**Problem.** A layout-2 project made before this step opens writable with `legacy` locations
and `fp1` fingerprints (Task 8 point 8).

**Design.** *Recommended:* at open of a writable branch, and from `fin asset relink <id>`, the
server probes each `legacy` asset whose file `locate` finds, roots it by Task 7's rule and
commits one `asset.update` (system author) with the new `location`, `fp2` and, when cheap,
`contentHash`. `sameContent` does not fire (the fingerprints differ); the stream and length
policies pass because the file is the same. A file that is not found stays `legacy` and
offline. Read-only (`OLD_LAYOUT`) folders are never converted.

**Files.** `apps/finisherd/src/media/legacy-relink.ts` (new), `crates/fin/src/commands/asset.rs`.

**Test-first steps.**
- [ ] 15.1 A schema-8 layout-2 fixture project opens, converts its found assets in one tx per
  asset, leaves a missing one `legacy`; undo restores the `legacy` location (internal apply).
- **Acceptance.** vitest and the `fin` contract fixture for `asset relink`.

## Task 16: specs

- [x] 16.1 Mark built, with this plan's designs, in: arch spec D39 and D40 rows, §4 rule 5,
  §6.2, §6.6, §6.7; sub-project 4 §2 principle 6, §3.1 (`m0012`, the class rule), §3.2 (step
  classes, the floor fields, the tolerant read, 8 → 9), §3.11, §4.9.5 (correct the stage-1
  table row, see "Spec contradictions"), §4.9.6, §5.7; media spec §3.1, §7.2, §9.1;
  control-plane spec §7.1, §7.3; mobile decisions §2; plugins-first-class §3.14 (the
  client-op step from 8). For point 10 (vocabularies plan Tasks 3.5 and 5.4, written by those
  branches): sub-project 4 §3.2, §4.9.6, §5.1 and the Task 3 scope rule; media §4.4, §5.1;
  plugins §10.4; plugins-first-class §3.3, §10. Record both owner decisions of 2026-11-23 (the `folder` root kind in
  arch D40 and sub-project 4 §5.7; older code writing until it meets an unknown member in
  sub-project 4 §2 principle 6 and §3.2).
- [ ] 16.2 Close #298, #301, #302 after the merge, citing the merge commit; note on #97 that
  the hash stage is Task 11 and on #114 that the linked folder is the vetted folder's root.

---

## Owner decisions (2026-11-23)

Both questions were answered by the owner on 2026-11-23 and recorded on #301 and #298.

1. **A third root kind, `folder`, for media outside the project and the libraries** (Task 6,
   Task 7): decided (a). A linked folder is registered server-locally when a file is linked
   (its id in the record, its directory in `control.db`), is not indexed, and is relinked as a
   unit. Not chosen: auto-registering a library per folder, or refusing such files.
2. **Older code may write after an additive step while it has understood everything**
   (Task 3 point 4): decided (a). It keeps writing at its own version until it meets a member
   it does not know on that branch; from then the branch is read-only "update needed". Not
   chosen: read-only from the first newer record.

Task 16 records both in the specs. Everything else above is decided by its recommendation
unless the design review changes it.

## Spec contradictions found

- **Sub-project 4 §4.9.5, stage table row 1** still says the 8 → 9 step "is an identity on
  shapes and a client-tx identity (`CLIENT_TX_IDENTITY_FROM`)"; the amendment under the table
  and D40 make it neither. Task 8 builds a `ClientOpStep` from 8; Task 16 corrects the row.
- **D40's two roots against #114's "link from anywhere"** and the registry's `LIBRARY_OVERLAP`
  rule: owner decision 1, 2026-11-23.
- **Library ids are per-server** (control-plane §7.1: a root belongs to one server) while D40
  puts a library id into records that travel: Task 7 point 3 lets a second server register
  the same id.
- **D39's "unknown ops are tolerated" against exact replay (D5):** a reader cannot skip an op
  that changes state it knows. Resolved by the classification rule (Task 1 point 2): a step
  with such an op is breaking.
- **Arch §6.2 and §976 say D47's parts ride this bump "where they can":** the generator item
  and the open transition kind and params ride it (Task 8 point 10, owner 2026-11-23); mask
  lists do not (scope), and replacing `mask` by a list would be breaking under Task 1's rule.
- **Media §7.2 leaves open whether a key names the full hash once filled:** artifact ids are
  named by committed ops, so the identity cannot switch at fill time (Task 13 point 1).
- **§4.9.5 "no upcaster, old folders are `OLD_LAYOUT`"** does not cover layout-2 folders made
  at schema 8 after U2 stage 1: they open writable (Task 8 point 8, Task 15).
- **Dropping mtime loses detection of an in-place edit outside the samples** that `fp1` gave by
  accident; D40 does not say so. Task 11 point 2 and Task 13 point 2 restore it through the
  full hash, with one stated residual.

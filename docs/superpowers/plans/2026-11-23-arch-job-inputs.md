# Architecture decisions: the job-input materialiser seam (arch D38) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.**

*Written 2026-11-23 (CET) for the owner's architecture decision of 2026-11-19 (arch D38, "cells": the job-input materialiser is one of the seams a cloud cell binds). Issue: Gitea #327. Read for it: arch spec `docs/specs/2026-11-01-finisher-architecture-design.md` rows D38, D40, D46 and §5 (seam table); control-plane spec §6.4 (the D38 note); media spec §3.1, §3.2, §3.3, §4.2; the schema-9 plan (`2026-11-19-arch-schema9.md` on branch `arch-d40-schema9`: Tasks 5–9, 11, 13); `2026-11-19-arch-plugins.md` Tasks 4, 7 and 11 (named handles). The sibling seam plan is `2026-11-23-arch-store-seam.md` (arch D55).*

**Scope.** One issue, seven tasks in three review batches:

| Task | Issue | Arch row | Branch | Kind |
|---|---|---|---|---|
| 1 | #327 | D38 | `arch-327-input-gate` | design record + a ratchet test |
| 2 | #327 | D38, D40 | `arch-327-input-types` | code (`fin-media` types) |
| 3 | #327 | D38 | `arch-327-worker-inputs` | code (`fin-workers`) |
| 4 | #327 | D38, D40 | `arch-327-materialise` | code (`fin-node`) |
| 5 | #327 | D38 | `arch-327-materialiser-seam` | code (`finisherd`) |
| 6 | #327 | D38 | `arch-327-relocate-gate` | test (the job runs somewhere else) |
| 7 | #327 | D38 | `arch-327-relocate-gate` | specs |

Each branch is cut from the integration branch `sp4c-edit-breadth`; Tasks 2–5 stack in order (2 → 3 → 4 → 5), each landed before the next starts.

**Decided, not reopened here.** Cells (D38). Asset records hold a fingerprint without mtime, an optional full hash and a location `(root, relative path)`; absolute host paths live only in server-local state (D40, built by the schema-9 plan). Files reach a plugin as named handles, never as absolute paths (D46, built in #312).

**Out of scope.** A second (remote) materialiser and remote process placement: the open core ships the interface and the local implementation; the cell binds its own (D21). The media blob store seam (arch §5 row 3). Plugin `in`/`out`, `model:<id>` and `runtime:<name>` roots (#440, 8C). `LookFrame.file` and other *answers* that name a host path (an RPC answer is not a job input; arch D52 note, media spec §3.2).

**Global constraints.** `AGENTS.md` (source files ≤ 600 lines: `crates/fin-workers/src/media/open_cache.rs` is at 588, Task 3 moves code out before adding any; TS model types are generated; no committed media: every test generates its bytes). No new dependency. The media cache keys, `RENDER_VERSION` and every recipe version stay as they are: nothing a key is made of changes.

---

## What reaches a media worker as a host path today

The inventory Task 1 freezes and Tasks 2–5 empty. Every row is a field a worker can read.

| # | Where | What | Read by |
|---|---|---|---|
| 1 | `crates/fin-media/src/jobs/manifest.rs:155` `OriginalFile {path, size, mtimeNs, fileId}` in `ManifestAsset.original` | the original's absolute path and the facts the opener checks | `crates/fin-workers/src/media/open_cache.rs:62` `open_original_in` → `fin_library::open_for_read` (`:93`: size, mtime and file id against the opened handle, `ORIGINALS_MISSING {reason: changed}`); `still_there` (`:181`) |
| 2 | `manifest.rs:126` `ManifestProxy.dir` | a media-cache entry directory | `fin-workers` `media/proxy_source.rs` |
| 3 | `manifest.rs:139` `ManifestPcm.dir` | a `pcm48` cache entry directory | `fin-workers` `media/mix_sources.rs` |
| 4 | `manifest.rs:173` `ManifestFonts.cache` | `<server-data>/fonts` | `fin-workers` `media/fonts.rs` |
| 5 | `manifest.rs:183` `FontFileRef.original` | a project font file, as row 1 | `media/fonts.rs` `from_file` |
| 6 | `crates/fin-media/src/jobs/proxy.rs:148` `ProxyLibraryFile.root` | a library's canonical root (with `rel`, `expect`) | `fin-workers` `media/proxy.rs` |
| 7 | `apps/finisherd/src/jobs/kinds/media.look.ts:277–280` `extra.reads` (and its twins in the other media kinds) | every granted path, sent in `start.job.extra` though only the host uses it (`KindSpec.reads`, `jobs/kinds.ts:101`; `jobs/runner.ts:264`) | nobody in the worker |
| 8 | `crates/fin-media/src/jobs/look.rs:68` `LookParams.out_dir`, `render.rs:146` `RenderParams.out` | the destination `onSucceeded` commits to, copied into `in/params.json` | nobody in the worker |
| 9 | `crates/fin-jobs/src/msg_host.rs:134` `FileGrant.path`, `:165` `Dirs {job, tmp}` | the job directory where the worker runs | every worker |

Who writes rows 1–6: `crates/fin-node/src/media/inputs.rs` (`manifest_original` `:113`, `granted` `:124`, `wire` `:103`, `font_file` `:157`, `manifest_of` `:221`), called from `media/mod.rs:145`, `asset_job.rs:52`, `matte_job.rs:82`, `listen.rs:132`, `render_inputs.rs:288`; proxies and PCM by `media/cache/mod.rs` `attachProxies`/`attachPcm` (`:299`, `:329`).

---

## Design (all tasks)

**Open design points** (recommendation first).

1. **How a job names an input.** (a) *Recommended:* by a **name the host resolves**, the D46 handle concept: `<scheme>:<id>`, with a relative path below it when the input is a directory. Schemes: `asset:<assetId>` (the original, a file), `font:<sha256>` (a project font file), `cache:<key>` (a media-cache entry, a directory), `library:<libraryId>` (a library root, a directory; the file below it stays 5D's `rel`), `fonts` (the server font cache, a directory). The manifest holds names, the content identity and the source; it holds no path, mtime or file id. (b) By content hash only (`blake3:…`): no key exists until a 100 GB file is read end to end (schema-9 plan Task 13 point 1 rejects the same), and a cache entry is not content-addressed by its bytes. (c) By location only (`(root, relative path)`): a location says where the server finds the file, not what a worker opens; the worker would need the roots.
2. **Reuse of the plugin handle type.** (a) *Recommended:* the **concept and the path rules, not the type**. `fin_plugin_api::protocol::handles::Handle` is a closed scheme set whose roots are fixed at spawn through `FIN_PLUGIN_ROOT_<SCHEME>` (`handles.rs:22`); a media input is per job and a warm worker serves many jobs, so a spawn-time environment cannot carry it, and `fin-media` must not depend on `fin-plugin-api`. `InputName` lives in `fin-media`; its relative paths obey the rules `fin-jobs` already states for plugins (`plugin_wire.rs` `PLUGIN_MAX_PATH_BYTES`; `/`-separated, no empty, `.` or `..` segment, no `\`, `:`, NUL or control character). When 8C serves a plugin job's `in` root (#440), the same materialiser fills it. (b) Extend `Handle` with media schemes: couples the internal media manifest to the published plugin protocol version.
3. **Where the host paths go.** (a) *Recommended:* into a **binding**, a second document made where the worker runs: `in/inputs.local.json`, `InputBinding {version, inputs: {<name>: Bound}}`, `Bound = present {path, size, mtimeNs, fileId?}` (a file, today's `OriginalFile` facts unchanged) `| presentDir {dir}` `| absent {reason?}` (today's `original: null` with `refused`). The manifest says what the job is; the binding says where its inputs are here. It is the only file of a job directory that may hold a host path. (b) In `start` (a new field): `--replay` needs it on disk, `prepare` runs once per job directory and `start` is typed in `fin-jobs` for every family. (c) Environment roots as plugins have: point 2.
4. **What "source" and "identity" an input carries**, for a materialiser that must fetch it. *Recommended:* `JobInput {name, kind: file|dir, source, identity?}` with `source` one of `asset {asset, location: AssetLocation}` (D40), `font {asset, location, sha256}`, `cache {key, entry: proxy|pcm48}`, `library {library, rel}`, `fonts {}`; `identity {fingerprint, contentHash?, size?}` for the two file sources. The list is `RenderManifest.inputs`. A materialiser that moves an input off the machine must require `contentHash` (D40: "required before an asset leaves the machine"; the schema-9 plan's `ASSET_HASH_MISSING`); the local one never asks for it.
5. **Who checks what.** *Recommended:* unchanged checks, moved. The materialiser proves identity (local: today's rule in `inputs.rs` `granted`, a file reached through links must carry the model's fingerprint, through `fin_probe::fingerprint_matches` once schema-9 Task 5 lands); the worker's opener keeps checking the binding's size, mtime and file id against the handle it opened (server-local change detection, schema-9 Task 13 point 4). The worker never sees a location.
6. **The materialiser interface** (TypeScript, in `finisherd`, as `ModelGateway` is: `apps/finisherd/src/secrets/gateway.ts:85`). *Recommended:*
   ```ts
   export interface JobInputMaterialiser {
     /** Makes `inputs` present where the job's worker runs and writes the binding there. */
     materialise(job: MaterialiseJob, inputs: ReadonlyArray<JobInput>): Effect.Effect<Materialised, FinError>;
     /** Brings `out/` back to the host before `onSucceeded` (local: nothing to do). */
     collect(job: MaterialiseJob): Effect.Effect<void, FinError>;
     /** Drops what `materialise` made for the job (local: nothing beyond the job directory). */
     release(jobId: string): Effect.Effect<void, FinError>;
   }
   export interface Materialised { readonly reads: ReadonlyArray<string> }  // sandbox read grants, canonical, host-only
   ```
   `LocalJobInputMaterialiser` resolves through `Engine.materialiseMediaInputs` (Task 4). The grants leave `extra` (row 7): the engine keeps `Materialised.reads` in its own job state.
7. **Outputs.** *Recommended:* unchanged: a worker names outputs relative to `out/` and `onSucceeded` commits them; `collect` is the only new step. Destinations (row 8) are the host's: they stay in the submitted params and are left out of `in/params.json`.
8. **The job directory itself** (row 9). *Recommended:* unchanged. `start.files[].path` and `start.dirs` are placement facts, filled where the worker runs by whoever places it; they are not job content and are never persisted in the job directory. Plugins already get the projected form (`fin_jobs::plugin_wire::PluginStart`).
9. **Replay.** *Recommended:* `fin-workers media --replay <jobdir>` (`crates/fin-workers/src/media/replay.rs`) binds each `asset:`/`font:` input to `<jobdir>/inputs/<scheme>/<id>` and each directory input to the directory of that name, when present; it reads `in/inputs.local.json` only with `--originals-anywhere` (today's meaning: trust the directory's own paths). A bug report's job directory then names no path of the reporter's machine.
10. **Manifest version.** *Recommended:* `MANIFEST_VERSION` 1 → 2, breaking, no reader for 1: a manifest lives for one job, and jobs found at a restart re-run `prepare` only when their directory has no `.prepared~` marker, so Task 4 also removes a version-1 job directory at the next start (the restart path already deletes directories it does not recognise; check in `apps/finisherd/src/jobs/restart.ts`).

**Decided (design review, 2026-11-23):** 1 (a), 2 (a), 3 (a), 4, 5, 6, 7, 8, 9 and 10 as recommended. No owner escalation is needed to build Tasks 1–7; the two questions at the end are about what follows.

---

## Review batch A (can start now)

### Task 1: record the design; a ratchet on host paths in media job types (#327)

**Branch.** `arch-327-input-gate`, from the integration branch.

**Problem.** Nothing stops a new media job type from adding a tenth path field while the seam waits for schema 9. The fields above are found by reading; no test knows them.

**Files.** New `crates/fin-media/tests/no_host_paths.rs`; specs (Step 1.3). No product code.

**Steps.**
- [ ] **1.1 Failing test.** `no_host_paths.rs` case `media_job_types_name_no_new_host_path`: walks the JSON Schema (`schemars::schema_for!`) of `RenderManifest`, `JobSnapshot` excluded, and of every media kind's params and result type exported from `fin_media::jobs`; collects each string property named `path`, `dir`, `root`, `cache`, `file`, `out`, `outDir`, or whose description contains "absolute"; compares the set of `Type.field` names with a literal `KNOWN` list. Write it first with `KNOWN` empty: it fails listing rows 1–6 and 8 of the inventory (and any result field such as `LookFrame.file`). Run: `cargo test -p fin-media --test no_host_paths`; expected failure: the listed names.
- [ ] **1.2 Fill `KNOWN`** with exactly what the run listed, each entry with a comment: `#327 input` (rows 1–6), `#327 destination` (row 8), or `answer, not an input` (result fields). The test now passes, and fails when a field is added or when an entry no longer exists (so Tasks 2–5 must delete entries as they go).
- [ ] **1.3 Spec.** Record "Design (2026-11-23, #327): …" with points 1–10 as decided, in: control-plane spec §6.4 (under the D38 note, replacing its "Design: …" sentence), media spec §3.1 and §3.2 (under the two "Superseded" notes) and §4.2 (the manifest), arch spec §5 (the materialiser row's "In code today" cell: "designed, #327").
- [ ] **1.4 Verify.** `cargo test -p fin-media --test no_host_paths`, `cargo clippy -p fin-media --all-targets -- -D warnings`, `pnpm gates`.
- [ ] **1.5 Review (Codex)** of the test and the recorded design; fixes on the branch. Commit subjects: `test(media): ratchet on host paths in media job types (#327)`, `docs(specs): the job-input design (#327, arch D38)`.

---

## Review batch B (waits for schema 9: see Dependencies)

### Task 2: input names, the portable manifest and the binding (#327)

**Branch.** `arch-327-input-types`, from the integration branch after the schema-9 plan's Tasks 8, 9 and 13 have landed.

**Problem.** `RenderManifest` (`manifest.rs:26`) mixes what a job is with where its files are on one machine (inventory rows 1–6).

**Files.** New `crates/fin-media/src/jobs/inputs.rs` (`InputName`, `InputKind`, `JobInput`, `InputSource`, `InputIdentity`, `InputBinding`, `Bound`, `BINDING_VERSION`, `BINDING_FILE = "inputs.local.json"`); `crates/fin-media/src/jobs/manifest.rs` (`MANIFEST_VERSION` 2; `RenderManifest.inputs`; `ManifestAsset.original: Option<OriginalFile>` → `input: InputName` with `refused` removed; `ManifestProxy.dir` and `ManifestPcm.dir` → `input: InputName`; `ManifestFonts.cache: Option<String>` → `cache: Option<InputName>`; `FontFileRef.original` → `input`; `OriginalFile` moves to `inputs.rs` as `Bound::Present`'s fields); `crates/fin-media/src/jobs/proxy.rs` (`ProxyLibraryFile.root` → `input: InputName`; `expect` and `hydrate` move to the binding entry); `crates/fin-media/src/jobs/mod.rs` (exports); `crates/fin-store/examples/export_schema.rs` only if it names a removed type; regenerated `packages/core-types`.

**Steps.**
- [ ] **2.1 Failing tests** in `jobs/inputs.rs`: `input_name_grammar` (each scheme accepted; unknown scheme, empty id, an id with `/`, `\`, NUL or a control character, a name over 256 bytes refused); `binding_round_trips` (each `Bound` variant; `mtimeNs` decimal and `fileId` base64 exactly as `fin_library::Expect` encodes them: a vector made from an `Expect`); `manifest_v2_holds_no_path` (a full manifest serialised to JSON has no key `path`, `dir`, `root`, `mtimeNs` or `fileId`); `every_named_input_is_listed` (`RenderManifest::check` refuses a manifest whose asset, proxy, PCM or font names an input missing from `inputs`). Run `cargo test -p fin-media inputs`: they fail to compile (types absent).
- [ ] **2.2 Implement** the types and `RenderManifest::check`. Delete the rows-1–6 entries from Task 1's `KNOWN`; the ratchet passes.
- [ ] **2.3 Regenerate** `pnpm --filter @finisher/core-types generate`.
- [ ] **2.4 Verify.** `cargo test -p fin-media`; the workspace does not build until Tasks 3 and 4 (the stack lands together: see Review batches).

### Task 3: the worker opens inputs by name (#327)

**Branch.** `arch-327-worker-inputs`, on Task 2.

**Problem.** Every opener takes a manifest path: `open_original_in(o: &OriginalFile, confine)` (`open_cache.rs:62`), `Fonts::from_file` (`fonts.rs:86`), the proxy and PCM sources by `dir`, `media/proxy.rs` by `ProxyLibraryFile.root`.

**Files.** New `crates/fin-workers/src/media/bound.rs` (`Inputs`: loads `in/inputs.local.json` through the checked reads of the existing `media/inputs.rs`, `open(&InputName) -> Result<File, OpenRefusal>` holding `open_original_in`'s body moved out of `open_cache.rs`, `dir(&InputName) -> Result<&Path, OpenRefusal>`, `absent_reason`); `open_cache.rs` (takes `&Inputs`; `still_there` by name); `fonts.rs`, `proxy_source.rs`, `mix_sources.rs`, `proxy.rs`, `images.rs`, `luts.rs`, `mattes.rs`, `mod.rs` (`MediaWorker` holds the job's `Inputs`); `replay.rs` (point 9); tests `crates/fin-workers/tests/media_support/mod.rs`, `render_support/mod.rs` and the `tests/media_*.rs` files that build an `OriginalFile` (the list is `rg -l OriginalFile crates/fin-workers`).

**Steps.**
- [ ] **3.1 Failing tests** in `media/bound.rs`: `opens_a_bound_file_and_checks_its_facts` (a changed size, mtime or file id is `changed`, as `open_cache.rs`'s tests assert today); `an_absent_input_reports_its_reason` (`escapes`, `link`, `cloudOnly`, `changed`, and none → `missing`: the `ORIGINALS_MISSING {reason}` values are unchanged); `a_name_without_a_binding_is_a_host_fault` (`JOB_FAILED {reason: unboundInput, input}`, never a path guess); `a_missing_binding_file_fails_the_job`. In `replay.rs` tests: `replay_binds_inputs_from_the_job_directory`, `replay_ignores_the_local_binding_without_originals_anywhere`. Run `cargo test -p fin-workers bound replay`: compile failure, then red.
- [ ] **3.2 Implement**; move the test helpers that build an `OriginalFile` into one `media_support` function `bind(dir, name, bytes) -> (InputName, Bound)` and switch the integration tests to it.
- [ ] **3.3 Verify.** `cargo test -p fin-workers` (with Task 4 for the workspace).

### Task 4: `fin-node` writes the portable manifest and materialises locally (#327)

**Branch.** `arch-327-materialise`, on Task 3.

**Problem.** `inputs.rs` resolves and verifies files while it builds the manifest (`granted`, `:124`), so the two cannot run in different places; `prepareMediaJob` answers `sources` (`media/mod.rs:83`, `:162`) only so the kind can grant them.

**Files.** `crates/fin-node/src/media/inputs.rs` (411 lines: keeps plan hashes, `referenced_assets`, the manifest builders, now pure over the snapshot: no `locate`, no `File`); new `crates/fin-node/src/media/materialise.rs` (`materialise_local(inputs: &[JobInput], roots: &Roots, cache, font_cache) -> (InputBinding, Vec<String> /*reads*/)`: `granted`, `wire`, `font_file` and `open` move here; the napi method `Engine.materialiseMediaInputs(inputDir, projectId, optionsJson)` on the libuv pool, writing `in/inputs.local.json` through `inputs::write_json`); `media/mod.rs`, `asset_job.rs`, `matte_job.rs`, `listen.rs`, `render_inputs.rs`, `render.rs` (answer `inputs` in place of `sources`; write manifest 2); `media/cache/mod.rs` (`attachProxies`/`attachPcm` add `cache:<key>` inputs and their binding entries); the generated napi typings under `packages/fin-node`; `apps/finisherd/src/jobs/restart.ts` (point 10, if the check shows a version-1 directory would be reused).

**Steps.**
- [ ] **4.1 Failing tests.** `inputs.rs`: `the_manifest_is_the_same_for_two_checkouts` (the same snapshot under two project directories and two mtimes of the same bytes gives byte-identical `manifest.json`; today it differs in `path` and `mtimeNs`). `materialise.rs`: `binds_an_original_under_each_root_kind` (project, library, folder, legacy: schema-9 Task 9's cases through the new entry point); `a_refused_original_is_absent_with_its_reason` (`escapes`, `link`, `changed`, `cloudOnly`, `unmapped`); `a_font_whose_bytes_are_not_its_sha_is_absent`; `reads_are_exactly_the_bound_paths`. Run `cargo test -p fin-node inputs materialise`: red.
- [ ] **4.2 Implement.** No change to what is granted or refused: the existing `inputs.rs` tests move with the functions and pass unchanged in `materialise.rs`.
- [ ] **4.3 Verify.** `cargo test -p fin-media -p fin-workers -p fin-node`, `cargo clippy --workspace --all-targets -- -D warnings`, `pnpm --filter @finisher/fin-node build`.

### Task 5: the `JobInputMaterialiser` seam in `finisherd` (#327)

**Branch.** `arch-327-materialiser-seam`, on Task 4.

**Problem.** Each media kind's `prepare` resolves its own inputs and returns the granted paths in `extra` (`media.look.ts:277–283`; the same in `media.frames.ts`, `media.proxy.ts`, `media.probeDeep.ts`, `media.waveform.ts`, `media.previewFrames.ts`, `media.listen.ts`, `media.pcm.ts`, `media.thumbs.ts`, and `media.render.ts`, `media.matteEncode.ts`, `media.svgCheck.ts`, `media.templateCheck.ts` in their own form), so `start.job.extra` carries host paths to the worker (row 7) and no one object stands between a job and where its inputs come from.

**Files.** New `apps/finisherd/src/jobs/materialiser.ts` (the interface of point 6, `LocalJobInputMaterialiser`, the Effect service tag); `jobs/kinds.ts` (`PrepareCtx.materialise(inputs)`; `KindSpec.reads` removed, `FamilySpec.warmReads` kept); `jobs/runner.ts` (`:264`: grants from the engine's `Materialised.reads`; `collect` before `onSucceeded`; `release` where the job directory is deleted), `jobs/warm-run.ts` (`:94`: the same source for the warm-reach check), `jobs/engine-state.ts` or `jobs/store.ts` (where `reads` is kept per job: a new `jobs.reads` JSON column in `control.db`'s jobs chain, so a restart grants the same; a migration), `jobs/layer.ts` (wires the service; default local); the media kinds listed above and `apps/finisherd/src/media/{look,render,listen,pcm,proxy,thumbs,wave,frames,preview-frames,probe-deep}.ts` where they pass `sources`; `apps/finisherd/src/projects.ts` (`:22–26`: `inputs` in place of `sources`; `materialiseMediaInputs`); `in/params.json` written without `outDir`/`out` (point 7); `in/inputs.local.json` added to each kind's `files` (`mode: "read"`); tests `apps/finisherd/test/jobs-materialiser.test.ts` (new), `media-sandbox.test.ts`, `media-look-kind.test.ts`, `media-render-kind.test.ts`.

**Steps.**
- [ ] **5.1 Failing tests** (`jobs-materialiser.test.ts`): `start carries no host path beyond the job directory` (a real `media.look` with the test worker: the `start` line's `job.params` and `job.extra` hold no string under the project, library or server-data roots; today `extra.reads` does); `grants equal the materialiser's reads` (spawn request grants = job files + `reads`, as `media-sandbox.test.ts` asserts today from `extra`); `a restart grants the same reads` (from `jobs.reads`); `a substituted materialiser is used` (a test implementation that copies every input into a temp root and binds the copies: the look succeeds and the worker opened only the copies); `collect runs before onSucceeded and release after the directory is deleted`; `params.json has no outDir`. Run `npx vitest run apps/finisherd/test/jobs-materialiser.test.ts`: red.
- [ ] **5.2 Implement.** Delete the row-7 and row-8 notes (they were never in `KNOWN`; the `start` test is their ratchet).
- [ ] **5.3 Verify.** `pnpm --filter @finisher/fin-node build`, `npx vitest run apps/finisherd/test/jobs apps/finisherd/test/media-`, `node scripts/check-typecheck.mjs`, `pnpm e2e`.
- [ ] **5.4 Review (Codex)** of Tasks 2–5 as one diff (`git diff sp4c-edit-breadth...arch-327-materialiser-seam`): that no check was weakened in the move (the refusal reasons, the fingerprint rule for linked paths, the font SHA rule), and that no host path remains in a persisted or worker-visible job type. Fixes on the top branch. Then the full set: `cargo test --workspace`, `pnpm test`, `pnpm gates`, `pnpm e2e`.

---

## Review batch C (after batch B)

### Task 6: the gate: a job runs where it was not written (#327)

**Branch.** `arch-327-relocate-gate`, from the integration branch after Task 5.

**Problem.** Media spec §3.1 and §3.2 claim a job is self-contained and that a remote pool "needs nothing but the job directory"; both are marked not yet true. After Task 5 they are true and nothing proves it.

**Files.** New `crates/fin-workers/tests/media_relocate.rs`; `scripts/gates.mjs` only if the test needs a gate entry of its own (it runs in `cargo test --workspace`).

**Steps.**
- [ ] **6.1 Failing test** `a_look_replays_from_a_moved_job_directory`: builds a job directory with `media_support` (generated originals, a font), copies `in/` and the inputs to a second temp root laid out per point 9, deletes the first root, runs `fin-workers media --replay` on the copy and compares the frame's bytes with the first run. Second case `the_moved_directory_names_no_path_of_the_first_root`: no file under the copied `in/` except `inputs.local.json` contains the first root's path, and the test fails if `inputs.local.json` was needed. Written before Task 3's replay change it fails `outsideReplay`/`notFound`; on this branch it must pass at once: if it does not, the defect is in Tasks 3–5 and is fixed there.
- [ ] **6.2 Verify.** `cargo test -p fin-workers --test media_relocate`.

### Task 7: specs (#327)

- [ ] **7.1** Turn Task 1's "Design (2026-11-23, #327)" notes into "As built (#327)", and in media spec §3.1 and §3.2 replace "not yet true" by the statement with its proof (Task 6's test); arch spec §5 materialiser row: "Built (#327): `JobInputMaterialiser` in `finisherd` (`materialise`, `collect`, `release`); `LocalJobInputMaterialiser` binds local files; media manifests name inputs, not paths"; arch §6.7's `WorkerPool` sentence; control-plane spec §6.4 and its §11 row "arch D38 (seams)".
- [ ] **7.2 Verify.** `pnpm gates` (the docs checks).
- [ ] **7.3 Review (Codex)** of Tasks 6–7. Close #327 after the merge, citing the merge commit; note on #440 that the plugin `in`/`out` roots are filled through the same seam.

---

## Review batches

- **A:** Task 1. Lands alone.
- **B:** Tasks 2–5, a stack of four branches reviewed as one diff (Step 5.4) and merged in order in one sitting: the workspace builds only from Task 4 on, so 2 and 3 are never merged alone.
- **C:** Tasks 6–7, one branch.

## File ownership

| Task | Creates | Edits |
|---|---|---|
| 1 | `crates/fin-media/tests/no_host_paths.rs` | control-plane spec §6.4; media spec §3.1, §3.2, §4.2; arch spec §5 |
| 2 | `crates/fin-media/src/jobs/inputs.rs` | `fin-media` `jobs/{manifest,proxy,mod}.rs`; `packages/core-types` (generated) |
| 3 | `crates/fin-workers/src/media/bound.rs` | `fin-workers` `media/{inputs,open_cache,fonts,proxy_source,mix_sources,proxy,images,luts,mattes,mod,replay}.rs`; `tests/media_support/`, `tests/render_support/`, `tests/media_*.rs` |
| 4 | `crates/fin-node/src/media/materialise.rs` | `fin-node` `media/{inputs,mod,asset_job,matte_job,listen,render_inputs,render}.rs`, `media/cache/mod.rs`; `jobs/restart.ts` (conditional) |
| 5 | `apps/finisherd/src/jobs/materialiser.ts`, `apps/finisherd/test/jobs-materialiser.test.ts`, a jobs-chain migration | `jobs/{kinds,runner,warm-run,layer,store}.ts`, `jobs/kinds/media.*.ts`, `media/*.ts` call sites, `projects.ts` |
| 6 | `crates/fin-workers/tests/media_relocate.rs` | — |
| 7 | — | the specs of Task 1 |

No task edits `crates/fin-jobs`, `crates/fin-jobhost`, `crates/fin-sandbox`, `crates/fin-plugin-*` or `crates/fin-store`.

## Dependencies

- **Can start now:** Task 1 (a new test file and spec notes).
- **Must wait for schema 9** (`arch-d40-schema9`, plan Tasks 5–9 and 13): Tasks 2–7. The source of an asset input is an `AssetLocation` (schema-9 Task 6), resolution takes `Roots` (Task 7), `manifest_original` is re-signed there (Task 9 point 1), and Task 13 rewrites the worker's fingerprint comparisons in the files Task 3 edits. Building the seam on schema 8 would write the resolver twice.
- **Does not wait for:** the plugin handle work (#312 landed; #447 and #440 are independent), 7G, 6F.
- **Unblocks:** #440 (the producer of plugin `in`/`out` roots), the cell's remote materialiser (private).

## Collisions

| With | Files | Sequence |
|---|---|---|
| A1 schema 9 (`arch-d40-schema9`) | `fin-node` `media/{inputs,locate,asset_job,matte_job,listen,render_inputs}.rs`; `fin-workers` `media/{proxy,proxy_source,pcm,wave,thumbs,frames,probe_deep,open_cache}.rs`; `fin-media` `jobs/*.rs` docs | schema 9 first; batch B is cut after its batches 3 and 4 merge |
| L3 SVG fonts (`svg-fonts`) | `apps/finisherd/src/jobs/kinds/{media.look,media.previewFrames,media.svgCheck}.ts`, `fin-workers` `media/{pictures,svgs,svg_check}.rs`, `tests/media_svgs.rs` | `svg-fonts` first; Task 5 rebases its three kind files |
| L3 6B-2 (`sp6b2-c-fix`, `sp6b2-w`) | `fin-workers` `tests/{media_probe_deep,media_proxy}.rs`, `media/caps.rs` | either order; Task 3 touches only the `OriginalFile` helper lines of those tests |
| P3b (`p3-448-pcm-import`) | `fin-workers` `tests/media_pcm.rs` | either order, same lines as above |
| MD1 media residuals (branch not visible) | likely `fin-workers` `media/*` and `apps/finisherd/src/media/*` | MD1 lands or pauses before batch B's stack is cut; batch B is merged in one sitting to keep the window short |
| `2026-11-23-arch-registries.md` (XCUT-8: job kinds registered per feature) | `apps/finisherd/src/jobs/kinds.ts`, `jobs/kinds/media.*.ts` registration lines | registries first if it is ready, else Task 5 first and registries rebases; they touch different lines of each kind file (registration against `prepare`) |
| `2026-11-23-arch-errors.md` and `2026-11-23-arch-fin-commands.md` (D51 catalogue) | the new `JOB_FAILED {reason: unboundInput}` detail | add the reason to the catalogue in whichever lands second |
| `2026-11-23-arch-store-seam.md` (D55) | none | independent |
| 6F preview (#148) | `media.previewFrames.ts`, `media/preview-frames.ts` | 6F first if it is in flight when batch B is cut |

## Spec corrections

- **Control-plane spec §6.4, D38 note:** "`start` hands the worker absolute paths (`files`, `dirs`, the granted media paths)" lists three different things as one. Proposed wording: "`start.files` and `start.dirs` name the job directory where the worker runs (placement, not job content); the media manifest names originals, cache entries and the font cache by absolute path, and `start.job.extra.reads` repeats them".
- **Media spec §3.1 "Superseded" note:** it names originals, proxy and PCM entries and the font cache; it omits `ProxyLibraryFile.root` (`fin-media` `jobs/proxy.rs:148`) and the project font files (`FontFileRef.original`). Add both.
- **Arch spec §5, materialiser row, "In code today":** "`fin-jobhost`'s `Spawner` hook places processes under the sandbox on the local host only" describes placement, not inputs. Add: "media manifests carry absolute paths (`fin_media::jobs::OriginalFile`)", which is the part #327 changes; the `Spawner` stays local-only.
- **Media spec §3.2:** "`--replay <jobdir>` reproduces a bug report" holds only on the reporter's machine today (`replay.rs` confines originals to the directory, and the manifest's paths are the reporter's). After Task 3 it holds anywhere; reword with Task 7.

## Owner questions

1. **Does the open core ever ship a second materialiser** (arch §6.7: "jobs can be routed to a paired workstation's worker pool (later)")? Options: (1) no: the open core ships the interface and the local implementation, a remote one exists only in a cell; (2) yes, later: a paired-workstation pool in the open core, its own sub-project; (3) decide when sub-project 9 is planned. **Recommendation: (3)**; nothing in Tasks 1–7 depends on it, and the seam is the same either way.
2. **Should a job directory be attachable to a diagnostics report with its inputs** (a one-command `fin job bundle <id>` that copies `in/` and the inputs laid out for `--replay`)? Options: (1) yes, as a follow-up issue under D34's consent rules (inputs are user content: training-class consent, never diagnostics-class); (2) no: `--replay` stays a developer tool on directories people assemble by hand. **Recommendation: (1)**, filed and not built here: Task 3 makes it a file copy, and the consent class is the owner's to set.

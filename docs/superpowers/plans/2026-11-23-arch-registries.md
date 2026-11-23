# Central registries: per-feature modules and generated indexes (XCUT-8) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.** Every task is a behaviour-preserving refactor: its first commit pins today's assembled list, its last commit leaves that pin green.

**Scope.** Readiness-audit row XCUT-8 (Gitea #230; not an arch D-row): every new RPC, job kind, error code or command edits the same central files, so parallel streams conflict with no name clash. This plan replaces those lists with per-feature registration modules and generated indexes, one registry per task, each a small mechanical PR on its own branch from the integration branch `sp4c-edit-breadth`.

| Task | Issue | Arch row | Branch | Kind |
|---|---|---|---|---|
| 1 | #230 | (XCUT-8) | `xcut-230-regen` | tooling: one command regenerates every generated file, also inside a conflicted merge |
| 2 | #230 | (XCUT-8) | `xcut-230-generator` | tooling + code: registry generator, drift gate, `.gitattributes`; first registry: `RPC_METHODS` mirror |
| 3 | #230 | (XCUT-8) | `xcut-230-contract-rpcs` | code: contract feature modules (RPCs, rules, streams), generated index |
| 4 | #230 | (XCUT-8) | `xcut-230-contract-drain-<feature>` | code: drain the inline RPCs and rules of `rpc.ts`/`scopes.ts`, one feature per PR |
| 5 | #230 | (XCUT-8) | `xcut-230-payloads` | tests: per-feature sample payloads |
| 6 | #230 | (XCUT-8) | `xcut-230-handlers` | code: handler feature modules over one `HandlerCtx`, generated index |
| 7 | #230 | (XCUT-8) | `xcut-230-job-kinds` | code: one descriptor per media job kind (Rust), generated kind tables |
| 8 | #230 | (XCUT-8) | `xcut-230-kind-wiring` | code: per-kind registration in finisherd |
| 9 | #230 | (XCUT-8) | `xcut-230-build-lists` | tooling: per-crate clippy allow lists; the lists that stay central, and why |
| 10 | #230 | (XCUT-8) | `xcut-230-fin-node-barrel` | code: `fin-node` JS/d.ts barrel split |

Not in this plan, and owned elsewhere (see "Registry ownership"): the error and exit code tables (D51, `2026-11-23-arch-errors.md` and `2026-11-23-arch-fin-commands.md`), the `fin` command registry and `registry.json` (D54, same plan), `apps/finisherd/src/main.ts` composition (D38/D55, `2026-11-23-arch-job-inputs.md` and `2026-11-23-arch-store-seam.md`). This plan defines the module shape and the generator those plans plug into; it does not rewrite their files.

**Global constraints.** `AGENTS.md`. No new crate and no new npm package (codegen lives in `scripts/`, so the dep-age and licence rules are not in play). Runtime behaviour is identical after every task: the same RPC tags, rules, streams, kinds, versions and orders. Generated files are committed, carry a "do not edit" banner, live under a `generated/` directory or end in `_gen.rs`, and are checked by a gate in `pnpm gates`. No file names a host, a user or an absolute path. Source files stay ≤ 600 lines.

---

## Measurement (2026-11-23)

Method. Every merge commit reachable from `home/sp4c-edit-breadth` (983) was replayed with `git merge-tree --write-tree --name-only <m>^1 <m>^2`; 299 of them (30%) had at least one textual conflict. "Conflicts" is the number of merges in which the file conflicted. "Touched" is the number of the last 200 first-parent merges whose branch changed the file (`git diff --name-only <m>^1...<m>^2`).

| Rank | File | Conflicts (of 983) | Touched (of 200) | Class | Task / owner |
|---|---|---|---|---|---|
| – | `TASKS.md` | 94 | 78 | tracker; removed from the tree on 2026-11-18 | done (backlog is in Gitea) |
| 1 | `packages/core-types/src/generated/index.ts` | 27 | 68 | generated | 1 |
| 1 | `packages/core-types/schema/fin-core.schema.json` | 18 | 68 | generated | 1 |
| 2 | `apps/finisherd/src/handlers.ts` (596 lines) | 25 | 44 | handler table | 6 |
| 3 | `apps/finisherd/src/main.ts` (600 lines) | 24 | 27 | composition root | composition root (no D-plan owns it); 8 takes its kind list |
| 4 | `Cargo.lock` | 17 | 43 | generated | 1 |
| 5 | `crates/fin-core/src/events/names_rpc.rs` | 15 | 18 | hand mirror of the RPC list | 2 |
| 6 | `packages/fin-node/index.js` / `index.d.ts` | 13 / 9 | 39 / 36 | barrel | 10 |
| 6 | `packages/contracts/src/scopes.ts` | 13 | 28 | rule table | 3, 4 |
| 6 | `crates/fin-store/examples/export_schema.rs` | 13 | 27 | schema root list | 7 (media roots); rest stays |
| 9 | `crates/fin/src/output.rs` + `output_codes*.rs` | 11 + 7 | 17 | error codes | D51 |
| 9 | `crates/fin-core/src/events/names.rs` (`CLI_COMMANDS`, `CLI_FLAGS`) | 11 | 27 | hand mirror of the command registry | D54 |
| 11 | `crates/fin-workers/src/media/mod.rs` | 10 | 19 | kind dispatch | 7 |
| 12 | `crates/fin-node/src/jobhost/params.rs` | 9 | 15 | kind table | 7 |
| 13 | `packages/contracts/src/index.test.ts` | 8 | 26 | hand snapshot of the RPC tags | 3 |
| 13 | `crates/fin-media/src/jobs/mod.rs` | 8 | – | kind module list | 7 |
| 13 | `apps/finisherd/src/media/wiring.ts` | 8 | – | kind wiring | 8 |
| 13 | `apps/finisherd/src/console/exit-codes.ts` | 8 | 22 | error codes | D51 |
| 17 | `scripts/clippy-allow.json` | 7 | 19 | JSON array | 9 |
| 17 | `apps/finisherd/src/jobs/kinds/media.look.ts` (`registerMediaKinds`) | 7 | 19 | kind registration | 8 |
| 17 | `.github/workflows/ci.yml`, `scripts/e2e.mjs`, `apps/finisherd/src/agent/wiring.ts`, `crates/fin-node/src/lib.rs` | 7 each | 21 / 17 / 21 / 34 | lists inside larger files | 9 (decision: stay) |
| 21 | `crates/fin-core/src/events/names_jobs.rs` | 6 | 14 | hand mirror of the kinds | 7 |
| 21 | `crates/fin/src/main.rs`, `packages/contracts/src/index.ts` | 6 each | 27 / 20 | enum and dispatch / barrel | D54 / 3 |
| 24 | `packages/contracts/src/rpc.ts` | 5 | 33 | RPC list | 3, 4 |
| 24 | `apps/finisherd/test/support/payloads.ts` | 5 | 23 | per-RPC fixture | 5 |
| 26 | `packages/contracts/registry.json` | 4 | 14 | generated | 1 (regenerate), D54 |
| 27 | `Cargo.toml` | 3 | 21 | workspace lists | 9 (decision: stay) |
| 28 | `crates/fin/src/registry*.rs`, `commands/mod.rs` | 2 each | 17 / 24 | command tables | D54 |

The specs and plans under `docs/` also conflict (architecture spec 6, sub-project 7 spec 9, `2026-11-19-arch-same-branch.md` 17); they are prose, not registries, and out of scope.

What one addition touches today (from `git grep` of the name):
- **One RPC** (`agent.note`): `packages/contracts/src/rpc.ts`, a `scopes*.ts`, `packages/contracts/src/index.test.ts` (the tag snapshot, line 35), `apps/finisherd/test/support/payloads.ts`, `crates/fin-core/src/events/names_rpc.rs`, `crates/fin/src/registry_rpcs.rs`, `packages/contracts/registry.json`, `crates/fin/tests/fixtures/rpc/hello.response.ndjson`, plus the handler module. A streaming RPC also edits `STREAM_RPCS` (`packages/contracts/src/diagnostics.ts:21`); an RPC that is no command edits `RPC_ONLY` (`apps/finisherd/src/agent/command-of.ts:23`).
- **One media job kind** (`media.encoderQuality`): `crates/fin-media/src/jobs/mod.rs` (module, re-export, doc list), `crates/fin-node/src/jobhost/params.rs` (the `MEDIA` table), `crates/fin-workers/src/media/mod.rs` (module, dispatch arm, line 300), `crates/fin-core/src/events/names_jobs.rs`, `crates/fin-store/examples/export_schema.rs`, `apps/finisherd/src/jobs/kinds/media.look.ts` (`registerMediaKinds`, line 363), the two generated type files.
- **One error code**: one `crates/fin/src/output_codes*.rs` table and one list of `apps/finisherd/src/console/exit-codes.ts`, held equal by `apps/finisherd/test/console.test.ts:158`.

Ranking for the split, by conflicts removed per unit of risk: generated files (no source change at all), the RPC mirror, the contract lists, the handler table, the job-kind tables, then the build lists.

---

## Design

### The feature module (the shape D51 and D54 reuse)

A registry is a directory of feature modules plus one generated index. The rules:

1. **One file per feature, named for it.** The feature is the first segment of the names it registers (`media`, `agent`, `review`), or a named sub-feature when one segment grows past the file-size limit (`agent-admin`).
2. **Fixed export names per registry**, so the generator never parses bodies. A module exports only `const` data (and, where the registry needs it, plain functions); it has no side effects at load.
3. **Local exhaustiveness.** What today is checked across the whole list (every RPC has a rule) is checked inside the feature module by its own types, so a missing entry is a compile error in the file that caused it.
4. **Order is declared, never implied by file position.** A registry whose order is observable (the `fin` command registry: the server names the first matching command in registry order, `crates/fin/src/registry_rpcs.rs:9-11`) has each module declare `ORDER` (an integer, steps of 10); the index sorts by `(ORDER, feature name)`. A registry whose order is not observable is sorted by feature name. Two streams that pick the same `ORDER` do not conflict; the name breaks the tie.
5. **The index is generated and committed**: `scripts/gen-registries.mjs` discovers modules by path pattern, reads nothing but file names and, where rule 4 applies, the `ORDER` line, and writes the index. Nobody edits an index.
6. **A flat list other languages need is a second generated file** (a sorted, one-entry-per-line mirror), derived from the assembled registry, never hand-kept.
7. **A new entry edits exactly one feature module per layer.** The index changes only when a feature file is added, removed or reordered.

Registry directory, module exports and generated outputs:

| Registry | Module path | Exports | Generated |
|---|---|---|---|
| Contract RPCs (this plan) | `packages/contracts/src/rpc/<feature>.ts` | `RPCS` (a `const` tuple of `Rpc.make`), `RULES` (`RulesFor<typeof RPCS>`), `STREAMS` (tags of `RPCS`) | `packages/contracts/src/generated/rpc-index.ts`; `crates/fin-core/src/events/names_rpc_gen.rs` |
| Handlers (this plan) | any file under `apps/finisherd/src` named `rpc.ts` or `*-rpc.ts` that exports it | `rpcHandlers(ctx: HandlerCtx)` | `apps/finisherd/src/generated/handlers-index.ts` |
| Media job kinds (this plan) | `crates/fin-media/src/jobs/<kind>.rs` | `pub const KIND: KindParams` | `crates/fin-media/src/jobs/kinds_gen.rs`; `crates/fin-core/src/events/names_jobs_gen.rs` |
| Error catalogue (D51) | `crates/fin-errors/src/codes/<feature>.rs` | `CODES` (rows `{code, class, feature, details schema}`) | `crates/fin-errors/src/codes/index_gen.rs`; exported to `packages/contracts/errors.json` and `packages/contracts/src/generated/errors.ts` (the errors plan owns the emitter) |
| `fin` commands (D54) | `crates/fin/src/registry/<group>.rs` | `ORDER`, `COMMANDS`, `ROWS` | `crates/fin/src/registry/index_gen.rs`; `packages/contracts/registry.json` (as today); `crates/fin-core/src/events/names_cli_gen.rs` |

### Options considered

**Rust collection.** Recommendation first.
1. **Codegen script in `scripts/`, committed output, drift gate** (chosen). It matches the three generators the repository already has (`scripts/check-generated-types.mjs`, `scripts/check-registry.mjs`, `scripts/gen-codex-protocol.mjs`), adds no dependency, keeps the assembled list visible in review, and works for `const` tables.
2. `build.rs` writing into `OUT_DIR`. No committed index and so no index conflicts at all, but the assembled list disappears from review, module declarations would need absolute `#[path]` lines, and it cannot produce the cross-language mirrors (`RPC_METHODS` comes from the TypeScript contract).
3. `inventory` or `linkme`. Rejected: registration order is unspecified (rule 4 needs a defined order); `NameTable::new` validates its entries in a `const fn` (`crates/fin-core/src/events/names.rs:26`), which a link-time slice cannot feed; `fin-core` also builds for `wasm32-unknown-unknown` (`scripts/gates.mjs:65`), where neither crate is dependable; and each is a new crate under the dep-age rule for no gain over option 1.

Decided (design review, 2026-11-23): option 1.

**TypeScript collection.**
1. **Generated static index that imports each module and spreads it** (chosen). `FinRpcs` is a type computed from the tuple given to `RpcGroup.make` (`packages/contracts/src/rpc.ts:382`), and `RPC_SCOPES` is a mapped type over its tags (`scopes.ts:228`); both need static imports.
2. `import.meta.glob`. Rejected: finisherd runs as `node src/main.ts` under type stripping, with no bundler (`scripts/check-strip-types.mjs:1-3`).
3. Scanning the directory at load with dynamic `import()`. Rejected: it erases the tag union and makes start-up order depend on the file system.

Decided (design review, 2026-11-23): option 1.

**`merge=union`.** Union keeps both sides' lines and never deletes one. It is safe only where all of these hold: one entry per line, no entry spans lines, order and duplicates do not matter or are repaired by a generator, and a gate compares the file with generated output (so a line a merge resurrects fails loudly and `pnpm regen` repairs it). That is exactly the generated mirrors and indexes of this plan:

```
packages/contracts/src/generated/rpc-index.ts      merge=union
apps/finisherd/src/generated/handlers-index.ts     merge=union
crates/fin-core/src/events/names_rpc_gen.rs        merge=union
crates/fin-core/src/events/names_jobs_gen.rs       merge=union
crates/fin-media/src/jobs/kinds_gen.rs             merge=union
```

It is NOT safe, and is not set, for:
- any hand-written list (a deletion or rename on one side comes back);
- `apps/finisherd/src/console/exit-codes.ts` and `crates/fin/src/output_codes*.rs` (several codes per line, comments between entries: union duplicates edited lines);
- `packages/contracts/registry.json`, `scripts/clippy-allow.json`, `fin-core.schema.json` and any other JSON (commas and nesting);
- TypeScript or Rust arrays whose last element has no trailing comma, and any multi-line entry (`Rpc.make({...})`, `Command {...}`);
- lists whose order is observable (the `fin` command tables) or that a test requires sorted;
- `Cargo.toml` (the attribute is per file and would also union dependency tables), `Cargo.lock`, `pnpm-lock.yaml`, `.github/workflows/ci.yml`;
- `packages/core-types/src/generated/index.ts` (multi-line declarations; Task 1 regenerates it instead).

Decided (design review, 2026-11-23): union for the five files above only; every other generated file is resolved by regeneration (Task 1).

### Registry ownership

So that no two plans rewrite the same file:

| Files | Owner | What the other plan does |
|---|---|---|
| `scripts/gen-registries.mjs`, `scripts/registries/*.mjs` (one emitter per registry), `scripts/check-registries.mjs`, `scripts/regen.mjs`, `.gitattributes` | this plan (Tasks 1, 2) | D51 and D54 each add one emitter file and one line to the emitter list; they do not edit another emitter |
| `packages/contracts/src/rpc.ts`, `scopes.ts`, `scopes-*.ts`, `*-rpcs.ts`, `diagnostics.ts` (`STREAM_RPCS`), `index.test.ts` (tag snapshot), `crates/fin-core/src/events/names_rpc.rs` | this plan (Tasks 2–4) | – |
| `apps/finisherd/src/handlers.ts` and the `*rpc.ts` handler modules' export shape | this plan (Task 6) | – |
| `crates/fin-media/src/jobs/mod.rs`, `crates/fin-node/src/jobhost/params.rs` (`MEDIA`), `crates/fin-workers/src/media/mod.rs` (dispatch), `crates/fin-core/src/events/names_jobs.rs`, `apps/finisherd/src/jobs/kinds/media.look.ts` (`registerMediaKinds`) | this plan (Tasks 7, 8) | – |
| `crates/fin/src/output.rs`, `output_codes*.rs`, `apps/finisherd/src/console/exit-codes.ts`, `packages/contracts/src/errors.ts`, the code half of `apps/finisherd/test/console.test.ts` | **D51** | this plan fixes only the module shape (table above) and provides the generator; it edits none of these files |
| `crates/fin/src/registry*.rs`, `registry_rpcs*.rs`, `commands/schema_registry.rs`, `crates/fin/src/main.rs` (`Cmd`), `packages/contracts/registry.json`, `packages/contracts/src/registry.ts`, `crates/fin-core/src/events/names.rs` (`CLI_COMMANDS`, `CLI_FLAGS`), `apps/finisherd/src/agent/command-of.ts` (`RPC_ONLY`) | **D54** | this plan fixes the module shape and rule 4 (`ORDER`); Task 1 regenerates `registry.json` in merges |
| `apps/finisherd/src/main.ts` | cell seams (D38/D55) | Task 8 changes one call (`registerMediaKinds`, line 203) and nothing else |

If D51 or D54 has not started when Batch C opens, its registry stays as it is; this plan does not take it over (a second rewrite of the same tables costs more conflicts than it saves).

---

## Task 1: one command regenerates every generated file (#230)

**Problem.** The most conflicted code files are generated: `packages/core-types/src/generated/index.ts` (27 merges), `fin-core.schema.json` (18), `Cargo.lock` (17), `packages/contracts/registry.json` (4). Each has its own command (`pnpm --filter @finisher/core-types generate`, `scripts/check-generated-types.mjs:20-22`; `node scripts/check-registry.mjs --write`, `scripts/check-registry.mjs:36`), nothing runs them in order, and a merge leaves conflict markers a person or agent resolves by hand in output nobody should read.

**Files.** New `scripts/regen.mjs`, `scripts/regen.test.mjs`; `package.json` (script `regen`); `AGENTS.md` (one rule line, owner question 2).

**Open design points.**
- *What it runs.* Decided (design review, 2026-11-23): in dependency order, each only if its inputs exist: (1) `packages/core-types/scripts/generate.mjs`, (2) `packages/eval/scripts/generate.mjs`, (3) `scripts/check-registry.mjs --write`, (4) `scripts/gen-registries.mjs --write` (from Task 2 on). The list is one array in `regen.mjs`; a later generator is one more row.
- *Inside a merge.* Decided (design review, 2026-11-23): `pnpm regen --merge` refuses while any path outside the generated set is unmerged (`git diff --name-only --diff-filter=U`), because the generators compile the sources; otherwise it overwrites every generated file with fresh output and stages exactly those files. It never chooses a side by hand.
- *`Cargo.lock`.* Options: (1) `--merge` takes the integration side of `Cargo.lock` and runs `cargo update --workspace --offline`, which re-resolves workspace members only and adds nothing newer than the lock already holds; then `pnpm check:crate-age` runs as for any dependency change; (2) leave the lock to hand resolution. Recommendation: 1, behind `--lock`, verified in Step 4 on a replayed merge before it becomes part of `--merge`. Decided (design review, 2026-11-23): 1, with that verification as the condition.

**Steps.**
- [ ] 1. Tests first, `scripts/regen.test.mjs` (fixture repositories built in a temp dir, generators replaced by stub scripts through a `--generators <file>` option, as `scripts/check-registry.mjs` takes `--generator`): `runs_generators_in_order`, `merge_refuses_with_unmerged_sources` (prints `REGEN_SOURCES_UNMERGED` and the paths), `merge_overwrites_and_stages_only_generated_files`, `failing_generator_stops_and_reports`. Run `node --test scripts/regen.test.mjs`; all fail with "Cannot find module regen.mjs".
- [ ] 2. Implement `scripts/regen.mjs`; add `"regen": "node scripts/regen.mjs"` to `package.json`.
- [ ] 3. Replay check: in a scratch worktree, repeat three historical merges in which `packages/core-types/src/generated/index.ts` conflicted (pick them with the method of "Measurement"), resolve the sources as the original merge did (`git checkout <merge> -- <source paths>`), run `pnpm regen --merge`, and confirm `git diff <merge> -- packages/core-types packages/contracts/registry.json` is empty.
- [ ] 4. `Cargo.lock`: on a replayed merge in which it conflicted, run the `--lock` path and confirm the result equals the original merge's lock or differs only in workspace-member entries; if it pulls any registry version the original did not have, drop `--lock` and record that in the handoff.
- [ ] 5. Spec: record "Design (2026-11-23, #230): generated files are regenerated, never merged by hand; `pnpm regen` runs every generator in order" in arch §23 under the generated-types drift gate.
- [ ] 6. Verify: `node --test scripts/regen.test.mjs`; `pnpm test:gates`; `pnpm regen` on a clean tree leaves `git status` clean; `pnpm gates`.
- [ ] 7. Commit `build(scripts): pnpm regen runs every generator and resolves generated files in a merge`.

---

## Task 2: the registry generator, its gate, and the `RPC_METHODS` mirror (#230)

**Problem.** `crates/fin-core/src/events/names_rpc.rs:22` is a hand-kept, sorted copy of the contract's RPC tags (15 conflicted merges), held equal only by finisherd's tests (`apps/finisherd/test/diagnostics.test.ts:372`, `diagnostics-principals.test.ts:189`). `.gitattributes` has no `merge=` rule. There is no generator to hang a registry index on.

**Files.** New `scripts/gen-registries.mjs`, `scripts/registries/rpc-methods.mjs` (the first emitter), `scripts/check-registries.mjs`, tests for each; new generated `crates/fin-core/src/events/names_rpc_gen.rs`; `crates/fin-core/src/events/names_rpc.rs` (keeps the doc comment and `RPC_METHODS`, takes its entries from the generated file); `scripts/gates.mjs` (one row after `check-registry.mjs`, line 25); `.gitattributes`.

**Open design points.**
- *Emitter interface.* Decided (design review, 2026-11-23): an emitter is a module exporting `{ name, outputs(root): Promise<Array<{ path, text }>> }`; `gen-registries.mjs` holds the list of emitters, runs them, and with `--write` writes the outputs, else prints them as JSON for the gate. `check-registries.mjs` compares with the committed files and reports `REGISTRIES_DRIFT: <path> differs; run pnpm regen`, the pattern of `scripts/check-registry.mjs`.
- *Source of the tags.* Decided (design review, 2026-11-23): the emitter imports `packages/contracts/src/index.ts` under Node's type stripping (the way finisherd itself runs) and reads `FinRpcs.requests.keys()`. Rule 4 of arch §4 makes the Effect contract the definition of the RPC list, so the Rust table is the mirror.
- *Shape of the Rust output.* Decided (design review, 2026-11-23): `names_rpc_gen.rs` is `pub(super) const RPC_METHOD_NAMES: &[&str] = &[` followed by one `"tag",` per line, sorted, and `];`; `names_rpc.rs` passes it to `NameTable::new`, so the compile-time name check (`names.rs:26`) still runs.
- *Does the finisherd drift test stay?* Decided (design review, 2026-11-23): yes, both tests stay; they now prove the generator, at no cost.

**Steps.**
- [ ] 1. Pin: in `crates/fin-core/tests/events.rs` add `rpc_methods_pin` comparing `names::RPC_METHODS.entries()` with a literal copy of today's list (taken from `names_rpc.rs`). Run `cargo test -p fin-core --test events rpc_methods_pin`; it passes. Commit `test(fin-core): pin RPC_METHODS before generating it`.
- [ ] 2. Tests first: `scripts/gen-registries.test.mjs` (`emits_sorted_one_per_line`, `output_is_stable_across_runs`, `unknown_flag_is_usage_error`) and `scripts/check-registries.test.mjs` (`clean_tree_passes`, `edited_generated_file_reports_drift`, `missing_generated_file_reports_drift`), each against a fixture root with a stub emitter. Run `pnpm test:gates`; they fail with "Cannot find module".
- [ ] 3. Implement the generator, the emitter and the gate; generate `names_rpc_gen.rs`; rewrite `names_rpc.rs` to use it. `rpc_methods_pin` still passes with no change to the test.
- [ ] 4. Add the gate row to `scripts/gates.mjs` and the generator to `scripts/regen.mjs`.
- [ ] 5. `.gitattributes`: add the `merge=union` line for `names_rpc_gen.rs` with a comment naming the gate that makes it safe. Check: in a scratch worktree, two branches each add one tag to a contract feature and regenerate; merging them leaves no conflict in the generated file, and `node scripts/check-registries.mjs` passes or names the file (then `pnpm regen` fixes it).
- [ ] 6. Delete `rpc_methods_pin` (the gate and the finisherd drift tests replace it).
- [ ] 7. Spec: record "Design (2026-11-23, #230): a registry is a directory of feature modules and a generated index; rules 1–7" in arch §7 (Rust / TypeScript boundary), and "registry drift" in the gate list of arch §23.
- [ ] 8. Verify: `pnpm test:gates`; `cargo test -p fin-core --test events`; `pnpm exec vitest run apps/finisherd/test/diagnostics.test.ts apps/finisherd/test/diagnostics-principals.test.ts`; `pnpm gates`.
- [ ] 9. Commit `build(scripts): generate fin-core's RPC_METHODS from the contract, with a drift gate`.

---

## Task 3: contract feature modules and a generated index (#230)

**Problem.** `FinRpcs` is one `RpcGroup.make` call with 132 inline `Rpc.make` entries and four spreads (`packages/contracts/src/rpc.ts:382-582`); `RPC_SCOPES` is one object with three spreads (`scopes.ts:228`, `:306`, `:409`, `:444`); `STREAM_RPCS` is a third list (`diagnostics.ts:21`); the tag snapshot is a fourth (`index.test.ts:35-224`). A feature that is already split still keeps its RPCs and its rules in two files (`media-rpcs.ts:13` and `scopes-media.ts`), and both central files still take a line per feature. `rpc.ts` is at 582 lines and `scopes.ts` at 445.

**Files.** New `packages/contracts/src/rpc/{media,device,review,models,agent}.ts` (moved from `media-rpcs.ts`, `scopes-media.ts`, `device-rpcs.ts`, `review-rpcs.ts`, the `MODEL_RPCS`/`MODEL_RULES` parts of `analysis-models.ts`, `scopes-agent.ts`); new `packages/contracts/src/rpc/rule.ts` (the rule types, moved out of `scopes.ts` so feature modules import no value from it); new generated `packages/contracts/src/generated/rpc-index.ts`; new `scripts/registries/contract-rpcs.mjs`; edits to `rpc.ts`, `scopes.ts`, `diagnostics.ts`, `index.ts`, `index.test.ts`, `scopes.test.ts`.

**Open design points.**
- *Rule typing.* Today `RuleOf<T>` is defined through `FinRpcs` (`scopes.ts:133-136`), which is why `scopes-media.ts` may import only types from `scopes.ts`. Decided (design review, 2026-11-23): `rule.ts` defines `RuleFor<R extends Rpc.Any>` over one RPC's payload and `RulesFor<L extends ReadonlyArray<Rpc.Any>> = { readonly [R in L[number] as R["_tag"]]: RuleFor<R> }`; `RuleOf<T>` in `scopes.ts` becomes an alias through `FinRpcs`, so no caller changes.
- *Moving at once or in steps.* Options: (1) the generated index composes the inline legacy lists and the feature modules, and Task 4 drains the inline lists feature by feature; (2) move all 132 entries in one PR. Recommendation: 1; it conflicts with nothing a running stream is doing, where option 2 conflicts with every branch that adds an RPC. Decided (design review, 2026-11-23): 1.
- *Order.* `FinRpcs.requests` is a map and every consumer sorts it (`apps/finisherd/src/handlers.ts:84`); `RPC_SCOPES` is read by key. Decided (design review, 2026-11-23): order is not observable; the index sorts features by name, and the pin compares sorted tags and the per-tag rule.
- *The tag snapshot.* Options: (1) `index.test.ts` compares `FinRpcs` with the generated `names_rpc_gen.rs` list read from disk, so the reviewable list is the generated mirror and a new RPC edits no test; (2) keep the hand list. Recommendation: 1; a removed tag still shows as a deleted line in review. Decided (design review, 2026-11-23): 1, in the last step of this task, after the pin has held through the move.

**Steps.**
- [ ] 1. Pin, in a new `packages/contracts/src/rpc-pin.test.ts`: `rpc_tags_pin` (sorted tags equal a committed `rpc-pin.json`), `rpc_rules_pin` (per tag: `scopes`, `resolve`, `writes`, and the source text of `escalate` and of any other function field), `stream_rpcs_pin`. Generate `rpc-pin.json` from the unchanged code (`node packages/contracts/scripts/write-rpc-pin.ts`, a throwaway script committed with the pin). Run `pnpm exec vitest run packages/contracts/src/rpc-pin.test.ts`; it passes. Commit `test(contracts): pin the RPC tags, rules and streams before splitting them`.
- [ ] 2. Tests first: `scripts/registries/contract-rpcs.test.mjs` (`index_imports_every_module_sorted`, `module_without_RPCS_export_is_reported`, `adding_a_module_changes_only_the_index`). Run; they fail with "Cannot find module".
- [ ] 3. Add `rpc/rule.ts`; move the five split features into `rpc/<feature>.ts` exporting `RPCS`, `RULES`, `STREAMS`; keep the old file names as one-line re-exports where other packages import them (`MEDIA_RPCS`, `DEVICE_RPCS`, `REVIEW_RPCS` are imported by `scopes.test.ts:3-5`).
- [ ] 4. Implement the emitter; generate `rpc-index.ts` exporting `FEATURE_RPCS`, `FEATURE_RULES`, `FEATURE_STREAMS`. In `rpc.ts` replace the four spreads with `...FEATURE_RPCS`; in `scopes.ts` the three spreads with `...FEATURE_RULES`; in `diagnostics.ts` append `...FEATURE_STREAMS` and remove the streams the five features own.
- [ ] 5. Run the pin, `pnpm exec vitest run packages/contracts`, `node scripts/check-typecheck.mjs`; all pass with no change to the pin.
- [ ] 6. Replace the hand snapshot in `index.test.ts:35-224` with the comparison against `names_rpc_gen.rs`; add the `merge=union` line for `rpc-index.ts`.
- [ ] 7. Spec: record "Design (2026-11-23, #230): a contract feature module declares its RPCs, their rules and its streams together" in sub-project 5 spec, the section that defines `RPC_SCOPES` (find it with `grep -n RPC_SCOPES docs/specs/2026-11-07-sub-project-5-control-plane-design.md`).
- [ ] 8. Verify: `pnpm exec vitest run packages/contracts`; `pnpm exec vitest run apps/finisherd/test/chain.test.ts apps/finisherd/test/diagnostics.test.ts apps/finisherd/test/agent-command-of.test.ts`; `pnpm gates`.
- [ ] 9. Commit `refactor(contracts): feature modules for the split RPC groups, with a generated index`.

The pin (`rpc-pin.test.ts`, `rpc-pin.json`, the throwaway script) stays until Task 4 ends, and is deleted by its last PR.

---

## Task 4: drain the inline RPCs and rules, one feature per PR (#230)

**Problem.** After Task 3, 132 RPCs (`rpc.ts:383-578`) and their rules (`scopes.ts:229-443`) are still inline, so a new `auth.*`, `project.*`, `history.*`, `jobs.*`, `library.*`, `plugins.*` or `agent.*` RPC still edits both central files.

**Files, per PR.** One new `packages/contracts/src/rpc/<feature>.ts`; deletions in `rpc.ts`, `scopes.ts`, `diagnostics.ts`; the regenerated index. Payload schemas stay where they are (`rpc.ts:1-380` and the domain files) and are imported by the feature module; moving them is not part of this plan.

**Order and when "streams are quiet" is required.** A drain PR conflicts only with a branch that adds or edits an RPC of the same feature while it is open; the fix on that branch is to move its line into the new file. So each feature needs only its own streams to be between merges, not the whole repository:

| PR | Feature (tag prefix) | Wait for |
|---|---|---|
| 4a | `server`, `auth`, `console`, `diagnostics` | nothing (no running stream adds these) |
| 4b | `project`, `snapshot`, `tx`, `ops`, `patches`, `asset`, `fonts` | A1 schema 9 (`arch-d40-schema9`) if it adds or changes an `asset.*` or `project.*` RPC; `2026-11-23-arch-client-gates.md` and `2026-11-23-arch-client-additions.md` (D50: `project.list`, patch stream, presence) |
| 4c | `history`, `branch` | `2026-11-23-arch-seen-rev.md` (D41) if it changes history payloads |
| 4d | `jobs`, `library` | P3b (`p3-448-pcm-import`) merged |
| 4e | `plugins`, `registry` | P4 (`plug-451-artifact-schema`, `arch-186-plugin-command-identity`, `arch-313-artifact-kinds`) merged |
| 4f | `agent` (the inline remainder), `training`, `rules`, `hooks`, `prompts` | 7G, 7H and 7E-2 between task merges; `2026-11-23-arch-subject.md` (D53/D44) |

The exact prefix list per PR comes from `rpc-pin.json` (group its tags by first segment) when the PR starts.

**Steps (each PR).**
- [ ] 1. Test first: add the feature's name to the `expected_features` list of `scripts/registries/contract-rpcs.test.mjs` case `index_lists_expected_features`; run; it fails because the module does not exist.
- [ ] 2. Move the feature's `Rpc.make` entries, rules and streams into `rpc/<feature>.ts`; `pnpm regen`.
- [ ] 3. Run the pin (unchanged), `pnpm exec vitest run packages/contracts`, `node scripts/check-typecheck.mjs`.
- [ ] 4. Verify: `pnpm exec vitest run apps/finisherd/test/chain.test.ts`; `pnpm gates`.
- [ ] 5. Commit `refactor(contracts): move the <feature> RPCs into their feature module`.
- [ ] Last PR only: delete `rpc-pin.test.ts`, `rpc-pin.json`, the throwaway script and the one-line re-export shims nobody imports; `FinRpcs` becomes `RpcGroup.make(...FEATURE_RPCS)`.

---

## Task 5: per-feature sample payloads (#230)

**Problem.** `apps/finisherd/test/support/payloads.ts:12` is one object with a payload per RPC (195 lines, 5 conflicted merges, touched by 23 of the last 200 branches); its mapped type makes a missing entry a type error, which is the property to keep.

**Files.** New `apps/finisherd/test/support/payloads/<feature>.ts` (one per contract feature module); `apps/finisherd/test/support/payloads.ts` becomes the spread of them, still typed `{ readonly [T in FinRpcTag]: Record<string, unknown> }`.

**Open design points.**
- *Generated index or hand spread.* Decided (design review, 2026-11-23): hand spread. The file changes only when a feature is added, the mapped type already fails the build when one is missing, and a test-support file does not justify an emitter.

**Steps.**
- [ ] 1. Pin: `apps/finisherd/test/payloads-pin.test.ts`, `sample_payloads_pin`, compares `SAMPLE_PAYLOADS` with a committed JSON copy written from the unchanged file. Passes. Commit `test(finisherd): pin the sample payloads before splitting them`.
- [ ] 2. Split by feature, each file typed over its feature's tags (`{ readonly [T in TagOf<typeof RPCS>]: … }`, so a missing sample is an error in the feature file).
- [ ] 3. The pin passes unchanged; delete it and its JSON.
- [ ] 4. Verify: `pnpm --filter finisherd typecheck`; `pnpm exec vitest run apps/finisherd/test/chain.test.ts apps/finisherd/test/agent-rules.test.ts`; `pnpm gates`.
- [ ] 5. Commit `test(finisherd): sample payloads per feature`.

Can run any time after Task 3; a feature whose contract module does not exist yet (Task 4 not there) keeps its samples in a `legacy.ts` part.

---

## Task 6: handler feature modules over one context (#230)

**Problem.** `apps/finisherd/src/handlers.ts` is 596 lines (the limit is 600), conflicted in 25 merges and is touched by 44 of the last 200 branches. It has 80 import lines (`:2-81`), builds every service (`:106-240`), holds the core handlers inline (`:240-550`) and spreads fourteen feature tables, each with its own hand-written dependency object (`:495`, `:550-576`). A new RPC in an existing feature often needs a new dependency passed at the spread; a new feature needs an import and a spread.

**Files.** New `apps/finisherd/src/handler-ctx.ts` (`HandlerCtx` and `makeHandlerCtx`); new generated `apps/finisherd/src/generated/handlers-index.ts`; new `scripts/registries/handlers.mjs`; edits to `handlers.ts` and to the modules behind its fourteen spreads (`:495`, `:550-576`): `media/preview-rpc.ts`, `plugins/rpc.ts`, `library/rpc.ts`, `jobs/rpc.ts`, `agent/rpc.ts`, `agent/rules-rpc.ts`, `hooks/rpc.ts`, `agent/saved-prompts-rpc.ts`, `project-list.ts` (its table moves to a new `project-list-rpc.ts`), `reviews/rpc.ts`, `auth/device-rpc.ts`, `net/settings-rpc.ts`, `env/rpc.ts`, `analysis/wiring.ts` (its table moves to `analysis/models-rpc.ts`); new `auth/rpc.ts`, `project-rpc.ts`, `history-rpc.ts`, `media/rpc.ts`, `diagnostics-rpc.ts`, `server-rpc.ts` for the inline handlers.

**Open design points.**
- *How features get their dependencies.* Options: (1) one `HandlerCtx` built once (the services `handlers.ts:106-240` builds today, `guard`, `withMeta`, `ownerOf`, `principalOf`), and every module exports `rpcHandlers(ctx: HandlerCtx)` that picks what it needs; (2) keep per-feature dependency objects and generate only the imports. Recommendation: 1; with option 2 the spread lines, which are what conflicts, stay hand-written. Decided (design review, 2026-11-23): 1. Each module keeps its existing typed function (`agentHandlers(deps)`) and adds `rpcHandlers = (ctx) => agentHandlers({...})`, so its own tests do not change.
- *Effectful features.* `modelRpcsLive` is an Effect (`analysis/wiring.ts:48`, yielded at `handlers.ts:576`). Decided (design review, 2026-11-23): its service lookup moves into `makeHandlerCtx` (`ctx.models`), so every `rpcHandlers` is a plain function and the index is one object spread.
- *Exhaustiveness.* Unchanged: `FinRpcs.toLayer` (`handlers.ts:104`) still requires a handler for every tag, so a missing one is a type error at the single call.
- *Module discovery.* Sixteen files match `rpc.ts` or `*-rpc.ts` today, and not all are `FinRpcs` handler tables (`agent/codex/rpc.ts` is the Codex app-server client; `agent/approvals-rpc.ts` and `analysis/models-rpc.ts` are parts of another module's table). Decided (design review, 2026-11-23): the emitter takes the files of that name pattern whose text has `export const rpcHandlers` or `export function rpcHandlers`, and ignores the rest; a module that forgets the export leaves its tags unhandled, which `FinRpcs.toLayer` already refuses at compile time.

**Steps.**
- [ ] 1. Pin: `apps/finisherd/test/handlers-pin.test.ts`, `every_rpc_has_one_handler` (build `HandlersLive` as `apps/finisherd/test/chain.test.ts` does and, for every tag of `FinRpcs`, send its `SAMPLE_PAYLOADS` entry unauthenticated: the answer is `UNAUTHENTICATED`, never an RPC defect or "not implemented"). Passes today. Commit `test(finisherd): pin that every RPC is handled before moving the handlers`.
- [ ] 2. Tests first: `scripts/registries/handlers.test.mjs` (`index_imports_every_exporting_module_sorted`, `rpc_named_file_without_the_export_is_ignored`). Fail with "Cannot find module".
- [ ] 3. Add `handler-ctx.ts`: move the service lookups and the helper closures out of `handlers.ts` unchanged. `handlers.ts` builds the context and keeps its inline handlers. Run the finisherd suite. Commit `refactor(finisherd): one HandlerCtx for the RPC handlers`.
- [ ] 4. Add `rpcHandlers` to the fourteen existing modules; implement the emitter; `handlers.ts` spreads `featureHandlers(ctx)` in place of the fourteen spreads. Suite and pin pass. Commit `refactor(finisherd): generated index of the handler modules`.
- [ ] 5. Move the inline handlers out by feature, one commit each (`auth`, `server`, `project`, `history`, `media`, `diagnostics`), each followed by `pnpm regen` and the suite.
- [ ] 6. Add the `merge=union` line for `handlers-index.ts`. `handlers.ts` is now the context call and `FinRpcs.toLayer(featureHandlers(ctx))`; confirm it is under 150 lines.
- [ ] 7. Spec: record "Design (2026-11-23, #230): a handler module exports `rpcHandlers(ctx)`; `handlers.ts` holds no handler" in sub-project 5 spec, beside the middleware chain (`grep -n withChain docs/specs/2026-11-07-sub-project-5-control-plane-design.md`).
- [ ] 8. Verify: `pnpm --filter finisherd typecheck`; `pnpm exec vitest run apps/finisherd`; `node scripts/e2e.mjs basic auth`; `pnpm gates`.

**Quiet requirement.** Steps 3 and 5 move code that many branches edit. Run Step 3 and Step 4 as one PR merged within a day; run each Step 5 move when the feature's stream is between merges (the table of Task 4 applies). A branch that conflicts resolves by re-applying its handler edit in the feature module.

---

## Task 7: one descriptor per media job kind (#230)

**Problem.** A media job kind is declared five times in Rust: the module, re-export and doc list of `crates/fin-media/src/jobs/mod.rs:22-58` (8 conflicted merges); a `KindParams` row and often a `validate_*` function in `crates/fin-node/src/jobhost/params.rs:46` (9); a module line and a dispatch arm in `crates/fin-workers/src/media/mod.rs:300-323` (10); an entry of `JOB_KINDS` in `crates/fin-core/src/events/names_jobs.rs:15` (6); and its params and result roots in `crates/fin-store/examples/export_schema.rs:105` onwards (13). The kind name and version are string and integer literals in three of them (`("media.look", 1)`).

**Files.** `crates/fin-media/src/jobs/<kind>.rs` (each gains `pub const KIND: fin_jobs::KindParams` and, where it has one, its `validate` function moved from `params.rs`); new generated `crates/fin-media/src/jobs/kinds_gen.rs` (`pub const MEDIA_KINDS: &[KindParams]` and `pub fn schema_roots(g: &mut SchemaGenerator)`); new generated `crates/fin-core/src/events/names_jobs_gen.rs`; new `scripts/registries/media-kinds.mjs`; edits to `crates/fin-node/src/jobhost/params.rs` (`MEDIA` becomes `fin_media::jobs::MEDIA_KINDS`), `crates/fin-workers/src/media/mod.rs`, `names_jobs.rs`, `export_schema.rs`.

**Open design points.**
- *Can `fin-media` hold `KindParams`?* `KindParams` is `fin_jobs`' (`params.rs:4`); `fin_library::params::PARAMS` already holds its family's rows in its own crate (`params.rs:17`). First step of the task: confirm `fin-media` may depend on `fin-jobs` under `scripts/check-crate-deps.mjs` (run it with the edge added). If the gate refuses the edge, the descriptor is a `fin-media` type of the same four fields and `params.rs` converts. Decided (design review, 2026-11-23): follow the gate.
- *Worker dispatch.* The arms take different arguments (`&mut self.state`, `self.warm`, none; `mod.rs:300-323`). Options: (1) keep the `match`, but match on each module's constants (`(look::KIND.kind, look::KIND.version)`), so a kind's name and version exist once and a version bump edits one file; (2) a generated dispatch table with a uniform `fn(job, ctx, &mut MediaFamily)` signature. Recommendation: 1 now; option 2 changes every `run` signature in a crate five streams are editing, for a file with 10 conflicts. Decided (design review, 2026-11-23): 1; the module and arm lines stay hand-written and the test below keeps them complete.
- *`JOB_KINDS` mirror.* The table also holds the `test.*`, `library.*` and plugin kinds (`names_jobs.rs:15`). Decided (design review, 2026-11-23): the emitter writes only the `media.*` entries to `names_jobs_gen.rs` by reading the `kind: "<name>"` line of each descriptor (a fixed, one-line form the emitter requires and reports when absent: `MEDIA_KIND_FORM <path>`); `JOB_KINDS` concatenates the hand-kept other families with the generated part through a `const` helper, or, if `const` concatenation costs more than a line, the generated file holds the whole table with the non-media entries copied from a `names_jobs_static.txt` list. Pick in Step 3; the pin decides nothing either way.
- *Test-only kinds.* `media.testMatteProducer` and `render_probe`/`escape` are `test-hooks` kinds (`mod.rs:307-318`). Decided (design review, 2026-11-23): the descriptor carries the same `#[cfg(feature = "test-hooks")]` as today's row, and the emitter copies a `// cfg: test-hooks` marker line into the generated table.

**Steps.**
- [ ] 1. Pin: `crates/fin-node/tests/kinds_pin.rs` (or a `#[cfg(test)]` module of `params.rs` if `job_kind_versions` is not reachable from an integration test), `job_kind_versions_pin`: the `(kind, version)` list, in order, equals a literal copy of today's, once with and once without `test-hooks`; and `crates/fin-core/tests/events.rs` `job_kinds_pin` for `JOB_KINDS.entries()`. Also save today's `packages/core-types/schema/fin-core.schema.json` as the schema pin (Step 5 compares with `git diff`). Both tests pass. Commit `test(fin-node): pin the job kinds and versions before moving their descriptors`.
- [ ] 2. Tests first: `scripts/registries/media-kinds.test.mjs` (`lists_every_kind_module_sorted_by_name_then_pin_order`, `descriptor_without_one_line_kind_is_reported`, `cfg_marker_is_copied`); and in `crates/fin-workers/tests/media_look.rs` (or the smallest existing media test file with room) `every_media_kind_is_dispatched`: for each `fin_media::jobs::MEDIA_KINDS` entry, starting it with empty params answers a params error, never "unknown kind". Run; the script tests fail with "Cannot find module", the Rust test fails to compile (`MEDIA_KINDS` not found).
- [ ] 3. Add `KIND` to each `fin-media/src/jobs/<kind>.rs`; move the `validate_*` functions beside them; implement the emitter; generate `kinds_gen.rs` and `names_jobs_gen.rs`.
- [ ] 4. `params.rs` uses `MEDIA_KINDS`; `mod.rs` matches on the constants; `export_schema.rs` calls `fin_media::jobs::schema_roots(&mut g)` in place of its media lines.
- [ ] 5. The order of `job_kind_versions` is observable (`jobKindVersions()` in `packages/fin-node/index.js:5`): if sorting by name changes it, the emitter takes the order from each descriptor's `ORDER` (rule 4) set to reproduce today's. Both pins pass unchanged; `pnpm regen` leaves `fin-core.schema.json` and `generated/index.ts` byte-identical (`git diff --exit-code packages/core-types`).
- [ ] 6. Delete the two pins; add the `merge=union` lines for the two generated files.
- [ ] 7. Spec: record "Design (2026-11-23, #230): a media job kind is declared once, as a `KIND` descriptor in `fin-media`" in sub-project 6 spec §3.3 (job kinds; confirm the section number with `grep -n 'media.look' docs/specs/2026-11-07-sub-project-6-media-engine-design.md | head`).
- [ ] 8. Verify: `cargo test -p fin-media -p fin-core`; `cargo test -p fin-node --features test-hooks`; `cargo test -p fin-workers --test media_look`; `pnpm exec vitest run packages/fin-node/test/jobhost.test.ts`; `pnpm gates` (includes `check-crate-deps`, `check-generated-types`, `check-registries`).
- [ ] 9. Commit `refactor(fin-media): one descriptor per media job kind, with generated kind tables`.

**Quiet requirement.** L3 (6B-2, `sp6b2-*`; `svg-fonts`) and MD1 add or change media kinds. Land this between their task merges; a branch that adds a kind afterwards writes one descriptor and one dispatch arm.

---

## Task 8: per-kind registration in finisherd (#230)

**Problem.** `registerMediaKinds` (`apps/finisherd/src/jobs/kinds/media.look.ts:363-392`) registers every media kind from the file of one of them, each behind its own condition on one shared dependency object; the file is 23.7 KB and conflicted in 7 merges, and `apps/finisherd/src/media/wiring.ts` (8) imports six kind modules by name (`:39-44`, `:69`). `apps/finisherd/src/main.ts:203` calls it with a hand-built object.

**Files.** New `apps/finisherd/src/jobs/kinds/media.register.ts` (`registerMediaKinds`, moved); each `apps/finisherd/src/jobs/kinds/media.<kind>.ts` gains `export const register = (registry, deps: MediaKindDeps) => void` holding its own condition; `media.look.ts` loses the function; `main.ts:73` imports from the new file.

**Open design points.**
- *Generated index?* Decided (design review, 2026-11-23): no. The order of registration is the order of today's function and several kinds share derived values (`report`, `onBranch`); `media.register.ts` is a short list of `x.register(registry, deps)` calls, one line per kind, in today's order. It stays hand-written and is not a union file (order matters).
- *`media/wiring.ts`.* Decided (design review, 2026-11-23): out of scope; its imports are services, not a registry, and it is composition, which no D-plan owns.

**Steps.**
- [ ] 1. Pin: `apps/finisherd/test/media-kinds-pin.test.ts`, `registered_media_kinds_pin`: with the dependency sets `{}`, `{proxy}`, `{proxy, svgChecks, templateChecks, shaderCache}` and the full set, the kinds registered into a recording `KindRegistry` (kind, version, in order) equal a literal copy of today's. Passes. Commit `test(finisherd): pin which media kinds register under which dependencies`.
- [ ] 2. Move each condition into its kind's `register`; add `media.register.ts`.
- [ ] 3. The pin passes unchanged. Keep it: it is small, kind-level, and the only test of the conditions.
- [ ] 4. Verify: `pnpm --filter finisherd typecheck`; `pnpm exec vitest run apps/finisherd/test/media-kinds-pin.test.ts apps/finisherd/test/media-look.test.ts`; `pnpm gates`.
- [ ] 5. Commit `refactor(finisherd): each media kind registers itself`.

---

## Task 9: build lists (#230)

**Problem.** `scripts/clippy-allow.json` is one JSON array every crate appends to (7 conflicted merges; read at `scripts/check-clippy-config.mjs:69`). `.github/workflows/ci.yml` (7), `scripts/e2e.mjs` (7) and `Cargo.toml` (3) hold lists inside larger files.

**Files.** New `crates/<crate>/clippy-allow.json` (one per crate that has entries); `scripts/check-clippy-config.mjs` and its test; `scripts/clippy-allow.json` removed.

**Open design points.**
- *`clippy-allow.json`.* Decided (design review, 2026-11-23): one file per crate, paths relative to the crate, found by listing `crates/*/clippy-allow.json`; the messages name the per-crate file.
- *`Cargo.toml` `default-members`.* `members` is already a glob (`Cargo.toml:3`); `default-members` cannot exclude, and 3 conflicts do not justify generating a manifest. Decided (design review, 2026-11-23): stays.
- *`ci.yml`.* Per-crate test lines are checked by `scripts/check-ci-tests.mjs`; a matrix generated from the workspace would hide what CI runs. Decided (design review, 2026-11-23): stays; no `merge=union` (YAML).
- *`scripts/e2e.mjs` scenario list.* Decided (design review, 2026-11-23): Step 1 measures first; split scenarios into `scripts/e2e/<scenario>.mjs` discovered by listing the directory only if the conflicts are in the scenario list and not in shared helpers.

**Steps.**
- [ ] 1. Measure `scripts/e2e.mjs`: for its 7 conflicted merges, list the conflicting hunks (`git merge-tree --write-tree <m>^1 <m>^2` and read the markers). Record the finding in the PR description; act on it only under the rule above.
- [ ] 2. Tests first, `scripts/check-clippy-config.test.mjs`: `per_crate_lists_are_read`, `entry_in_the_wrong_crate_is_reported`, `central_list_is_refused` (the old file's presence is a finding). Run `pnpm test:gates`; the three fail.
- [ ] 3. Implement; split the entries; delete the central file.
- [ ] 4. Verify: `pnpm test:gates`; `pnpm gates`.
- [ ] 5. Commit `build(scripts): per-crate clippy allow lists`.

---

## Task 10: `fin-node` barrel (#230)

**Problem.** `packages/fin-node/index.js` (305 lines, 13 conflicted merges) and `index.d.ts` (600 lines, at the limit, 9) are hand-written; about thirty feature files already sit beside them (`jobhost.js`, `library.js`, `media-proxy.js`, …), but wrappers are still added inline in the barrel. `crates/fin-node/src/lib.rs:99-123` re-exports per feature (7).

**Files.** `packages/fin-node/index.js`, `index.d.ts`; new feature files for whatever is still inline (the list is Step 1's output); `packages/fin-node/package.json` `files` if it lists modules.

**Open design points.**
- *Generated barrel?* Decided (design review, 2026-11-23): no. Once the barrel is only `export * from "./<feature>.js"` lines, sorted, it changes only when a feature file is added. No emitter and no union.
- *`lib.rs`.* Decided (design review, 2026-11-23): stays; each `pub use` is a feature's own line and napi needs the items in the crate root.

**Steps.**
- [ ] 1. Inventory: list every export declared in `index.js`/`index.d.ts` that is not a re-export, grouped by the Rust module it wraps.
- [ ] 2. Pin: `packages/fin-node/test/exports-pin.test.ts`, `export_names_pin`: `Object.keys(await import("../index.js")).sort()` equals a literal copy of today's. Passes. Commit `test(fin-node): pin the export names before splitting the barrel`.
- [ ] 3. Move each group into its feature file (`.js` and `.d.ts`); the barrel becomes re-exports. The pin passes unchanged; keep it (it is the package's public surface, and it changes only when an export is added).
- [ ] 4. Verify: `pnpm exec vitest run packages/fin-node`; `pnpm --filter finisherd typecheck`; `node scripts/check-pack-files.mjs`; `pnpm gates`.
- [ ] 5. Commit `refactor(fin-node): the barrel only re-exports feature files`.

Note for Step 3: the pin in Step 2 is itself a central list; it is acceptable because exports are added far less often than the barrel is edited today. If it conflicts more than twice in the month after landing, replace it with a generated export list under the Task 2 gate.

---

## Review batches

| Batch | Tasks | Ends with |
|---|---|---|
| A (tooling; start now) | 1, 2 | Codex review of `scripts/regen.mjs`, the generator, the gate and `.gitattributes`; then merge |
| B (contracts) | 3, 5, 4a | Codex review; 4b–4f each get a short review as they land |
| C (server) | 6 | Codex review after Step 4, and again after the last Step 5 move |
| D (jobs) | 7, 8 | Codex review |
| E (build and bindings) | 9, 10 | Codex review |

Each review brief: the diff, the pin test and the statement "runtime behaviour is identical; find a difference".

## File ownership

| Task | Creates | Edits |
|---|---|---|
| 1 | `scripts/regen.mjs`, `scripts/regen.test.mjs` | `package.json`, `AGENTS.md` |
| 2 | `scripts/gen-registries.mjs`, `scripts/registries/rpc-methods.mjs`, `scripts/check-registries.mjs`, their tests, `crates/fin-core/src/events/names_rpc_gen.rs` | `crates/fin-core/src/events/names_rpc.rs`, `crates/fin-core/tests/events.rs`, `scripts/gates.mjs`, `scripts/regen.mjs`, `.gitattributes` |
| 3 | `packages/contracts/src/rpc/{rule,media,device,review,models,agent}.ts`, `packages/contracts/src/generated/rpc-index.ts`, `scripts/registries/contract-rpcs.mjs` and test, `rpc-pin.test.ts`, `rpc-pin.json` | `packages/contracts/src/{rpc,scopes,diagnostics,index,media-rpcs,scopes-media,scopes-agent,device-rpcs,review-rpcs,analysis-models}.ts`, `index.test.ts`, `scopes.test.ts`, `.gitattributes` |
| 4 | `packages/contracts/src/rpc/<feature>.ts` | `packages/contracts/src/{rpc,scopes,diagnostics}.ts`, the generated index |
| 5 | `apps/finisherd/test/support/payloads/*.ts` | `apps/finisherd/test/support/payloads.ts` |
| 6 | `apps/finisherd/src/handler-ctx.ts`, `apps/finisherd/src/generated/handlers-index.ts`, the new `*-rpc.ts` modules (`auth/rpc.ts`, `project-rpc.ts`, `project-list-rpc.ts`, `history-rpc.ts`, `media/rpc.ts`, `diagnostics-rpc.ts`, `server-rpc.ts`), `scripts/registries/handlers.mjs` and test | `apps/finisherd/src/handlers.ts`, the fourteen handler modules, `.gitattributes` |
| 7 | `crates/fin-media/src/jobs/kinds_gen.rs`, `crates/fin-core/src/events/names_jobs_gen.rs`, `scripts/registries/media-kinds.mjs` and test | `crates/fin-media/src/jobs/*.rs`, `crates/fin-node/src/jobhost/params.rs`, `crates/fin-workers/src/media/mod.rs`, `crates/fin-core/src/events/names_jobs.rs`, `crates/fin-store/examples/export_schema.rs`, `.gitattributes` |
| 8 | `apps/finisherd/src/jobs/kinds/media.register.ts`, `apps/finisherd/test/media-kinds-pin.test.ts` | `apps/finisherd/src/jobs/kinds/media.*.ts`, `apps/finisherd/src/main.ts` (one import) |
| 9 | `crates/*/clippy-allow.json` | `scripts/check-clippy-config.mjs` and test; removes `scripts/clippy-allow.json` |
| 10 | feature `.js`/`.d.ts` files, `packages/fin-node/test/exports-pin.test.ts` | `packages/fin-node/index.js`, `index.d.ts` |

`.gitattributes`, `scripts/gates.mjs` and `scripts/regen.mjs` are edited by several tasks of this plan, one line each; tasks land in order within a batch, so they do not race.

## Collisions

Checked on 2026-11-23 with `git diff --name-only home/sp4c-edit-breadth...home/<branch>` against the files of "File ownership".

| Stream / plan | Shared files | Sequencing |
|---|---|---|
| P4 `plug-451-artifact-schema` | `packages/core-types/src/generated/index.ts` | none needed; Task 1 makes its merge a regeneration |
| P4 `arch-186-plugin-command-identity`, `arch-313-artifact-kinds` | none today; plugin RPCs later | merge before 4e |
| P3b `p3-425-rows`, `p3-448-pcm-import`, `p3-449-fake-codex-home` | none today | `p3-448-pcm-import` before 4d and before Task 7 if it adds a kind |
| A1 `arch-d40-schema9` | none today; its plan edits `apps/finisherd/src/jobs/kinds/` (hash fill), `crates/fin/src/commands/asset.rs`, generated types | Task 8 after its hash-fill kind lands, or A1 writes the kind in the new form; 4b after its RPC changes |
| L2 7G (`sp7g-*`), 7H (`sp7h-*`), 7E-2 (`sp7e2-*`) | `packages/contracts/src/rpc.ts`, `scopes-agent.ts`, `apps/finisherd/src/handlers.ts`, `agent/rpc.ts`, `payloads.ts`, `names_rpc.rs` (all three have merged tasks that touched these; no open branch does today) | Task 2 and 3 any time; 4f and the `agent` move of Task 6 between their task merges |
| L3 6B-2 (`sp6b2-c-fix`, `sp6b2-w`), `svg-fonts` | `apps/finisherd/src/jobs/kinds/media.look.ts`, `media.previewFrames.ts`, `media.svgCheck.ts`, `scripts/clippy-allow.json`, `Cargo.toml`, `crates/fin/src/output_codes_media.rs` (D51's) | Tasks 7, 8 and 9 after `svg-fonts` and the open `sp6b2-*` branches merge |
| `audio-master`, `beautify-*` | `.github/workflows/ci.yml`, `Cargo.toml` | none (this plan edits neither) |
| AG1, MD1, S1 (branches unknown) | likely `handlers.ts`, `agent/rpc.ts`, `rpc.ts`, `scopes*.ts` (AG1); `fin-media/src/jobs`, `fin-workers/src/media/mod.rs`, `output_codes_media.rs` (MD1); `fin-store`, `export_schema.rs`, `project*` RPCs (S1) | as L2 for AG1; Task 7 around MD1; 4b around S1 |
| W1 `win-followups`, M1 `mac-hook-ready` | none | – |
| `2026-11-23-arch-errors.md` and `2026-11-23-arch-fin-commands.md` (D51, D54) | `scripts/gen-registries.mjs` (one emitter line each), `scripts/regen.mjs`, `.gitattributes`; `names.rs` and `registry.json` are theirs | Batch A lands first; they add emitters after it |
| `2026-11-23-arch-client-gates.md` and `2026-11-23-arch-client-additions.md` (D49, D50) | `packages/contracts/src/rpc.ts`, `scopes.ts`, `project-rpcs.ts`, `diagnostics.ts` (new stream RPCs), `handlers.ts` | Task 3 first, so its new RPCs are written as a feature module (`rpc/client.ts` or `rpc/project.ts`); else 4b after it |
| `2026-11-23-arch-seen-rev.md` (D41), `-arch-subject.md` (D53/D44) | payload fields of existing RPCs in `rpc.ts`; `handlers.ts` | 4c / 4f and the matching Task 6 move after them, or they rebase onto the moved lines |
| `2026-11-23-arch-job-inputs.md` and `2026-11-23-arch-store-seam.md` (D38, D55) | `apps/finisherd/src/main.ts`, `media/wiring.ts`, possibly `handlers.ts` service lookups | Task 6 Step 3 (`handler-ctx.ts`) and that plan must agree who moves the service lookups: whichever starts first owns `handler-ctx.ts`, the other consumes it |
| `2026-11-23-arch-vocabularies.md` (D47, D48) | `packages/core-types` generated files; `export_schema.rs` | none beyond Task 1 |
| `2026-11-21-arch-test-infra.md` | `scripts/gates.mjs` | one line each; no ordering |

## Dependencies

- **Can start now:** Tasks 1, 2, 3, 4a, 5, 9, 10. None waits for 7G, schema 9 or 6F.
- Task 4 needs Task 3; each drain PR waits for the streams in its row.
- Task 6 needs Task 3 (so handler features line up with contract features) and Task 5 (the pin uses the payloads); its `agent` move waits for L2.
- Task 7 needs Task 2; waits for the open L3 branches. Task 8 needs nothing but lands after Task 7 to keep media review in one batch.
- D51 and D54 need Task 2 (the generator and gate). D54's `registry.json` conflicts are already eased by Task 1.

## Spec corrections

1. (Withdrawn, coordinator 2026-11-23.) The error catalogue's source stays in Rust (`2026-11-23-arch-errors.md` Task 1, decision 1: Rust rows, exported as JSON Schema into contracts), which is what arch §4 rule 4 already says; D51's "catalogue in contracts" is the generated output. No rule 4 change.
2. Arch §23 lists the gates but not the command-registry drift gate that exists (`scripts/check-registry.mjs`, `scripts/gates.mjs:25`). Proposed addition to the gates bullet: "command-registry drift, registry-index drift".
3. `apps/finisherd/src/console/exit-codes.ts:2` says the console test reads three Rust files; it reads four (`apps/finisherd/test/console.test.ts:159` includes `output_codes_analysis.rs`). A code comment, for D51 to fix when it replaces the file.
4. Issue #230 says "`.gitattributes` has no `merge=` rules. Fix: … `merge=union` for append-only lists." No hand-written list in the tree is safe for union (see "Design"); the fix as built applies union to generated mirrors only. Proposed: a comment on the issue with that finding when Task 2 lands.

## Owner questions

1. **Timing.** Issue #230 says "Do it last, when the streams are quiet"; this effort ranks it first because it taxes every parallel stream. The measurement shows the open branches touch almost none of these files today.
   1. Start Batches A and B now (tooling, the contract index for already-split features, the drains with no waiting stream); run the moves of Tasks 4, 6 and 7 feature by feature between each stream's merges.
   2. Batch A now, everything else after L2 and L3 land.
   3. As the issue says: all of it last.
   Recommendation: 1 — Batch A changes no source list and removes the two largest conflict sources at once; the per-feature moves need only their own feature to be quiet.

2. **A rule in `AGENTS.md`.** Proposed lines: "A new RPC, job kind, error code or command goes in its feature module; never edit a generated index. After a merge, run `pnpm regen` instead of resolving generated files by hand."
   1. Add both when Tasks 1 and 2 land.
   2. Keep them in the plan and the spec only.
   Recommendation: 1 — agents read `AGENTS.md` first, and the split only pays if new work follows it.

3. **`Cargo.lock` in `pnpm regen --merge`.** Re-resolving the lock mechanically (`cargo update --workspace --offline` on the integration side) is convenient but touches the dependency rules.
   1. Allow it when Task 1 Step 4 shows it adds no version the lock did not already hold; `pnpm check:crate-age` still runs.
   2. Never; the lock is always resolved by hand.
   Recommendation: 1 — it is the same result a careful hand resolution reaches, and the age check stays the gate.

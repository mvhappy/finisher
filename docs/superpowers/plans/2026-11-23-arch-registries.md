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
| Media job kinds (this plan) | `crates/fin-media/src/jobs/kinds/<kind>.rs` (as built; Task 7) | `NAME`, `VERSION`, `ORDER`, `pub const KIND: MediaKind<P>` (the gate's fallback: `fin-media` may not link `fin-jobs`), `impl MediaParams for P` (its `CHECK`), `register_schemas`; optional `WORKER_FEATURE` | `crates/fin-media/src/jobs/kinds_gen.rs`; `crates/fin-node/src/jobhost/media_kinds_gen.rs` (the `KindParams` rows); `crates/fin-core/src/events/names_jobs_gen.rs` |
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

**`merge=union`.** Union keeps both sides' lines and never deletes one. It is safe only where all of these hold: one entry per line, no entry spans lines, order and duplicates do not matter or are repaired by a generator, and a gate compares the file with generated output (so a line a merge resurrects fails loudly and `pnpm regen` repairs it). That is the unordered generated mirrors and indexes of this plan (four files; the ordered `kinds_gen.rs` is not one of them):

```
packages/contracts/src/generated/rpc-index.ts      merge=union
apps/finisherd/src/generated/handlers-index.ts     merge=union
crates/fin-core/src/events/names_rpc_gen.rs        merge=union
crates/fin-core/src/events/names_jobs_gen.rs       merge=union
```

It is NOT safe, and is not set, for:
- any hand-written list (a deletion or rename on one side comes back);
- `apps/finisherd/src/console/exit-codes.ts` and `crates/fin/src/output_codes*.rs` (several codes per line, comments between entries: union duplicates edited lines);
- `packages/contracts/registry.json`, `scripts/clippy-allow.json`, `fin-core.schema.json` and any other JSON (commas and nesting);
- TypeScript or Rust arrays whose last element has no trailing comma, and any multi-line entry (`Rpc.make({...})`, `Command {...}`);
- lists whose order is observable (the `fin` command tables) or that a test requires sorted;
- `Cargo.toml` (the attribute is per file and would also union dependency tables), `Cargo.lock`, `pnpm-lock.yaml`, `.github/workflows/ci.yml`;
- `packages/core-types/src/generated/index.ts` (multi-line declarations; Task 1 regenerates it instead).

Approved for the sibling plans, on the same conditions, and added by this plan's Task 2 (no one else edits `.gitattributes`):

```
crates/fin-core/src/events/names_cli_gen.rs        merge=union
crates/fin-errors/tests/data/classes.txt           merge=union
packages/contracts/registry-ledger.txt             merge=union
```

The two ledgers are append-only, one entry per line, rewritten sorted by their owner's `--write`; union cannot resurrect a line in a file no line ever leaves. That holds only while each has a history check against the merge base (the sibling plans own those checks); a ledger whose lines may change or go (the errors plan's shrinking `untyped.txt`) gets no union.

Decided (design review, 2026-11-23): union for the four files above and these three only; every other generated file is resolved by regeneration (Task 1).

### Registry ownership

So that no two plans rewrite the same file:

| Files | Owner | What the other plan does |
|---|---|---|
| `scripts/gen-registries.mjs`, `scripts/registries/*.mjs` (one emitter per registry), `scripts/check-registries.mjs`, `scripts/regen.mjs`, `.gitattributes` | this plan (Tasks 1, 2) | D51 and D54 each add one emitter file (discovered by directory listing) and edit none of these files; see the integration matrix below |
| `packages/contracts/src/rpc.ts`, `scopes.ts`, `scopes-*.ts`, `*-rpcs.ts`, `stream-rpcs.ts` (`STREAM_RPCS`, out of `diagnostics.ts` since 4a), `index.test.ts` (tag snapshot), `crates/fin-core/src/events/names_rpc.rs` | this plan (Tasks 2–4) | – |
| `apps/finisherd/src/handlers.ts` and the `*rpc.ts` handler modules' export shape | this plan (Task 6) | – |
| `crates/fin-media/src/jobs/mod.rs`, `crates/fin-node/src/jobhost/params.rs` (`MEDIA`), `crates/fin-workers/src/media/mod.rs` (dispatch), `crates/fin-core/src/events/names_jobs.rs`, `apps/finisherd/src/jobs/kinds/media.look.ts` (`registerMediaKinds`) | this plan (Tasks 7, 8) | – |
| `crates/fin/src/output.rs`, `output_codes*.rs`, `apps/finisherd/src/console/exit-codes.ts`, `packages/contracts/src/errors.ts`, the code half of `apps/finisherd/test/console.test.ts` | **D51** | this plan fixes only the module shape (table above) and provides the generator; it edits none of these files |
| `crates/fin/src/registry*.rs`, `registry_rpcs*.rs`, `commands/schema_registry.rs`, `crates/fin/src/main.rs` (`Cmd`), `packages/contracts/registry.json`, `packages/contracts/src/registry.ts`, `crates/fin-core/src/events/names.rs` (`CLI_COMMANDS`, `CLI_FLAGS`), `apps/finisherd/src/agent/command-of.ts` (`RPC_ONLY`) | **D54** | this plan fixes the module shape and rule 4 (`ORDER`); Task 1 regenerates `registry.json` in merges |
| `apps/finisherd/src/main.ts` | cell seams (D38/D55) | Task 8 changes one call (`registerMediaKinds`, line 203) and nothing else |

If D51 or D54 has not started when Batch C opens, its registry stays as it is; this plan does not take it over (a second rewrite of the same tables costs more conflicts than it saves).

Integration matrix (one owner per artefact; agreed with the coordinator, 2026-11-23):

| Artefact | Owning PR | Sibling plans |
|---|---|---|
| `scripts/regen.mjs` (stages, exporter rows for core types, eval, the error catalogue and the command registry, the generated-set inventory, `--merge`, `--lock`) | this plan, Task 1 | add nothing; their exporter rows already exist and are skipped until their crate or script does |
| `scripts/gen-registries.mjs`, `scripts/check-registries.mjs` (`REGISTRIES_DRIFT`) | this plan, Task 2 | add nothing |
| `.gitattributes` (all seven approved union lines) | this plan, Task 2 | add nothing; a different line needs a change to this plan first |
| `scripts/registries/{rpc-methods,contract-rpcs,handlers,media-kinds}.mjs` | this plan, Tasks 2, 3, 6, 7 | – |
| `scripts/registries/error-codes.mjs` (index emitter for `codes/index_gen.rs`) | errors plan, the PR that replaces its hand-written `codes/mod.rs`, after Batch A | exactly this one file under `scripts/` |
| `scripts/registries/fin-commands.mjs` (index emitter for `registry/index_gen.rs`, mirror emitter for `names_cli_gen.rs`) | commands plan, its Task 6, after Batch A | exactly this one file under `scripts/` |
| `errors.json`, `generated/errors.ts`: content and the export example | errors plan | run by `regen.mjs` stage 2(c) and by `scripts/check-generated-types.mjs`' isolated `--out` run, which the errors plan extends with its own `GENERATORS` row |
| `registry.json`, `fin-outputs.json`: content and `scripts/check-registry.mjs` | commands plan | run by `regen.mjs` stage 2(d) |
| History checks: the class ledger (`crates/fin-errors/tests/data/classes.txt`), the name ledger (`packages/contracts/registry-ledger.txt`) | errors plan / commands plan, each under its own gate name | not part of `REGISTRIES_DRIFT`; `regen` rewrites a ledger only through its owner's `--write` |

Review (Codex, 2026-11-23): finding 2 asked this plan to settle the sibling plans' own text (a hand-written-first index in the errors plan, its output split over two generators). Rejected as an edit here because those files are theirs; the matrix above is the binding rule they conform to.

---

## Task 1: one command regenerates every generated file (#230)

**Problem.** The most conflicted code files are generated: `packages/core-types/src/generated/index.ts` (27 merges), `fin-core.schema.json` (18), `Cargo.lock` (17), `packages/contracts/registry.json` (4). Each has its own command (`pnpm --filter @finisher/core-types generate`, `scripts/check-generated-types.mjs:20-22`; `node scripts/check-registry.mjs --write`, `scripts/check-registry.mjs:36`), nothing runs them in order, and a merge leaves conflict markers a person or agent resolves by hand in output nobody should read.

**Files.** New `scripts/regen.mjs`, `scripts/regen.test.mjs`; `package.json` (script `regen`); `AGENTS.md` (one rule line, owner question 2).

**Open design points.**
- *What it runs: the one regeneration order.* Decided (design review, 2026-11-23; binding on the errors and commands plans). Each stage is written to disk before the next starts; a row is skipped when its input does not exist yet.
  0. **Lock** (only with `--lock`): `Cargo.lock`, before any Cargo consumer.
  1. **Source indexes** (`gen-registries.mjs --stage index --write`; file names and text only, nothing imported or compiled): `packages/contracts/src/generated/rpc-index.ts`, `apps/finisherd/src/generated/handlers-index.ts`, `crates/fin-media/src/jobs/kinds_gen.rs`, `crates/fin-core/src/events/names_jobs_gen.rs`, `crates/fin-errors/src/codes/index_gen.rs` (errors plan's emitter), `crates/fin/src/registry/index_gen.rs` (commands plan's emitter).
  2. **Rust exporters**, in this order: (a) core types and JSON Schema, `packages/core-types/scripts/generate.mjs` (`fin-core.schema.json`, `core-types/src/generated/index.ts`, `contracts/src/generated/schemas.ts`); (b) `packages/eval/scripts/generate.mjs`; (c) the error catalogue export, `cargo run --locked -q -p fin-errors --example export_catalogue` (`packages/contracts/errors.json`, `contracts/src/generated/errors.ts`, its class ledger); (d) the `fin` command registry export, `node scripts/check-registry.mjs --write` (`packages/contracts/registry.json`, the commands plan's `fin-outputs.json` and name ledger).
  3. **Mirrors** (`gen-registries.mjs --stage mirror --write`; may import the contracts barrel and read stage 2's JSON): `crates/fin-core/src/events/names_rpc_gen.rs` (from `FinRpcs`), `crates/fin-core/src/events/names_cli_gen.rs` (commands plan's emitter, from `registry.json`).
  4. **Fixpoint check**: stages 1 and 3 are run again without `--write` and must produce no difference (`REGEN_NOT_A_FIXPOINT <path>` otherwise).
  The mirrors of stage 3 are compiled into `fin-core`, which stage 2 builds. That is not a cycle only because **no exporter may read a mirror**: the schema export and `fin schema --registry` are functions of the Rust sources and the stage 1 indexes. Stage 4 proves it on every run, and the bootstrap of `--merge` (below) makes stage 2 compile when a mirror is missing or conflicted. A mirror that an exporter would need (the commands plan's `CLI_FLAGS`, whose source is clap's flags and not `registry.json`) must be exported by stage 2(d) into JSON first and mirrored in stage 3; it is never derived from a build that includes it.
  The exporter rows and their declared outputs are one array in `regen.mjs`, written in Task 1 with all four rows; the sibling plans add no line to it.
- *Inside a merge.* Decided (design review, 2026-11-23): `pnpm regen --merge` refuses while any path outside the generated set is unmerged (`git diff --name-only --diff-filter=U`), because stage 2 compiles the sources. The generated set is not a hand list: it is the union of every exporter's declared outputs and every emitter's outputs, so the sibling plans' files are in it the day their emitter or exporter row exists. Before stage 1 it restores each generated file that is unmerged, missing or carries conflict markers to a **bootstrap**: the `HEAD` version (`git show HEAD:<path>`, valid by construction), or for a file `HEAD` does not have, the emitter's empty form. That is what lets stage 2 compile `fin-core` and `fin` while their mirrors (`names_rpc_gen.rs`, `names_cli_gen.rs`) are not yet regenerated. It then runs the stages, and stages exactly the generated set. It never chooses a side by hand.
- *`Cargo.lock`.* Options: (1) `--merge --lock` takes the integration side of `Cargo.lock`, runs `cargo update --workspace --offline`, then proves at run time that the result holds no package version absent from both parents' locks (Step 4), and runs before any Cargo consumer (stage 0); (2) leave the lock to hand resolution. Recommendation: 1, opt-in. Not decided here: owner question 3; until answered the lock is resolved by hand and `--merge` refuses while `Cargo.lock` is unmerged.

**Steps.**
- [ ] 1. Tests first, `scripts/regen.test.mjs` (fixture repositories built in a temp dir, generators replaced by stub scripts through a `--generators <file>` option, as `scripts/check-registry.mjs` takes `--generator`): `runs_generators_in_order`, `merge_refuses_with_unmerged_sources` (prints `REGEN_SOURCES_UNMERGED` and the paths), `merge_overwrites_and_stages_only_generated_files`, `failing_generator_stops_and_reports`. Run `node --test scripts/regen.test.mjs`; all fail with "Cannot find module regen.mjs".
- [ ] 2. Implement `scripts/regen.mjs`; add `"regen": "node scripts/regen.mjs"` to `package.json`.
- [ ] 3. Replay check: in a scratch worktree, repeat three historical merges in which `packages/core-types/src/generated/index.ts` conflicted (pick them with the method of "Measurement"), resolve the sources as the original merge did (`git checkout <merge> -- <source paths>`), run `pnpm regen --merge`, and confirm `git diff <merge> -- packages/core-types packages/contracts/registry.json` is empty.
- [ ] 4. `Cargo.lock` (`--lock`, off by default, owner question 3): implement the run-time check `lock_adds_no_version` (after the re-resolve, every `(name, version, source)` in the result is in the lock of one of the two parents, `git show :2:Cargo.lock` and `:3:Cargo.lock`; otherwise restore the conflicted file, print `REGEN_LOCK_NEW_VERSION <name> <version>` and leave the lock to hand resolution). Test it in `regen.test.mjs` with a stub resolver that adds a version. A replayed merge is a smoke test only; the check, not the replay, is the guarantee.
- [ ] 5. Spec: record "Design (2026-11-23, #230): generated files are regenerated, never merged by hand; `pnpm regen` runs every generator in order" in arch §23 under the generated-types drift gate.
- [ ] 6. Verify: `node --test scripts/regen.test.mjs`; `pnpm test:gates`; `pnpm regen` on a clean tree leaves `git status` clean; `pnpm gates`.
- [ ] 7. Commit `build(scripts): pnpm regen runs every generator and resolves generated files in a merge`.

**Review fixes (Codex, 2026-11-23).**
- Finding 1 (blocker, holds): the flat generator list ran the Rust exporters before the indexes they compile and let a mirror read a stale index. Replaced by the staged order above (0 lock, 1 source indexes, 2 exporters, 3 mirrors, 4 fixpoint), each stage on disk before the next, with a bootstrap for missing or conflicted generated files. Added tests in `scripts/regen.test.mjs`: `clean_regen_with_missing_indexes`, `changed_feature_list_reaches_the_mirror_in_one_run`, `merge_with_conflicted_generated_dependencies_bootstraps_from_head`, `exporter_reading_a_mirror_fails_the_fixpoint`.
- Finding 7 (holds): the lock step is opt-in, checked at run time against both parents on every use, ordered before every Cargo consumer, and waits for owner question 3; a single replay is no longer the evidence.

---

## Task 2: the registry generator, its gate, and the `RPC_METHODS` mirror (#230)

**Problem.** `crates/fin-core/src/events/names_rpc.rs:22` is a hand-kept, sorted copy of the contract's RPC tags (15 conflicted merges), held equal only by finisherd's tests (`apps/finisherd/test/diagnostics.test.ts:372`, `diagnostics-principals.test.ts:189`). `.gitattributes` has no `merge=` rule. There is no generator to hang a registry index on.

**Files.** New `scripts/gen-registries.mjs`, `scripts/registries/rpc-methods.mjs` (the first emitter), `scripts/check-registries.mjs`, tests for each; new generated `crates/fin-core/src/events/names_rpc_gen.rs`; `crates/fin-core/src/events/names_rpc.rs` (keeps the doc comment and `RPC_METHODS`, takes its entries from the generated file); `scripts/gates.mjs` (one row after `check-registry.mjs`, line 25); `.gitattributes`.

**Open design points.**
- *Emitter interface.* Decided (design review, 2026-11-23; revised in the Task 2 review, 2026-11-23, to the code's interface): an emitter is a file `scripts/registries/<name>.mjs` (discovered by listing that directory, sorted; `*.test.mjs` excluded, so adding a registry adds a file and edits nothing) exporting `{ name, inputs, files, outputs }`: `name` (a string, for messages); `inputs` (the paths it reads, relative to the root; `check-registries.mjs` copies them into its temp root); `files: [{ path, empty, stage: "index" | "mirror" }]` (every output, each with its stage; `empty` is a valid stand-in that `regen --merge` bootstraps from when HEAD lacks the file; one path has one owner; a module-level `stage` is refused); `outputs(root, stage): Promise<Array<{ path, text }>>` (exactly that stage's declared files, nothing else: an output not declared for that stage is `GEN_REGISTRIES_UNDECLARED`). One emitter may declare files of both stages (the commands plan's `fin-commands.mjs`: index `crates/fin/src/registry/index_gen.rs`, mirror `names_cli_gen.rs`). **Imports:** an emitter module statically imports only `node:` builtins; repository code (the contracts barrel, an exported JSON's reader) is loaded only by a dynamic `import()` inside `outputs(root, "mirror")`. While the modules load (every run, `--list` included) and while the index stage runs, any other resolution from an emitter module is refused, `GEN_REGISTRIES_INDEX_IMPORT <emitter> <specifier>` (a resolve hook, `module.registerHooks`, so computed `import()` and `createRequire` are caught and a conflicted barrel is never read). An index file is made from file names and file text only. CLI: `gen-registries.mjs --stage index|mirror --write` writes that stage's changed outputs before returning (outputs are never collected across stages); without `--write` it is a check, `GEN_REGISTRIES_STALE <path>` and exit 1; `--list --stage <s>` prints that stage's `[{ path, empty }]` and runs no `outputs`. `--root` defaults to the repository holding the script (not the cwd); no emitter in `scripts/registries/` is `GEN_REGISTRIES_NO_EMITTERS`. `check-registries.mjs` runs both stages in order into a temp copy of the inputs (the `--out` pattern of `scripts/check-generated-types.mjs:17-38`), compares with the committed files and reports `REGISTRIES_DRIFT: <path> differs; run pnpm regen`. Sibling history checks keep their own names and scripts (the errors plan's class ledger, the commands plan's name ledger); this gate checks drift only.
- *Source of the tags.* Decided (design review, 2026-11-23): the emitter imports `packages/contracts/src/index.ts` under Node's type stripping (the way finisherd itself runs) and reads `FinRpcs.requests.keys()`. Rule 4 of arch §4 makes the Effect contract the definition of the RPC list, so the Rust table is the mirror.
- *Shape of the Rust output.* Decided (design review, 2026-11-23): `names_rpc_gen.rs` is `pub(super) const RPC_METHOD_NAMES: &[&str] = &[` followed by one `"tag",` per line, sorted, and `];`; `names_rpc.rs` passes it to `NameTable::new`, so the compile-time name check (`names.rs:26`) still runs.
- *Does the finisherd drift test stay?* Decided (design review, 2026-11-23): yes, both tests stay; they now prove the generator, at no cost.

**Steps.**
- [ ] 1. Pin: in `crates/fin-core/tests/events.rs` add `rpc_methods_pin` comparing `names::RPC_METHODS.entries()` with a literal copy of today's list (taken from `names_rpc.rs`). Run `cargo test -p fin-core --test events rpc_methods_pin`; it passes. Commit `test(fin-core): pin RPC_METHODS before generating it`.
- [ ] 2. Tests first: `scripts/gen-registries.test.mjs` (`emits_sorted_one_per_line`, `output_is_stable_across_runs`, `unknown_flag_is_usage_error`, `emitters_are_discovered_by_directory_listing`, `index_stage_is_written_before_the_mirror_stage_runs` (a stub mirror emitter reads the file a stub index emitter writes and must see the new text), `mirror_emitter_fails_cleanly_when_its_input_is_missing`) and `scripts/check-registries.test.mjs` (`clean_tree_passes`, `edited_generated_file_reports_drift`, `missing_generated_file_reports_drift`), each against a fixture root with a stub emitter. Run `pnpm test:gates`; they fail with "Cannot find module".
- [ ] 3. Implement the generator, the emitter and the gate; generate `names_rpc_gen.rs`; rewrite `names_rpc.rs` to use it. `rpc_methods_pin` still passes with no change to the test.
- [ ] 4. Add the gate row to `scripts/gates.mjs`; `scripts/regen.mjs` calls the generator once per stage (stages 1 and 3 of the order in Task 1).
- [ ] 5. `.gitattributes`: add every line of the approved list in "Design" (this plan's four files and the three sibling files; a pattern for a path that does not exist yet is inert), each group with a comment naming the gate that makes it safe. Check: in a scratch worktree, two branches each add one tag to a contract feature and regenerate; merging them leaves no conflict in the generated file, and `node scripts/check-registries.mjs` passes or names the file (then `pnpm regen` fixes it).
- [ ] 6. Delete `rpc_methods_pin` (the gate and the finisherd drift tests replace it).
- [ ] 7. Spec: record "Design (2026-11-23, #230): a registry is a directory of feature modules and a generated index; rules 1–7" in arch §7 (Rust / TypeScript boundary), and "registry drift" in the gate list of arch §23.
- [ ] 8. Verify: `pnpm test:gates`; `cargo test -p fin-core --test events`; `pnpm exec vitest run apps/finisherd/test/diagnostics.test.ts apps/finisherd/test/diagnostics-principals.test.ts`; `pnpm gates`.
- [ ] 9. Commit `build(scripts): generate fin-core's RPC_METHODS from the contract, with a drift gate`.

**Review fixes (Codex, 2026-11-23).**
- Finding 1: emitters declare a stage; an index emitter imports nothing; stages are written separately (the tests added to Step 2).
- Finding 2 (blocker, holds): one integration matrix ("Registry ownership"); emitters are discovered by directory listing so the sibling plans add one file and edit nothing of this plan's; `.gitattributes` carries the three sibling lines from this task on, and drift and history checks keep separate names.

---

## Task 3: contract feature modules and a generated index (#230)

**Problem.** `FinRpcs` is one `RpcGroup.make` call with 132 inline `Rpc.make` entries and four spreads (`packages/contracts/src/rpc.ts:382-582`); `RPC_SCOPES` is one object with three spreads (`scopes.ts:228`, `:306`, `:409`, `:444`); `STREAM_RPCS` is a third list (`diagnostics.ts:21`); the tag snapshot is a fourth (`index.test.ts:35-224`). A feature that is already split still keeps its RPCs and its rules in two files (`media-rpcs.ts:13` and `scopes-media.ts`), and both central files still take a line per feature. `rpc.ts` is at 582 lines and `scopes.ts` at 445.

**Files.** New `packages/contracts/src/rpc/{media,device,review,models}.ts` (moved from `media-rpcs.ts`, `scopes-media.ts`, `device-rpcs.ts`, `review-rpcs.ts`, the `MODEL_RPCS`/`MODEL_RULES` parts of `analysis-models.ts`; none of these imports a value from `rpc.ts` today, so the move adds no cycle); new `packages/contracts/src/rpc/rule.ts` (the rule types, moved out of `scopes.ts` so feature modules import no value from it); new generated `packages/contracts/src/generated/rpc-index.ts`; new `scripts/registries/contract-rpcs.mjs`; edits to `rpc.ts`, `scopes.ts`, `diagnostics.ts`, `index.ts`, `index.test.ts`, `scopes.test.ts`.

**Open design points.**
- *Rule typing.* Today `RuleOf<T>` is defined through `FinRpcs` (`scopes.ts:133-136`), which is why `scopes-media.ts` may import only types from `scopes.ts`. Decided (design review, 2026-11-23): `rule.ts` defines `RuleFor<R extends Rpc.Any>` over one RPC's payload and `RulesFor<L extends ReadonlyArray<Rpc.Any>> = { readonly [R in L[number] as R["_tag"]]: RuleFor<R> }`; `RuleOf<T>` in `scopes.ts` becomes an alias through `FinRpcs`, so no caller changes.
- *Moving at once or in steps.* Options: (1) the generated index composes the inline legacy lists and the feature modules, and Task 4 drains the inline lists feature by feature; (2) move all 132 entries in one PR. Recommendation: 1; it conflicts with nothing a running stream is doing, where option 2 conflicts with every branch that adds an RPC. Decided (design review, 2026-11-23): 1.
- *Agent rules.* `AGENT_RPC_SCOPES` is typed over every `agent.*` tag (`scopes-agent.ts:24-26`) while the `agent.*` RPCs are still inline in `rpc.ts`, so a `rpc/agent.ts` whose `RULES` is `RulesFor<typeof RPCS>` cannot exist before its RPCs move. Decided (design review, 2026-11-23): Task 3 leaves `scopes-agent.ts` and its spread (`scopes.ts:409`) as they are; PR 4f moves the agent RPCs and their rules together.
- *Order.* `FinRpcs.requests` is a map and every consumer sorts it (`apps/finisherd/src/handlers.ts:84`); `RPC_SCOPES` is read by key. Decided (design review, 2026-11-23): order is not observable; the index sorts features by name, and the pin compares sorted tags and the per-tag rule.
- *The tag snapshot.* Options: (1) `index.test.ts` compares `FinRpcs` with the generated `names_rpc_gen.rs` list read from disk, so the reviewable list is the generated mirror and a new RPC edits no test; (2) keep the hand list. Recommendation: 1; a removed tag still shows as a deleted line in review. Decided (design review, 2026-11-23): 1, in the last step of this task, after the pin has held through the move.

**Steps.**
- [ ] 1. Pin, inside this PR only, in a new `packages/contracts/src/rpc-pin.test.ts`, for the tags of the four groups being moved (not the whole contract): `moved_tags_pin` (sorted), `moved_rules_pin` (per tag: `scopes`, `resolve`, `writes`, and the source text of `escalate` and of any other function field), `moved_streams_pin`; the fixture `rpc-pin.json` is written from the unchanged base by the test itself under `UPDATE_PIN=1`. Run `pnpm exec vitest run packages/contracts/src/rpc-pin.test.ts`; it passes. Commit `test(contracts): pin the split groups' tags, rules and streams before moving them`.
- [ ] 2. Tests first: `scripts/registries/contract-rpcs.test.mjs` (`index_imports_every_module_sorted`, `module_without_RPCS_export_is_reported`, `adding_a_module_changes_only_the_index`). Run; they fail with "Cannot find module".
- [ ] 3. Add `rpc/rule.ts`; move the four split features (media, device, review, models) into `rpc/<feature>.ts` exporting `RPCS`, `RULES`, `STREAMS`; keep the old file names as one-line re-exports where other packages import them (`MEDIA_RPCS`, `DEVICE_RPCS`, `REVIEW_RPCS` are imported by `scopes.test.ts:3-5`).
- [ ] 3a. Cold-import test, permanent, `packages/contracts/src/cold-import.test.ts`: `barrel_loads_in_a_fresh_process` and `each_feature_module_loads_first` spawn `node -e "await import(<path>)"` for `src/index.ts` and for every `src/rpc/*.ts` in turn (each as the first module loaded) and expect exit 0; plus `server_entry_imports` for `apps/finisherd/src/handlers.ts`. They catch an initialisation cycle that vitest's shared module graph can hide. The generator's own import (Task 2's mirror emitter) is the third entry point and is exercised by `pnpm regen`.
- [ ] 4. Implement the emitter; generate `rpc-index.ts` exporting `FEATURE_RPCS`, `FEATURE_RULES`, `FEATURE_STREAMS`. In `rpc.ts` replace the four spreads with `...FEATURE_RPCS`; in `scopes.ts` the media and model spreads (`:306`, `:444`) with `...FEATURE_RULES` (the agent spread, `:409`, stays until PR 4f); in `diagnostics.ts` append `...FEATURE_STREAMS` and remove the streams the five features own.
- [ ] 5. Run the pin, `pnpm exec vitest run packages/contracts`, `node scripts/check-typecheck.mjs`; all pass with no change to the pin.
- [ ] 6. Replace the hand snapshot in `index.test.ts:35-224` with the comparison against `names_rpc_gen.rs`.
- [ ] 7. Spec: record "Design (2026-11-23, #230): a contract feature module declares its RPCs, their rules and its streams together" in sub-project 5 spec, the section that defines `RPC_SCOPES` (find it with `grep -n RPC_SCOPES docs/specs/2026-11-07-sub-project-5-control-plane-design.md`).
- [ ] 8. Verify: `pnpm exec vitest run packages/contracts`; `pnpm exec vitest run apps/finisherd/test/chain.test.ts apps/finisherd/test/diagnostics.test.ts apps/finisherd/test/agent-command-of.test.ts`; `pnpm gates`.
- [ ] 9. Commit `refactor(contracts): feature modules for the split RPC groups, with a generated index`.

**Review fixes (Codex, 2026-11-23).**
- Finding 3 (blocker, holds for Task 4; checked: `media-rpcs.ts`, `device-rpcs.ts` and `review-rpcs.ts` import no value from `rpc.ts`, so this task adds no cycle): the cold-import tests of Step 3a guard it from here on, and `rpc/agent.ts` is no longer created here, because `AGENT_RPC_SCOPES` covers tags whose RPCs are still inline.
- Finding 4 (holds): the pin covers only the moved groups and lives inside the PR.

The pin is deleted in this PR's last commit. Task 4's PRs each carry their own, scoped to the tags they move: a repository-wide literal snapshot kept across several PRs would have to change with every RPC a concurrent stream lands, which is the conflict this plan removes.

---

## Task 4: drain the inline RPCs and rules, one feature per PR (#230)

**Problem.** After Task 3, 132 RPCs (`rpc.ts:383-578`) and their rules (`scopes.ts:229-443`) are still inline, so a new `auth.*`, `project.*`, `history.*`, `jobs.*`, `library.*`, `plugins.*` or `agent.*` RPC still edits both central files.

**Files, per PR.** One new `packages/contracts/src/rpc/<feature>.ts`; a leaf module for the feature's schemas (Step 0); deletions in `rpc.ts`, `scopes.ts`, `stream-rpcs.ts`; the regenerated index. **A feature module never imports a value from `rpc.ts`, `scopes.ts` or the barrel**: `rpc.ts` imports the generated index, which imports the feature module, and `rpc.ts` initialises its schemas (`ProjectCreatePayload`, `rpc.ts:244`) before `FinRpcs` (`:382`), so a feature calling `Rpc.make` on a value imported back from `rpc.ts` would read an uninitialised binding at load.

**Order and when "streams are quiet" is required.** A drain PR conflicts only with a branch that adds or edits an RPC of the same feature while it is open; the fix on that branch is to move its line into the new file. So each feature needs only its own streams to be between merges, not the whole repository:

| PR | Feature (tag prefix) | Wait for |
|---|---|---|
| 4a | `server`, `auth`, `console`, `diagnostics` | nothing (no running stream adds these) |
| 4b | `project`, `snapshot`, `tx`, `ops`, `patches`, `asset`, `fonts` | A1 schema 9 (`arch-d40-schema9`) if it adds or changes an `asset.*` or `project.*` RPC; `2026-11-23-arch-client-gates.md` and `2026-11-23-arch-client-additions.md` (D50: `project.list`, patch stream, presence) |
| 4c | `history`, `branch` | `2026-11-23-arch-seen-rev.md` (D41) if it changes history payloads |
| 4d | `jobs`, `library` | P3b (`p3-448-pcm-import`) merged |
| 4e | `plugins`, `registry` | P4 (`plug-451-artifact-schema`, `arch-186-plugin-command-identity`, `arch-313-artifact-kinds`) merged. As built: `arch-186` is a plan change only (no contract change), so 4e went first; one module, `rpc/plugins.ts` |
| 4f | `agent` (every `agent.*` RPC, including `agent.rules.*`, `agent.hooks.list` and `agent.savedPrompt.*`, and all of `scopes-agent.ts`, in one PR, or two PRs each moving a named set of tags with exactly their rules), `training`. As built: one PR; `scopes-agent.ts` is deleted, so a later task that names it edits `rpc/agent.ts` | 7G, 7H and 7E-2 between task merges; `2026-11-23-arch-subject.md` (D53/D44) |

The exact prefix list per PR comes from `[...FinRpcs.requests.keys()]` grouped by first segment when the PR starts.

**Steps (each PR).**
- [ ] 0. Leaf move (its own commit, no behaviour change): move the feature's payload and answer schemas out of `rpc.ts` into a leaf module that imports nothing from `rpc.ts`, `scopes.ts` or the generated index (the feature's domain file where one exists, else `packages/contracts/src/rpc/<feature>.schemas.ts`); `rpc.ts` re-exports them, so every importer and the barrel's exports are unchanged. Commit `refactor(contracts): <feature> payload schemas in a leaf module`.
- [ ] 1. Pin, inside this PR only: `rpc-pin.test.ts` for the tags being moved (their sorted names, each rule's `scopes`, `resolve`, `writes` and function sources, and which are streams), written from the PR's base with `UPDATE_PIN=1`. Test first for an addition to an existing module or a new one alike: `moved_tags_come_from_the_feature_module` (each pinned tag is in `rpc/<feature>.ts`'s `RPCS`) fails because they are still inline. Discovery itself is tested on a fixture directory (Task 3 Step 2), not on the real feature list.
- [ ] 2. Move the feature's `Rpc.make` entries, rules and streams into `rpc/<feature>.ts`; `pnpm regen`.
- [ ] 3. Run the pin (unchanged), `pnpm exec vitest run packages/contracts`, `node scripts/check-typecheck.mjs`.
- [ ] 4. Verify: `pnpm exec vitest run apps/finisherd/test/chain.test.ts`; `pnpm gates`.
- [ ] 5. Commit `refactor(contracts): move the <feature> RPCs into their feature module`.

**Review fixes (Codex, 2026-11-23).**
- Finding 3: Step 0 moves a feature's schemas to a leaf module before its RPCs move, with the barrel's exports preserved; a feature module imports no value from `rpc.ts`; Task 3's cold-import tests run in every drain PR; the agent RPCs and rules move together in 4f.
- Finding 4: no pin spans PRs; the red test checks the tags actually moved, for a new module or an addition to an existing one; discovery is tested on a fixture.
- [x] Last PR only: delete the one-line re-export shims nobody imports; `FinRpcs` becomes `RpcGroup.make(...FEATURE_RPCS)`. As built (4e): no shim was left unused; `INLINE_RPCS` stays empty until `index.test.ts` drops its import (#677).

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
- [ ] 1. Pin, inside this PR only: `apps/finisherd/test/handlers-pin.test.ts`, `every_tag_answers_as_on_the_base`: build `HandlersLive` as `apps/finisherd/test/chain.test.ts` does and, for every tag of `FinRpcs`, send its `SAMPLE_PAYLOADS` entry with no credential; the outcome per tag (the error code, or `ok` for the public RPCs `server.hello` and `auth.prove`, `scopes.ts:229-230`) equals a JSON fixture written from the unchanged base by the same test with `UPDATE_PIN=1`. Passes. The existing behaviour suites (`chain.test.ts` and each feature's own tests) stay untouched and are the behaviour proof for guarded handlers. Commit `test(finisherd): pin every RPC's unauthenticated outcome before moving the handlers`. The pin is deleted in the PR's last commit.
- [ ] 2. Tests first: `scripts/registries/handlers.test.mjs` (`index_imports_every_exporting_module_sorted`, `rpc_named_file_without_the_export_is_ignored`). Fail with "Cannot find module".
- [ ] 2a. Tests first, permanent, `apps/finisherd/test/handlers-assembly.test.ts`: `handler_tags_are_disjoint_and_complete` (the generated index exports `HANDLER_MODULES`, a list of `[path, rpcHandlers]`; the keys of each module's table, taken before any spread, are pairwise disjoint and their union is exactly `FinRpcs`' tags) and `duplicate_tag_is_refused` (two stub modules with one tag in common make `assembleHandlers` throw, naming the tag and both paths). They fail: `HANDLER_MODULES` and `assembleHandlers` do not exist. `handlers.ts` calls `assembleHandlers(HANDLER_MODULES, ctx)`, never an object spread, so a duplicate cannot hide before `FinRpcs.toLayer`.
- [ ] 3. Add `handler-ctx.ts`: move the service lookups and the helper closures out of `handlers.ts` unchanged. `handlers.ts` builds the context and keeps its inline handlers. Run the finisherd suite. Commit `refactor(finisherd): one HandlerCtx for the RPC handlers`.
- [ ] 4. Add `rpcHandlers` to the fourteen existing modules; implement the emitter; `handlers.ts` calls `assembleHandlers(HANDLER_MODULES, ctx)` in place of the fourteen spreads. Suite and pin pass. Commit `refactor(finisherd): generated index of the handler modules`.
- [ ] 5. Move the inline handlers out by feature, one commit each (`auth`, `server`, `project`, `history`, `media`, `diagnostics`), each followed by `pnpm regen` and the suite.
- [ ] 6. Delete the Step 1 pin and its fixture. `handlers.ts` is now the context call and `FinRpcs.toLayer(assembleHandlers(HANDLER_MODULES, ctx))`; confirm it is under 150 lines.
- [ ] 7. Spec: record "Design (2026-11-23, #230): a handler module exports `rpcHandlers(ctx)`; `handlers.ts` holds no handler" in sub-project 5 spec, beside the middleware chain (`grep -n withChain docs/specs/2026-11-07-sub-project-5-control-plane-design.md`).
- [ ] 8. Verify: `pnpm --filter finisherd typecheck`; `pnpm exec vitest run apps/finisherd`; `node scripts/e2e.mjs basic auth`; `pnpm gates`.

**Review fixes (Codex, 2026-11-23).**
- Finding 5 (blocker, holds: `server.hello` and `auth.prove` are `public`, `scopes.ts:229-230`, so "every tag answers `UNAUTHENTICATED`" was false on the current tree, and an object spread hides a duplicate key): the pin records each tag's outcome from the base; ownership is checked per module before assembly; `assembleHandlers` refuses a duplicate, with a negative test.
- Finding 7: sequenced after `sp7g-f21-plan-reach`.

**Quiet requirement.** The task starts only after `sp7g-f21-plan-reach` has merged (it edits `handlers.ts` and `plugins/host/command-rpc.ts`). Steps 3 and 5 move code that many branches edit. Run Step 3 and Step 4 as one PR merged within a day; run each Step 5 move when the feature's stream is between merges (the table of Task 4 applies). A branch that conflicts resolves by re-applying its handler edit in the feature module.

---

## Task 7: one descriptor per media job kind (#230)

**Problem.** A media job kind is declared five times in Rust: the module, re-export and doc list of `crates/fin-media/src/jobs/mod.rs:22-58` (8 conflicted merges); a `KindParams` row and often a `validate_*` function in `crates/fin-node/src/jobhost/params.rs:46` (9); a module line and a dispatch arm in `crates/fin-workers/src/media/mod.rs:300-323` (10); an entry of `JOB_KINDS` in `crates/fin-core/src/events/names_jobs.rs:15` (6); and its params and result roots in `crates/fin-store/examples/export_schema.rs:105` onwards (13). The kind name and version are string and integer literals in three of them (`("media.look", 1)`).

**Files.** `crates/fin-media/src/jobs/<kind>.rs` (each gains `pub const KIND: fin_jobs::KindParams` and, where it has one, its `validate` function moved from `params.rs`); new generated `crates/fin-media/src/jobs/kinds_gen.rs` (`pub const MEDIA_KINDS: &[KindParams]` and `pub fn schema_roots(g: &mut SchemaGenerator)`); new generated `crates/fin-core/src/events/names_jobs_gen.rs`; new `scripts/registries/media-kinds.mjs`; edits to `crates/fin-node/src/jobhost/params.rs` (`MEDIA` becomes `fin_media::jobs::MEDIA_KINDS`), `crates/fin-workers/src/media/mod.rs`, `names_jobs.rs`, `export_schema.rs`.

**Open design points.**
- *Can `fin-media` hold `KindParams`?* `KindParams` is `fin_jobs`' (`params.rs:4`); `fin_library::params::PARAMS` already holds its family's rows in its own crate (`params.rs:17`). First step of the task: confirm `fin-media` may depend on `fin-jobs` under `scripts/check-crate-deps.mjs` (run it with the edge added). If the gate refuses the edge, the descriptor is a `fin-media` type of the same four fields and `params.rs` converts. Decided (design review, 2026-11-23): follow the gate. `fin-media` also builds for `wasm32-unknown-unknown` (`scripts/gates.mjs:68`): before adding the edge, run `cargo tree -p fin-media --target wasm32-unknown-unknown -e normal` with it and confirm `fin-jobs` brings nothing that fails that build (`cargo build -q -p fin-media -p fin-container --target wasm32-unknown-unknown`); if it does, the same fallback applies.
- *Worker dispatch.* The arms take different arguments (`&mut self.state`, `self.warm`, none; `mod.rs:300-323`). Options: (1) keep the `match`, but match on each module's constants (`(look::KIND.kind, look::KIND.version)`), so a kind's name and version exist once and a version bump edits one file; (2) a generated dispatch table with a uniform `fn(job, ctx, &mut MediaFamily)` signature. Recommendation: 1 now; option 2 changes every `run` signature in a crate five streams are editing, for a file with 10 conflicts. Decided (design review, 2026-11-23): 1; the module and arm lines stay hand-written and the test below keeps them complete.
- *`JOB_KINDS` mirror.* The table also holds the `test.*`, `library.*` and plugin kinds (`names_jobs.rs:15`). Decided (design review, 2026-11-23): the emitter writes only the `media.*` entries to `names_jobs_gen.rs` by reading the `kind: "<name>"` line of each descriptor (a fixed, one-line form the emitter requires and reports when absent: `MEDIA_KIND_FORM <path>`); `JOB_KINDS` concatenates the hand-kept other families with the generated part through a `const` helper, or, if `const` concatenation costs more than a line, the generated file holds the whole table with the non-media entries copied from a `names_jobs_static.txt` list. Pick in Step 3; the pin decides nothing either way.
- *Build-specific membership.* The four consumers do not hold the same set: `params.rs` lists `media.testMatteProducer` in `MEDIA` with no `cfg` (`:142-147`); the worker dispatches `escape::KIND`, `render_probe::KIND` and the matte producer under its own test overlay (`mod.rs:307-318`); `fin-media` has only a `testing` feature (`crates/fin-media/Cargo.toml:13`) and no `test-hooks`. A comment copied into a generated file cannot carry a Cargo feature. Decided (design review, 2026-11-23): the generated table holds exactly the kinds every build has; a kind that exists only under one crate's feature stays a hand-written row in that crate, under that crate's own `cfg`, appended to the generated table there. Step 1 inventories the four sets (node params with and without `test-hooks`; worker dispatch with and without its test feature; `JOB_KINDS`; the schema roots) into a table in the PR, and each has its own pin.

**Steps.**
- [ ] 1. Pin: `crates/fin-node/tests/kinds_pin.rs` (or a `#[cfg(test)]` module of `params.rs` if `job_kind_versions` is not reachable from an integration test), `job_kind_versions_pin`: the `(kind, version)` list, in order, equals a literal copy of today's, once with and once without `test-hooks`; and `crates/fin-core/tests/events.rs` `job_kinds_pin` for `JOB_KINDS.entries()`. Also save today's `packages/core-types/schema/fin-core.schema.json` as the schema pin (Step 5 compares with `git diff`). Both tests pass. Commit `test(fin-node): pin the job kinds and versions before moving their descriptors`.
- [ ] 2. Tests first: `scripts/registries/media-kinds.test.mjs` (`lists_every_kind_module_sorted_by_name_then_pin_order`, `descriptor_without_one_line_kind_is_reported`, `feature_only_kind_is_not_in_the_generated_table`); and `undispatched_kind_is_reported` (the emitter reads `crates/fin-workers/src/media/mod.rs` and reports `MEDIA_KIND_UNDISPATCHED <kind>` when no arm names `<module>::KIND`; membership is asserted directly, since several kinds accept empty params). Run; the script tests fail with "Cannot find module".
- [ ] 3. Add `KIND` to each `fin-media/src/jobs/<kind>.rs`; move the `validate_*` functions beside them; implement the emitter; generate `kinds_gen.rs` and `names_jobs_gen.rs`.
- [ ] 4. `params.rs` uses `MEDIA_KINDS`; `mod.rs` matches on the constants; `export_schema.rs` calls `fin_media::jobs::schema_roots(&mut g)` in place of its media lines.
- [ ] 5. The order of `job_kind_versions` is observable (`jobKindVersions()` in `packages/fin-node/index.js:5`): if sorting by name changes it, the emitter takes the order from each descriptor's `ORDER` (rule 4) set to reproduce today's. Both pins pass unchanged; `pnpm regen` leaves `fin-core.schema.json` and `generated/index.ts` byte-identical (`git diff --exit-code packages/core-types`).
- [ ] 6. Delete the two pins; add the `merge=union` line for `names_jobs_gen.rs` only (a sorted set). `kinds_gen.rs` is ordered and gets no union: a conflict in it is resolved by `pnpm regen --merge`.
- [ ] 7. Spec: record "Design (2026-11-23, #230): a media job kind is declared once, as a `KIND` descriptor in `fin-media`" in sub-project 6 spec §3.3 (job kinds; confirm the section number with `grep -n 'media.look' docs/specs/2026-11-07-sub-project-6-media-engine-design.md | head`).
- [ ] 8. Verify: `cargo test -p fin-media -p fin-core`; `cargo test -p fin-node --features test-hooks`; `cargo test -p fin-workers --test media_look`; `pnpm exec vitest run packages/fin-node/test/jobhost.test.ts`; `pnpm gates` (includes `check-crate-deps`, `check-generated-types`, `check-registries`).
- [ ] 9. Commit `refactor(fin-media): one descriptor per media job kind, with generated kind tables`.

**Review fixes (Codex, 2026-11-23).**
- Finding 6 (holds: `params.rs:142-147` lists the test matte producer with no `cfg`, the worker's test arms are its own overlay, `fin-media` has no `test-hooks` feature): the four consumer sets are inventoried and pinned separately; a feature-only kind stays a hand-written row in the crate that owns the feature; the copied `cfg` comment is dropped; the WASM build of `fin-media` is traced before the `fin-jobs` edge; dispatch membership is asserted directly by the emitter instead of an empty-params probe; `kinds_gen.rs` gets no union.

**As built (2026-11-26, `xcut-t7-media-kinds`).**
- `check-crate-deps` refused the `fin-media` → `fin-jobs` edge (fin-wasm and fin-audio would reach it), so the fallback holds: a descriptor `crates/fin-media/src/jobs/kinds/<kind>.rs` (file named for the kind: `media.probeDeep` is `probe_deep.rs`) has `pub const KIND: MediaKind<P>`, and `P` implements `MediaParams`, whose `CHECK` holds the checks the `validate_*` functions of `params.rs` made. fin-node turns each into a `KindParams` row (`media(&k::<kind>::KIND)`, one generic `validate_media::<P>`) in the generated `crates/fin-node/src/jobhost/media_kinds_gen.rs`. Separate descriptor files, not a `KIND` in each types module: two modules hold two kinds, and a `KIND` in every glob-re-exported module trips `ambiguous_glob_reexports`.
- One-line form: `pub const NAME: &str = "media.<name>";`, `VERSION`, `ORDER` (steps of 10 reproducing today's `jobKindVersions` order), `KIND`, `pub fn register_schemas(g: &mut SchemaGenerator)`; else `MEDIA_KIND_FORM`, also for a file named for another kind. `NAME` and `VERSION` are separate constants because a match pattern cannot read `KIND.kind`.
- The worker's hello lines and arms stay hand-written and name the constants: `KindVersion::new(k::<kind>::NAME, k::<kind>::VERSION)` and `(k::<kind>::NAME, k::<kind>::VERSION) =>`. The emitter reports a missing arm (`MEDIA_KIND_UNDISPATCHED`) or hello line (`MEDIA_KIND_UNLISTED`), ignoring commented-out lines; a `"media.…"` literal in either (`MEDIA_KIND_LITERAL`: a kind with no descriptor); a `cfg` on a descriptor item, multi-line attributes included, or on a worker line unless the descriptor names its `WORKER_FEATURE` and the line carries exactly that feature's `cfg` (`MEDIA_KIND_CFG`; `media.testMatteProducer` is the one such kind).
- `JOB_KINDS` is the hand-kept `OTHER_JOB_KINDS` joined with the generated `MEDIA_JOB_KINDS` by a `const fn`; `export_schema.rs` calls `fin_media::jobs::kinds::schema_roots`. `kinds_gen.rs` and `media_kinds_gen.rs` are ordered (no union).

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

**As built (2026-11-26, `xcut-t8-media-register`).**
- `registerMediaKinds` moved from `media.look.ts` to `media.register.ts`; its caller is `apps/finisherd/src/server-kinds.ts` (`serverKinds`), so `main.ts` is untouched. Each kind module exports `register: MediaKindRegister` (`(registry, deps: MediaKindDeps) => void`, declared beside `MediaKindDeps` in `media.look.ts`; kind modules import it as a type only, so no runtime import cycle) holding its condition; `media.shaderCache`, which has no kind module, registers from `media/shader-cache.ts` (`registerShaderCacheKind`); `media.matteEncode.ts` holds two kinds and two registrars (`register`, `registerTestMatteProducer`, the latter in test builds only).
- The family and its #238 `onCall` (`templateSizeOnCall`, keyed by `media.look` and `media.previewFrames`) stay in `registerMediaFamily` (`media.look.ts`), which `media.register.ts` calls first: a family has one `onCall`, so it cannot be split per kind.
- The pin (`media-kinds-pin.test.ts`) records each kind as `kind@version` in order and the family with its optional hooks (`warmReads`, `spawnExtras`, `onCall`), under `{}`, `{proxy}`, `{shaderCache}`, `{svgChecks}`, `{proxy, svgChecks, templateChecks, shaderCache}`, the full set, `{templateChecks, templateJobs}`, `{templateJobs}`, `{onBranch}`, `{proxy, onBranch}`, `{onBranch, every matte read}` and `{onBranch, the matte reads but resolveBranch}`. What `media.render` and `media.previewFrames` are handed is pinned too (`renderKindDeps`, `previewFramesKindDeps`), and a `RenderKindDeps` field `MediaKindDeps` also names but `renderKindDeps` drops is a compile error.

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

**As built (2026-11-26, `xcut-t9-build-lists`).**
- Step 1: replaying every merge reachable from `home/sp4c-edit-breadth` whose two sides both changed `scripts/e2e.mjs` found the 7 conflicted merges (2026-11-08 to 2026-11-14: `1fb6c4927`, `6614de826`, `cf70f5939`, `09d6e70a9`, `618807b5a`, `a922802d6`, `780d0d38b`). All 25 hunks were in the scenario list: the `Usage` line (7 merges of 7), the `SCENARIOS` map (7), the scenario's `import` (5), its paragraph in the head comment (4) and its `names.includes` build line (2); none in a shared helper. The scenario bodies were already `scripts/e2e/<scenario>.mjs`; the list was not, so the split applies.
- Scenarios: a module of `scripts/e2e/` with a line starting `export const SCENARIO = { order, builds?, deadlineFactor? }` is the scenario named after its file (`scripts/e2e/scenarios.mjs`, which never imports a helper). `order` (steps of 10, ties run in name order, as arch §4 rule 4) reproduces today's run order; a bad declaration, or a module exporting `run()` without one, is `E2E_SCENARIO_FORM`. The `names.includes` builds became each scenario's `builds` (the five drawing scenarios share `FIXTURE_BUILDS`; a command runs once, after the shared builds); the claude scenario's doubled deadline is its `deadlineFactor: 2`. Each head-comment paragraph moved above its scenario's declaration. `scripts/e2e.mjs` names no scenario.
- Clippy: the 74 entries (73 after merging the duplicate) went to eight `crates/<crate>/clippy-allow.json` (fin-node 46, fin-workers 19, fin-library 3, and one each in fin-media, fin-codecs, fin-audio, fin-speech, fin-graphics), paths relative to the crate, order kept. A path that leaves its crate (`../`, absolute, or `crates/…`) is `CLIPPY_ALLOW_WRONG_CRATE`; a `scripts/clippy-allow.json` is `CLIPPY_ALLOW_CENTRAL`; a path listed twice is `CLIPPY_ALLOW_DUPLICATE` (fin-node's two `src/test_registry.rs` entries became one); a list anywhere but `crates/<crate>/` is `CLIPPY_ALLOW_MISPLACED`; a list that is not an array is `CLIPPY_CONFIG`. The convention is recorded in the architecture spec under rule (7). The check scans only `crates/`, as before, and no Rust outside it allows the lint, so no list lives elsewhere. The crates' comments that cited the central file now cite their own list.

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
| 1 | `scripts/regen.mjs`, `scripts/regen.test.mjs` | `package.json`; `AGENTS.md` (owner question 2: yes) |
| 2 | `scripts/gen-registries.mjs`, `scripts/registries/rpc-methods.mjs`, `scripts/check-registries.mjs`, their tests, `crates/fin-core/src/events/names_rpc_gen.rs` | `crates/fin-core/src/events/names_rpc.rs`, `crates/fin-core/tests/events.rs`, `scripts/gates.mjs`, `scripts/regen.mjs`, `.gitattributes` (all seven lines, once) |
| 3 | `packages/contracts/src/rpc/{rule,media,device,review,models}.ts`, `packages/contracts/src/generated/rpc-index.ts`, `scripts/registries/contract-rpcs.mjs` and test, a pin that lives only inside the PR | `packages/contracts/src/{rpc,scopes,diagnostics,index,media-rpcs,scopes-media,device-rpcs,review-rpcs,analysis-models}.ts`, `index.test.ts`, `scopes.test.ts`, `.gitattributes` |
| 4 | `packages/contracts/src/rpc/<feature>.ts` | `packages/contracts/src/{rpc,scopes,diagnostics}.ts`, the generated index |
| 5 | `apps/finisherd/test/support/payloads/*.ts` | `apps/finisherd/test/support/payloads.ts` |
| 6 | `apps/finisherd/src/handler-ctx.ts`, `apps/finisherd/src/generated/handlers-index.ts`, the new `*-rpc.ts` modules (`auth/rpc.ts`, `project-rpc.ts`, `project-list-rpc.ts`, `history-rpc.ts`, `media/rpc.ts`, `diagnostics-rpc.ts`, `server-rpc.ts`), `scripts/registries/handlers.mjs` and test, `apps/finisherd/test/handlers-assembly.test.ts` | `apps/finisherd/src/handlers.ts`, the fourteen handler modules |
| 7 | `crates/fin-media/src/jobs/kind.rs`, `crates/fin-media/src/jobs/kinds/*.rs`, `crates/fin-media/src/jobs/kinds_gen.rs`, `crates/fin-node/src/jobhost/media_kinds_gen.rs`, `crates/fin-core/src/events/names_jobs_gen.rs`, `scripts/registries/media-kinds.mjs` and test | `crates/fin-media/src/jobs/*.rs`, `crates/fin-node/src/jobhost/params.rs`, `crates/fin-workers/src/media/mod.rs`, `crates/fin-core/src/events/names_jobs.rs`, `crates/fin-store/examples/export_schema.rs` |
| 8 | `apps/finisherd/src/jobs/kinds/media.register.ts`, `apps/finisherd/test/media-kinds-pin.test.ts` | `apps/finisherd/src/jobs/kinds/media.*.ts`, `apps/finisherd/src/main.ts` (one import) |
| 9 | `crates/*/clippy-allow.json` | `scripts/check-clippy-config.mjs` and test; removes `scripts/clippy-allow.json` |
| 10 | feature `.js`/`.d.ts` files, `packages/fin-node/test/exports-pin.test.ts` | `packages/fin-node/index.js`, `index.d.ts` |

`.gitattributes`, `scripts/gates.mjs` and `scripts/regen.mjs` are edited by several tasks of this plan, one line each; tasks land in order within a batch, so they do not race.

## Collisions

Checked on 2026-11-23 with `git diff --name-only home/sp4c-edit-breadth...home/<branch>` against the files of "File ownership". Review fix (Codex, 2026-11-23, finding 7): the first check missed `sp7g-f21-plan-reach`; it is two commits ahead and edits `handlers.ts`. `sp7g-b4-apply` and `sp7g-d10-place` are merged (0 ahead).

| Stream / plan | Shared files | Sequencing |
|---|---|---|
| P4 `plug-451-artifact-schema` | `packages/core-types/src/generated/index.ts` | none needed; Task 1 makes its merge a regeneration |
| P4 `arch-186-plugin-command-identity`, `arch-313-artifact-kinds` | none today; plugin RPCs later | merge before 4e |
| P3b `p3-425-rows`, `p3-448-pcm-import`, `p3-449-fake-codex-home` | none today | `p3-448-pcm-import` before 4d and before Task 7 if it adds a kind |
| A1 `arch-d40-schema9` | none today; its plan edits `apps/finisherd/src/jobs/kinds/` (hash fill), `crates/fin/src/commands/asset.rs`, generated types | Task 8 after its hash-fill kind lands, or A1 writes the kind in the new form; 4b after its RPC changes |
| L2 7G `sp7g-f21-plan-reach` (the only live 7G branch, verified 2026-11-23: `git rev-list --count` 2 ahead) | `apps/finisherd/src/handlers.ts`, `apps/finisherd/src/plugins/host/command-rpc.ts` (also `plugins/host/{command-run,hooks,processes,reach,rights}.ts`, `agent/reach.ts`) | Task 6 does not start until it has merged: `handler-ctx.ts` is cut from the `handlers.ts` that contains its change, and `command-rpc.ts` gets `rpcHandlers` after its edit. Tasks 1–5 do not touch its files |
| L2 7H (`sp7h-*`), 7E-2 (`sp7e2-*`), later 7G tasks | `packages/contracts/src/rpc.ts`, `scopes-agent.ts`, `apps/finisherd/src/handlers.ts`, `agent/rpc.ts`, `payloads.ts`, `names_rpc.rs` (merged tasks of all three touched these; no other open branch does today) | Tasks 2 and 3 any time; 4f and the `agent` move of Task 6 between their task merges |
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

- **Can start now (owner question 1 answered 1: Batches A and B merge as they are ready):** Tasks 1, 2, 3, 4a, 5, 9, 10. None waits for schema 9 or 6F; Task 6 alone waits for a 7G branch (below).
- Task 4 needs Task 3; each drain PR waits for the streams in its row.
- Task 6 needs Task 3 (so handler features line up with contract features) and Task 5 (the pin uses the payloads). It starts only after `sp7g-f21-plan-reach` has merged (the one live 7G branch, two commits ahead on 2026-11-23; it edits `apps/finisherd/src/handlers.ts` and `plugins/host/command-rpc.ts`); its `agent` move also waits for 7H and 7E-2 to be between merges.
- Task 7 needs Task 2; waits for the open L3 branches. Task 8 needs nothing but lands after Task 7 to keep media review in one batch.
- D51 and D54 need Batch A merged (the generator, the gate, the staged order). Each may start its own Task 1 before that with a hand-written module list (`codes/mod.rs`, `registry.rs`); the hand-written list is replaced by the generated index in that plan's own PR after Batch A, never kept beside it.
- **Drafting versus merging.** Every task may be drafted on its branch now. All three owner questions are answered (below): tasks merge as they are ready, the moves of Tasks 4, 6 and 7 one feature at a time between that feature's stream merges; `AGENTS.md` gains both rules with Tasks 1 and 2; `--lock` is built as the opt-in of Task 1.

## Spec corrections

1. (Withdrawn, coordinator 2026-11-23.) The error catalogue's source stays in Rust (`2026-11-23-arch-errors.md` Task 1, decision 1: Rust rows, exported as JSON Schema into contracts), which is what arch §4 rule 4 already says; D51's "catalogue in contracts" is the generated output. No rule 4 change.
2. Arch §23 lists the gates but not the command-registry drift gate that exists (`scripts/check-registry.mjs`, `scripts/gates.mjs:25`). Proposed addition to the gates bullet: "command-registry drift, registry-index drift".
3. `apps/finisherd/src/console/exit-codes.ts:2` says the console test reads three Rust files; it reads four (`apps/finisherd/test/console.test.ts:159` includes `output_codes_analysis.rs`). A code comment, for D51 to fix when it replaces the file.
4. Issue #230 says "`.gitattributes` has no `merge=` rules. Fix: … `merge=union` for append-only lists." No hand-written list in the tree is safe for union (see "Design"); the fix as built applies union to generated mirrors only. Proposed: a comment on the issue with that finding when Task 2 lands.

## Owner questions

**Decided (owner, 2026-11-23; D1 questions 3–5):** 1. Timing: option 1, Batches A and B merge now, the per-feature moves between stream merges. 2. `AGENTS.md`: option 1, both rules added when Tasks 1 and 2 land. 3. `Cargo.lock`: option 1, the opt-in `--lock` with its run-time check.

1. **Timing.** Issue #230 says "Do it last, when the streams are quiet"; this effort ranks it first because it taxes every parallel stream. The measurement shows the open branches touch almost none of these files today.
   1. Merge Batches A and B now (tooling, the contract index for already-split features, the drains with no waiting stream); run the moves of Tasks 4, 6 and 7 feature by feature between each stream's merges.
   2. Batch A now, everything else after L2 and L3 land.
   3. As the issue says: all of it last.
   Until this is answered every task may be drafted on its branch and none merges. Recommendation: 1 — Batch A changes no source list and removes the two largest conflict sources at once; the per-feature moves need only their own feature to be quiet.

2. **A rule in `AGENTS.md`.** Proposed lines: "A new RPC, job kind, error code or command goes in its feature module; never edit a generated index. After a merge, run `pnpm regen` instead of resolving generated files by hand."
   1. Add both when Tasks 1 and 2 land.
   2. Keep them in the plan and the spec only.
   Recommendation: 1 — agents read `AGENTS.md` first, and the split only pays if new work follows it.

3. **`Cargo.lock` in `pnpm regen --merge`.** Re-resolving the lock mechanically (`cargo update --workspace --offline` on the integration side) is convenient but touches the dependency rules.
   1. Allow it as the opt-in `--lock`: every run proves that the result holds no package version absent from both parents' locks and otherwise leaves the lock conflicted for a person; `pnpm check:crate-age` still runs.
   2. Never; the lock is always resolved by hand.
   Recommendation: 1 — the check runs on every merge, not once in a replay, and fails closed.

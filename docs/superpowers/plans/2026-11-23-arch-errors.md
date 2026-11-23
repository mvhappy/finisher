# Arch D51: the error catalogue and provider-neutral transcripts — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.**

**Scope.** Arch D51 (owner, 2026-11-19): error codes with typed details in one generated catalogue (#323), and stored tool calls in a provider-neutral shape with tolerant kind lists (#322). Designed together with `2026-11-23-arch-fin-commands.md` (arch D54): both use the same mechanism, **Rust rows in per-feature modules → a JSON export → generated TypeScript in `@finisher/contracts`, drift-gated**, which is how the model types (`packages/core-types/scripts/generate.mjs`) and the command registry (`scripts/check-registry.mjs`) already work.

| Task | Issue | Arch row | Branch | Kind |
|---|---|---|---|---|
| 1 | #323 | D51 | `arch-323-error-catalogue` | code (new crate, generator, gate; no behaviour change) |
| 2 | #323 | D51 | `arch-323-catalogue-consumers` | code (`fin` and the console read the catalogue; the hand lists go) |
| 3 | #323 | D51, D39 | `arch-323-typed-errors` | code (typed `FinError`, writer checks, the ratchet) |
| 4a–4e | #323 | D51 | `arch-323-details-<feature>` | code (typed details per feature, parallel) |
| 5 | #322 | D51, D39 | `arch-322-neutral-tool-calls` | code (node shape, read upcast, tolerant kinds) |
| 6 | #322 | D51 | `arch-322-journal-tool-calls` | code (`agent.toolCall` v2, name tables) |

Each branch starts from `sp4c-edit-breadth` after its predecessors merged, unless stated.

**Spec.** Arch §2 D51, D39, §8.1 (the D51 note), §17.1, §19; control-plane spec §4.13 (the D51 note), §5.11; agent spec §3.2, §12.2, §15; plugins-first-class spec §9; media spec §17. Related: #202 (the ICU message catalogue, D33): not built here, see Task 1 point 6.

**Not in this plan.** Moving message texts into ICU messages (#202). The registry's stable ids and aliases (D54, the sibling plan). Any change to which code a call site raises.

## Global constraints

- `AGENTS.md`. No new external dependency: the new crate uses `serde`, `serde_json` and `schemars`, all in the tree. File limits: 600 lines non-test, 1,500 test; generated files sit under a `generated/` directory (`scripts/check-file-size.mjs` skips those).
- **No behaviour change in Tasks 1–2:** every code keeps its exit; `crates/fin/src/output_tests.rs` passes unchanged.
- One source: after Task 2 no list of error codes exists outside `crates/fin-errors/src/codes/` and its generated outputs.
- Codes are append-only: a code is never renamed, never changes class and is never reused (Task 1's ledger). Changing a class changes a `fin` exit code, a breaking step (D39).
- Prefix shell commands with `rtk`. One `CARGO_TARGET_DIR` per worktree; `df -h` before a full build.

## What exists (read 2026-11-23)

- `FinError` is `{code: string, message, details: unknown, fix?}` (`packages/contracts/src/errors.ts:4-9`); the Rust form is `CoreError` (`crates/fin-core/src/error.rs`, `details: Value`). 931 `finError(` calls in TypeScript (`apps/finisherd/src/errors.ts:41`), 953 `CoreError::new(` in Rust.
- Classes by hand, twice: `crates/fin/src/output_codes.rs`, `output_codes_agent.rs`, `output_codes_media.rs`, `output_codes_analysis.rs` (read by `output::exit_code`, `crates/fin/src/output.rs:38-63`) and `apps/finisherd/src/console/exit-codes.ts` (`exitCodeOf`, `FIN_ERROR_CODES`). A test reads the Rust files as text to keep them equal (`apps/finisherd/test/console.test.ts:158`).
- Other hand copies: `packages/preview/src/session/rpc.ts:25` (`FinErrorLike`) and `snapshot.ts` (`RETRYABLE`, `reasonOf`); `FIN_ERROR_CODES` is imported by `apps/finisherd/src/agent/journal.ts:37` and `plugins/host/family.ts:12`; fin-core's `DETAIL_KEYS` (`crates/fin-core/src/events/names_details.rs`) lists detail keys for the journal.
- Type generation: `packages/core-types/scripts/generate.mjs` runs `cargo run -p fin-store --example export_schema`, writes `schema/fin-core.schema.json`, TypeScript (`json-schema-to-typescript`) and Effect schemas (`src/codegen/effect.ts` `effectSchemas`) into `packages/contracts/src/generated/schemas.ts`; `scripts/check-generated-types.mjs` fails on drift.
- A stored `toolCall` node's payload is the provider's own `{tool, input}` (`apps/finisherd/src/agent/runtime-engine.ts:426`). Adapters announce their own names: Claude Code `b.name`/`b.input` (`claude/map.ts:264`), Codex `shell {command, cwd}`, `apply_patch` and others (`codex/map.ts:15-22,305`), the built-in loop `fin {argv, stdin?}` and `workspace_*` (`builtin/loop.ts:316`, `builtin/tools.ts:13-55`). Readers: `console.ts:182` (`nodeLine`), `builtin/loop-history.ts:219-222` (rebuilds the model request from `p.tool`, `p.input`), `cli/resume.ts:49`, `journal.ts:312-335`.
- `NodeKind` is a closed `Schema.Literals` list (`packages/contracts/src/agent-events.ts:15-29`) used by the `Node` schema of the read RPCs (`agent.ts:127-139`); `Harness`, `RunTrigger` (`agent.ts:101`) and `ApprovalKind` (`agent.ts:141`) are closed too. `note` joined in 7G: an older client would have refused the stream.
- The journal's `agent.toolCall` (`crates/fin-core/src/events/payloads/agent.rs:351-371`, kind version 1 in `events/kinds.rs:217`) holds `tool` (table `AGENT_TOOLS`, `agent_names.rs:255`), `command?` (`CLI_COMMANDS`), `argsHash` and `args` (the provider's input as a content body). `journal.ts:90` `toolOf` folds only `workspace_*`; any other provider name reaches `names::agent_tool` (`names.rs:462`), which maps a name outside the table to `other`.
- Already there for the neutral shape: `commandOfArgv` (`agent/command-of.ts:233`), `FinIndex.parse` (`builtin/fin-tool.ts:105`), `finRuns` (`cli/shell-words.ts:151`: the `fin` runs a shell line shows statically, else opaque), the exported registry (`@finisher/contracts/registry`).

---

# Batch A: the catalogue (Tasks 1–2)

## Task 1: `fin-errors`, the export and the generated catalogue (#323)

**Problem.** There is no place a code is declared: a new code is a string at its raise site plus a line in two hand lists. Details are untyped everywhere.

**Files.** New crate `crates/fin-errors/` (`src/lib.rs`, `src/class.rs`, `src/codes/mod.rs`, `src/codes/<feature>.rs`, `examples/export_catalogue.rs`, `tests/catalogue.rs`, `tests/data/classes.txt`, `tests/data/untyped.txt`). New generated `packages/contracts/errors.json` and `packages/contracts/src/generated/errors.ts`. Modify `packages/core-types/scripts/generate.mjs` (a second export and two more outputs), `scripts/check-generated-types.mjs` (the two files join `FILES`), `scripts/check-generated-types.test.mjs`, `Cargo.toml` (`default-members`), `Cargo.lock`, `.github/workflows/ci.yml` only if `scripts/check-ci-tests.mjs` asks for a line, `packages/contracts/package.json` (`exports`: `./errors.json`, `./errors`), new `packages/contracts/src/error-catalogue.ts` (hand-written helpers over the generated file), `packages/contracts/src/error-catalogue.test.ts`.

**Open design points** (recommendation first):

1. **Where the source lives.** (a) *Recommended:* Rust rows in a new leaf crate `fin-errors`: `Entry {code, class, feature, schema: fn() -> Value, check: fn(&Value) -> Result<(), String>}`, the details a `serde` + `schemars` type per code. The same road as the model types: Rust types → JSON Schema → generated TypeScript; `fin` links the table, so it needs no generated Rust and no JSON parse at start. (b) JSON data files with JSON Schema in `packages/contracts/errors/`: language-neutral, but Rust has no validator for it (`fin-schema-subset` takes no `$ref`, no `oneOf`, and requires closed objects), so Rust raise sites could never be checked. (c) Hand-written Effect schemas in contracts with an export for `fin`: TypeScript-owned, Rust untyped for good.
   - Decided (design review, 2026-11-23): (a). It is also what arch §4 rule 4 already says ("model, op, diff and error types are owned by `fin-core` and exported as JSON Schema, from which TypeScript types are generated"), and D51's words are "one **generated** catalogue in contracts". A leaf crate, not a module of `fin-core`: ~430 codes of media, plugins and auth do not belong in the model kernel or its wasm build, and `fin` (a thin client) needs the table without the engine. `fin-core` may depend on it (Task 4a). **This differs from the shape `2026-11-23-arch-registries.md` pencils in for D51** (TypeScript modules `packages/contracts/src/errors/<feature>.ts` and a generated `crates/fin/src/output_codes_gen.rs`): with a TypeScript source the 953 Rust raise sites can never be typed and `fin` would read a generated copy; see Collisions.
2. **Per-feature modules.** One file per feature under `src/codes/` (`core`, `store`, `server`, `auth`, `devices`, `jobs`, `library`, `registry`, `plugins`, `review`, `agent`, `media`, `analysis`, `cli`), each `pub const CODES: &[Entry]`; `codes/mod.rs` is the index (a `mod` line and one entry in `ALL: &[&[Entry]]` per feature). A new code touches one feature file. The index changes only when a feature is added.
   - Decided (design review, 2026-11-23): as stated, following the registries plan's feature-module rules (one file per feature, fixed export name `CODES`, no side effects, order not observable so sorted by feature name). `codes/mod.rs` is written by hand if this task lands before that plan's Task 2; after it, one emitter (`scripts/registries/error-codes.mjs`, new, owned by this plan) generates `crates/fin-errors/src/codes/index_gen.rs` and `codes/mod.rs` only includes it.
3. **The class.** `Class {Usage = 2, Validation = 3, Conflict = 4, Unavailable = 5, Internal = 6, Denied = 7, Pending = 8}`; `class.exit()` is the number. Today's `JOB_RESULT_CODES` are `Conflict` (exit 4, as now). `INTERNAL` is a row. A code no row lists is `Internal`, as now.
4. **Seeding without a typo.** A one-off script (in `archive/`, not committed) reads the nine lists of `exit-codes.ts` and writes the rows, every one with the details type `Open` (any JSON object). `tests/data/classes.txt` (`CODE<TAB>class`, one per line) is produced from the old tables **before** the rows exist and is committed: it is the regression pin of this task and from then on the **ledger** (point 5).
5. **Append-only.** `tests/catalogue.rs` `ledger_holds`: every ledger line is a row with that class; every row is a ledger line; a line never changes or goes. Adding a code appends a line. `cargo run -p fin-errors --example export_catalogue -- --ledger` rewrites the file sorted and without duplicates, and the test compares it with the rows, so the file meets the registries plan's conditions for `merge=union` (one entry per line, order and duplicates repaired by a generator, a gate compares it); the `.gitattributes` line is asked of that plan, which owns the file.
   - Decided (design review, 2026-11-23): a removed code stays as a row flagged `retired: true` (nothing raises it; its class and schema stay for old stored errors: job rows and session nodes keep `FinErrorData`).
6. **#202 (ICU messages).** (a) *Recommended:* nothing of i18n is built here; the catalogue is what #202 keys on: message id `error.<CODE>`, parameters = the code's details fields (arch §17.1: "codes plus parameters"). `errors.json` carries each code's details schema so #202's catalogue test can check placeholders against it. (b) Add a default message per row now: a second copy of 931 call-site texts.
   - Decided (design review, 2026-11-23): (a).
7. **What is generated.** `packages/contracts/errors.json`: `{version: 1, codes: [{code, class, feature, retired?, details: <JSON Schema>}], $defs}`, sorted by code. `packages/contracts/src/generated/errors.ts`: `ERROR_CLASS` (code → class), `ErrorCode` (the union), `ErrorDetails` (an interface keyed by code), one Effect schema per details type (through `effectSchemas`, as `schemas.ts`). The hand-written `error-catalogue.ts` holds `EXIT`, `exitCodeOf(code, wireClass?)`, `classOf`, `isKnownCode`.

**Steps.**
- [ ] **1.1 Pin.** Produce `tests/data/classes.txt` from the current tables (the one-off script) and commit it with a failing `ledger_holds` (no rows yet). Run: fails, "no row for …".
- [ ] **1.2 Failing tests (Rust, `crates/fin-errors/tests/catalogue.rs`).** `codes_are_unique_across_features`; `codes_match_the_grammar` (`^[A-Z][A-Z0-9_]*$`); `ledger_holds`; `open_details_only_where_listed` (a row with `Open` details must be a line of `tests/data/untyped.txt`, and every line there is such a row: the file can only shrink, Task 3); `check_accepts_and_refuses` (a sample typed row: its `check` takes its own serialised value and refuses an unknown field). Run: fail to compile, then fail.
- [ ] **1.3 Implement** the crate, the rows, `examples/export_catalogue.rs` (deterministic: sorted, no timestamps).
- [ ] **1.4 Failing tests (generator).** `scripts/check-generated-types.test.mjs`: a hand edit of `errors.json` or `generated/errors.ts`, or a missing file, is `GENERATED_TYPES_DRIFT`. `error-catalogue.test.ts`: `exitCodeOf` equals the old `exit-codes.ts` `exitCodeOf` for every old code (imported from the console file, still present in this task); an unknown code is 6; an unknown code with a wire class `unavailable` is 5.
- [ ] **1.5 Implement** the second `cargo run -q -p fin-errors --example export_catalogue` in `generate.mjs`, the outputs, the gate rows, `error-catalogue.ts`.
- [ ] **1.6 Spec.** "Design (2026-11-23, #323): …" in arch §19 (source, generator, classes, ledger), control-plane §4.13, agent §15, plugins-first-class §9; arch §7 (the Rust/TypeScript boundary: `fin-errors` in the crate list).
- [ ] **1.7 Verify.** `rtk cargo test -p fin-errors`, `rtk cargo clippy -p fin-errors --all-targets -- -D warnings`, `rtk pnpm --filter @finisher/core-types generate` (no diff after), `rtk pnpm --filter @finisher/contracts test`, `rtk pnpm test:gates`, `rtk pnpm gates`. Commit `feat(errors): one catalogue of error codes in fin-errors, generated into contracts (#323)`.

## Task 2: `fin` and the console read the catalogue (#323)

**Problem.** The hand lists still decide every exit (`output.rs:38-63`, `exit-codes.ts:131-139`).

**Files.** `crates/fin/Cargo.toml` (`fin-errors`), `crates/fin/src/output.rs`; delete `crates/fin/src/output_codes.rs`, `output_codes_agent.rs`, `output_codes_media.rs`, `output_codes_analysis.rs`; `crates/fin/src/output_tests.rs` (imports only), `crates/fin/tests/cli_7g_flags.rs` (`codes_reserved` reads the catalogue); delete `apps/finisherd/src/console/exit-codes.ts`; its importers `console/format.ts`, `console/dev-plugin.ts`, `console/client.ts` (comment), `agent/journal.ts`, `plugins/host/family.ts`; `apps/finisherd/test/console.test.ts` (the text-parity test at line 158 and `exit_code_parity` go; the catalogue is the one list); `packages/preview/src/session/snapshot.ts` + `packages/preview/test/snapshot.test.ts` (every code named in `RETRYABLE` and `reasonOf` is a catalogue code).

**Open design points.**
1. **`DENIED_CODES` is public** (`output.rs:29`, `pub use`). *Recommended:* replace its users with `fin_errors::class_of(code) == Class::Denied`; find them with `rtk proxy grep -rn DENIED_CODES crates`.
   - Decided (design review, 2026-11-23): as recommended; no re-export stays.
2. **`packages/preview`'s own `FinErrorLike`.** (a) *Recommended:* keep the structural type (the package must not pull Effect into the browser bundle; check its imports first) and add the test above. (b) Import `FinError` from contracts.
   - Decided (design review, 2026-11-23): (a) unless the package already imports `effect`, then (b).

**Steps.**
- [ ] **2.1 Failing tests.** `crates/fin/src/output_tests.rs` unchanged must still pass at the end; add `exit_code_is_the_catalogue_class` (every `fin_errors` row: `exit_code(code) == class.exit()`), failing while `exit_code` reads the old tables only for codes the old tables lack (none today: so first add one row-only assertion on a `retired` sample to see it fail). `apps/finisherd/test/console.test.ts`: `exit codes come from the catalogue` (`format.ts`'s exit for three sample codes of different classes, and an unknown one). Preview: `retryable codes are catalogue codes`.
- [ ] **2.2 Implement.** `exit_code` = `fin_errors::class_of(code).exit()`; delete the four files and the console file; switch importers to `@finisher/contracts` (`exitCodeOf`, `isKnownCode`); fix the stale comment that cited arch §17.1 for exit codes (they are arch §9 item 7).
- [ ] **2.3 Spec.** Agent §15 and control-plane §4.13: the "not built" lines become "as built (2026-11-23, #323)"; see Spec corrections 1–2.
- [ ] **2.4 Verify.** `rtk cargo test -p fin output_tests`, `rtk cargo test -p fin --test cli_7g_flags`, `rtk pnpm --filter finisherd test console plugins-errors agent-journal`, `rtk pnpm --filter @finisher/preview test`, typecheck, `rtk pnpm gates`. Commit `refactor(errors): fin and the console read the catalogue; the hand lists are gone (#323)`.
- [ ] **Batch A review (Codex):** the diff of Tasks 1–2 against `classes.txt`: no code changed class, none was lost; the generator is deterministic; no list of codes is left (`rtk proxy grep -rn '"SCOPE_DENIED"' crates apps packages` shows raise sites and tests only).

---

# Batch B: typed details (Tasks 3–4)

## Task 3: typed `FinError`, writer checks and the ratchet (#323)

**Problem.** A caller cannot know what `details` holds without reading the raise site; nothing checks that a raise site sends what the catalogue says; a client meeting a code it does not know learns nothing about it.

**Files.** `packages/contracts/src/errors.ts`, `error-catalogue.ts`, `index.ts`, `index.test.ts`; `apps/finisherd/src/errors.ts` (`finError` typed, `finErrorRaw`); the place a handler's failure is encoded for the wire (find it in step 3.1: the chain under `apps/finisherd/src/chain/` or `handlers.ts`; not verified here); `crates/fin/tests/support/mod.rs` (`finish`, line 316); `crates/fin/src/output.rs` (`fail` in debug builds); the root `vitest.config.ts` (`FIN_STRICT_ERRORS=1` in `test.env`); new `crates/fin/tests/catalogue_details.rs`.

**Open design points.**
1. **The wire shape and unknown codes (D39).** (a) *Recommended:* `code` stays a string on the wire and in the type (`ErrorCode | (string & {})`); `details` stays `unknown` on the wire; the server stamps an optional **`class`** on every error it sends (from the catalogue; a plugin's own code inherits its carrier's). A reader that knows the code uses its own row; one that does not uses `class` (retry, wait, give up; `fin`: the exit), and with neither treats it as `internal`. Typed access is by narrowing: `detailsOf(e, "CONFLICT")` decodes with the generated schema and returns the typed details or `undefined`. (b) No `class`: an unknown code is always `internal` (a client one version behind shows a retryable error as a failure). (c) Close the `code` type to the union: an older reader then refuses a newer server's error, against D39.
   - Recommended (a); the optional `class` field is Owner question 1 (arch §19 fixes the error shape).
2. **Writers are strict, readers are tolerant.** A details type is closed for its writer (`deny_unknown_fields` in `check`; a field a raise site sends must be declared) and open for readers (generated Effect structs ignore fields they do not know; the raw `details` keeps them). Adding an optional field is additive; removing or retyping one is breaking.
   - Decided (design review, 2026-11-23): as stated.
3. **Where writers are checked.** (a) *Recommended:* in tests, at the boundaries, never in production: (i) `finish()` (`crates/fin/tests/support/mod.rs:316`) runs `fin_errors::find(code).check(details)` on every error document any `fin` integration test prints; (ii) the server's one encode point checks every outgoing error when `FIN_STRICT_ERRORS=1` (set in `vitest.config.ts` and by `scripts/e2e.mjs`), failing the test with the code, the path and the reason; (iii) in production a mismatch is never turned into another error: it is sent as is. (b) Check in production and replace a mismatching error with `INTERNAL`: hides the real error from an agent.
   - Decided (design review, 2026-11-23): (a).
4. **Typed raise sites.** TypeScript: `finError<C extends ErrorCode>(code: C, message: string, details: ErrorDetails[C], fix?)`; a code relayed from elsewhere (`runtime-engine.ts:406`, plugin codes) uses the new `finErrorRaw(code: string, …)`. Codes still `Open` type as `Record<string, unknown>`, so all 931 calls compile at once and tighten per feature. Rust: `CoreError::new(..).with_details(json!(..))` stays valid; typed constructors arrive per feature (Task 4a), not as a mass rewrite.
   - Decided (design review, 2026-11-23): as stated.
5. **The ratchet.** `crates/fin-errors/tests/data/untyped.txt` lists the codes whose details are `Open`; it only shrinks (Task 1's test); a new code may not be `Open`. `merge=union` does not suit a shrinking list: deletions of different lines merge cleanly as they are.

**Steps.**
- [ ] **3.1 Read** the server's failure path and name the one encode point in this file's Task 3 Files line (plan edit, same commit).
- [ ] **3.2 Failing tests.** Contracts `index.test.ts`: `FinError` round-trips with and without `class`; an unknown code and an unknown class decode; `detailsOf` returns typed details for a known code, `undefined` for a mismatch. Server: `strict errors: a handler failing with undeclared details fails the test run` (a test-only handler); `every error carries its class`. `crates/fin/tests/catalogue_details.rs`: `finish` panics on a document whose details its row refuses (a hand-built document). `crates/fin` test `detail_keys_cover_the_catalogue`: every property name of a typed details schema is in fin-core's `DETAIL_KEYS` (else the journal scrubs it to `other`).
- [ ] **3.3 Implement**; run the whole server and `fin` suites under strict mode and fix what they show **only by declaring** (rows move from `Open` to a type when a test shows the real shape; raise sites do not change).
- [ ] **3.4 Spec.** "Design (2026-11-23, #323)" in arch §19 (the `class` field, strict writers and tolerant readers, unknown codes), control-plane §4.13, arch §4 (D39 readers).
- [ ] **3.5 Verify.** `rtk pnpm --filter @finisher/contracts test`, `rtk pnpm --filter finisherd test`, `rtk cargo test -p fin`, typecheck, `rtk pnpm gates`. Commit `feat(errors): typed details by code, an optional class on the wire, writers checked in tests (#323)`.

## Tasks 4a–4e: details types per feature (#323)

**Problem.** After Task 3 every code is declared but most are `Open`.

One branch per group, in parallel (each owns its feature files and deletes its own lines of `untyped.txt`): **4a** `core`, `store`, `cli` (adds `fin-errors` to `fin-core` and `CoreError::typed<D: Details>(message, details)`; `fin-core` stays wasm-clean; if `scripts/check-sdk-surface.mjs` sees a new public name through the plugin SDK, record it as that gate asks); **4b** `agent`; **4c** `jobs`, `media`, `analysis`; **4d** `plugins`, `registry`; **4e** `server`, `auth`, `devices`, `library`, `review`.

**Method (each).** For each code: read every raise site (`rtk proxy grep -rn '"<CODE>"' crates apps packages`), write the details type (a `reason`-tagged enum where sites differ by `details.reason`, as `ASSET_UPDATE_INVALID` and `CONFLICT` do), delete its `untyped.txt` line. A code whose sites disagree on a field's type is listed in the PR, not papered over.

**Steps (each).**
- [ ] **4x.1 Failing test:** remove the group's lines from `untyped.txt`: `open_details_only_where_listed` fails for each.
- [ ] **4x.2 Implement** the types; regenerate; strict-mode suites green; the TypeScript raise sites of the group now type-check against `ErrorDetails[C]` (fix the sites the compiler shows, by declaring the field or correcting a real mistake, named in the commit).
- [ ] **4x.3 Verify.** `rtk cargo test -p fin-errors`, the group's server tests, `rtk cargo test -p fin`, typecheck, `rtk pnpm gates`. Commit `feat(errors): typed details for the <group> codes (#323)`.
- [ ] **Batch B review (Codex):** per group, three raise sites picked at random against their type; no production path validates or rewrites an error; `untyped.txt` is empty or its rest is listed in #323 with a reason.

---

# Batch C: transcripts (Tasks 5–6)

## Task 5: the neutral `toolCall` node, read upcast, tolerant kinds (#322)

**Problem.** A reader of a transcript must know three providers' tool vocabularies (`runtime-engine.ts:426` stores `{tool, input}` as announced), and a client one version behind refuses a stream holding a node kind it does not know (`agent-events.ts:15-29`).

**Files.** New `packages/contracts/src/agent-nodes.ts` (`ToolCallPayload`, `ToolKind`, `open` helper) + test; `packages/contracts/src/agent-events.ts` (`NodeKind` split), `agent.ts` (`Node.kind`, `Run.trigger`, `Approval.kind`, `Session.harness` in **results**), `index.ts`; new `apps/finisherd/src/agent/tool-call.ts` (`neutralOf`, `readToolCall`) + `apps/finisherd/test/agent-tool-call.test.ts`; `runtime-engine.ts` (`#toolStarted`), `store.ts` (`append`: the raw part may go to the blob alone), `store-rows.ts`, `console.ts` (`nodeLine`), `builtin/loop-history.ts`, `cli/resume.ts`, `rpc.ts` (nodes are upcast where they leave), each adapter's kind table (`claude/map.ts`, `codex/map.ts`, `builtin/tools.ts`), `apps/finisherd/test/stream-tolerance.test.ts`, `agent-console.test.ts`, `agent-builtin-loop.test.ts`, `agent-store.test.ts`.

**Open design points.**
1. **The shape.**
   ```ts
   ToolCallPayload = {
     v: 2,
     kind: ToolKind,                       // fin | shell | read | write | edit | search | webFetch | webSearch | mcp | workspace | other (open)
     commands: Array<{                     // the Finisher commands the call runs, in order; [] for none
       id: string,                         // the registry id (D54); the name until ids exist
       name: string,                       // as written (may be an alias)
       argv: string[],                     // the words after `fin`, as written
       args?: Record<string, unknown>,     // the parse {args, flags} of FinIndex.parse, when it parsed
     }>,
     opaque?: true,                        // a shell line that may run fin in a way not read statically
     more?: number,                        // commands left out past the cap
     raw: { tool: string, input?: unknown } // the provider's announced form
   }
   ```
   `kind` uses the journal's existing vocabulary (`AGENT_TOOLS`, agent spec §12.2), so the node and the journal say the same word.
   - Decided (design review, 2026-11-23): as stated.
2. **Which values are copied.** *Recommended:* only what `fin` itself would report of the call: the command (name → id), its words and its parse (the same `{args, cmd, flags}` object the `fin-args-hash` header hashes, `crates/fin/src/diag.rs:234-243`), global flags included. Not copied: stdin (a `fin apply -` spec stays in `raw`), the working directory, environment, a shell line's other programs, any provider field. Paths are copied as written, not resolved. Caps: 16 commands (then `more`), 2 KiB of JSON per command's `args` (over it: `args` left out), so the neutral part always fits inline.
   - Decided (design review, 2026-11-23): as recommended.
3. **A call that is not one `fin` command.** Built-in `fin`: one command. `workspace_*`: `kind: workspace`, no command. A CLI's shell tool (`shellToolsOf(harness)`): `finRuns(command, finPath)` gives the commands; a line outside its grammar is `opaque: true` with the commands it could still read. A CLI's own file, search, web and MCP tools: their `kind` from the adapter's table, no command. A provider tool no table lists: `other`.
   - Decided (design review, 2026-11-23): as stated; each adapter exports `TOOL_KINDS: Record<string, ToolKind>` beside its mapping, and `neutralOf` takes it. A test per adapter pins every tool name its role vocabulary (`roles.ts` `KNOWN_TOOLS`) can enable.
4. **Large inputs.** Today a payload over `INLINE_MAX` (4 KiB) moves whole into a blob and readers see `(large: …)` (`store.ts:273`, `console.ts:171`). *Recommended:* for a v2 `toolCall` the row keeps the neutral part with `raw: {tool}` inline and only `raw.input` goes to the blob (`payload` **and** `blobRef` set). `Node`'s docs change accordingly; `readBlob` callers get the input.
   - Decided (design review, 2026-11-23): as recommended.
5. **Old stored transcripts.** (a) *Recommended:* **upcast at read, rows never rewritten.** `readToolCall(node, index)` returns v2 for both forms: a v1 payload `{tool, input}` becomes `raw`, `kind` and `commands` are derived with the same function and today's registry (an old name resolves through D54's aliases; a name no longer known keeps `id` = `name` and gains `unknown: true`). Every reader goes through it; RPC results carry v2 only, so clients never see v1. (b) A one-time migration rewriting rows and blobs: irreversible, and what it derives depends on the registry at the day it runs. (c) Leave v1 for every reader to handle: each client repeats the mapping.
   - Decided (design review, 2026-11-23): (a). `loop-history.ts` rebuilds provider requests from `raw` only, so a resumed built-in session sends byte-identical tool calls.
6. **Tolerant kinds (D39).** New helper `open(known)` in `agent-nodes.ts`: a schema taking any string, typed `Known | (string & {})`. Results (`Node.kind`, `Run.trigger`, `Approval.kind`, `Session.harness`, `ToolKind`, a `ContentBlock` of an unknown `type` kept as `{type, …}`) use it; **requests** keep the closed lists (`agent.session.start {harness}` still refuses an unknown harness); the server's own writer type is the closed `KnownNodeKind`. *How a reader shows an unknown kind:* the console prints `#seq <kind>  <payload, 300 chars>` (the `default` branch of `nodeLine` already does); a client shows a generic row with the kind's name; the built-in loop leaves it out of the model's history (`HISTORY_KINDS`, `wiring.ts:194`, is an allow-list already). Never dropped from a listing.
   - Decided (design review, 2026-11-23): as stated.

**Steps.**
- [ ] **5.1 Failing tests.** `agent-nodes.test.ts`: a v2 payload round-trips; `Node` decodes kind `"somethingNew"` and keeps its payload; a request with harness `"somethingNew"` is refused. `agent-tool-call.test.ts`: `neutralOf` for built-in `fin {argv:["clip","insert",…]}` (one command, parsed args), `workspace_read`, Claude Code `Bash` with `fin a && fin b` (two commands), with `$(…)` (`opaque`), `Read`, an `mcp__…` tool, Codex `shell` and `apply_patch`, an unlisted tool (`other`); the caps; `readToolCall` upcasts a v1 payload to the same value `neutralOf` gives; a v1 blob-only row. `agent-store.test.ts`: a 1 MiB input leaves the neutral part inline. `agent-builtin-loop.test.ts`: a history rebuilt over v1 and v2 nodes sends the same request bytes. `stream-tolerance.test.ts`: the console's `--nodes` line for an unknown kind. Run: fail (no module; closed lists).
- [ ] **5.2 Implement** in the order contracts → `tool-call.ts` → writer → readers → RPC edge.
- [ ] **5.3 Spec.** "Design (2026-11-23, #322)" in agent §3.2 (shape, copied values, non-`fin` calls, blobs, upcast at read, unknown kinds), arch §8.1.
- [ ] **5.4 Verify.** `rtk pnpm --filter @finisher/contracts test`, `rtk pnpm --filter finisherd test agent stream-tolerance`, typecheck, `rtk pnpm gates`, `rtk pnpm e2e` (the agent scenarios). Commit `feat(agent): provider-neutral toolCall nodes, upcast at read; kind lists tolerate new values (#322)`.

## Task 6: the journal's `agent.toolCall` (#322)

**Problem.** Agent spec §12.2 (D51 note): the entry's `args` take the neutral shape with the raw form alongside, and its kind lists tolerate new values. Today `tool` is `other` for every provider tool name outside `AGENT_TOOLS` and `command` is one name guessed from the argv (`journal.ts:319-325`).

**Files.** `crates/fin-core/src/events/payloads/agent.rs`, `wire_agent.rs`, `kinds.rs` (the kind's version), `names.rs`, the samples and goldens under `crates/fin-core/tests/events_samples/` and `events_golden/`, `crates/fin-core/tests/events_agent.rs`, `events_agent_wire.rs`; `apps/finisherd/src/agent/journal.ts`; regenerate `packages/core-types`; `apps/finisherd/test/agent-journal.test.ts`.

**Open design points.**
1. **The payload.** *Recommended:* version 2 of `agent.toolCall`: `tool` = the node's `kind`; `commands: Vec<Name>` (ids, table `CLI_COMMANDS`, at most 16) replaces `command` (kept readable from v1 entries); `opaque: bool`; `argsHash` unchanged (over the raw input, so joins with v1 hold); the `args` content body is the JSON `{commands: [{id, argv, args?}], raw: {tool, input}}`. Follow how `log.commit` and `job.done` went to v 2 in `kinds.rs` for the mechanics of reading v1.
   - Decided (design review, 2026-11-23): as recommended.
2. **Tolerant name tables.** *Recommended:* a **stored** entry whose name is not in this build's table but matches `NAME_PATTERN` is kept as written when read; mapping to `other` stays where untrusted input enters (the wire forms, `wire_agent.rs`: D34's "free-form names are never stored raw" is a rule about writers). First confirm in step 6.1 that the stored payload's `deserialize_with = "names::agent_tool"` (`payloads/agent.rs:354`) runs on reads of the journal and so loses a newer writer's value; if reads never pass through it, this point is only a test.
   - Decided (design review, 2026-11-23): as recommended, for the tables §12.2 names (`AGENT_TOOLS`, harness, weights, trigger, approval kind).

**Steps.**
- [ ] **6.1 Read** the journal's read path; record what it does with a name outside the table (plan edit, same commit).
- [ ] **6.2 Failing tests.** `events_agent.rs`: v2 sample round-trips; a v1 sample reads as v2 with one command; a stored entry with tool `"futureTool"` reads back as `futureTool`; the same on the wire form is `other`. `agent-journal.test.ts`: a Claude Code `Bash` call running two `fin`s journals `tool: shell`, both commands; an opaque line `opaque: true`.
- [ ] **6.3 Implement**; regenerate types; update goldens.
- [ ] **6.4 Spec.** "Design (2026-11-23, #322)" in agent §12.2; arch §21.1 if the payload list there names the fields.
- [ ] **6.5 Verify.** `rtk cargo test -p fin-core events`, `rtk pnpm --filter @finisher/core-types generate` (no diff after), `rtk pnpm --filter finisherd test agent-journal`, `rtk cargo build -q -p fin-core --target wasm32-unknown-unknown`, `rtk pnpm gates`. Commit `feat(journal): agent.toolCall v2 in the neutral shape; stored names outside the table are kept (#322)`.
- [ ] **Batch C review (Codex):** a resumed built-in session over old nodes sends unchanged requests; no reader of `payload.tool`/`payload.input` is left outside `tool-call.ts` (`rtk proxy grep -rn "p\.tool\|payload\.tool\|\.input" apps/finisherd/src/agent`); nothing unscrubbed reaches the journal through the tolerant read.

---

## File ownership

| Task | Owns (creates or edits) |
|---|---|
| 1 | `crates/fin-errors/**` (new), `packages/contracts/errors.json`, `src/generated/errors.ts`, `src/error-catalogue.ts` (+ test), `packages/core-types/scripts/generate.mjs`, `scripts/check-generated-types.mjs` (+ test), `Cargo.toml`, `Cargo.lock`, `packages/contracts/package.json` |
| 2 | `crates/fin/src/output.rs`, `output_codes*.rs` (deleted), `output_tests.rs`, `crates/fin/Cargo.toml`, `apps/finisherd/src/console/{exit-codes,format,dev-plugin,client}.ts`, `console.test.ts`, the two `FIN_ERROR_CODES` importers, `packages/preview/src/session/snapshot.ts` (+ test) |
| 3 | `packages/contracts/src/errors.ts`, `apps/finisherd/src/errors.ts`, the server's encode point, `crates/fin/tests/support/mod.rs` (`finish`), `crates/fin/tests/catalogue_details.rs`, `vitest.config.ts` |
| 4a–4e | their `crates/fin-errors/src/codes/<feature>.rs`, their lines of `untyped.txt`, the raise sites the compiler names; 4a also `crates/fin-core/src/error.rs`, `crates/fin-core/Cargo.toml` |
| 5 | `packages/contracts/src/agent-nodes.ts`, `agent-events.ts`, `agent.ts`; `apps/finisherd/src/agent/{tool-call,runtime-engine,store,store-rows,console,rpc}.ts`, `builtin/loop-history.ts`, `cli/resume.ts`, the adapters' kind tables |
| 6 | `crates/fin-core/src/events/{payloads/agent,wire_agent,kinds,names}.rs` and their tests, `apps/finisherd/src/agent/journal.ts`, regenerated `packages/core-types` |

## Dependencies

- **Can start now:** Task 1 (new files only, plus four small edits). Task 5 (no dependency on Tasks 1–4; `id` is the name until D54's ids exist, then `tool-call.ts` calls the registry's resolver: one line).
- Task 2 after 1. Task 3 after 2. Tasks 4a–4e after 3, in parallel. Task 6 after 5.
- **D54 plan** (`2026-11-23-arch-fin-commands.md`): its Task 1 gives the ids and the alias resolver Task 5's upcast uses for old names; its Task 3 also edits `finish()` (see Collisions).
- Not needed: 7G, schema 9 (U2 stage 1), 6F.

## Collisions

- **`2026-11-23-arch-registries.md` (XCUT-8, #230).** It leaves `output.rs`, `output_codes*.rs`, `console/exit-codes.ts`, `contracts/src/errors.ts` and the code half of `console.test.ts` to D51 and provides the generator. Three things to settle with it: (1) **its table row for D51 names a TypeScript source** (`packages/contracts/src/errors/<feature>.ts`, generated `errors-index.ts` and `crates/fin/src/output_codes_gen.rs`); this plan's source is Rust (`crates/fin-errors/src/codes/<feature>.rs`, Task 1 point 1) and its generated files are `packages/contracts/errors.json` and `src/generated/errors.ts`: that row, and its Spec correction 1 (which rewrites arch §4 rule 4 to move error types out of Rust), should follow this plan; (2) this plan adds one emitter (`scripts/registries/error-codes.mjs`) and one line in `scripts/gen-registries.mjs` once its Task 2 exists, and registers the catalogue export in its `scripts/regen.mjs`; Task 1 here can start before that with a hand-written `codes/mod.rs`; (3) `.gitattributes`: `merge=union` for `crates/fin-errors/tests/data/classes.txt` (the ledger; it meets that plan's conditions, Task 1 point 5); the generated `errors.json` and `generated/errors.ts` are resolved by regeneration, not union. It refers to this plan as `2026-11-23-arch-errors.md` and `2026-11-23-arch-fin-commands.md`: the plan was split into this file and `2026-11-23-arch-fin-commands.md`.
- **`2026-11-23-arch-fin-commands.md`**: both edit `crates/fin/tests/support/mod.rs` `finish()` (errors here, success documents there): Task 3 lands first, its Task 3 adds a branch beside it. Both extend `scripts/check-generated-types.mjs`/`check-registry.mjs` separately (no shared lines).
- **`-arch-seen-rev.md` (D41)** adds conflict details (the other author, what changed) and **`-arch-subject.md` (D53)** may change `SCOPE_DENIED` details: each declares its details in `codes/core.rs`/`codes/auth.rs` if it lands after Task 3, else Task 4 types them. **`-arch-client-gates.md` (D49)**: its skew test (a client one version behind) is the consumer of Task 3's `class` and Task 5's open kinds. **`-arch-client-additions.md` (D50)**: presence and patch streams add union members, not node kinds; `ClientContext` on prompts does not touch node payloads. **`-arch-vocabularies.md`, `-arch-store-seam.md`, `-arch-job-inputs.md`**: no shared file expected (each adds error codes: a row in its feature file after Task 2).
- **Running streams.** Every stream that adds a code today edits `output_codes*.rs` and `exit-codes.ts`: after Task 2 it adds a row in its feature file instead (tell P4 plugins, P3b, 7G Tasks 11–14, 6B-2, AG1, MD1, S1 when Task 2 merges; a branch rebased over Task 2 fails to compile on the deleted files, which is the signal). `packages/core-types/schema/fin-core.schema.json` and `src/generated/index.ts` are regenerated by `plug-451-artifact-schema`, `sp6b2-c-fix`, `svg-fonts` and schema 9: Task 1 does not change them (its outputs are new files), Task 6 does (regenerate on rebase). `Cargo.toml`/`Cargo.lock`: any stream adding a crate. Task 5's files under `apps/finisherd/src/agent/` are also AG1's ground (agent safety: `permissions.ts`, `rules.ts`, `reach.ts` are not touched here; `runtime-engine.ts` at 575 lines is near the limit: Task 5 moves `#toolStarted`'s payload building into `tool-call.ts`, a net reduction). 7E-2 (`sp7e2-*`) edits `claude/map.ts`/`codex/map.ts`: Task 5 only adds an exported table beside each. No file of `win-followups`, `mac-hook-ready`, `p3-*` or `arch-d40-schema9` is touched (checked with `git diff --name-only` against the integration branch, 2026-11-23).

## Spec corrections

1. Agent spec §15, the D51 amendment: "today `crates/fin/src/output_codes.rs` and `output_codes_media.rs` … hold the lists" → "`output_codes.rs`, `output_codes_agent.rs`, `output_codes_media.rs` and `output_codes_analysis.rs`" (four files, `crates/fin/src/output.rs:21-28`).
2. Control-plane spec §4.13, the D51 note: "listed by hand in `fin`'s `output_codes.rs`" → the same four files.
3. Arch §2 row D51 cites §19 only; the tool-call half is decided in §8.1: add "(§8.1, §19)".
4. Arch §19 first bullet, after Owner question 1: "`{ code, message, details, fix? }`" → "`{ code, message, details, fix?, class? }` (`class` is stamped by the server from the catalogue)".
5. Arch §4 rule 4: "model, op, diff and error types are owned by `fin-core`" → "model, op and diff types are owned by `fin-core`, error codes and their details by `fin-errors`; both are exported as JSON Schema, from which TypeScript types are generated". (The registries plan proposes the opposite wording; one of the two must go.)
6. Agent spec §12.2 lists `AGENT_TOOLS` as the tool kinds an entry holds; as built every Claude Code and Codex tool name but the shell-less built-in ones is journaled as `other` (`journal.ts:90`, `names.rs:462`). Record it as a known gap closed by #322 Task 6 (to confirm in step 6.1).

## Owner questions

1. **An optional `class` on the wire error.** Arch §19 fixes the shape `{code, message, details, fix?}`. A reader that does not know a code (a client one version behind, D39/D49) cannot tell "retry later" from "failed".
   1. Add an optional `class` (`usage | validation | conflict | unavailable | internal | denied | pending`), stamped by the server.
   2. No new field: an unknown code is always treated as `internal`.
   - **Recommendation: 1**: additive, one field, and it is what lets an older client behave correctly on a code added after it shipped.

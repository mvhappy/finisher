# P0: Parity gates and dogfood packs — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer: `opus` for semantics (what counts as a private door and which §2.3 row a site maps to, name resolution with no kernel fallback, start-up without bundled roles), `sonnet` for plumbing (scenarios, generators, moves, docs). **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.**

**Goal:** the first-class principle (fc §2.1) is checked by CI, and the last built-ins that are host files become bundled packs. After P0:
- **P0a, gates (fc §2.4 gates 1–4):** `pnpm gates` refuses any read of a plugin's `source`, a publisher scope or a plugin id in host code outside an allow-list whose every entry names its fc §2.3 row (gate 3), and refuses any bundled plugin id in client code at all (fc §14.0 answer 6); the **fork test** runs for `@finisher/captions-basic` and the two SDK examples (gate 1; speech already has it); the **deletion test** runs with every bundled plugin disabled (gate 2); the handbook's rows for consumable kinds and served methods are **generated from `HOST_FEATURES`** plus doc comments, with a drift gate (gate 4). The unmoved roles, saved prompt, skills and format templates are allow-list **debts**.
- **P0b, packs (fc §2.5, §14.0 answer 2):** `@finisher/formats` (the four first-party templates) and `@finisher/agents` (seven roles, the saved prompt `make-shorts`, twenty `fin guide` skills) replace the host files, each with its `BUNDLED_PLUGINS` row, its fork test and its deletion-test leg; the debts leave the allow-list; **no kernel fallback hides a disabled pack** (`NAME_UNQUALIFIED` naming the pack to enable).

**Spec:** `docs/specs/2026-11-15-plugins-first-class-design.md` revision 15 (cited *fc §n*): §2.1 (the three properties), §2.2 (kernel), **§2.3 (the closed table of allowed differences; Decision P2)**, **§2.4 (gates 1–4 and their as-built line)**, **§2.5 (which built-ins take plugin form; "no kernel fallback hides a disabled pack"; the `BUNDLED_PLUGINS` rule)**, §3.14 (feature ids), §4.4 (name steps; "what is written down is the qualified id"), §7.3 (CI runs the fork test), §7.4 (the handbook under `docs/plugins/`, generated), **§8.1 row P0**, §9 (`NAME_UNQUALIFIED`), **§14.0 answers 2, 6 and 11** and **"Owner decision (2026-11-28)"**, whose judged addition "Where the dogfood moves go" splits P0 into P0a and P0b. Plugins spec (*pl §n*): §4.1 (reserved publishers), §5.1–5.3 (sources), §11 (closed name tables). 8C plan (`2026-11-15-sub-project-8c-analysis-speech.md`) Tasks 21–22 as built (the speech fork and the analysis leg of gate 2). 8J plan (`2026-11-28-sub-project-8j-agent-content.md`, written in parallel): its consumer tasks for `roles`, `prompts` and `skills` and its §4.4 name-step task, referred to by name.

**Branch:** this plan on `p5-plan-p0` (from `p5-plugin-plans`). Implementation from the integration branch `home/sp4c-edit-breadth`, **one branch per task**, `p0-t<N>-<slug>` (named in each task), merged into integration green on Linux x86_64 by the controller. Read at `0cb613e8` (`p5-plugin-plans`: integration `a6d91d11` plus spec revision 15), 2026-11-28.

**Depends on:** P0a: 8A, 8B, 8C Tasks 21–22 (all built). P0b: P0a's Task 1 (the gate whose debts it clears) and, for `@finisher/agents`, **8J's consumer tasks** for `roles`, `prompts` and `skills` and **8J's name-step task** (`editor` means `@finisher/agents:editor`). `@finisher/formats` needs no 8J task (`formatTemplates` is consumable today); owner question 3 asks whether it starts before 8J. **Not waiting for:** 8I (the resolver; P0b's template step is §4.4 step 5 only, as 6E was to ship, fc §8.2), 8K, sub-project 9.

**Decided, not reopened:** fc §14.0 (2026-11-18) answers 2 (dogfood built features too; `@finisher/formats` beside `@finisher/agents`), 6 (gate 3 extends to the client, strict), 11 (P0 now); "Owner decision (2026-11-28)" (P0a now, P0b after 8J's consumers). **Where the spec body disagrees, these win:** §8.1's 8J row still lists "`@finisher/agents` replacing the role and prompt files" inside 8J; the 2026-11-28 judged addition moves the packs to P0b, so 8J builds the consumers and P0b ships the pack.

**Builds on, as built** (read at `0cb613e8`):
- **Sources and publishers.** A plugin row's `source` is `bundled | registry | dev` (`packages/contracts/src/plugins.ts:115` `PluginSourceSchema`; `apps/finisherd/src/control/migrations/plugins/0001.ts:26` its `CHECK`; Rust `SourceKind` in `fin-registry`, `SourceClass` in `fin-plugin-api/src/validate/mod.rs`). Reserved publishers `RESERVED_PUBLISHERS = ["finisher", "fin", "official", "system", "local"]`, `DEV_PUBLISHER = "dev"` (`crates/fin-plugin-api/src/manifest/id.rs:12,14`, read by `is_reserved`/`is_dev`, `:109,113`); finisherd's own `DEV_PUBLISHER = "@dev/"` (`plugins/host/dev.ts:34,137`).
- **Bundled packages.** `resources/plugins/bundled/{captions-basic,speech}`; `crates/fin-node/build.rs:22` hashes every folder into the compiled-in list (`bundled_gen.rs:180`), which must be a subset of fin-core's closed `BUNDLED_PLUGINS = ["finisher/captions-basic", "finisher/speech"]` (`crates/fin-core/src/events/plugin_names.rs:10–13`; read by name in `events/names.rs:224`); `ANALYZERS`, `MODELS` beside it (`:18`, `:23–32`). Bundled content packs install enabled, code plugins disabled (8A); an owner-disabled bundled pack stays off across restarts (`scripts/e2e/plugins.mjs` step 12). `apps/finisherd/src/plugins/bundled.ts` (154 lines): `bundledIntegrity()` `hashesOnly` (`:24,36`), the source check `:115`; a native pack without this platform's executable is omitted in dev builds (`:137`).
- **The fork helpers.** `scripts/e2e/speech-lib.mjs` (218 lines) `forkTree(src, dest, {from, to, languages})` (`:67–108`: every text file's `@pub/name` and `pub/name` rewritten, a non-text file naming the id refused, `bin/` byte for byte, `languages` the 8C test hook's one extra edit); `scripts/e2e/plugins-lib.mjs` (186 lines) `makeRegistry(work, name, dir, publishers)` with `publishDir(src, id)` (`:131–169`), `finPlugin`/`mustPlugin` (`:14,29`); `scripts/e2e/plugin-code-lib.mjs` (142 lines) `stageExamples(work)` (`:28`) builds and stages both examples, `examplesRunHere()` (`:21`). `scripts/e2e/speech.mjs` (350 lines) steps 8–9 (`:296–330`) are gate 2's analysis leg and gate 1 for speech: fork, throwaway registry with publisher `e2e`, `registry.add`/`refresh`, `plugin.plan` (warns `thirdPartyCode`), install, enable, `fin-plugin test --profile analyzer` on the fork (the bundled tree cannot be run through `fin-plugin`: `PLUGIN_MANIFEST_INVALID {reason: reservedPublisher}`, `crates/fin-plugin-api/src/validate/kind.rs:22`, because the CLI and harness validate as `SourceClass::Registry`, `fin-plugin-cli/src/cmd/mod.rs:27`, `fin-plugin-test/src/plugin.rs:125`).
- **Examples.** `examples/plugins/rust-tools` and `ts-tools` (`@example/*`, `kind: code`, `contributes.commands`); `scripts/e2e/plugin-code.mjs` (323 lines) publishes them under publisher `example` (`:128–129`) and runs their commands. Conformance profiles are `command | hook | analyzer` only (`crates/fin-plugin-test`); there is no `content` profile (8J adds it, fc §7.3).
- **`HOST_FEATURES`** (`crates/fin-plugin-api/src/features.rs`, 276 lines; `:182–240`): six `Feature::Kind` rows (`fontCatalogs`, `captionStyles`, `commands`, `hooks`, `formatTemplates`, `analyzers`), five `Field` rows (`:143–155`), nine `Call` rows, `Model` and `Wire` rows; `PENDING_FEATURES` empty (`:241`); tests `crates/fin-plugin-api/tests/host_api_features.rs` (`every_consumed_kind_and_served_method_has_one_id`). `HostMethod` variants carry doc comments (`protocol/calls.rs:18–49`); **`ContributionKind` variants carry none** (`contribution.rs:32–79`), and `Contributes` is hand-written, not `JsonSchema` (`manifest/contributes.rs:107–124`, 273 lines). No `docs/plugins/` exists.
- **Generators.** `pnpm regen` (`scripts/regen.mjs`, 482 lines) runs stage-2 exporters by row `{stage, input, run, outputs}` (`:74–110`; e.g. `crates/fin-errors/examples/export_catalogue.rs`) and proves a fixpoint; `scripts/gates.mjs` (160 lines) lists the checks (`ro(...)` read-only, parallel; `:16–101`). Line-based source checks with marker comments are the house style (`scripts/check-principal-kind.mjs`, 159 lines; `check-test-hooks.mjs`, 111).
- **Host content that P0b moves.** Roles: `apps/finisherd/src/agent/roles/*.json` (7 files) read by `loadRoles(dir = new URL("./roles/", import.meta.url))` (`agent/roles.ts:143`, 189 lines), loaded at start in `agent/wiring.ts:423–424` (575 lines; **split first**) with `checkRoleTopics(roles, BUNDLED_TOPICS)`; `editor` is the bare default (`agent/planner.ts:72`; `agent/session-environment.ts:26` `d.roles.get("editor")!`; `agent/rpc.ts:275`). Saved prompt: `agent/prompts/make-shorts.json`, `BUNDLED_DIR` and `loadBundled` (`agent/saved-prompts.ts:199–206`, 336 lines; owner over project over bundle, `:5–9`). Skills: `agent/skills/*.md` (20 files), `loadTopics(dir = new URL("./skills/", …))` (`agent/guide.ts:75`, 134 lines). **Not a debt:** `agent/builtin/prompts/compaction-v1.md` is the built-in loop's own prompt (`builtin/compact.ts:34`), and the three agent providers stay kernel (fc §2.5).
- **Templates.** `crates/fin-media/src/export/template.rs` (552 lines) `FIRST_PARTY_JSON` `include_str!`s the four files (`:161–166`), `first_party()`/`find()` (`:173–183`); `test-av1-aac.json` only under the `testing` feature (`:167–169`; never shipped, not a debt). fin-node exposes `templateList`/`templateFind` (`crates/fin-node/src/media/render_facts.rs:180–192`). finisherd: `resolveTemplateRef` sends a bare name to `templateFind` and `@pub/pack:name` to the pack (`media/preflight.ts:137–145`, 282 lines); the default pick `PICK_TALL = "social-9x16-1080p"`, `PICK_WIDE = "master-16x9-1080p"`, `PICK_FALLBACK = "av1-web"` goes through `firstParty()` (`media/render.ts:47–49,115,211,215`, 277 lines); `--list-templates` lists `templateList()` then the packs (`media/templates.ts:73`, 79 lines); `templateName` writes a pack's as `@pub/pack:name`, a first-party one bare (`render.ts:121`). fin-workers' render tests call `template::find` (`render_encode_test.rs:25`, `render_fail_closed_test.rs:15`). **As-built deviation from fc §8.2's 6E row:** 6E did not ship §4.4's bundled-name step for templates; bare names reach the compiled-in tables.
- **Errors.** `NAME_UNQUALIFIED` is in no code table (`crates/fin-errors/src/codes/plugins.rs` holds the plugin rows); 8J's name-step task is its first raiser.

**Architecture (P0 slice):**
- `scripts/check-private-door.mjs` (+ `.test.mjs`) and `scripts/private-door-allow.json`: gate 3, host and client; in `pnpm gates`.
- `scripts/e2e/fork-lib.mjs` (+ test): `forkTree` moved out of `speech-lib.mjs`, generic; `scripts/e2e/fork.mjs` (captions-basic, both examples; later the two new packs); `scripts/e2e/deletion.mjs` + `deletion-lib.mjs` (+ test).
- `crates/fin-plugin-api/src/handbook.rs` (pure rows from `HOST_FEATURES` and `schemars` descriptions), `crates/fin-plugin-api/examples/export_handbook.rs`, a `regen` stage-2 row writing `docs/plugins/host-features.md`; `scripts/check-handbook.mjs` in `pnpm gates`.
- `resources/plugins/bundled/formats/` and `resources/plugins/bundled/agents/` (content packs); `BUNDLED_PLUGINS` gains `finisher/formats` and `finisher/agents`.

## Global Constraints

- **File sizes:** non-test source ≤ 600 lines, tests ≤ 1,500; re-count with `wc -l` before editing and split first. Near the limit: `apps/finisherd/src/agent/wiring.ts` **575**, `main.ts` 566, `crates/fin-media/src/export/template.rs` 552, `plugins/host/processes.ts` 523.
- **Primitive ops live only in `fin-core`:** P0 adds no op, no model field, no `SCHEMA_VERSION` bump. Moving the templates changes no render output (the digest test in Task 9 is the guard).
- **TypeScript model types are generated** (`rtk pnpm --filter @finisher/core-types generate`; `check-generated-types.mjs`); P0 adds none by hand. Removing `templateList`/`templateFind` from fin-node regenerates its `.d.ts`.
- **Feature ids:** P0 consumes no new kind and serves no new method, so **`HOST_FEATURES` gains no row** and `HOST_API` stays `1.6.0`; the handbook reads it, never edits it.
- **Errors** are rows in `crates/fin-errors/src/codes/<feature>.rs` with typed details; the catalogue regenerates (`pnpm regen`). P0 raises `NAME_UNQUALIFIED` (row owned by 8J's name-step task; Task 8 adds the `reason: noDefault` variant if that row lacks it).
- **New RPCs, job kinds and commands go in their feature module; never edit a generated index.** P0 adds none. Gates join `scripts/gates.mjs` by one `ro(...)` line each.
- **No new dependency** (crate or npm). If one becomes necessary, `rtk pnpm check:dep-age` before merge (AGENTS.md).
- **Tracked files never name hosts, users, absolute paths or local-only files**; the allow-list and the handbook included.
- **Testing:** `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace`, `rtk cargo clippy --workspace --all-targets -- -D warnings`, `rtk pnpm test`, `rtk pnpm gates`, `rtk pnpm e2e -- <scenario>`. One `CARGO_TARGET_DIR` per worktree, outside the checkout; `df -h` before a full build.

## Batches

| Batch | Tasks | Needs | Branch prefix | Can run beside |
|---|---|---|---|---|
| **A** Gate 3: no private door (host, client, debts) | 1–2 | integration (now) | `p0-t1`, `p0-t2` | B, C |
| **B** Gates 1–2: fork and deletion tests | 3–5 | integration (now); 5 after 3 | `p0-t3`…`p0-t5` | A, C |
| **C** Gate 4: the generated handbook and its drift gate | 6 | integration (now) | `p0-t6` | A, B |
| **D** P0a as built | 7 | A–C | `p0-t7` | — |
| **E** `@finisher/formats` | 8–9 | A (Task 1), B (Tasks 3–5); owner question 3 | `p0-t8`, `p0-t9` | F |
| **F** `@finisher/agents` | 10–11 | A, B; **8J's consumer tasks and name-step task on integration** | `p0-t10`, `p0-t11` | E |
| **G** P0b as built | 12 | E, F | `p0-t12` | — |

**Shared files (serialise the commits that touch them):**
- `scripts/private-door-allow.json`: Tasks 1–2 create it; Tasks 9 and 11 remove their debts; any other batch that adds a site adds its entry in the same commit (fc §2.3 Decision P2: a row-less site amends §2.3 first).
- `crates/fin-core/src/events/plugin_names.rs` (`BUNDLED_PLUGINS`): Task 8 adds `finisher/formats`, Task 10 `finisher/agents`; additive, rebased at merge (8D–8H add theirs).
- `scripts/gates.mjs`: Tasks 1 and 6 add one line each.
- `scripts/e2e/fork.mjs`, `deletion.mjs`: Tasks 4–5 create; Tasks 9 and 11 add a leg each.
- `apps/finisherd/src/agent/wiring.ts` (575): Task 10 extracts the content loading into `agent/content-wiring.ts` before changing it (8J's consumer tasks may already have; rebase onto theirs).

## Decisions taken here

1. **Gate 3 reads lines, not an AST**, as `check-principal-kind.mjs` does: comment lines (`//`, `///`, `//!`, `*`, `/*`) and tests (`/test/`, `/tests/`, `*.test.*`, `*_test.rs`, `fixtures/`, `testdata/`) are not read, nor generated files (`*/generated/*`, `bundled_gen.rs`'s output). **Host code** is `apps/finisherd/src/`, `packages/contracts/src/` and every `crates/*/src/` and `build.rs` except plugin code (`crates/fin-analyze`, `crates/fin-plugin-sdk`, `examples/`, `resources/plugins/`). **Client code** is `crates/fin/src/`, `packages/preview/src/`, `apps/finisherd/src/console/` and any future `apps/<client>/`: there, a bundled plugin id is refused with no allow-list (answer 6); a `source` read for display is a host-side row (`whatItIs`) and allowed by entry.
2. **Six patterns**, each refused as `PRIVATE_DOOR <path>:<line>: <pattern>: <text>`: (P1) a `source` compared with a source literal (`bundled|registry|dev|local`), either side, `===`/`!==`/`==`/`!=`, or a `switch` on `.source` with such cases; (P2) Rust `SourceClass::`/`SourceKind::` variants and `"bundled" | "registry" | "dev"` match arms; (P3) a derived bundled flag read (`.bundled` on a plugin row, install or analyzer row; `bundled?.(`); (P4) a publisher-scope read (`is_reserved()`, `is_dev()`, `RESERVED_PUBLISHERS`, `DEV_PUBLISHER`, `.publisher()` compared with a literal, `startsWith("@dev/")`); (P5) a plugin-id literal `"@?<reserved>/<name>"` that is not a workspace package name (read from every `package.json` `name`: `@finisher/contracts`, `@finisher/core-types`, …), plus every bundled id read from `resources/plugins/bundled/*/finisher-plugin.json`; (P6) a `BUNDLED_PLUGINS` read. P5 also refuses the unqualified `finisher/<bundled>` spelling.
3. **The allow-list is a file, entry by entry, with counts.** `scripts/private-door-allow.json`: `{ "rows": { <key>: "<§2.3 row title>" }, "entries": [{ "path", "sites": <n>, "row": <key> | "debt", "closes"?: "<task>", "why" }] }`. A file may hold only as many matching lines as its entries' `sites` sum (a new site in an allowed file fails too); an entry with no match is stale and fails; a `debt` entry must name the task that closes it. The **row keys are the thirteen rows of fc §2.3 in order**: `whatItIs`, `verifiedBy`, `installedBy`, `thirdPartyCode`, `removable`, `publisherScopes`, `diagnostics`, `licence`, `agentVisible`, `egressDefault`, `shortName`, `fallback`, `keyChords`; a test parses §2.3's table and fails when the titles drift. Review: the file's changes are reviewed like a licence exception (the PR states each new entry's row).
4. **The fork test addresses forks by qualified ids** (fc §2.3, last paragraph) and compares **behaviour**, not provenance: outputs, written records minus the plugin id, and profile findings; the provenance rows (thirdPartyCode warning, keyed diagnostics, `installed disabled` for code) are asserted as the expected differences. Design addition 6's per-plugin records do not exist yet; when they land, the comparison moves to them.
5. **The deletion test is an e2e scenario**, not a unit test: it must start a real server with the bundled rows disabled. "Every bundled plugin" is read at run time from `plugin.list` (`source: bundled`), so P0b's packs and 8D–8H's join it without an edit; a pack added later must give its feature-return leg (Tasks 9, 11 do so for theirs).
6. **The handbook's prose lives on the Rust types**: a consumed kind's text is the doc comment of its contribution item type (via `schemars`' `description`), a served method's the doc comment of its params type and its `HostMethod` variant, a field's on the `Feature::Field` constant. The page is written by `pnpm regen`; drift is `check-handbook.mjs` re-rendering and comparing. Designed and unconsumed kinds stay listed by hand in fc §3 (gate 4's text).
7. **No source-dependent fallback is added for the packs.** A bare template or role name reaches a bundled pack's definition by fc §4.4 step 5 ("the one bundled plugin's that defines it"), which is the `shortName` row, never by a host copy; the `fix` naming the pack to enable is computed from the installed rows (the disabled bundled plugin whose manifest defines the name), so no bundled id is written in host code.

## Batch A: gate 3, no private door

### Task 1: The private-door gate and the host allow-list — tier: opus — A

**Depends on:** integration. **Branch:** `p0-t1-private-door`.
**Files:** `scripts/check-private-door.mjs`, `scripts/check-private-door.test.mjs`, `scripts/private-door-allow.json`, `scripts/gates.mjs` (one `ro` line).
**Failing tests first:** `check-private-door.test.mjs`: `source_literal_compare_refused` (P1, both sides, `switch`), `derived_bundled_flag_refused` (P3), `dev_prefix_check_refused` (P4), `plugin_id_literal_refused` (P5; `@finisher/speech` and `finisher/speech`), `workspace_package_names_are_not_ids` (`@finisher/contracts` passes), `comments_tests_generated_not_read`, `allowed_file_over_its_count_refused`, `stale_entry_refused`, `entry_without_row_refused`, `debt_without_closer_refused`, `rows_match_spec_table` (parses fc §2.3), `real_tree_passes` (the repository as committed).
- [ ] Tests → FAIL; implement Decisions 1–3 for the TypeScript host (`apps/finisherd/src`, `packages/contracts/src`), the allow-list below; → PASS. **Commit** `feat(gates): no private door in host code (fc §2.4 gate 3)`.

**The TypeScript host allow-list** (surveyed with `git grep` at `0cb613e8`; the implementer re-runs the survey and the counts are the gate's):

| Path (sites, lines) | Row | Why |
|---|---|---|
| `plugins/lifecycle.ts` (`:74, 196, 256, 342, 359`) | `installedBy` | `system:bundled` asker; an owner's switch kept across a bundled update; only registry content auto-updates; the bundled install row |
| `plugins/lifecycle.ts` (`:172`) | `whatItIs` | a dev plugin has no store folder |
| `plugins/lifecycle.ts` (`:308`) | `removable` | `PLUGIN_BUNDLED`: disable, not remove |
| `plugins/lifecycle.ts` (`:328`) | `publisherScopes` | a bundled id held by another source |
| `plugins/lifecycle.ts` (`:390, 407`) | `verifiedBy` | a revoked bundled pack restored when its files match the compiled hash |
| `plugins/plans.ts` (`:76`; `:125`; `:152`) | `verifiedBy`; `installedBy`; `whatItIs` | registry root changed; bundled updates with the app; dev has no refill |
| `plugins/store-sync.ts` (`:62, 101`; `:99`) | `installedBy`; `whatItIs` | the reinstall fix and the deferred bundled restore; dev has no store folder |
| `plugins/bundled.ts` (`:115`), `plugins/content.ts` (`:169`) | `verifiedBy` | compiled-in hash; `PLUGIN_BUNDLED_MISMATCH` vs `PLUGIN_REVOKED` |
| `plugins/registries.ts` (`:232`), `plugins/host/program.ts` (`:49`) | `whatItIs` | dev rows live for one run, from their own folder |
| `plugins/host/dev.ts` (`:34, 137`; `:159`) | `publisherScopes`; `removable` | `@dev` only by `--plugin-dir`; gone at server stop |
| `plugins/host/commands.ts` (`:56`), `plugins/host/hooks.ts` (`:190, 235`) | `agentVisible` | dev never visible to agents |
| `plugins/host/hooks.ts` (`:329, 335`), `hooks/plugin-closed.ts` (`:46`) | `installedBy` | the fix says "restart to restore from the app" for bundled |
| `plugins/host/processes.ts` (`:203`), `plugins/host/log.ts` (`:245`) | `diagnostics` | named by name, else keyed hash |
| `analysis/run-wiring.ts` (`:50`), `analysis/choose.ts` (`:92`; `:98`) | `shortName`; `fallback` | a bare analyzer name and the unnamed choice reach the bundled one only |
| `console/plugin-render.ts` (`:112`), `console/plugin.ts` (`:100`) | `whatItIs` | the console shows where a plugin came from |
| `control/migrations/plugins/0001.ts` (`:26`), `packages/contracts/src/plugins.ts` (`:115`) | `whatItIs` | the vocabulary's definition |
| `analysis/test-hooks.ts` (`:16, 32`) | `debt`, closes 8C Task 25 | the speech language test hook, test-hooks builds only (`check-test-hooks.mjs`); owner question 2 |

**Design point (recommendation first):** (a) keep the derived `bundled` flag (P3) allow-listed where it is computed (`run-wiring.ts:50`) and read (`choose.ts`), since it is the `shortName`/`fallback` rows' one derivation; (b) forbid derived flags and read `source` directly. (a): fewer sites, and a new reader of the flag still fails P3.

### Task 2: The gate in Rust and in client code, and the content debts — tier: sonnet — A

**Depends on:** Task 1. **Branch:** `p0-t2-private-door-rust-client`.
**Files:** `scripts/check-private-door.mjs` (Rust patterns, the client rule, content debts; split into `scripts/private-door/{patterns,client,debts}.mjs` if it passes 300 lines), its test, `scripts/private-door-allow.json`.
**Failing tests first:** `rust_source_class_refused` (P2), `rust_reserved_publisher_read_refused` (P4), `rust_bundled_plugins_read_refused` (P6), `client_bundled_id_refused_with_no_allow_list` (an entry for a client path is itself refused), `client_source_display_allowed_by_entry`, `content_debt_stale_when_files_gone`, `new_host_content_dir_refused` (an `include_str!("templates/…")` or `new URL("./roles/"…)` outside a debt entry), `real_tree_passes`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(gates): no private door in Rust and client code; content debts`.

**The Rust allow-list:**

| Path (lines) | Row |
|---|---|
| `fin-plugin-api/src/manifest/id.rs` (`:12, 14, 109, 113`), `validate/kind.rs` (`:22, 32`) | `publisherScopes` |
| `fin-plugin-cli/src/cmd/mod.rs` (`:27`), `fin-plugin-test/src/plugin.rs` (`:125`), `fin-registry/src/editor/publish.rs` (`:206`) | `publisherScopes` (the tools validate as a publishable package) |
| `fin-plugin-api/src/validate/mod.rs` (`:234`; `:260`) | `licence` (see owner question 1) |
| `fin-registry/src/plan/mod.rs` (`:194, 205`; `:215`), `fin-registry/src/store.rs` (`:453`) | `whatItIs`; `thirdPartyCode` |
| `fin-registry/src/plan/names.rs` (`:47`) | `installedBy` (the re-pointing window is a registry update's) |
| `fin-node/src/registry/mod.rs` (`:220, 389, 548–550`), `fin-node/src/models/store.rs` (`:195`) | `whatItIs` (mapping the vocabulary) |
| `fin-node/src/registry/log.rs` (`:89–91`), `fin-core/src/events/plugin_names.rs` (`:10–13, 65`), `fin-core/src/events/names.rs` (`:149, 179, 224`), `fin-node/src/bundled.rs` (`:55`) | `diagnostics` |
| `fin-node/build.rs`, `fin-node/src/bundled_gen.rs`, `fin-node/src/registry/bundled.rs` | `verifiedBy` |
| `fin-node/src/models/fetch.rs` (`:138–142`) | **no row**: owner question 1; until answered a `debt` closing "owner question 1" |

**Client code** (`crates/fin/src`, `packages/preview/src`, `apps/finisherd/src/console/`): no bundled id today (verified: `git grep` finds none); the two console `source` displays are Task 1's `whatItIs` entries. **The content debts** (`row: "debt"`): `apps/finisherd/src/agent/roles.ts` (`loadRoles`' default directory) and `agent/roles/`, `agent/saved-prompts.ts` (`BUNDLED_DIR`) and `agent/prompts/`, `agent/guide.ts` (`loadTopics`' default, `BUNDLED_TOPICS`) and `agent/skills/` (all closing Task 11); `crates/fin-media/src/export/template.rs` (`FIRST_PARTY_JSON`, `first_party`, `find`), `crates/fin-node/src/media/render_facts.rs` (`templateList`, `templateFind`), `apps/finisherd/src/media/{preflight,render,templates}.ts` (their callers) and `crates/fin-media/src/export/templates/` minus `test-av1-aac.json` (closing Task 9).

## Batch B: gates 1–2, the fork and deletion tests

### Task 3: One fork helper — tier: sonnet — B

**Depends on:** integration. **Branch:** `p0-t3-fork-lib`.
**Files:** `scripts/e2e/fork-lib.mjs` (+ `fork-lib.test.mjs`), `scripts/e2e/speech-lib.mjs` (re-exports nothing; `forkTree` leaves), `scripts/e2e/speech-lib.test.mjs`, `scripts/e2e/speech.mjs` (import).
**Failing tests first:** `fork-lib.test.mjs` `rewrites_both_spellings_everywhere`, `refuses_binary_naming_the_id`, `keeps_bin_byte_for_byte`, `edit_hook_rewrites_manifest_once` (the speech `languages` edit becomes a caller's `editManifest(m)`), `refuses_nonempty_dest`; `publish_and_install_fork` (a helper `installFork({server, work, src, from, to})`: `makeRegistry` with the fork's publisher, `registry.add`/`refresh`, `plugin.plan`, install, enable; answers the plan's warnings).
- [ ] Tests → FAIL; move and generalise; `rtk pnpm e2e -- speech` (with `FIN_MODELS_DIR`) still passes or skips as before; → PASS. **Commit** `refactor(e2e): one fork helper for every bundled plugin`.

### Task 4: The fork test for `@finisher/captions-basic` and the two examples — tier: sonnet — B

**Depends on:** Task 3. **Branch:** `p0-t4-fork-scenario`.
**Files:** `scripts/e2e/fork.mjs` (a scenario), `scripts/e2e/fork-cases.mjs` (+ test), `.github/workflows/ci.yml` only if the scenario list is not discovered (it is, by `scenarios.mjs`; verify).
**Steps of the scenario:** (1) **captions-basic**: fork to `@e2e/captions-basic`, `fin-plugin validate` the fork (the bundled tree cannot be: `reservedPublisher`, an asserted §2.3 `publisherScopes` difference), install from a throwaway registry; the plan warns no `thirdPartyCode` (content); for each of `bold`, `clean`, `punch`: `fin style add --from @finisher/captions-basic:<n>` and `--from @e2e/captions-basic:<n>` in one project give style records equal except `origin`'s plugin id; a caption rendered by `fin look` with each style gives the same frame hash; (2) **the examples**: `stageExamples`, fork each to `@e2e/{ts,rust}-tools`, `fin-plugin test --profile command` on original and fork give equal findings, both installed from one registry (publishers `example`, `e2e`), and each command `plugin-code.mjs` runs answers the same `data` and commits the same ops (minus the plugin id in `author`) on two copies of one project; (3) the expected differences: the fork's journal entries are keyed hashes where the bundled original's name `finisher/captions-basic` (`diagnostics`). The examples skip with `SKIP fork: examples need <platform>` when `examplesRunHere()` is false.
**Failing tests first:** `fork-cases.test.mjs` `style_records_equal_but_origin`, `command_results_equal_but_author`, `findings_equal`.
- [ ] Tests → FAIL; implement; `rtk pnpm e2e -- fork` → PASS. **Commit** `test(e2e): the fork test for captions-basic and the SDK examples (fc §2.4 gate 1)`.

**Design point:** (a) compare the pack styles by record and by one rendered frame (recommended: the record proves the copy, the frame proves eval reads nothing by publisher); (b) record only.

### Task 5: The deletion test — tier: sonnet — B

**Depends on:** Task 3 (helpers). **Branch:** `p0-t5-deletion`.
**Files:** `scripts/e2e/deletion.mjs`, `scripts/e2e/deletion-lib.mjs` (+ test).
**Steps:** (1) a server; every `plugin.list` row with `source: bundled` disabled by the owner (a native pack omitted in a dev build is listed as omitted and skipped with a line saying so); (2) the server stopped and **started again**: it starts, every bundled row is still disabled, `plugin.list` shows them `disabled`; (3) a project created and opened; primitive-op edits commit (an item insert, `fin item split`, a caption with a `preset:` style, undo, redo); `fin view` prints the timeline, `fin look` renders a frame (hash against `look-golden`'s neighbour fixture or a recorded hash); `fin style add --from @finisher/captions-basic:bold` is `PLUGIN_DISABLED` whose fix says to enable the plugin; (4) **each feature returns, no restart:** captions-basic enabled, the same `style add` succeeds; speech's return is `speech.mjs` step 8 (named in the scenario's log, not repeated); (5) the server's pid is the same throughout (2)'s restart onward.
**Failing tests first:** `deletion-lib.test.mjs` `bundled_rows_from_list`, `omitted_native_pack_skipped_with_reason`, `return_legs_cover_every_bundled_row` (a bundled row with no return leg fails, naming the plugin: Decision 5).
- [ ] Tests → FAIL; implement; `rtk pnpm e2e -- deletion` → PASS. **Commit** `test(e2e): the deletion test with every bundled plugin disabled (fc §2.4 gate 2)`.

## Batch C: gate 4, the generated handbook

### Task 6: Handbook rows from `HOST_FEATURES`, and the drift gate — tier: sonnet — C

**Depends on:** integration. **Branch:** `p0-t6-handbook`.
**Files:** `crates/fin-plugin-api/src/handbook.rs` (pure: `rows() -> Vec<HandbookRow {feature, area, name, summary, requires_line, schema?}>` over `HOST_FEATURES` in order), `crates/fin-plugin-api/src/lib.rs` (module), doc comments on the six consumed contribution item types (`FontCatalogContribution`, `CaptionStyleContribution`, `CommandContribution`, `HookContribution`, the format-template entry, `AnalyzerContribution`) and on the five `Field` constants (`features.rs:143–155`), `crates/fin-plugin-api/examples/export_handbook.rs`, `scripts/regen.mjs` (one stage-2 row: input the example, output `docs/plugins/host-features.md`), `docs/plugins/README.md` (hand-written index: the principle in two paragraphs, a link to fc §2, the generated page), `scripts/check-handbook.mjs` (+ test), `scripts/gates.mjs`; tests `crates/fin-plugin-api/tests/handbook.rs`.
**Failing tests first:** `handbook.rs` `one_row_per_host_feature_in_order`, `every_consumed_kind_has_a_summary` (an empty `schemars` description fails, naming the kind), `every_served_method_has_a_summary`, `every_field_has_a_summary`, `requires_line_is_the_feature_id` (the line a manifest adds: `"requires": ["kind:analyzers"]`), `pending_features_listed_as_reserved` (empty today; a row appears when one is pending); `check-handbook.test.mjs` `drift_fails_with_the_regen_command`, `real_tree_matches`.
- [ ] Tests → FAIL; implement; `rtk pnpm regen`; → PASS. **Commit** `feat(plugins): handbook rows generated from HOST_FEATURES, with a drift gate (fc §2.4 gate 4)`.

**Design point:** (a) one generated page `host-features.md` (consumed kinds with their schema summary, served methods, fields, model and wire rows) now, a page per kind when sub-project 11 publishes the handbook (recommended: gate 4 asks for the rows, §7.4's full handbook is sub-project 11's, fc §8.2); (b) a page per kind now.

## Batch D: P0a as built

### Task 7: P0a as built — tier: sonnet — D

**Depends on:** Tasks 1–6. **Branch:** `p0-t7-docs`.
**Files:** `docs/specs/2026-11-15-plugins-first-class-design.md` (§2.4's as-built line: gates 1 (captions-basic, examples, speech), 2, 3, 4 built, with their scripts; §2.3: the answer to owner question 1; §8.1 row P0: P0a done), `docs/superpowers/plans/2026-11-28-sub-project-p0-parity-gates.md` (as-built notes per task), `docs/plugins/README.md` (the allow-list's review rule).
- [ ] `rtk pnpm gates` and `rtk pnpm e2e -- fork deletion` green on the merged integration; record the runs (date, platform, duration). **Commit** `docs(spec): P0a as built`.

## Batch E: `@finisher/formats`

### Task 8: The `@finisher/formats` pack and the bundled-name step for templates — tier: opus — E

**Depends on:** Tasks 1–2 (so its debt exists to clear), owner question 3. **Branch:** `p0-t8-formats-pack`.
**Files:** `resources/plugins/bundled/formats/{finisher-plugin.json,messages/en.json,templates/*.json}` (the four files `git mv`d from `crates/fin-media/src/export/templates/`; `test-av1-aac.json` stays), `crates/fin-core/src/events/plugin_names.rs` (`finisher/formats`), `apps/finisherd/src/media/{preflight,render,templates}.ts` (bare names by §4.4 step 5), `apps/finisherd/src/plugins/content.ts` (a lookup of bundled packs' templates by local name, if `content.templates` has none), `crates/fin-errors/src/codes/plugins.rs` (`NAME_UNQUALIFIED {kind, reason: noDefault}` if 8J's row lacks the variant), `crates/fin-media/src/export/template.rs` (`FIRST_PARTY_JSON` reads the pack's files by path until Task 9; no behaviour change); tests `apps/finisherd/test/media-templates-pack.test.ts`, `crates/fin-core/tests/events_plugin_names.rs` (existing file or its neighbour), `crates/fin-node/tests/bundled_*.rs` (subset rule).
**Manifest:** `@finisher/formats` 1.0.0, `content`, `hostApi ^1.6`, `requires ["kind:formatTemplates", "field:formatTemplates[].video.encoder"]`, `license MIT`, `contributes.formatTemplates` the four paths.
**Failing tests first:** `bundled_names_include_formats`, `formats_manifest_validates_as_bundled`, `bare_template_resolves_to_bundled_pack` (`av1-web` → `@finisher/formats:av1-web`), `default_pick_goes_through_the_pack` (9:16 → `@finisher/formats:social-9x16-1080p`; fallback `av1-web`), `report_and_hooks_name_the_qualified_id` (§4.4 "what is written down"; owner question 4), `list_templates_has_no_first_party_section` (the pack's rows only), `disabled_pack_bare_name_is_name_unqualified` (`{kind: formatTemplate, name, candidates}`, `fix` "enable @finisher/formats", the id taken from the installed row's manifest, Decision 7), `disabled_pack_default_is_no_default` (`fin render` with no `--template`: `NAME_UNQUALIFIED {kind: formatTemplate, reason: noDefault}`), `registry_pack_never_takes_a_bare_name` (an installed `@acme/fmt` defining `av1-web` changes nothing), `two_bundled_definers_fail_the_start`, `render_digest_unchanged` (the four templates' `renderFactsDigest` over a fixture timeline equals the value before the move).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): bundled @finisher/formats; bare template names by the bundled-name step`.

**Design points (recommendation first):** (1) where step 5 lives: (a) a small `media/template-names.ts` (bundled packs' templates by local name, built from the installed rows at each call, so enable/disable needs no restart) that 8I's resolver later replaces; (b) inside `content.ts`. (2) `--list-templates`: (a) the pack's rows under its qualified ids, bare alias shown beside; (b) bare only.

### Task 9: No compiled-in templates; the formats fork and deletion legs — tier: sonnet — E

**Depends on:** Task 8, Tasks 4–5. **Branch:** `p0-t9-formats-debt`.
**Files:** `crates/fin-media/src/export/template.rs` (`FIRST_PARTY_JSON`, `first_party`, `find` removed; `testing` keeps `test-av1-aac` and gains `fixture(name)` reading the pack's files by `include_str!` path for tests only), `crates/fin-node/src/media/render_facts.rs` (`templateList`, `templateFind` removed; `.d.ts` regenerated), `crates/fin-workers/src/media/{render_encode_test,render_fail_closed_test}.rs` (`fixture`), `crates/fin-media/tests/export_templates.rs` (reads the pack), `scripts/private-door-allow.json` (template debts removed), `scripts/e2e/fork.mjs` (formats leg: `@e2e/formats`, `fin render --template @e2e/formats:av1-web` and `@finisher/formats:av1-web` give the same render facts digest and output hash), `scripts/e2e/deletion.mjs` (formats disabled: `fin render` → `NAME_UNQUALIFIED` with the enable fix; enabled, renders, no restart).
**Failing tests first:** `fin_media_ships_no_template` (no `first_party` symbol outside `testing`; a `check-private-door` stale-debt run), `pack_templates_parse_with_fin_media` (each pack file through `template::parse`), the scenario legs.
- [ ] Tests → FAIL; implement; `rtk pnpm e2e -- fork deletion render` → PASS. **Commit** `refactor(media): the kernel keeps no format template; formats fork and deletion legs`.

## Batch F: `@finisher/agents`

### Task 10: The `@finisher/agents` pack — tier: opus — F

**Depends on:** **8J's consumer tasks** for `roles`, `prompts`, `skills` and **8J's name-step task**, on integration; Task 2. **Branch:** `p0-t10-agents-pack`.
**Files:** `resources/plugins/bundled/agents/{finisher-plugin.json,messages/en.json,roles/*.json,prompts/make-shorts.json,skills/*.md}` (`git mv` from `apps/finisherd/src/agent/`), `crates/fin-core/src/events/plugin_names.rs` (`finisher/agents`), `apps/finisherd/src/agent/content-wiring.ts` (extracted from `wiring.ts` first: the roles, prompts and topics come from 8J's consumers over enabled packs; nothing reads `agent/roles/`, `prompts/`, `skills/`), `agent/roles.ts`, `agent/saved-prompts.ts`, `agent/guide.ts` (default directories removed; loaders take a pack's files), `agent/session-environment.ts`, `agent/planner.ts`, `agent/rpc.ts` (`editor` through 8J's name step, no `!`); tests `apps/finisherd/test/agent-pack-*.test.ts`.
**Manifest:** `@finisher/agents` 1.0.0, `content`, `requires` the three kind ids 8J's consumers add, `license MIT`; role files keep their names, so `editor` → `@finisher/agents:editor`.
**Failing tests first:** `bundled_names_include_agents`, `agents_manifest_validates_as_bundled` (every role, prompt and skill passes 8J's install-time validation, which replaces "a bad bundled role fails the start"), `server_starts_with_agents_disabled`, `editor_unresolved_when_disabled` (`NAME_UNQUALIFIED {kind: role, name: editor, candidates}`, the enable fix from the installed row, Decision 7), `guide_topics_from_pack` (`fin guide` lists the twenty; disabled: none, and the guide says which pack holds them), `make_shorts_bundle_step_reads_pack` (owner over project over bundle order unchanged), `role_topics_checked_at_install` (`checkRoleTopics` moves to pack validation), `registry_pack_role_never_takes_editor`, `session_records_qualified_role` (8J's record of role id and hash names `@finisher/agents:editor`).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(agent): bundled @finisher/agents replaces the role, prompt and skill files`.

**Design point:** where a session that starts with the pack disabled fails: (a) at `agent.session.start`, before any provider is spawned (recommended: no half-started session to clean up); (b) at the first turn.

### Task 11: The agents fork and deletion legs; the debts cleared — tier: sonnet — F

**Depends on:** Task 10, Tasks 4–5; 8J's `content` profile task if on integration. **Branch:** `p0-t11-agents-debt`.
**Files:** `scripts/private-door-allow.json` (role, prompt, skill debts removed), `scripts/e2e/fork.mjs` (agents leg: `@e2e/agents`; with the fake provider (`fin-agent-fakes`), a session `--role @e2e/agents:editor` and one `--role @finisher/agents:editor` get the same system prompt hash and tool list; `fin guide` topics equal by content; `--profile content` on the fork when 8J's profile exists, and the captions-basic leg gains it too), `scripts/e2e/deletion.mjs` (agents disabled: the server starts, the kernel legs pass, `agent.session.start` is `NAME_UNQUALIFIED` with the enable fix; enabled, a session starts, no restart).
**Failing tests first:** the scenario legs; `check-private-door.test.mjs` `real_tree_has_no_debts` (the allow-list holds no `debt` closing Task 9 or 11).
- [ ] Tests → FAIL; implement; `rtk pnpm e2e -- fork deletion agent` → PASS. **Commit** `test(e2e): agents fork and deletion legs; content debts cleared`.

## Batch G: P0b as built

### Task 12: P0b as built — tier: sonnet — G

**Depends on:** Tasks 8–11. **Branch:** `p0-t12-docs`.
**Files:** fc §2.5 (rows for roles, saved prompt, skills and templates: done, with the packs' paths; `BUNDLED_PLUGINS`' contents), §2.4's as-built line, §8.1 row P0 done and §8.2's 6E row (the bundled-name step for templates built by P0 Task 8), this plan's as-built notes; `docs/plugins/README.md` (the bundled packs as reference implementations, fc §7.4).
- [ ] `rtk pnpm gates`, `rtk pnpm e2e -- fork deletion render agent` green on the merged integration; recorded. **Commit** `docs(spec): P0b as built`.

## Owner questions

1. **Two as-built source branches have no fc §2.3 row** (Decision P2 says a new one amends the table first; both came with 8C): (i) model download origins by source, `crates/fin-node/src/models/fetch.rs:138–142` (a bundled manifest's models may come only from its files' hosts and their CDNs; a registry or dev one's from any origin the egress policy admits); (ii) bundled-only refusals at validation, `crates/fin-plugin-api/src/validate/mod.rs:234–240, 260` (copyleft licences and the model licence gate refuse a bundled plugin; elsewhere the plan warns), where §2.3's licence row names only `unknown`. Options: **(a) amend §2.3: a row "Model download origins" and the licence row's text, both restrictions on bundled, never capability (recommended; Task 7 writes it, the entries map to the rows)**; (b) make both branches source-free (registry models listed-origin only; copyleft refused for every source unless accepted in the plan), a product change; (c) keep them as debts with no closer.
2. **The 8C test hook names `@finisher/speech` in host code** (`apps/finisherd/src/analysis/test-hooks.ts:16, 32`, test-hooks builds only). Options: **(a) an allow-list debt closed by 8C Task 25, when the manifest lists languages and the hook goes (recommended)**; (b) widen the hook to any analyzer a test names, removing the id now.
3. **When `@finisher/formats` lands.** §8.1 puts P0b after 8J's consumers, but the formats pack needs none of them (`formatTemplates` is consumable since 1.3; answer 2 says it ships beside `@finisher/agents`). Options: **(a) Batch E starts once Batch A and B land, independent of 8J (recommended: it clears half the debts early and needs no 8J code)**; (b) Batch E waits for 8J with Batch F.
4. **Template names in render reports, `PreRender` hook payloads and `--list-templates` become qualified** (`@finisher/formats:social-9x16-1080p` in place of `social-9x16-1080p`), as §4.4 "what is written down is the qualified id" reads; a third-party hook that matches bare names would see another string, though `--template av1-web` still works by step 5. Options: **(a) qualified everywhere, bare accepted on input (recommended, §4.4)**; (b) keep bare names in hook payloads for the rest of 1.x and qualify only reports.

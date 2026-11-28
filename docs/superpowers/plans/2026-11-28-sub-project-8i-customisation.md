# Sub-project 8I: Customisation — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer: `opus` for semantics (the key table and its flags, the resolvers, layer precedence and the managed ceiling, trust and pins, enablement and the hook exception, the update rule), `sonnet` for plumbing (error rows, the source class, consumers that call a finished resolver, console wiring, the dev flag, e2e, docs). **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.**

**Goal:** a person can customise Finisher in layers, and nothing they or a plugin customise changes anything already committed (fc §4.1, Decision C1). After 8I:
- **`fin-plugin-api`** holds the closed **kernel key table** (name, type, class V/N/A, `projectSettable`, `agentVisible`, `guarded`, default) and the alias kinds with their flags, generated into TypeScript and a reference page; it types the contribution kinds **`settings`**, **`profiles`** and **`suggestions`**, the layer documents and `finisher.customise.json`, and a fourth source class **`local`** that admits exactly the two person packs, while a bundled source may no longer use `@local`;
- **`finisherd`** has `src/customise/`: one **pure value resolver** over the layers `kernel < bundled < plugin < server < (folder, reserved) < user < project < local`, with `managed` as a ceiling and profiles applied inside the layer that defines them; one **pure name resolver** (fc §4.4's six steps) and the provider default (§4.5); both cached by file identity and a digest of the plugin rows, and both explaining every answer;
- **storage**: the `server` layer file and pack in server data, the `customise` key of `settings.json` and the `@local/user` pack, a `customise` chain in `control.db` for the `local` layer, pins and evidence; **`finisher.customise.json`** applies only while trusted, by a new **`customiseHash`** in `project_trust`;
- **RPCs** `customise.get`, `customise.names`, `customise.set`, `customise.ack`, `plugin.project.set` and `plugin.project.list`, and `plugin.commands` filtered per project; per-project enablement narrows commands, content and analyzers but **never a hook** unless a person says so;
- plugin **`settings`** reach code in `PluginContext.settings`; **profiles** switch with pins (`PROFILE_CHANGED`); **suggestions** are ticked in the install plan; profiles, keymaps, suggestions (and later workflows and QA profiles) are **behaviour-changing content that never auto-updates**; guarded values edited outside `customise.set` raise **`CUSTOMISE_EDITED`**;
- a plugin row records **who disabled it**, so a host-made disable keeps the plugin's blocking hooks failing closed (fc §4.6 part 3);
- the console has `finisherd customise get|set|why|names|ack` and `finisherd plugin project`, and `finisherd --plugin-dir` takes content packs and repeats.

**Spec:** first-class spec `docs/specs/2026-11-15-plugins-first-class-design.md` (*fc §n*): §2.3 (the `local` source row, `ValidateCtx`), §3.5 (`profiles`, `suggestions`), §3.12 (`settings`), **§4 whole**, §6.4 (the 64 KiB context bound), §7.2 (the dev loop), §8.1 row 8I, §9 (codes and plan warnings), §11 (the 8I rows of "changes to as-built behaviour"), §3.14's changelog entry *Planned, 8I: the `@local` ban*, and **§14.0** (2026-11-18 answers 3, 4, 11, 13, 14 and the 2026-11-28 decision; fixed, not reopened). Plugins spec `docs/specs/2026-11-07-sub-project-8-plugins-design.md` (*pl §n*): §3.4 (`start.extra`), §4.1 (reserved publishers), §5.1–5.5 (sources, plans, updates, dev mode). Agent spec (*agent §n*): §7.2 (managed and rule layers), §7.3, §9.3–9.4 (file reads, project trust).

**Branch:** implementation branches from the integration branch `home/sp4c-edit-breadth` (read at `a6d91d11`, 2026-11-28 10:02 CET), **one branch per task**, named `sp8i-t<N>-<slug>`; this plan on `p5-plan-8i`. Each task merges into integration green on Linux x86_64 after its review (the controller's rule). Tasks of one batch marked parallel touch disjoint files and run in their own worktrees and target directories.

**Depends on:** 8B and 7B's trust record (built), the `sec-hooks` fail-closed fixes (built, on integration since `dc79f6cb`). **Not waiting for:** 8J (its role and prompt name steps land first or after; Task 6 resolves those kinds when 8J's consumers exist, and until then answers them from the as-built saved-prompt order), 8K (keymaps and themes are only *values* here; their resolver is 8K's), 8G (a `secretRef` setting is refused until 8G types `secrets`), sub-project 10 (`defaults.qa.profile` is stored and explained, read by nothing yet).

**Builds on, as built** (read on integration at `a6d91d11`):
- **Feature ids, not minors (arch D39; owner answer 11 is already done).** `consumable(features)` derives the consumed kinds from `HOST_FEATURES` (`crates/fin-plugin-api/src/contribution.rs:183`, 188 lines; `features.rs:182`, 276 lines); `LEGACY_MINORS` is frozen at 1.6.0 (`features.rs:257`); `HOST_API = (1, 6, 0)` no longer moves for additive steps (`contribution.rs:19`). The cumulative per-version arrays answer 11 names no longer exist, so **8I adds no `since` table**: each consumable kind is one `Feature::Kind` row in `HOST_FEATURES`, added in the commit that consumes it.
- **Kinds.** `ContributionKind::ALL: [_; 36]` (`contribution.rs:82`) has no `settings`, `profiles`, `suggestions` or `workflows`; it has `UiKeymaps` and `QaProfiles` (typed, refused). `agent_facing()` = skills, prompts, roles, rubrics (`contribution.rs:169`). `Contributes` types five kinds and keeps every other key in `unsupported` (`manifest/contributes.rs:108`, 273 lines).
- **Sources.** `SourceClass = Bundled | Registry | Dev` (`validate/mod.rs:99`, 278 lines); `identity()` refuses a reserved publisher outside `Bundled` (`validate/kind.rs:22`); `RESERVED_PUBLISHERS = [finisher, fin, official, system, local]` (`manifest/id.rs:12`), so **a bundled source may use `@local` today**. The `plugins` table's `source` has `CHECK (source IN ('bundled','registry','dev'))` (`control/migrations/plugins/0001.ts:26`).
- **Context.** `PluginContext {hostApi, plugin, grants, handles, locale, limits, runtimes?, features?}` decodes leniently (`protocol/context.rs:47`, 80 lines); finisherd builds it in `contextOf` (`plugins/host/processes.ts:469`, file 523 lines).
- **Dev mode.** `--plugin-dir` is one optional path (`apps/finisherd/src/config.ts:48,66`); `plugins/host/dev.ts:137–142` (213 lines) refuses ids outside `@dev` and **refuses content packs** (`devCodeOnly`, line 141).
- **Plugin rows.** `PluginTables.setState(id, enabled, state, at)` (`plugins/tables.ts:323`, 391 lines; chain `plugins` formatVersion 8, `tables.ts:17`). Host-made disables: a signed advisory sets `enabled: false, state: revoked` (`plugins/lifecycle.ts:104`, 477 lines); `store-sync` disables a non-guarding row whose folder is gone (`plugins/store-sync.ts:103`). Nothing records who disabled a row. Hook rows come from enabled code plugins only (`plugins/host/hooks.ts:174`, 339 lines), so an advisory's disable lifts its guards.
- **Updates.** `autoUpdatable(plan)` refuses agent-facing content (`plugins/plans.ts:213`); `reapproval_reasons` has `Permissions | AgentContent | Kind | Runtime` (`fin-plugin-api/src/approval.rs:23,53`); `InstallPlan.agent_facing` (`crates/fin-registry/src/plan/types.rs:44`).
- **Layers that exist.** `managed-settings.json` read-only (`agent/trust.ts:87`); `settings.json` written only through `patchSection` (`settings-write.ts:74`); rule layers `managed > local > project > user > role` (`agent/rules.ts:19`); local rules live in `control.db` per project. File reads are cached by `(path, ino, size, mtime, ctime)` with a racy window (`agent/file-cache.ts`, 208 lines).
- **Trust.** `project_trust (projectId, rulesHash, hooksHash, promptsHash, trustedAt, by)` (agent migrations 0004, 0009; chain `agent` formatVersion 21, `agent/store.ts:39`); `RuleStore.trustOf`/`trustPrompts` (`agent/rule-store.ts:131`, 414 lines); `agent.project.trust` with `expected*Hash` binding (`agent/rules-rpc.ts:236`, 259 lines); console `finisherd project trust` (`agent/console-rules.ts:297–337`, 339 lines).
- **Name orders as built.** Saved prompts: owner settings > project > bundle (`agent/saved-prompts.ts:5–9`). Templates: `fin render` without `--template` picks `PICK_TALL | PICK_WIDE | PICK_FALLBACK` (`media/render.ts:46–49`, 277 lines); a pack template is reached only by `@pub/pack:name` (`plugins/content.ts:248`, 257 lines). Analyzers: `chooseAnalyzer` = named, else bundled, else `ANALYZER_NOT_FOUND`, and **its header reserves `defaults.provider.<capability>` and per-project narrowing for 8I** (`analysis/choose.ts:4,13,52,101`, 129 lines).
- **RPC surface.** Contracts feature modules `packages/contracts/src/rpc/<feature>.ts` with a generated `generated/rpc-index.ts`; finisherd handler modules are any `rpc.ts`/`*-rpc.ts` exporting `rpcHandlers`, indexed into `generated/handlers-index.ts` (`scripts/registries/handlers.mjs`). `plugin.commands` takes `{}` (`packages/contracts/src/plugin-commands.ts:15`); `plugin.suggest {id, reason, projectId}` exists (`plugin-lifecycle.ts:84`). `ServerStatusSuccess` is in `packages/contracts/src/auth.ts:172` (280 lines); `AgentSessionStartSuccess.warnings` exists (`agent.ts:327`). Scopes `project.read`, `server.read`, `settings.admin` (human-only), `plugin.read`, `plugin.admin` (human-only) exist (`scope-names.ts`).
- **Errors.** One file per feature in `crates/fin-errors/src/codes/<feature>.rs` with `CODES: &[Entry]`, index generated (`codes/mod.rs`); none of fc §9's 8I codes exists (`PROVIDER_AMBIGUOUS` is only a comment in `choose.ts`).
- **Files at or near the limit** (re-count with `wc -l` before editing; split first): `apps/finisherd/src/main.ts` 566, `hooks/config.ts` 589, `plugins/host/processes.ts` 523, `plugins/lifecycle.ts` 477, `crates/fin-plugin-sdk/src/open_at.rs` 553.

**Architecture (8I slice):**
- **`fin-plugin-api`**: `customise/{mod,keys,names,doc}.rs` (the kernel key table, alias kinds, the layer document and project-file types), `manifest/customise.rs` (`SettingContribution`, `ProfileContribution`, `SuggestionContribution`), `validate/customise.rs`; `ContributionKind` gains `Settings`, `Profiles`, `Suggestions` and `behaviour_changing()`; `SourceClass::Local`.
- **`fin-errors`**: `codes/customise.rs` (new feature file); `PLUGIN_NOT_ENABLED_FOR_PROJECT` in `codes/plugins.rs`.
- **`finisherd`** `src/customise/`: `resolve.ts` (pure values), `names.ts` (pure names and providers), `enablement.ts` (pure intersection), `sources.ts` (layer readers and the snapshot cache), `store.ts` (the `customise` chain), `project-file.ts` (`finisher.customise.json` and its hash), `pins.ts`, `evidence.ts`, `rpc.ts` (handler module), `wiring.ts`; `src/plugins/project-rpc.ts` (handler module for `plugin.project.*`); `src/console/commands/customise.ts`.
- **`packages/contracts`**: `src/rpc/customise.ts` (feature module), `src/customise.ts` (payloads), `generated/customise-keys.ts` (mirror emitter `scripts/registries/customise-keys.mjs`).
- **SDKs**: `fin-plugin-sdk` `Context::settings()`; `@finisher/plugin-sdk` `ctx.settings`; `fin-plugin-test` a `settings` fixture.

## Decisions taken here

1. **Layer names follow owner answer 3.** The value order is `managed` (ceiling) > `local` > `project` > `user` > `folder` (reserved: in the enum and the order, never read; `customise.set {layer: folder}` is `INVALID_REQUEST {field: layer, reason: reserved}`) > `server` > `plugin` > `bundled` > `kernel` (answers 3 and 13). The spec body's `workspace` is `server` in files, RPCs and UI: `<server-data>/server/customise.json` and the pack in `<server-data>/server/pack/`. **The pack's id** is `@local/server` (owner question 1 confirms; one constant, `LOCAL_SERVER_PACK`).
2. **Names keep answer 4 (as built):** a person's alias or definition wins over a trusted project's for every kind; §4.4's six steps unchanged.
3. **The `@local` packs are not `plugins` rows.** They have no install, no plan, no enable switch and no grants, so a row would only need the `source` CHECK rebuilt; they are layer sources read by `customise/sources.ts` and served by the content registry beside installed packs, and listed by `customise.names` and an additive `local` array on `plugin.list`.
4. **Layer documents share one shape:** `{values?: {<key>: value}, names?: {<aliasKind>: {<short>: <qualified id>}}, profiles?: {active: [<qualified id>]}}`; the user layer is the `customise` key of `settings.json`, the server layer the whole `server/customise.json`, the `local` layer rows in `control.db`. A key the table does not know is listed `ignored` on read (a newer server's), and refused `CUSTOMISE_KEY_UNKNOWN` on write.
5. **Pins and evidence are `control.db` records** in a new chain `customise` (`customise_local`, `customise_pins {layer, projectId, kind: profile|keymap, id, sha256}`, `customise_evidence {layer, projectId, key, sha256, by, at}`), never fields in the files a person edits.
6. **`settings` stays inside 64 KiB by construction.** Validation bounds a pack's settings (≤ 64 entries, `string` and `enum` values with a declared `maxLength` ≤ 1024 bytes) so the worst-case canonical JSON is ≤ 64 KiB (`PLUGIN_MANIFEST_INVALID {reason: settingsTooLarge}`); delivery never fails a job for size.
7. **Who disabled it** is a column `plugins.disabledBy` (`person | advisory | storeMissing | bundledSync`, NULL while enabled). The migration sets `advisory` for registry rows already `revoked` and disabled, and `person` for every other disabled row (no behaviour change for what exists). A row disabled by the host keeps its blocking-before handlers failing closed (`HOOK_BLOCKED {reason: revoked | storeMissing, disabledBy}`) until a person's own disable or removal, which sets `person` (owner question 2).
8. **RPC names are fixed** as fc §4.8 lists, plus `customise.ack` (human-only, `settings.admin`) for `CUSTOMISE_EDITED`. `finisherd customise why` is the console over `customise.get`'s provenance; it needs no RPC of its own.
9. **Out of scope, named so nothing is lost:** `@finisher/formats` (P0b), role and prompt name steps (8J, which Task 6 generalises when present), the keymap and theme resolvers (8K), `customise.propose` and agents writing unguarded class-N content (design addition 1; owner question 3), the QA gate's pins (sub-project 10).

## Global Constraints

- MIT; no GPL/LGPL/AGPL/SSPL/EUPL. **No new dependency** is planned; any that becomes necessary is ≥ 7 days old at its locked version (`rtk pnpm check:dep-age`) before merge.
- **Primitive ops live only in `fin-core`:** 8I adds **no op, no model field and no `SCHEMA_VERSION` step**. Customisation never reaches eval, replay or sync (C1); a consumer writes the qualified id or a copy, as today.
- **TypeScript model types are generated:** every new Rust type (`KernelKey`, `CustomiseDoc`, `ProjectCustomise`, the three contributions, `PluginContext.settings`) derives `JsonSchema`, is listed in `crates/fin-store/examples/export_schema.rs`, and is regenerated with `rtk pnpm --filter @finisher/core-types generate`; `check-generated-types.mjs` fails on drift. RPC envelopes are Effect schemas in `packages/contracts`.
- **Feature ids**: a consumable kind is a `Feature::Kind` row in `crates/fin-plugin-api/src/features.rs` `HOST_FEATURES`, added in the commit that consumes it (Tasks 12–14); `HOST_API` does not move.
- **Error codes** are rows in `crates/fin-errors/src/codes/customise.rs` (and `plugins.rs` for `PLUGIN_NOT_ENABLED_FOR_PROJECT`) with typed details; exits come from the class.
- **New RPCs, job kinds and commands go in their feature module** (`packages/contracts/src/rpc/customise.ts`, `src/rpc/plugins.ts`; finisherd `customise/rpc.ts`, `plugins/project-rpc.ts`); never edit a generated index; during a conflicted merge run `rtk pnpm regen --merge`.
- **Migrations are frozen once merged**; numbers are taken at merge (8J adds agent and plugins migrations too: rebase and renumber before merge).
- **File sizes:** non-test source ≤ 600 lines, tests ≤ 1500; re-count before editing and split first. `main.ts` gains one call into `customise/wiring.ts`.
- **Agents read, never write:** every write RPC is human-only; agent and `mcp` answers are filtered (§4.8).
- Tests: `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace`, `rtk cargo clippy --workspace --all-targets -- -D warnings`, `rtk pnpm test`, `rtk pnpm gates`, `rtk pnpm e2e` (Task 19).

## Batches

| Batch | Tasks | Needs | Can run beside |
|---|---|---|---|
| **A** Pure pieces: key table, schemas, source class, codes, resolvers | 1–6 | integration (now) | B9 |
| **B** Sources and records: layer readers, the project file and its trust, who disabled it | 7–9 | A (9 needs nothing: start now) | — |
| **C** RPCs, per-project enablement, settings delivery | 10–12 | B | each other (disjoint files after 10's contracts land) |
| **D** Profiles, suggestions, update rule, evidence | 13–15 | C | each other |
| **E** Consumers, console, dev mode, e2e and docs | 16–19 | D (16 and 18 need only C) | — |

**Shared files (serialise the commits that touch them):**
- `crates/fin-plugin-api/src/contribution.rs` (`ALL`, `behaviour_changing`), `manifest/contributes.rs`, `features.rs` `HOST_FEATURES`: 8I's additions are Task 2 (kinds, typed), Tasks 12–14 (one `HOST_FEATURES` row each). 8J (`roles`, `prompts`, `skills`), 8C and 8G edit the same lists: additive, rebased at merge.
- `apps/finisherd/src/plugins/host/hooks.ts`: Task 9 (host-made disables), Task 11 (a person's per-project hook stop); **8J's per-project crash loop edits it too**. One at a time, in merge order.
- `plugins/tables.ts` and the `plugins` chain: Task 9 (`0009`), Task 11 (`0010`); the `agent` chain: Task 8 (`0022`); 8J adds to both.
- `apps/finisherd/src/plugins/plans.ts`, `crates/fin-registry/src/plan/{mod,types}.rs`, `fin-plugin-api/src/approval.rs`: Tasks 12–14 (warnings, suggestions, the update rule); 8J's per-plugin install tick touches the plan too.
- `apps/finisherd/src/agent/{trust,rule-store,rules-rpc,console-rules}.ts`: Task 8 only.
- `packages/contracts/src/auth.ts` (`ServerStatusSuccess`): Task 15 only.
- fc §3.14's changelog line *Planned, 8I: the `@local` ban*: Task 3 rewrites it as landed.

---

### Task 1: The kernel key table and alias kinds — tier: opus — A

**Depends on:** —.
**Files:** `crates/fin-plugin-api/src/customise/{mod,keys,names}.rs`, `src/lib.rs` (re-export), `crates/fin-store/examples/export_schema.rs`, `scripts/registries/customise-keys.mjs` (+ test; mirror emitter → `packages/contracts/src/generated/customise-keys.ts` and `docs/reference/customise-keys.md`), tests `crates/fin-plugin-api/tests/customise_keys.rs`.
**The table (v1)**, each `{name, type, class, projectSettable, agentVisible, guarded, default, consumer}`:

| Key | Type | Class | Project | Agent | Guarded | Consumer |
|---|---|---|---|---|---|---|
| `defaults.export.template` | ref `formatTemplate` | V | yes | yes | no | 8I (Task 16) |
| `defaults.captions.style` | ref `captionStyle` | V | yes | yes | no | 8I (Task 16) |
| `defaults.provider.<capability>` | ref provider (generation: `{provider, model}`) | V | **no** | yes | **yes** | 8I for `transcribe:<lang>` (Task 16); 8G for modalities |
| `defaults.qa.profile` | ref `qaProfile` | V | **no** | yes | **yes** | sub-project 10 |
| `defaults.agent.role` | ref `role` | V | **no** | no | **yes** | 8J |
| `profiles.active` | list of ref `profile` | V | **no** (project names one by its `profile` key) | no | **yes** | 8I (Task 13) |
| `ui.theme`, `ui.layout` | ref | V | yes | no | no | 8K / sub-project 9 |
| `ui.keymap` | ref `keymap` | V | **no** | no | **yes** | 8K (pinned by Task 13) |

**Alias kinds** (`names.<kind>.<short>`), each with the flag of its kind (fc §4.3): `captionStyle`, `formatTemplate`, `exportPreset`, `editPreset`, `theme`, `layout` project-settable; `role`, `prompt`, `skill`, `rubric`, `qaProfile`, `keymap`, `provider`, `profile` not, and all guarded. A key name is `[a-z][A-Za-z0-9]*(\.[a-z][A-Za-z0-9:-]*)+`; `<capability>` is a closed pattern list (`transcribe:<bcp47 primary>`, `matte`, `generate:<modality>`). `ref` values are qualified ids (`@pub/name:<local>`) or a kernel/bundled bare name; **a project-layer value is never a path** (no type admits one).
**Failing tests first:** `key_table_is_closed_and_sorted`, `guarded_keys_are_never_project_settable`, `alias_flag_follows_kind`, `capability_pattern_refuses_unknown`, `ref_value_refuses_paths`, `default_values_type_check`, `ts_mirror_matches_table` (`customise-keys.test.mjs`), `docs_table_generated`.
- [ ] Tests → FAIL; implement; `rtk pnpm regen` → PASS. **Commit** `feat(plugin-api): the kernel key table and alias kinds`.

### Task 2: The customisation schemas: `settings`, `profiles`, `suggestions` and the layer documents — tier: opus — A

**Depends on:** Task 1.
**Files:** `crates/fin-plugin-api/src/manifest/customise.rs`, `manifest/contributes.rs` (three typed fields, presence kept as `hooks`), `contribution.rs` (`Settings`, `Profiles`, `Suggestions` in `ALL` → 39; `behaviour_changing()` = `Profiles | Suggestions | UiKeymaps | QaProfiles`, and the key `workflows` by name until 8L types it), `customise/doc.rs` (`CustomiseDoc`, `ProjectCustomise`), `validate/customise.rs`, `validate/mod.rs` (call it), `export_schema.rs`; tests `tests/customise_schema.rs`, `tests/consumable.rs` (the three stay refused: no `HOST_FEATURES` row yet).
**Shapes:** `settings: [{key, type: bool|int|number|string|enum|secretRef, default, min?, max?, maxLength?, values?, title, description, scope: [server|user|project]+, agentVisible?}]` (fc §3.12; `scope` spells `server` per answer 3, and the decoder accepts the body's `workspace` as an alias for it); `profiles: [{name, title, values?, names?, plugins?: {only|except: [glob]}}]` (§4.7); `suggestions: [{values?, names?, title}]`; `ProjectCustomise {plugins?: {recommend?, disable?}, profile?, values?, names?}` (§4.6).
**Validation:** keys unique; `title`/`description` are message keys; `default` matches its type and bounds; `project` scope never on `secretRef`; **a `secretRef` setting is refused (`reason: secretsUnavailable`) until 8G adds `secrets`**; Decision 6's size bound; a profile's or suggestion's `values` name only kernel keys of class V (not `profiles.active`), its `names` only alias kinds, and it may not set the plugin's own settings keys through `values` (those are defaults); globs are `@pub/*` or a qualified id.
**Failing tests first:** `settings_default_must_match_type`, `secret_ref_never_project_scoped`, `secret_ref_refused_until_secrets`, `settings_worst_case_fits_64k`, `workspace_scope_reads_as_server`, `profile_values_kernel_class_v_only`, `profile_cannot_set_profiles_active`, `plugins_only_and_except_exclusive`, `project_file_round_trips`, `behaviour_changing_kinds`, `new_kinds_refused_without_feature` (`PLUGIN_CONTRIBUTION_UNSUPPORTED {kind, feature}`).
- [ ] Tests → FAIL; implement; regenerate types → PASS. **Commit** `feat(plugin-api): settings, profiles and suggestions schemas`.

### Task 3: The `local` source class and the `@local` ban — tier: sonnet — A

**Depends on:** —. Parallel with Tasks 1–2 (disjoint: `validate/kind.rs`, `manifest/id.rs`).
**Files:** `crates/fin-plugin-api/src/validate/{mod,kind}.rs`, `manifest/id.rs` (`LOCAL_PUBLISHER`, `LOCAL_USER_PACK`, `LOCAL_SERVER_PACK`), fin-node's `validateManifest` source string (`"local"`), `docs/specs/2026-11-15-plugins-first-class-design.md` §3.14 changelog line; tests `crates/fin-plugin-api/tests/validate.rs`.
**Rule:** `SourceClass::Local` admits exactly the two pack ids, kind `content` only (`reason: localContentOnly`), any other `@local/*` id is `reservedPublisher`; licence `unknown` is not flagged, `nonCommercial` refused (fc §2.3 row); **`Bundled` may no longer use `@local`** (`reason: localReserved`); `Registry` and `Dev` refuse it as before.
**Failing tests first:** `local_admits_only_the_two_packs`, `local_refuses_code`, `local_unknown_licence_accepted`, `local_noncommercial_refused`, `bundled_may_not_use_local`, `bundled_tree_has_no_local_pack` (every folder of `resources/plugins/bundled/` validates).
- [ ] Tests → FAIL; implement; rewrite the changelog entry as landed (host API 1.6.0, the date, the commit) → PASS. **Commit** `feat(plugin-api)!: the local source class; bundled packs may not use @local`.

### Task 4: The 8I error codes and warnings — tier: sonnet — A

**Depends on:** —. Parallel with Tasks 1–3.
**Files:** `crates/fin-errors/src/codes/customise.rs` (new feature file), `codes/plugins.rs` (one row), tests `crates/fin-errors/tests/customise_codes.rs`; regenerated `packages/contracts/src/generated/{errors,error-class}.ts`.
**Rows:** `NAME_UNQUALIFIED {kind, name?, candidates?, reason?: noDefault}` (NotFound), `PROVIDER_AMBIGUOUS {capability, candidates}` (Conflict), `CUSTOMISE_KEY_UNKNOWN {key}`, `CUSTOMISE_LOCKED {key, by: managed}`, `CUSTOMISE_NOT_PROJECT_SETTABLE {key}`, `PROFILE_UNKNOWN {id}`; warnings `PROFILE_CHANGED {id, layer}`, `CUSTOMISE_EDITED {layer, keys}`; `PLUGIN_NOT_ENABLED_FOR_PROJECT {plugin, projectId, by: server|managed|profile|projectFile|person}` in `plugins.rs`. `WORKFLOW_CHANGED` stays 8L's.
**Failing tests first:** `customise_codes_typed`, `catalogue_has_8i_codes` (the generated catalogue), `warning_class_for_status_codes`.
- [ ] Tests → FAIL; implement; `rtk pnpm regen` → PASS. **Commit** `feat(errors): customisation codes`.

### Task 5: The value resolver — tier: opus — A

**Depends on:** Tasks 1, 2, 4.
**Files:** `apps/finisherd/src/customise/{resolve,types}.ts`, tests `apps/finisherd/test/customise-resolve.test.ts`.
**Contract:** `resolveValues(snapshot, {projectId?, keys?, principal}) → {values: {[key]: {value, layer, profile?, plugin?, locked?, overrides: [{layer, value}]}}, ignored: [...]}`, pure over a `Snapshot {kernel, bundled, plugins: [{id, settingsDefaults, profiles}], server, user, project?: {trusted: ProjectCustomise | null, profile?}, local?, managed, activeProfiles: [{id, layer, sha256, current}]}`. Rules: strongest layer setting a key wins, key by key; inside a layer, a value set outside a profile beats that layer's profiles, later `profiles.active` entries beat earlier; a pack profile applies at `plugin`, a `@local` profile at its own layer, a project-named profile at `project` with only `projectSettable` entries (rest `ignored`); a profile whose pin does not match does not apply (Task 13 fills `current`); `managed` locks override everything and mark `locked`; a plugin's own setting key resolves `plugin default < server < user < project (if the key lists project) < local`, never from a profile of another plugin. Non-human principals see agent-visible keys only and provenance reduced to `layer`.
**Failing tests first:** `empty_snapshot_is_kernel_defaults`, `local_beats_project_beats_user_beats_server` (answer 13), `folder_layer_never_read`, `explicit_value_beats_same_layer_profile`, `later_profile_entry_wins`, `stronger_layer_beats_any_profile`, `project_profile_applies_project_settable_only`, `changed_pin_profile_does_not_apply`, `managed_lock_wins_and_marks_locked`, `plugin_setting_project_scope_opt_in`, `agent_view_filters_keys_and_provenance`, `overrides_listed_in_order`, `no_customisation_is_a_map_read` (a fast path returns the precomputed kernel map).
- [ ] Tests → FAIL; implement → PASS. **Commit** `feat(customise): the pure value resolver`.

### Task 6: The name resolver and the provider default — tier: opus — A

**Depends on:** Task 5.
**Files:** `apps/finisherd/src/customise/names.ts`, tests `apps/finisherd/test/customise-names.test.ts`.
**Contract:** `resolveName(snapshot, kind, short, projectId?) → {id, step, layer?} | NAME_UNQUALIFIED` with fc §4.4's steps in order: (1) a person's alias, `local` → `user` → `server`; (2) a person's definition (`@local/user:<n>`, a saved prompt in `settings.json`, then `@local/server:<n>`); (3) an alias from a switched-on profile, in `profiles.active` order; (4) a trusted project's alias (project-settable kinds only, a project-named profile's included), then the project's own definition (today `prompts/*.json`); (5) the kernel's or the one bundled plugin's (two bundled definitions are a build error, a test over `resources/plugins/bundled/`); (6) `NAME_UNQUALIFIED {kind, name, candidates}`. A qualified id passes through after an existence check; install order is never an input. `resolveProvider(snapshot, capability, candidates)`: `defaults.provider.<capability>` of the strongest layer, else the bundled candidate (the key table's named default where several bundled cover it), else `PROVIDER_AMBIGUOUS`; one candidate that is not bundled is still ambiguous (as `choose.ts:101` already refuses unnamed non-bundled analyzers). `customise.names` is `listNames(snapshot, kind)` here, with the same agent filter as fc §4.8.
**Failing tests first:** `person_alias_beats_everything`, `person_definition_beats_profile_alias`, `profile_alias_beats_project_alias` (answer 4), `project_alias_never_displaces_local_user`, `project_alias_refused_for_guarded_kinds`, `registry_definition_reached_only_qualified`, `second_pack_same_name_breaks_nothing`, `saved_prompt_order_unchanged` (owner settings > project > bundle, as `saved-prompts.ts`), `unqualified_lists_candidates`, `provider_default_then_bundled_then_ambiguous`, `agent_names_only_usable_kinds`.
- [ ] Tests → FAIL; implement → PASS. **Commit** `feat(customise): the name resolver and provider defaults`.

### Task 7: Layer sources, the `@local` packs and the `customise` store — tier: opus — B

**Depends on:** Tasks 3, 5, 6.
**Files:** `apps/finisherd/src/customise/{sources,store,wiring}.ts`, `control/migrations/customise/0001.ts` (`customise_local`, `customise_pins`, `customise_evidence`; chain `customise` formatVersion 1), `plugins/content.ts` (local packs as extra content sources), `config.ts` (paths), `main.ts` (one wiring call), tests `apps/finisherd/test/customise-sources.test.ts`, `customise-local-packs.test.ts`.
**Behaviour:** reads `managed-settings.json` `customise` (`{locks: {key: value}, forbid: {plugins, kinds, profiles}}`), `server/customise.json`, `settings.json` `customise`, the `local` rows, the installed rows' settings defaults and profiles, and the two packs (validated as `SourceClass::Local`, re-read by file identity as hook files are, `agent/file-cache.ts`); builds the `Snapshot`, cached by file identities + a digest of plugin rows + the trust row + the local rows' generation. A file that does not parse applies **nothing from that layer** and is reported (`problems`, `layer.unreadable`), except `managed`, whose unreadable file locks nothing but forbids every non-bundled plugin's offer until fixed (fail closed, as `managed` rules deny). A pack that does not validate is left out whole and reported.
**Failing tests first:** `user_layer_is_settings_customise_key`, `server_layer_file_and_pack_paths`, `local_rows_per_project`, `unreadable_layer_reported_not_applied`, `unreadable_managed_fails_closed`, `local_pack_revalidated_on_change`, `local_pack_code_refused`, `local_pack_styles_served_by_content_get` (`fin style add --from @local/user:bold`), `cache_hit_without_change`, `racy_write_not_cached`.
- [ ] Tests → FAIL; implement → PASS. **Commit** `feat(customise): layer sources, local packs and the customise store`.

### Task 8: `finisher.customise.json` and `customiseHash` — tier: opus — B

**Depends on:** Task 7.
**Files:** `apps/finisherd/src/customise/project-file.ts`, `control/migrations/agent/0022.ts` (`project_trust.customiseHash`), `agent/store.ts` (formatVersion), `agent/rule-store.ts`, `agent/rules-rpc.ts` (`expectedCustomiseHash`), `agent/console-rules.ts` (the trust screen; split first if it passes 560), `packages/contracts/src/rules.ts` (payload field), tests `apps/finisherd/test/customise-project-file.test.ts`, `agent-trust.test.ts` (extended).
**Behaviour:** the hash is `sha256:` over the file's bytes **and** the content hash of the profile its `profile` key names (so a pack update makes it `changed`); `none` for no file; checked separately like `promptsHash`; untrusted or changed → nothing applies (values, names, `disable`, `recommend`, profile); trusted → only project-settable keys and aliases, the rest `ignored`; `recommend` yields `plugin.suggest`-shaped suggestions labelled `projectFile`, never a plan. `finisherd project trust` prints the file, the profile expanded and the plugin settings it sets, and binds them with `expectedCustomiseHash`.
**Failing tests first:** `untrusted_file_applies_nothing`, `changed_file_stops_applying`, `profile_update_changes_customise_hash`, `non_project_settable_ignored`, `path_value_ignored`, `recommend_is_suggestion_not_plan`, `trust_binds_expected_customise_hash`, `trust_screen_expands_profile`, `remember_does_not_touch_customise_hash`.
- [ ] Tests → FAIL; implement → PASS. **Commit** `feat(customise): the project file and customiseHash in project trust`.

### Task 9: Who disabled it: a host-made disable keeps guards — tier: opus — B

**Depends on:** Task 4 only; **can start now**. Serialise with 8J's `hooks.ts` change.
**Files:** `control/migrations/plugins/0009.ts` (`disabledBy`), `plugins/tables.ts` (`setState(..., by)`), `plugins/lifecycle.ts:104` (`advisory`), `plugins/store-sync.ts:103` (`storeMissing`), `plugins/lifecycle.ts:378,393` (bundled sync: `bundledSync`), `plugins/host/hooks.ts` (rows: enabled, **or disabled by the host**), `hooks/plugin-closed.ts` (reason and `disabledBy` in details), `packages/contracts/src/plugins.ts` (`disabledBy` on rows), tests `apps/finisherd/test/plugins-disabled-by.test.ts`, `plugins-hooks.test.ts` (extended).
**Behaviour (Decision 7):** a person's `plugin.disable`/`plugin.remove` sets `person` and lifts guards as today; an advisory's revocation keeps every blocking-before handler of the plugin failing closed with `HOOK_BLOCKED {reason: revoked, disabledBy: advisory}` and a fix naming `finisherd plugin disable <id>` (the acknowledgement) or the reinstall; observe-only and `PostCommand` handlers lapse, as for `crashLoop`; nothing else of the plugin runs. `plugin.list` and the console show who disabled each row.
**Failing tests first:** `migration_marks_revoked_registry_rows_advisory`, `legacy_disabled_rows_read_person`, `advisory_disable_keeps_guard_failing_closed`, `person_disable_lifts_guard`, `observe_handlers_lapse_after_advisory`, `store_missing_disable_records_reason`, `plugin_list_shows_disabled_by`.
- [ ] Tests → FAIL; implement → PASS. **Commit** `feat(plugins): rows record who disabled them; host-made disables keep guards`.

### Task 10: `customise.get`, `customise.names`, `customise.set` — tier: opus — C

**Depends on:** Tasks 7, 8.
**Files:** `packages/contracts/src/{customise.ts,rpc/customise.ts}` (with rules), `apps/finisherd/src/customise/rpc.ts`, `customise/write.ts` (server file temp-then-rename 0600; user through `patchSection`; local rows; the project file), `control/audit.ts` kinds `customise.set`, tests `apps/finisherd/test/customise-rpc.test.ts`, `packages/contracts/src/customise.test.ts`.
**Behaviour:** as fc §4.8's table: `get` (`project.read`; server-wide `server.read`) answers values with provenance and overrides; `names` (`project.read`); `set {layer: server|user|local|project, projectId?, key, value | null}` (`settings.admin`, human-only) refuses unknown keys, `managed` locks, non-project-settable keys on `project`, `folder`; writing the project file moves its trust to the new hash only if it was trusted with the old one; `profiles.active` and `ui.keymap` writes record pins (Task 13 hook point); every write audited `{layer, key, projectId?}` with no value for guarded keys. Agents read, never write.
**Failing tests first:** `get_returns_provenance`, `get_agent_filtered`, `set_unknown_key_refused`, `set_locked_refused`, `set_project_non_settable_refused`, `set_folder_reserved`, `set_project_moves_trust_only_if_trusted`, `set_null_removes`, `set_by_agent_forbidden`, `set_keeps_other_settings_keys`, `set_audited_without_guarded_value`.
- [ ] Tests → FAIL; implement; `rtk pnpm regen` → PASS. **Commit** `feat(customise): customise.get, names and set`.

### Task 11: Per-project enablement and `plugin.project.*` — tier: opus — C

**Depends on:** Tasks 8, 9 (hooks.ts order), 10.
**Files:** `apps/finisherd/src/customise/enablement.ts` (pure), `control/migrations/plugins/0010.ts` (`plugin_project {projectId, pluginId, enabled, by, at}`), `apps/finisherd/src/plugins/project-rpc.ts`, `packages/contracts/src/{plugin-commands.ts (projectId?),rpc/plugins.ts}`, `plugins/host/{command-rpc,command-run}.ts`, `plugins/content.ts`, `analysis/choose.ts` (`analyzersFor(projectId)`), `plugins/host/hooks.ts` (a person's project disable only), `plugins/host/processes.ts` (stop the project's warm keys), `apps/finisherd/src/console/plugin.ts` (typed-back id), tests `apps/finisherd/test/plugins-project.test.ts`, `customise-enablement.test.ts`.
**Behaviour:** offered = installed ∧ enabled ∧ not revoked ∧ not `managed`-forbidden ∧ admitted by active profiles ∧ not in a trusted project file's `disable` ∧ not disabled by the person for the project. Not offered → commands, content, analyzers and `plugin.commands` entries hidden; a call answers `PLUGIN_NOT_ENABLED_FOR_PROJECT {by}`; pins untouched. **Hooks:** profile and project-file narrowing never stop a hook; only `plugin.project.set` (human, `plugin.admin`), the server disable or `managed` does; where the plugin has a blocking-before handler the console asks for the id typed back and the audit kind is `plugin.project.disable {hooks: true}`. `plugin.project.list {projectId}` (`plugin.read`) answers each plugin with `offered` and every term that narrowed it.
**Failing tests first:** `intersection_each_term_narrows`, `project_file_disable_hides_commands_not_hooks`, `profile_except_hides_content_not_hooks`, `person_project_disable_stops_hooks`, `blocking_hook_disable_needs_typed_id`, `not_enabled_call_answers_code`, `plugin_commands_filtered_by_project`, `analyzers_for_project_narrowed`, `pins_untouched_by_disable`, `warm_process_stopped_for_project`, `list_explains_why`.
- [ ] Tests → FAIL; implement; `rtk pnpm regen` → PASS. **Commit** `feat(plugins): per-project enablement with plugin.project.set and list`.

### Task 12: `settings` consumable and `PluginContext.settings` — tier: opus — C

**Depends on:** Tasks 5, 7, 10.
**Files:** `crates/fin-plugin-api/src/features.rs` (`Feature::Kind(Settings)`), `protocol/context.rs` (`settings: BTreeMap<String, Value>`, skipped when empty), `plugins/host/processes.ts:469` (`contextOf` fills it for the job's project), `crates/fin-registry/src/plan/mod.rs` (warning `projectSettable {keys}`), `crates/fin-plugin-sdk/src/host.rs` (`Context::settings()`, typed getters), `packages/plugin-sdk` (`ctx.settings`), `crates/fin-plugin-test` (settings fixture), tests `crates/fin-plugin-api/tests/context.rs`, `apps/finisherd/test/plugins-settings.test.ts`, SDK unit tests.
**Behaviour:** the values of the plugin's **own** keys, resolved for the job's project (project-less: no `project`/`local` layers), never which layer; a `secretRef` is still refused (Task 2); an older plugin ignores the field. No host call, no restart: the next job sees a change.
**Failing tests first:** `context_settings_only_own_keys`, `context_settings_project_resolved`, `context_settings_absent_when_none`, `older_sdk_ignores_settings`, `plan_lists_project_settable_keys`, `settings_kind_consumable_with_feature`, `rust_sdk_typed_getter`, `ts_sdk_settings`.
- [ ] Tests → FAIL; implement → PASS. **Commit** `feat(plugins): settings reach plugins in PluginContext.settings`.

### Task 13: Profiles: consumable, pins and `PROFILE_CHANGED` — tier: opus — D

**Depends on:** Tasks 10, 11.
**Files:** `features.rs` (`Feature::Kind(Profiles)`), `apps/finisherd/src/customise/pins.ts`, `customise/rpc.ts` (pin on `set`), `customise/resolve.ts` (`current`), `packages/contracts/src/auth.ts` (`ServerStatusSuccess.customise?`; serialise with Task 15), `crates/fin/src/commands/view.rs` (`fin status` warning line), `crates/fin-registry/src/plan/mod.rs` (warning `changesDefaults {keys}`), tests `apps/finisherd/test/customise-profiles.test.ts`.
**Behaviour (fc §4.7):** switching on writes `profiles.active` and a pin `{id, sha256}` per entry (and for `ui.keymap`); a definition that no longer matches stops applying and reads `changed` in `customise.get`, `server.status` and `fin status` (`PROFILE_CHANGED {id, layer}`) until switched on again; `@local` profiles are not pinned; a bundled pack's pins move with the app's bundled sync; a person's approval of an update plan that showed the change re-pins the entries it showed. `PROFILE_UNKNOWN` for an id nobody defines; `managed` may forbid a profile.
**Failing tests first:** `switch_on_records_pin`, `changed_profile_stops_applying`, `changed_profile_reported_everywhere`, `local_profile_not_pinned`, `bundled_pin_moves_with_app`, `approved_plan_repins_shown_entries`, `keymap_pinned`, `managed_forbids_profile`, `unknown_profile_refused`, `profile_never_enables_or_unhooks`.
- [ ] Tests → FAIL; implement → PASS. **Commit** `feat(customise): profiles with pins and PROFILE_CHANGED`.

### Task 14: Suggestions and behaviour-changing content — tier: opus — D

**Depends on:** Task 13.
**Files:** `features.rs` (`Feature::Kind(Suggestions)`), `crates/fin-plugin-api/src/approval.rs` (`Reapproval::BehaviourContent`, a `behaviour_content_sha256`), `crates/fin-registry/src/plan/{mod,types}.rs` (`behaviourChanging`, the diff of the behaviour content, `suggestions`), `apps/finisherd/src/plugins/plans.ts:213` (`autoUpdatable` refuses it), `packages/contracts/src/plugin-lifecycle.ts` (`plugin.install {acceptSuggestions?: [index]}`), `plugins/lifecycle.ts` (write ticked entries to the `user` layer through `customise/write.ts`), tests `crates/fin-plugin-api/tests/approval.rs`, `apps/finisherd/test/plugins-suggestions.test.ts`, `plugins-auto-update.test.ts` (extended).
**Behaviour:** installing or updating writes nothing unticked (C3); each ticked suggestion is an ordinary, audited `user`-layer value or alias; an update that adds or changes profiles, keymaps, suggestions, QA profiles or (by key) workflows is a widening, never automatic, and its plan shows the change; removing them needs no approval (as agent content).
**Failing tests first:** `install_writes_only_ticked_suggestions`, `suggestion_values_visible_and_undoable`, `profile_change_blocks_auto_update`, `keymap_change_is_reapproval`, `untyped_workflows_key_counts`, `removal_needs_no_approval`, `plan_shows_behaviour_diff`.
- [ ] Tests → FAIL; implement → PASS. **Commit** `feat(plugins): suggestions; behaviour-changing content never auto-updates`.

### Task 15: `CUSTOMISE_EDITED` evidence and `customise.ack` — tier: sonnet — D

**Depends on:** Tasks 10, 13 (`auth.ts` after it).
**Files:** `apps/finisherd/src/customise/evidence.ts`, `customise/rpc.ts` (`customise.ack`, human, `settings.admin`), `packages/contracts/src/{customise.ts,rpc/customise.ts,auth.ts}`, `agent/` session start (`AgentSessionStartSuccess.warnings` entry; `fin context` line), tests `apps/finisherd/test/customise-evidence.test.ts`.
**Behaviour (fc §4.2, answer 14: watched, not gated):** `customise.set` of a guarded key records `{layer, projectId, key, sha256}`; a guarded value, or an agent-facing definition in a `@local` pack, that differs from the record raises `CUSTOMISE_EDITED {layer, keys}` in `server.status`, `fin status` and the next session start's warnings until `finisherd customise ack` records the current state; unguarded content (styles, themes) raises nothing; nothing is blocked.
**Failing tests first:** `set_records_guarded_evidence`, `hand_edit_of_guarded_key_raises`, `unguarded_edit_raises_nothing`, `local_role_edit_raises`, `ack_clears_and_records`, `ack_human_only`, `session_start_carries_warning`, `nothing_blocks_on_evidence`.
- [ ] Tests → FAIL; implement → PASS. **Commit** `feat(customise): CUSTOMISE_EDITED evidence and customise.ack`.

### Task 16: Consumers: the default template, short names and the analyzer provider — tier: sonnet — E

**Depends on:** Tasks 6, 11 (needs only C).
**Files:** `apps/finisherd/src/media/render.ts` (`defaults.export.template` before the aspect pick; `--template <short>` through `resolveName`), `plugins/content.ts` (short names for caption styles and templates), `crates/fin/src/commands/{render,style}.rs` (pass short names through), `analysis/choose.ts` (`resolveProvider` for `transcribe:<lang>`, `PROVIDER_AMBIGUOUS`), `crates/fin/src/commands/context.rs` (resolved defaults an agent needs), tests `apps/finisherd/test/{render-pick,analysis-choose}.test.ts` (extended), `crates/fin/tests/cli_render.rs`.
**Behaviour:** a default or short name resolves at use and **the qualified id is what the job's params and the copied style record** (C1); `fin render`'s `picked` says `reason: default` with the layer; with nothing set, the as-built pick is unchanged (`PICK_TALL | PICK_WIDE | PICK_FALLBACK`).
**Failing tests first:** `render_default_template_from_user_layer`, `render_unset_keeps_aspect_pick`, `render_short_name_resolves_and_records_qualified`, `style_add_short_name`, `name_unqualified_lists_candidates_in_cli`, `analyzer_provider_default`, `analyzer_ambiguous_without_default`, `fin_context_shows_resolved_defaults`.
- [ ] Tests → FAIL; implement → PASS. **Commit** `feat(customise): defaults and short names reach render, styles and analysis`.

### Task 17: Console: `finisherd customise` and `finisherd plugin project` — tier: sonnet — E

**Depends on:** Tasks 10, 11, 15.
**Files:** `apps/finisherd/src/console/commands/customise.ts`, `console/main.ts` (one entry), `console/plugin.ts` (`project set|list`), tests `apps/finisherd/test/console-customise.test.ts`.
**Commands:** `customise get [<key>…] [--project <id>]`, `customise set <layer> <key> <json> [--project]`, `customise why <key> [--project]` (the winning layer, profile or plugin, what it overrides, a lock), `customise names <kind> [--project]`, `customise ack`; `plugin project list <projectId>`, `plugin project set <projectId> <id> on|off` (typed-back id when it stops blocking hooks).
**Failing tests first:** `why_prints_layer_and_overrides`, `why_prints_managed_lock`, `set_refusal_prints_fix`, `names_shows_resolution_and_candidates`, `project_off_with_hooks_requires_typed_id`.
- [ ] Tests → FAIL; implement → PASS. **Commit** `feat(console): customise and plugin project commands`.

### Task 18: `--plugin-dir` takes content packs and repeats; scaffolds — tier: sonnet — E

**Depends on:** Task 12 (scaffold of settings), Task 13 (profile).
**Files:** `apps/finisherd/src/config.ts` (`pluginDirs: string[]`), `plugins/host/dev.ts:137–142` (content packs accepted; `@dev` still required), `main.ts`/`console/dev-plugin.ts` (one approval per folder), `crates/fin-plugin-cli/src/main.rs` (`new --with settings,profile`, each with a passing test), tests `apps/finisherd/test/plugins-dev.test.ts` (extended), `crates/fin-plugin-cli/tests/new.rs`.
**Failing tests first:** `dev_dir_accepts_content_pack`, `dev_dir_repeats`, `dev_dir_duplicate_id_refused`, `dev_content_pack_never_visible_to_agents` (fc §2.3 row), `new_with_settings_scaffold_tests_pass`, `new_with_profile_scaffold_tests_pass`.
- [ ] Tests → FAIL; implement → PASS. **Commit** `feat(plugins): --plugin-dir takes content packs and repeats`.

### Task 19: e2e `customise`, the fork leg, spec and arch amendments — tier: sonnet — E

**Depends on:** Tasks 1–18.
**Files:** `scripts/e2e/{customise,customise-lib}.mjs` (+ test), `docs/specs/2026-11-15-plugins-first-class-design.md` (as-built notes in §4, §2.3, §3.5, §3.12; §11's 8I rows marked built), the architecture spec §8.3 (the order `managed` ceiling, `local > project > user > server`, three classes) and §14.2.
**Scenario:** a `@local/user` pack with a style and a profile; a registry pack with `settings`, a profile and a suggestion installed through a plan (`changesDefaults`, `projectSettable`), one suggestion ticked; a trusted `finisher.customise.json` sets `defaults.captions.style` and disables a plugin (its commands hidden, its `PreCommand` guard still blocks); `customise why` names each layer; an update of the pack's profile is not automatic and the active profile reads `changed`; a hand edit of `profiles.active` raises `CUSTOMISE_EDITED`, `ack` clears it; **the fork leg** (fc §2.4): a fork of the pack addressed by qualified ids, defaults set explicitly and keys bound in the `user` layer gives the same resolved values.
**Failing tests first:** `customise-lib.test.mjs` `fork_values_equal`, `scenario_lists_each_layer`.
- [ ] Tests → FAIL; implement; `rtk pnpm e2e -- customise` → PASS; amend the specs. **Commit** `test(e2e): customise scenario; docs(spec): 8I as built`.

---

## Owner questions

1. **The server pack's id.** Answer 3 names the layer `server` "in files, RPCs and UI"; the spec body and §2.3 still write `@local/workspace` and `<server-data>/workspace/`. (a) **Recommended:** `@local/server` in `<server-data>/server/`, matching answer 3 and avoiding a clash with the existing agent `workspace` feature (`packages/contracts/src/rpc/workspace.ts`); the body is rewritten by Task 19. (b) Keep `@local/workspace` as the pack id and call only the layer `server`. The plan builds (a); one constant changes for (b).
2. **What acknowledges a host-made disable** (fc §4.6 part 3 says "until a person acknowledges it" and names no act). (a) **Recommended:** a person's own `plugin.disable` or `plugin.remove`, which records `disabledBy: person` and lifts the guards (no new RPC; the `HOOK_BLOCKED` fix names it). (b) A separate `plugin.ack <id>` that keeps the row's `disabledBy` and only lifts the guards. The plan builds (a).
3. **Design addition 1 (2026-11-18): `customise.propose` and agents writing unguarded class-N content directly.** It is adopted but not written into the body, and it changes agent authority over person layers. (a) **Recommended:** a later task of 8I, planned once fc §4 specifies it (the drafted pack's location, review flow and audit); 8I's write RPCs stay human-only. (b) Add it to this plan now with `customise.propose` drafting into `<server-data>/user/drafts/` and a review in the console.

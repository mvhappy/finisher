# Sub-project 8J: Agent content — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer: `opus` for semantics (crash-loop keys and fail-closed reach, rule layers and `where` resolution, the spill boundary, role authority, the hook-steer replay, schema moves and name resolution), `sonnet` for plumbing (RPC and CLI wiring, plan display, the conformance profile, docs). **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.** **The six security tasks come first, in the owner's order (1 to 6), each its own branch and review.**

**Goal:** agent-facing content becomes pack content without weakening any guard, and the security debts the first-class spec assigned to 8J are closed. After 8J:
- a **crash loop is counted and blocks per project** (owner answer 15): one project's loop leaves the plugin's handlers and jobs running in every other; a job without a project counts under the plugin's server-wide key, which is today's `crashLoop` state; a person ends one project's loop with `plugin.enable {id, projectId}`;
- each plugin holding `net` or `secrets` has a **per-plugin record "agents may call this plugin unasked"** (owner answer 10): set at install from the plan's tick, by the human-only `plugin.agents.set`, audited and revocable; bundled plugins pre-set;
- a command's **`data` is path-scrubbed for `agent` and `mcp` callers (M2)** and **spilled above a 16 KiB inline limit** to the session workspace as `{spilled: {file, bytes}}` (M3), the 1 MiB limit unchanged, no 256 KiB cap;
- a **`default` rule layer binds every `agent` principal**, session-less ones included, holding `default.plugin-install`, `default.render-long-draft` (moved out of the seven role files) and the new **`default.plugin-egress`** with the server-resolved `where: {pluginHolds}` (M5);
- **the critic is recognised by its declared role** (`critic: true`) and by the person's recorded `critics: [{id, sha256}]`, never by the string `"critic"`;
- **a forgotten hook-context block never comes back as the person's words** (M1a point 5);
- the **role and saved-prompt schemas are Rust** (`fin-plugin-api`, JSON Schema export, generated TypeScript); **`roles`, `prompts` and `skills` are consumable** from packs under qualified ids with §4.4's name steps for roles and prompts; a pack's invalid role is refused at install validation;
- a **session records its role's and saved prompt's qualified id and content hash**;
- **command metadata is token-checked** at validation, the install plan shows agent-facing content line by line, and `fin-plugin test --profile content` exists.

**Spec:** `docs/specs/2026-11-15-plugins-first-class-design.md` (cited *fc §n*, revision 15): §2.3 (the rows "Default agent rule for plugins that can send data out" and "A short name without an alias"; Decision P2), §2.4 (gate 3, the fork test), §3.2 (roles, prompts, skills; "A role's authority comes from what it declares"; "Where the schemas live"; "The server's default rules stop living in role files"; references checked at use), §3.14 (feature ids as built; the changelog's *Planned, 8J* entries), §4.1 (record the qualified id and hash), §4.4 (names, steps 1–6), §6.3 (M1, M1a point 5, M2, M3, M5, M6's 8I part excluded), §6.4, §6.5 (crash isolation; the per-project residual), §7.3 (`content` profile), §8.1 row 8J and row P0, §9 (`NAME_UNQUALIFIED`, plan warnings), §11 (the 7A, 7B, 7F and 8B rows marked 8J), **§14.0 answers 10 and 15 and the owner decision of 2026-11-28 (fixed; not reopened)**, design addition 5. Agent spec *agent §n* (`docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md`): §6.2, §6.4, §7.2–7.4, §9.1–9.2, §27.4a. Plugins spec *pl §n*: §3.8, §4.3, §5.3, §24.4 (the token-check residual).

**Branch:** one implementation branch per task, `sp8j-t<N>-<slug>`, from the integration branch `home/sp4c-edit-breadth` (read at `a6d91d11`, 2026-11-28 09:02 CET); this plan on `p5-plan-8j`. Each task merges into integration green on Linux x86_64 after its review (the controller's rule); Tasks 1–6 merge in their numbered order even when built in parallel.

**Depends on:** 7B, 7F, 8B and the hook security fixes (`dc79f6cb`), all on integration; 7G's `fin guide` (built: `apps/finisherd/src/agent/guide.ts`) for Task 11. **Not waiting for:** 8I (8J ships §4.4's steps 2, 4 and 5 for roles and prompts only; 8I generalises them and adds aliases, `@local` packs and per-project enablement), P0a, sub-project 10 (the console's critic proposal and the QA gate). **Depended on by:** P0b (`@finisher/agents` replaces the role, prompt and skill files and adds its `BUNDLED_PLUGINS` row) needs Tasks 9–11; the bundled-file moves are **not** in 8J.

**Builds on, as built** (read on integration at `a6d91d11`; paths under `apps/finisherd/src/` unless they start with `crates/` or `packages/`):
- **Crash loop:** `plugins/host/crash-loop.ts` (64 lines): `makeCrashLoop` keys a `Map<pluginId, number[]>` by `splitVia(job.via.plugin).id` alone (`:28–45`), "one plugin, any key" (`:1–2`); three `PLUGIN_CRASHED` ends in `CRASH_LOOP_WINDOW_MS` set the row's `state: crashLoop` and `problem: PLUGIN_CRASH_LOOP` (`:49–52`), audit `plugin.crashLoop {auto: true}` and stop every process (`:61`). `plugins/host/program.ts:35–42` `unusable(row)` refuses a `crashLoop` row with `PLUGIN_CRASH_LOOP {plugin}` at warm dispatch and spawn (`jobRow`, `:98–110`). `plugins/host/processes.ts:360–364,505,518` wires it (`hooks.enabled` → `clear`). Hooks: `plugins/host/hooks.ts:174–182` `applying(row)` keeps only an enabled non-active plugin's `blockingBefore` handlers and `closedState` reads the row's state; the event's project is `at.projectId` (`:236–257`); `hooks/plugin-closed.ts` (141 lines) `PluginBlockState = "crashLoop" | "revoked" | "unreadable" | "storeMissing"` (`:29`) and its fix text (`:53–54`). `plugins/lifecycle.ts:202` keeps `crashLoop` across a rebuild. `JobView.project` is the job's project (`packages/contracts/src/jobs.ts:225,256`). `plugin.enable {id}` is `plugins/rpc.ts:235–236`. The plugin tables' migrations stop at `control/migrations/plugins/0008.ts`.
- **Install plans:** `InstallPlan` is Rust (`crates/fin-registry/src/plan/types.rs:14`, `deny_unknown_fields`, generated into `@finisher/core-types`); its `digest` binds permissions, risks, licence and tree hash; `agent_facing: bool` exists (`:42`); warnings `thirdPartyCode`, `yanked`, `registryChanged`, `advisory` (`plugins/plans.ts:216`). `plugin.install {planId, digest, accept?: {copyleft?, thirdPartyCode?}, autoUpdate?, challenge}` (`packages/contracts/src/plugin-lifecycle.ts:36–53`). Bundled plugins install without a plan as `system:bundled`, audited `auto: true` (fc §2.3; `plugins/bundled.ts`, 154 lines).
- **Command data:** `plugins/host/command-run.ts` (279 lines) returns `{outcome: data, data}` unchanged to every invoker (`:225`); only a plugin error's `fix` is dropped for `agent`/`mcp` and scrubbed for people (`:136–145`). Scrubbers: `plugins/scrub.ts` (`stripPluginPaths`, `rootStripper`, `stripPaths`), `plugins/host/log.ts` `scrubLogText` and `hostRoots`, `PluginHost.rootsOf(projectId)` (#697). The built-in agent shows a tool result at most 16 KiB (head 12 KiB + tail 4 KiB, `agent/builtin/loop.ts:16–17`); the session workspace is `<project>/workspace/<sessionId>/` (`agent/sandbox.ts:167–170`), reads ≤ 256 KiB, files ≤ 8 MiB, workspace ≤ 256 MiB (`agent/builtin/workspace-tools.ts:10–11`).
- **Rules:** `RuleLayer = managed | local | project | user | role` (`packages/contracts/src/rules.ts:17`, 368 lines); `where` keys `branch, mode, preset, bytesOver, costOver, minutesOver` (`:105–116`, strict decode `:125–127`). `agent/rules.ts` (350 lines): `LAYER_ORDER` (`:90`), `where` evaluation (`:119`); `agent/rule-layers.ts` (205 lines) collects `role` rules only from `ctx.session` (`:154`) and joins the layers (`:177`), so a hand-minted credential meets no role rule. **Each of the seven `agent/roles/*.json` carries exactly two default rules, `default.plugin-install` (deny `plugin.install`) and `default.render-long-draft` (ask `render` where `minutesOver: 10, mode: draft`)** — fc §3.2 lists four; `default.asset-add` went with 7G OD2 and `default.workspace-gc` with #731 (`apps/finisherd/test/agent-rules-args.test.ts:195`).
- **Critic by name:** `CRITIC_ROLE = "critic"` (`agent/outcomes.ts:48`), `by: critic` attribution (`:245`); the `auto` gate's `by.role !== CRITIC_ROLE` (`agent/auto-merge.ts:141`); a critic's root under the reviewed branch (`agent/runtime.ts:251`, 590 lines); the critic's branch rule (`agent/credentials.ts:474`, 522 lines); `autoMerge.roles` checked against loaded role names (`reviews/policy.ts:38,62–72`); `AUTO_MERGE_AVAILABLE` is off until sub-project 10 (`:79`). `AGENT_ROLES` (`crates/fin-core/src/events/agent_names.rs:242`) names the seven roles and `other`.
- **Hook context:** `agent/hook-context.ts` (295 lines): `returned()` (`:200–219`) holds again only steers whose node id is in `#sent`; any other entry stays in `steerReturned` as the person's (`:214`), so "an id no longer known comes back as a person's steer" (`:26–27`); `#sent` evicts beyond `HELD_MAX = 64` (`:43,230`); `replayedHookSteer` re-frames a stored block (`:108`); `resendReturned` resends `steerReturned` texts (`agent/child-resume.ts:65–76`).
- **Roles and prompts:** role schema v1 is an Effect schema inside finisherd (`agent/roles.ts`, 189 lines: `{name, title, prompt: {text, skills}, modeCeiling, defaultMode, models, rules, tools: {allow}, budget, spawn?}`, a bad file fails start `ROLE_INVALID`, `:1–26`); `SavedPrompt` is in `@finisher/contracts`, loaded by `agent/saved-prompts.ts` (336 lines; owner settings > project > bundle, `:5–8`; project prompts behind `promptsHash` trust); skills are `agent/skills/*.md` served by `fin guide` (`agent/guide.ts`, 134 lines; "Plugin `skills` packs are not read (OD9)", `:8`). Sessions store `role TEXT` (`control/migrations/agent/0001.ts:27`; latest migration `0021`).
- **fin-plugin-api:** `ContributionKind::{Skills, Prompts, Roles, Rubrics}` exist and are `agent_facing` (`contribution.rs:37–39,169–176`); `consumable(features)` (`:182`); `HOST_FEATURES` (`features.rs:182`) has no `kind:roles|prompts|skills`; `PENDING_FEATURES` is empty (`:241`); `Contributes` types fonts, styles, commands, hooks, analyzers, format templates (`manifest/contributes.rs:108`, 273 lines); command names are already `[a-z0-9][a-z0-9-]{0,63}` (`validate/content.rs:200–205`), **argument property names and the `en` texts are not checked** (pl §24.4 residual). `fin-plugin-test` profiles `command`, `hook`, `analyzer` (`crates/fin-plugin-test/src/lib.rs:36–63`). `BUNDLED_PLUGINS` = `finisher/captions-basic`, `finisher/speech` (`crates/fin-core/src/events/plugin_names.rs:10–13`). Error rows: `crates/fin-errors/src/codes/{plugins,agent}/*.rs`.
- **Files at or near the limit:** `agent/runtime.ts` 590, `hooks/engine.ts` 582, `main.ts` 566, `agent/credentials.ts` 522 (any task touching one splits first).

**Architecture (8J slice):**
- **`fin-plugin-api`**: `definitions/{mod,role,saved_prompt,skill}.rs` (new; 8I adds `settings`, `profile`, `keys` beside them, whichever batch lands first creates `mod.rs`); `manifest/contributes.rs` gains `roles`, `prompts`, `skills`; `validate/agent_content.rs` (new); `validate/command_text.rs` (new, the token checks); `features.rs` rows.
- **`fin-registry`**: `InstallPlan.agentAccess?`, `InstallPlan.agentContent?` (per-role lines, text diff on update), warnings `blockingHooks`, `addsAgentContext`.
- **`fin-node`**: `agentContent` bindings (parse/validate a role, saved prompt or skill with the Rust types; read a pack's definition, as `Registry.packStyle` does).
- **finisherd**: `plugins/host/crash-loop.ts` (keys), `plugins/crash-loops.ts` (new, the per-project store); `plugins/agent-access.ts` (new); `plugins/host/command-data.ts` (new, scrub and spill); `agent/default-rules.ts` (new, the `default` layer), `agent/rules-plugin-holds.ts` (new); `agent/critics.ts` (new); `agent/hook-context.ts`; `agent/definitions/{roles,prompts,skills,names}.ts` (new: pack readers and §4.4's steps).
- **`fin`**: `fin plugin enable <id> --project <p>`, `fin plugin agents <id> allow|ask`.
- **`fin-plugin-test`**: `profiles/content.rs`.

## Global Constraints

- **File sizes:** non-test source ≤ 600 lines, tests ≤ 1,500; re-count with `wc -l` before editing and split first (the near-limit list above).
- **TypeScript model types are generated:** the role, saved-prompt and skill types, `InstallPlan`'s new fields and every new Rust type derive `JsonSchema`, are listed in `crates/fin-store/examples/export_schema.rs` and regenerated with `rtk pnpm --filter @finisher/core-types generate`; `check-generated-types.mjs` fails on drift. RPC envelopes stay Effect schemas in `packages/contracts`.
- **Primitive ops live only in `fin-core`:** 8J adds no op and no model field; no `SCHEMA_VERSION` bump. `control.db` changes are migrations (`plugins/0009+`, `agent/0022+`, `reviews/0005+`), numbered at merge.
- **Feature ids** are rows of `crates/fin-plugin-api/src/features.rs` `HOST_FEATURES`; a kind's `kind:` id moves in **in the commit that makes its consumer**, never before (fc §3.14 rule 5). The host stays `1.6.0`.
- **Error codes** are rows in `crates/fin-errors/src/codes/<feature>/*.rs` (the generated catalogue is the single source); **new RPCs and commands live in their feature module** (`plugins/rpc.ts`, `agent/rpc.ts`, `crates/fin/src/commands/plugin*.rs`), never in a generated index.
- **Decision P2:** no new source branch in host code; the bundled pre-set (Task 2) is a default value written at bundled install, and the critic, roles and names never compare with a plugin id (gate 3).
- **Dependencies:** none new expected; any added is ≥ 7 days old (`rtk pnpm check:dep-age`).
- **Licences:** MIT; no GPL/LGPL/AGPL/SSPL/EUPL.
- **Testing:** `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace`, `rtk cargo clippy --workspace --all-targets -- -D warnings`, `rtk pnpm test`, `rtk pnpm gates`, `rtk pnpm e2e` for Tasks 1, 3, 4, 9.

## Decisions taken here

1. **Crash-loop key** (Task 1). `(pluginId, projectId)`, with `projectId = ""` for a job without one. Three `PLUGIN_CRASHED` ends of one key in ten minutes loop that key only. The empty key is today's server-wide loop: row `state: crashLoop`, every project blocked. A project key is a row of the new `plugin_crash_loops (pluginId, projectId, since)` table in `control.db`. The plugin row stays `active`, its processes for that project's authority keys are stopped, and its other projects are untouched. A per-project loop survives a restart (the row persists), as the server-wide state does.
2. **The refusal** (Task 1). A job of a looped project fails `PLUGIN_CRASH_LOOP {plugin, projectId}`, and a blocking handler for one of its events answers `HOOK_BLOCKED {reason: crashLoop, plugin, pluginState: crashLoop, projectId}`. **Deviation:** fc §6.5 writes `PLUGIN_CRASHED {reason: crashLoop, projectId}`, but the code already refuses a looped plugin with `PLUGIN_CRASH_LOOP` (`program.ts:39`). One code for one condition keeps `fin`'s exit code and the fix text. See owner question 1.
3. **Ending a project's loop** (Task 1). `plugin.enable {id, projectId?}`, under the same human-only scope as today. With `projectId`, it deletes that project's row and its counter. Without it, it ends the server-wide loop and every project row (today's enable, widened). The audit carries `projectId`. 8I's `plugin.project.set` will later call the same clear.
4. **The agent-access record** (Task 2). A new nullable column `plugins.agentsUnasked`: `1` (unasked), `0` (ask), NULL (the plugin holds neither `net` nor `secrets`, so the question does not arise). It is written in the commit transaction from `accept.agentsUnasked`, by `plugin.agents.set {id, unasked, challenge}` (human-only, `plugin.admin`), and as `1` by a bundled install. An update keeps the value unless it **adds** `net` or `secrets` to the grants, which resets it to `0` and says so in the plan (`agentAccess: {offered, current, reset}`). It is not part of the plan's `digest`, which binds what the package is, not the person's answer, just as `autoUpdate` is not.
5. **The inline limit for M3** (Task 3) is **16 KiB** of scrubbed `data` JSON, the built-in agent's tool-result view (`loop.ts:16`), so nothing larger ever goes inline. The spill file is `workspace/<sessionId>/plugin-data/<cmd>-<runId>.json`: written temp-then-rename, read-only, counted against the workspace's 256 MiB cap and collected with the session's folder. `file` is workspace-relative. A full workspace, or a caller with no session (`mcp`, a hook's or workflow's credential), gets `{truncated: true, bytes}`. People get `data` as today, unscrubbed.
6. **The `default` layer** (Task 4) is compiled-in data (`agent/default-rules.ts`), last in `LAYER_ORDER`. It applies to every `agent` principal whether or not it has a session, and a role file can neither drop nor redefine it: a role rule id starting with `default.` is `ROLE_INVALID {reason: reservedId}`. `where.pluginHolds: [perm…]` (`net`, `secrets`) is resolved by the server from the plugin the call would run. That is `plugin:<id>/<cmd>` for a command, and the analyzer's plugin for `analysis.run` (`fc §6.3` M5: "every agent call that runs such a plugin's code"). The condition holds when that plugin's grants include a listed permission **and** its `agentsUnasked` is not `1`. A call whose plugin cannot be resolved holds, so it fails closed.
7. **Qualified ids before P0b** (Tasks 5, 9, 10). The host role and prompt files take the ids they will have in the pack, `@finisher/agents:<name>`, so that P0b's move changes no recorded id or hash. Hash is the SHA-256 of the definition's canonical JSON.

## Batches

| Batch | Tasks | Needs | Can run beside |
|---|---|---|---|
| **A** Security (owner order) | 1–6 | integration (now); 4 after 2 | 1, 2, 3, 5, 6 build in parallel and merge in order |
| **B** Schemas and kinds | 7–8 | A merged (5 for `critic`) | — |
| **C** Consumers | 9–12 | B; 12 after 9 and 10 | 9, 10, 11 in parallel |
| **D** Metadata, plan, profile, record | 13–16 | 13 now (after A); 14 after 8; 15 after C; 16 last | 13 beside A–C |

**Shared files (serialise the commits that touch them):**
- `apps/finisherd/src/plugins/tables.ts` and `control/migrations/plugins/` — Tasks 1 and 2. Migration numbers are taken at merge.
- `packages/contracts/src/rules.ts` and `agent/rule-layers.ts` — Task 4 only.
- `agent/roles.ts` — Tasks 4 (reserved ids), 5 (`critic`) and 7 (replaced by the Rust type), in that order.
- `crates/fin-plugin-api/src/features.rs` `HOST_FEATURES` and `manifest/contributes.rs` — Tasks 8 to 11. 8I and 6E edit the same files; the change is additive and rebased at merge.
- `crates/fin-registry/src/plan/types.rs` — Tasks 2 and 14.
- `agent/runtime.ts` (590 lines) — Task 5 extracts `agent/session-start-plan.ts` before adding anything, and Task 9 uses that file.

---

### Task 1: Crash loops counted and blocking per project — tier: opus — A

**Depends on:** integration.
**Files:**
- `plugins/host/crash-loop.ts` (keyed by `(id, project)`); `plugins/crash-loops.ts` (new: the table, `looped(id, projectId)`, `clear`); `control/migrations/plugins/0009.ts`; `plugins/tables.ts`.
- `plugins/host/program.ts` (`unusable(row, projectId)`); `plugins/host/hooks.ts` (`applying` per event project); `hooks/plugin-closed.ts` (`projectId` in the block and its fix).
- `plugins/host/processes.ts` (stop the project's keys only); `plugins/lifecycle.ts` (`enable {projectId?}`); `plugins/rpc.ts`; `packages/contracts/src/plugin-lifecycle.ts`.
- `crates/fin/src/commands/plugin_cmd.rs` (`--project`); `crates/fin-errors/src/codes/plugins/lifecycle.rs` (`PLUGIN_CRASH_LOOP` gains `projectId?`).
- Tests: `test/plugins-crash-loop-project.test.ts`, `crates/fin/tests/plugin_enable_project.rs`; e2e `scripts/e2e/plugin-code.mjs` row.

**Failing tests first:**
- `three_crashes_in_one_project_loop_that_project_only`: the other project's jobs and hooks run.
- `projectless_job_counts_under_server_key`: the row becomes `crashLoop` and every project blocks, as today.
- `crashes_across_projects_do_not_sum`: two in A and two in B make no loop.
- `looped_project_blocking_hook_fails_closed`: `HOOK_BLOCKED {reason: crashLoop, projectId}`.
- `looped_project_advisory_and_observe_handlers_lapse`.
- `looped_project_job_refused_crash_loop`: `PLUGIN_CRASH_LOOP {plugin, projectId}`.
- `project_enable_clears_only_that_project` and `server_enable_clears_every_project`.
- `project_loop_survives_restart`.
- `project_enable_is_human_only` (`HUMAN_ONLY` for agent, mcp and local).
- `crash_loop_audit_names_project`.
- `server_scoped_event_blocked_only_by_server_loop`: an event without a project ignores project rows.

- [ ] Tests → FAIL; implement Decisions 1–3; → PASS. Mutation-check the key (drop `projectId` from it and `crashes_across_projects_do_not_sum` must fail). **Commit** `feat(plugins): count and block crash loops per project`.

*Open point:* should `plugin.list` show project loops as `problems: [{code: PLUGIN_CRASH_LOOP, projectId}]` or as their own field? **Recommend** `problems`, the list people already read, one entry per project.

### Task 2: Agent access per plugin, set at install — tier: opus — A

**Depends on:** integration (serialise migrations with Task 1).
**Files:**
- `crates/fin-registry/src/plan/types.rs` (`agentAccess?: {offered: bool, current?: bool, reset?: bool}`) and `plan/mod.rs` (offered iff the new version holds `net` or `secrets`).
- `plugins/agent-access.ts` (new); `plugins/lifecycle.ts` (commit writes the column; the update reset); `plugins/bundled.ts` (pre-set `1`); `plugins/rpc.ts` (`plugin.agents.set`); `plugins/tables.ts`; `control/migrations/plugins/0010.ts`.
- `packages/contracts/src/plugin-lifecycle.ts` (`accept.agentsUnasked?`, `PluginAgentsSetPayload`); `packages/contracts/src/plugins.ts` (`InstalledRow.agentsUnasked?`).
- `crates/fin/src/commands/plugin_cmd.rs` (`fin plugin agents <id> allow|ask`; `fin plugin install` asks the question when offered).
- Tests: `crates/fin-registry/tests/plan_agent_access.rs`, `test/plugins-agent-access.test.ts`.

**Failing tests first:**
- `plan_offers_agent_access_for_net_or_secrets` and `plan_omits_it_otherwise`.
- `install_records_tick` (`1`), `install_without_tick_records_ask` (`0`), and `install_tick_ignored_when_not_offered` (`INVALID_REQUEST {field: accept.agentsUnasked, reason: notOffered}`).
- `bundled_install_preset_unasked` (audit `auto: true`).
- `update_adding_net_resets_to_ask` (plan `reset: true`) and `update_keeping_grants_keeps_choice`.
- `agents_set_human_only_audited_revocable`.
- `digest_unchanged_by_answer`.
- `fork_ticked_matches_original_record` (the fork test compares records, design addition 6).

- [ ] Tests → FAIL; implement Decision 4; → PASS. **Commit** `feat(plugins): per-plugin agent access record, set at install`.

### Task 3: Command `data` scrubbed and spilled for agents (M2, M3) — tier: opus — A

**Depends on:** integration.
**Files:**
- `plugins/host/command-data.ts` (new: `forCaller(principal, data, ctx)`); `plugins/host/command-run.ts:225` calls it.
- `agent/workspace/place.ts` (a host-written spill: temp-then-rename, read-only); `agent/workspace/gc-folders.ts` (`plugin-data/` is collected with the session).
- `packages/contracts/src/plugin-commands.ts` (`data` | `{spilled: {file, bytes}}` | `{truncated: true, bytes}`); `crates/fin/src/commands/plugin_out.rs` (prints the handle).
- Tests: `test/plugins-command-data.test.ts`, `crates/fin/src/commands/plugin_out_tests.rs`.

**Failing tests first:**
- `agent_data_paths_scrubbed`: every string, keys too, through the M2 scrubber with the process's roots and the project's (`rootsOf`), in all the native, `\\?\`, UNC, `/` and `file:` forms; a project-relative path stays relative.
- `mcp_data_scrubbed`.
- `person_data_unchanged`.
- `agent_data_over_16k_spilled` (the file holds the scrubbed JSON, `bytes` is its length, and the path is workspace-relative and read back by `workspace_read`).
- `under_limit_inline`.
- `sessionless_agent_truncated` and `mcp_truncated`.
- `workspace_full_truncated`.
- `spill_file_not_writable_by_session`.
- `limit_still_1mib_for_all`.
- `spill_removed_with_session_gc`.
- `journal_never_holds_data` (the existing free-text grep, extended).

- [ ] Tests → FAIL; implement Decision 5; → PASS. **Commit** `feat(plugins): scrub command data for agents and spill it above the inline limit`.

*Open point:* should control and bidi characters in `data` become spaces, as M2 does for text? **Recommend** yes, in every string value, since `data` is model-bound text; JSON structure and numbers are untouched.

### Task 4: `default.plugin-egress` and the `default` rule layer (M5) — tier: opus — A

**Depends on:** Task 2.
**Files:**
- `packages/contracts/src/rules.ts` (`RuleLayer` gains `default`; `where.pluginHolds`); `agent/default-rules.ts` (new); `agent/rules-plugin-holds.ts` (new resolver).
- `agent/rules.ts` (`LAYER_ORDER` ends `…, role, default`); `agent/rule-layers.ts` (the layer for every agent principal); `agent/roles.ts` (refuses `default.*` ids).
- `agent/roles/*.json` (the two default rules removed); `agent/approvals.ts` (the card names the layer `default`).
- Tests: `test/agent-rules-default-layer.test.ts`, `test/agent-rules-plugin-egress.test.ts`, `packages/contracts/src/rules.test.ts`.

**Failing tests first:**
- `default_layer_binds_session_agent` and `default_layer_binds_hook_credential`: the session-less principal meets `default.plugin-install`.
- `role_file_cannot_drop_or_redefine_default`.
- `role_files_hold_no_default_rules`.
- `egress_asks_for_net_plugin_command`; `egress_asks_for_secrets_plugin`.
- `egress_skipped_when_agents_unasked`; `bundled_preset_not_asked`.
- `egress_covers_analysis_run_of_net_analyzer`.
- `unresolvable_plugin_holds_fails_closed`.
- `remembered_exact_allow_lifts_per_project`.
- `ask_without_run_is_approval_required_naming_default`.
- `mcp_principal_unchanged` (per owner question 2's interim answer).
- `pluginHolds_strict_decode` (an unknown permission is refused).
- `layer_order_tie_break_default_last`.

- [ ] Tests → FAIL; implement Decision 6; → PASS. **Commit** `feat(agent): a default rule layer for every agent, with default.plugin-egress`.

### Task 5: The critic by its declared role and the person's record — tier: opus — A

**Depends on:** integration.
**Files:**
- `agent/session-start-plan.ts` (new, extracted from `agent/runtime.ts` first); `agent/critics.ts` (new: `isCritic(session)`, `recordedCritic(policy, session)`).
- `agent/roles.ts` (`critic?: true`; `id` and `sha256` of each loaded role); `control/migrations/agent/0022.ts` (sessions `roleId`, `roleSha256`); `agent/store-rows.ts`.
- `agent/auto-merge.ts:141`; `agent/outcomes.ts:48,245` (`CRITIC_ROLE` removed; `by: critic` carries `roleId`); `agent/runtime.ts:251`; `agent/credentials.ts:474`.
- `reviews/policy.ts` (`autoMerge.roles` as qualified ids; `autoMerge.critics: [{id, sha256}]`, each a loaded role declaring `critic: true`); `control/migrations/reviews/0005.ts` (bare names map to `@finisher/agents:<name>`).
- `agent/roles/critic.json` (`"critic": true`); `crates/fin-core/src/events/` (a non-bundled role is `other`).
- Tests: `test/agent-critic-identity.test.ts`, `test/reviews-policy-critics.test.ts`.

**Failing tests first:**
- `role_named_critic_without_flag_is_not_critic`: no branch rule, no `by: critic`, and the gate gives `criticNotCritic`.
- `flagged_role_of_other_name_is_critic`.
- `gate_needs_record_and_flag`.
- `recording_unflagged_role_refused`.
- `record_hash_mismatch_refused` (`criticChanged`).
- `verdict_attribution_carries_role_id`.
- `session_records_role_id_and_hash`.
- `autoMerge_roles_migrated_to_qualified`.
- `no_literal_role_or_plugin_id_in_host_code` (gate 3's grep over `agent/`, `reviews/`).
- `branch_and_author_keep_local_name`.

- [ ] Tests → FAIL; implement fc §3.2's four bullets with Decision 7; → PASS. **Commit** `feat(agent): recognise the critic by its declared role and the recorded critics`.

*Note:* the console's flow that proposes the critic and records it is sub-project 10's (fc §11, 7B row). 8J builds the stored field, its validation in `branch.policy.set` and the gate, and sub-project 10 builds the proposal.

### Task 6: A forgotten hook-context block never returns as the person's (M1a point 5) — tier: opus — A

**Depends on:** integration.
**Files:** `agent/hook-context.ts` (`returned`), `agent/child-resume.ts` (`resendReturned` filters by stored node kind), tests `test/agent-hook-context-returned.test.ts`.

**Failing tests first:**
- `evicted_hook_id_not_returned_as_person`: 65 blocks are steered, the first is handed back, and it is held as hook context, re-framed by `replayedHookSteer`.
- `next_session_late_tail_hook_id_reframed`.
- `unknown_node_id_dropped_and_logged`: a steer the runtime never sent is never resent.
- `person_steer_still_returned`.
- `resendReturned_never_sends_hook_text`.
- `lookup_by_node_kind_not_text`: a person's steer whose text matches a hook block is still the person's.

- [ ] Tests → FAIL; implement: for an id not in `#sent`, read the node from the store. If it is a `userMessage {trigger: hook}`, hold it again re-framed. If it is a person's `userMessage`, it stays. If there is no such node, drop it with a log line. → PASS. **Commit** `fix(agent): never hand a forgotten hook block back as the person's words`.

### Task 7: Role and saved-prompt schemas in Rust — tier: opus — B

**Depends on:** Tasks 4, 5.
**Files:**
- `crates/fin-plugin-api/src/definitions/{mod,role,saved_prompt}.rs` (new: the types plus `validate`: modes, tools vocabulary `ROLE_TOOLS`, skills slugs, spawn names, rule shape, `default.*` reserved, `critic`, template slots, params); `crates/fin-plugin-api/src/lib.rs`.
- `crates/fin-store/examples/export_schema.rs`; `packages/core-types` (generated).
- `crates/fin-node/src/agent_content.rs` (new napi `parseRole`, `parseSavedPrompt`).
- `agent/roles.ts` (decodes through fin-node; host-only checks stay: a literal `allow` of a human-only scope, `NEVER_SESSION_SCOPES`); `agent/saved-prompts.ts`; `packages/contracts/src/` (`SavedPrompt` re-exported from the generated type, the RPC envelopes kept).
- Tests: `crates/fin-plugin-api/tests/definitions_role.rs`, `definitions_saved_prompt.rs`, `test/agent-roles-rust.test.ts`.

**Failing tests first:**
- `every_bundled_role_parses_in_rust` and `every_bundled_prompt_parses_in_rust`.
- `ts_and_rust_refuse_the_same_corpus` (a table of bad files, the reasons matching).
- `role_schema_exports_json_schema`.
- `generated_types_no_drift`.
- `role_rule_default_id_refused`.
- `prompt_template_unknown_slot_refused`.

- [ ] Tests → FAIL; move the schemas, delete the Effect role schema; → PASS. **Commit** `refactor(agent): role and saved-prompt schemas in fin-plugin-api`.

*Open point:* the human-only-scope check needs `@finisher/contracts`' scope table. **Recommend** exporting that table's human-only set to Rust as a generated constant (one source), so install validation refuses it too, over keeping it TS-only.

### Task 8: `roles`, `prompts` and `skills` typed and validated in manifests — tier: sonnet — B

**Depends on:** Task 7.
**Files:**
- `crates/fin-plugin-api/src/manifest/contributes.rs` (`roles`, `prompts`, `skills`: package paths, presence-refused as `hooks`).
- `crates/fin-plugin-api/src/definitions/skill.rs` (front matter `slug, title, summary, version`, ≤ 1,200 tokens, as `guide.ts`); `crates/fin-plugin-api/src/validate/agent_content.rs` (new: each file parsed and validated, names `[a-z0-9][a-z0-9-]{0,63}`, unique per kind, spawn names qualified or local to the pack); `validate/content.rs` (dispatch).
- Tests: `crates/fin-plugin-api/tests/validate_agent_content.rs`.

**Failing tests first:**
- `pack_with_invalid_role_refused_at_validation` (`PLUGIN_MANIFEST_INVALID {path, reason: role, problems}`).
- `kinds_still_unsupported_without_feature` (`PLUGIN_CONTRIBUTION_UNSUPPORTED {feature: kind:roles}`).
- `requires_lists_kind_roles`.
- `agent_facing_true_for_pack`.
- `skill_over_budget_refused`.
- `duplicate_local_name_refused`.

- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugin-api): roles, prompts and skills in manifests, validated at install`.

### Task 9: Roles consumable from packs, with the name steps — tier: opus — C

**Depends on:** Task 8.
**Files:**
- `agent/definitions/roles.ts` (new: the role catalogue over host files and enabled packs; `@pub/pack:name` ids); `agent/definitions/names.ts` (new: §4.4 steps 5 and 6 for roles, the seam 8I replaces); `agent/session-start-plan.ts`; `agent/rule-layers.ts:154` (the `role` layer by id).
- `crates/fin-node/src/agent_content.rs` (`packRole`); `features.rs` (`kind:roles` into `HOST_FEATURES`).
- `crates/fin-errors/src/codes/agent/sessions.rs` (`NAME_UNQUALIFIED {kind: role, name, candidates}`); `crates/fin-core/src/events/` (`AGENT_ROLES`: a non-bundled role is `other`).
- Tests: `test/agent-roles-packs.test.ts`.

**Failing tests first:**
- `start_with_qualified_pack_role`.
- `short_name_resolves_bundled_only`: a registry pack's `editor` changes nothing.
- `unknown_short_name_unqualified_with_candidates`.
- `pack_role_narrows_mode_never_widens`.
- `disabled_pack_role_unavailable_with_problem`.
- `spawn_reference_checked_at_use`: a missing target makes that child unavailable, and nothing else.
- `two_bundled_same_local_name_build_error`.
- `pack_role_diagnostics_other`.
- `role_layer_rules_from_pack_role`.

- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(agent): roles from packs by qualified id`.

### Task 10: Saved prompts consumable from packs — tier: sonnet — C

**Depends on:** Task 8.
**Files:**
- `agent/definitions/prompts.ts` (new); `agent/saved-prompts.ts` (the bundle step reads host files and bundled packs; registry packs by qualified id only); `agent/saved-prompts-rpc.ts`; `features.rs` (`kind:prompts`).
- Tests: `test/agent-saved-prompts-packs.test.ts`.

**Failing tests first:**
- `run_pack_prompt_by_qualified_id`.
- `clash_order_settings_project_bundle_kept` (fc §14.0 answer 4).
- `registry_pack_prompt_never_short_named`.
- `prompt_naming_missing_role_unavailable`.
- `people_only_agent_refused`.
- `list_marks_source_and_id`.

- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(agent): saved prompts from packs`.

### Task 11: Skills consumable from packs (`fin guide`) — tier: sonnet — C

**Depends on:** Task 8.
**Files:**
- `agent/definitions/skills.ts` (new); `agent/guide.ts` (OD9 lifted: pack topics under `@pub/pack:slug`, a role's `prompt.skills` may name them); `features.rs` (`kind:skills`).
- Tests: `test/agent-guide-packs.test.ts`.

**Failing tests first:**
- `guide_lists_pack_topics_for_role_naming_them`.
- `bare_slug_is_bundled_only`.
- `missing_topic_problem_at_use`.
- `pack_topic_text_scrubbed_of_paths`.
- `topic_budget_enforced`.

- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(agent): fin guide topics from packs`.

### Task 12: The session's record of role and prompt id and hash — tier: sonnet — C

**Depends on:** Tasks 9, 10 (and Task 5's columns).
**Files:**
- `control/migrations/agent/0023.ts` (`promptId`, `promptSha256`); `agent/store-rows.ts`; `agent/saved-prompts.ts` (passes them to the start).
- `packages/contracts/src/agent.ts` (`Session.role` stays the local name; `roleId`, `roleSha256`, `promptId?`, `promptSha256?` added); `agent/admin.ts` listing.
- Tests: `test/agent-session-definition-record.test.ts`.

**Failing tests first:**
- `session_from_prompt_records_both`.
- `resume_uses_recorded_role_hash_and_reports_change` (a changed role is reported and never silently swapped).
- `journal_unchanged` (no new free text; ids are closed-grammar ASCII).
- `old_sessions_null_ids_read`.

- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(agent): sessions record their role's and prompt's id and hash`.

*Open point:* what should a resume do when the role's hash changed since the session started? **Recommend** keeping the stored allow-set and rules as today (agent 0010's tools precedent) and adding a `roleChanged` notice, never a refusal.

### Task 13: Token-checked command metadata — tier: sonnet — D

**Depends on:** integration (after Batch A merges).
**Files:**
- `crates/fin-plugin-api/src/validate/command_text.rs` (new): argument property names `^[A-Za-z][A-Za-z0-9_]{0,63}$` at every level; `title` and description message keys `^[a-z0-9][a-z0-9._-]{0,127}$`; their `en` texts free of control, bidi, line-separator and tag characters, a title ≤ 120 characters and a description ≤ 1 KiB.
- `validate/content.rs`; `plugins/command-names.ts` (MCP descriptions scrubbed with M2 for non-human callers); host API changelog line (fc §3.14 *Planned, 8J: stricter names* → as built).
- Tests: `crates/fin-plugin-api/tests/validate_command_text.rs`, `test/plugins-mcp-descriptions.test.ts`.

**Failing tests first:**
- `property_name_with_escape_refused` (`PLUGIN_MANIFEST_INVALID {path: /contributes/commands/0/args/properties, reason: propertyName}`).
- `title_with_bidi_refused`.
- `examples_and_bundled_still_valid`.
- `mcp_description_scrubbed`.
- `fin_help_prints_token_names_only`.

- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugin-api): token-check command and property names and their texts`.

### Task 14: The install plan shows agent-facing content and hook policies — tier: sonnet — D

**Depends on:** Task 8 (and Task 2's `agentAccess`).
**Files:**
- `crates/fin-registry/src/plan/{types,mod}.rs`: `agentContent?: {roles: [{id, title, critic, tools, models, budget, spawn, modeCeiling}], prompts: [{id, role, mode, budget}], skills: [{id, title}], diff?}`, where `diff` on an update is a text diff of every agent-facing file. Warnings `blockingHooks {handlers: [{event, handler, onTimeout}]}` and `addsAgentContext {events}`.
- `crates/fin/src/commands/plugin.rs` (prints them line by line); tests `crates/fin-registry/tests/plan_agent_content.rs`, `crates/fin/tests/plugin_plan_print.rs`.

**Failing tests first:**
- `plan_lists_role_tools_models_budget_spawn`.
- `plan_says_critic_in_words`.
- `update_plan_text_diff`.
- `agent_facing_update_never_auto`.
- `blocking_hooks_warning_with_policy`.
- `adds_agent_context_warning`.
- `digest_binds_agent_content`.

- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(registry): plans show agent-facing content, diffs and hook policies`.

### Task 15: The `content` conformance profile — tier: sonnet — D

**Depends on:** Tasks 9–11, 13.
**Files:** `crates/fin-plugin-test/src/profiles/content.rs` (new), `src/lib.rs` (`Profile::Content`), `examples/plugins/agent-content/` (one role, one prompt, one skill: the parity example), tests `crates/fin-plugin-test/tests/profile_content.rs`.

**Failing tests first:**
- `content_profile_validates_each_definition_with_consumer_check`.
- `names_qualified_and_collide_with_nothing_reserved`.
- `message_keys_exist`.
- `agent_facing_text_passes_scrubber`.
- `example_passes_on_ci`.
- `fork_of_example_passes_fork_test`.

- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugin-test): the content profile`.

### Task 16: As-built record and docs — tier: sonnet — D

**Depends on:** Tasks 1–15.
**Files:** fc §2.3, §3.2, §3.14 changelog (the two *Planned, 8J* lines rewritten), §6.3, §6.5, §11 rows marked built; agent spec §6.2, §6.4, §7.2 (the `default` layer); pl §24.4 (residual closed); `docs/` plugin author pages for `roles`, `prompts`, `skills`.

- [ ] `rtk pnpm gates` green (file size, generated types, catalogue drift), and every as-built claim cites `path:line`. **Commit** `docs(spec): 8J as built`.

---

## Owner questions

1. **The per-project crash-loop refusal code.** (a) `PLUGIN_CRASH_LOOP {plugin, projectId}`, one code for the server-wide and the per-project loop, as the code refuses today (**recommended**: one exit code and one fix text). (b) `PLUGIN_CRASHED {reason: crashLoop, projectId}` as fc §6.5 words it.
2. **MCP principals and the `default` layer** (design addition 5, which the owner adopted, opens the question for 7B). (a) 8J binds `agent` principals only, and the 7B plan that takes design addition 5 adds `mcp` to every layer, `default` included (**recommended**: rules for `mcp` need their own approval path, since no session card exists, and that is 7B's design). (b) 8J also binds `mcp` to the `default` layer now, so an `ask` comes back as `APPROVAL_REQUIRED` to the MCP client.
3. **Who may end one project's crash loop before 8I.** (a) The same human-only `plugin.admin` scope as the server-wide enable (**recommended**: fewest new permissions, and 8I's per-project enablement can widen it). (b) Any person with write access to that project.
4. **An update that adds `net` or `secrets`.** (a) It resets the agent-access record to ask, and the plan says so (**recommended**: a person ticked a plugin that could not send data out). (b) It keeps the person's earlier answer.

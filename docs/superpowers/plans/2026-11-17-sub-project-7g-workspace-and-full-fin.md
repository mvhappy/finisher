# Sub-project 7G: Workspace artifacts and the full `fin` — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer: `opus` for semantics (the line and spec parsers, transactions and `expect`, the model change and its inverse, placing files and the reach rules, rules that read arguments, mode scopes and the render-minute ledger, the guide texts, `fin mcp` and its attribution), `sonnet` for plumbing (tracker, file splits, console text, streams that copy an existing pattern, e2e, docs). **Every task is test-first:** write the failing tests, run them and see them fail for the stated reason, then implement. Task 22 is controller-run (it needs the macOS and Windows hosts).

**Goal:** an agent has the whole `fin` the spec promises, and what it makes in its workspace becomes a project asset with provenance. After 7G:
- **`fin asset add`** takes a file from `workspace/<session>/` (or the project folder), validates it (size and type limits, SVG sanitised, Lottie templates checked, media probed), has the server **copy a workspace file into `assets/`** (write-once, content-addressed) and records `asset.add` with **provenance**; **`fin asset update <asset> <file>`** records a new version of an asset (Owner question 3);
- the bundled `default.asset-add` rule is live: **`where.unlicensedDownload`** holds for a download with no licence or `unknown`; **`where.minutesOver`** holds for a long `render`;
- **`fin workspace ls|gc`** list and (after a person approves) delete scratch files; `finisherd` serves a **drafts bin** stream, `workspace.watch`, of unregistered workspace files;
- **`fin batch`** takes every write command and **`fin apply <spec.json|->`** commits a declarative edit list, validated in full by the linked `fin-core` before anything is sent, with `expect.rev` and (after 8C) **paper edits from quotes**;
- **`fin context`** (≤ 800 tokens), **`fin budget`**, **`fin note <text>`** and **`fin guide <topic>`** (the roles' 20 skill topics, Finisher's own text) exist;
- sessions can **look, listen and render** (`jobs.submit` in the mode scopes), and render minutes are a budget kind;
- **`fin mcp`** is a stdio MCP server generated from the same registry, offered to Claude Code (`--mcp-config`) and Codex (`mcp_servers`) behind a per-harness setting, and to a person's registered MCP client.

**What exists that this plan starts from** (integration branch `sp4c-edit-breadth` at `1be0008d`, read 2026-11-17; 7A, 7B, 7C (but seccomp and Task 16), 7D (but Task 18), 7E-0/7E-1, 7F (but Task 13), 6A–6E (but 6E Batches F–H), Batches N, O, Q, R, U part 1 and V's CI part built):
- **`fin batch`** (`crates/fin/src/commands/mod.rs:387-420`): JSONL on stdin, `BATCHABLE = ["asset.add", "clip.insert", "clip.trim", "clip.delete"]` (`registry.rs:66`), line schema `batch_line()` (`registry.rs:69-79`), a hard-coded `batch_step` match (`mod.rs:322`). **The whole input is one transaction** (one `Builder`, one `finish`), each line's result `{line, cmd, resolved}`, errors tagged `details.line`, `$clipN`/`$assetN` bindings (`builder.rs:47`); **one** `--idem-key`/`FIN_CALL` for the batch, `argsHash` over every line (`mod.rs:247,257`). The 4C edits (`Write::Edit`, Decision 44) are not batchable. **This differs from spec §11.2** ("each line one transaction"): Owner question 1.
- **No `fin apply`**, no spec type, no edit-list validator. `APPLY_INVALID` (exit 3) is listed (`output_codes.rs:140`, `console/exit-codes.ts:77`) and raised nowhere. Reusable: `enum Write` (`mod.rs:163`), `enum Edit` (`commands/edit.rs:25`, `name()`, `args()`, `plan(b, suffix)`), `plan()` (`mod.rs:278`), the `Builder` (`commands/builder.rs`, 419 lines: `new` takes a snapshot, `push` validates each op on the working copy with `fin_core::apply_tx` in `ApplyMode::Client`, `finish` commits or dry-runs). `Edit`'s subcommands are **clap types**: no JSON → `Edit` deserialiser exists.
- **`fin asset`** (`commands/asset.rs`, 158 lines): `add|move|remove|reprobe|ls`, **no `update`**. `add` checks the path (`agent_paths::check`), calls **`asset.probe`** (held with the `svgCheck` budget, `budget.rs:95`; the server probes in place, stages an SVG through `media.svgCheck` and checks its fonts, `handlers-asset.ts:57`, `probe.ts`), and commits an `asset.add` op whose `path` is the file **where it lies**: nothing is copied into `assets/`. The one copy-into-`assets/` path is the matte job's `placeMatte` → `placeContentOnce` (`jobs/kinds/media.matteEncode.ts:204`, `assets/matte-<BLAKE3>.mp4`). No client or server code raises `ASSET_TOO_LARGE`; `ASSET_TYPE_UNSUPPORTED` is raised by media RPCs only.
- **`AssetAdd`** (`crates/fin-core/src/ops/defs.rs:246-278`, module `ops/asset_add.rs`): `id, kind, path, fingerprint, duration?, video?, audio?, image?, lottie?, font?, lut?, bin?`; **no provenance, licence or source URL**; no `asset.update` op (asset ops: `add|ls|move|remove|reprobe`, `events/names.rs:71-75`). `SCHEMA_VERSION` is **7** (`model/mod.rs:43`).
- **Workspace:** `<projectDir>/workspace/<sessionId>/` and `workspace/shared/`, created 0700 by `openSessionSandbox` (`agent/sandbox.ts:131-135`), the path rebuilt in `wiring.ts:349`, `builtin/environment.ts:55`, `permissions.ts:223`, `reach.ts:273`. The built-in agent's `workspace_read|write|list` (`builtin/workspace-tools.ts`: `READ_MAX` 256 KiB, `FILE_MAX` 8 MiB, `WORKSPACE_MAX` 256 MiB, `WORKSPACE_FULL`). **Nothing cleans a workspace.** The `agent` profile writes the session's workspace and `workspace/shared/` (not in `plan`), reads the whole project folder, and protects `.finisher/`, `assets/`, `finisher.project.json`, `finisher.rules.json` (`crates/fin-sandbox/src/profile/agent.rs`). `look` writes `workspace/shared/look/`, `render` `workspace/shared/exports/` and `workspace/shared/qa/` by default.
- **Client-side paths:** `PATH_ARGS` (`crates/fin/src/agent_paths.rs:22-36`: `asset.add path`, `caption.import words|srt`, `look out`, `project.create|open dir`, `project.recover import`, `registry.add dir|root`, `render out`), `PROJECT_BASED = [("render","out")]`, drift test `every_path_argument_is_marked`; `argKinds` in `fin schema` is derived from it.
- **Rules:** `RuleWhere.unlicensedDownload: true` (`packages/contracts/src/rules.ts:48`) and `Resolved.unlicensedDownload` (`agent/rules.ts:87`) exist; `resolveFor` (`rules.ts:309-338`) never sets it, so `default.asset-add` (ask) is inert. `where.minutesOver` is inert: `commandRules` is wired without a `minutes` source (`handlers.ts:205`). The defaults are repeated in each of the 7 role files (`default.plugin-install`, `default.render-long-draft` `{minutesOver: 10, mode: draft}`, `default.asset-add`, `default.workspace-gc` for a command that does not exist yet). `command-of.ts:145-147` `SERVER_NAMED` names `jobs.submit {kind: "render"}` as `render`, but the kind is `media.render` (stale).
- **Budgets:** `agent/budget.ts` (`DEFAULT_BUDGET`: tokens 2M, money $10, wall 60 min, 60 model calls and 200 tool calls per run, $50/day), `ledger.ts` (`BudgetKind = tokens|money|wallMs`: **no render minutes**), `BudgetState` only in the `usageUpdated` watch item (`contracts/src/agent.ts:50,198`). **No `agent.budget` RPC**; a session cannot read `agent.session.get`/`agent.watch` (`reach.ts:298`).
- **`agent.self`** (`agent/rpc.ts:62-71,191`): `{sessionId, projectId, rootBranch?, defaultBranch, tries[]}` (scope `project.read`, agent kind only); `fin` reads it once per run (`crates/fin/src/agent_session.rs`). `agent.approval.list|wait` and `agent.session.list` (own children) exist. **No `note` node kind** (`contracts/src/agent-events.ts:15-28`), no `fin context`, though the `editor` role's prompt tells the agent to run it.
- **Role skills:** 20 distinct slugs in the 7 roles' `prompt.skills` (validated as slugs, `roles.ts:37,75`; "`fin guide` topics (7G)", `roles.ts:24`); **no topic text exists anywhere** and nothing reads `skills` (only `prompt.text`, `wiring.ts:341`).
- **Media:** `media.look`, `media.listen`, `media.render` RPCs and job kinds; `fin look|listen|render` (registry `read`, `render` `mutates: true` and in `flag_guard::PLANS_DRY_RUN`). **No mode holds `jobs.submit`** (`agent/credentials.ts:50-56`; `media.render` needs `project.read` + `jobs.submit`, + `project.write` for `out`, `scopes.ts:340`), so **sessions cannot look, listen or render today**.
- **MCP:** Claude Code runs with `--strict-mcp-config --mcp-config settings/mcp.json` (`claude/launch.ts:286`), declaring only finisherd's `finisher` SDK server (`claude/mcp-host.ts`: `shell`, `approve`); Codex forces `mcp_servers={}` (`codex/launch.ts:193`), and 7E Task 10's `unexpected_item_kills_instance` treats an `mcpToolCall` item as unexpected. The `mcp` principal (`contracts/src/auth.ts:9`, `finisherd mcp setup`). **No MCP crate in `Cargo.lock`**; `crates/fin` has no async runtime.
- **D3 and D4 are built (Batch Q):** one idempotency scope (principal + project + branch + kind + args hash) with `IDEM_KEY_REUSED`; `flag_guard.rs` refuses `--idem-key` where it cannot be honoured (`honours_idem_key = write && !NO_IDEM_KEY`) and `--dry-run` on `!write && mutates` commands outside `PLANS_DRY_RUN`; `FRAME_TOO_LARGE` before sending (`client.rs:39`, 16 MiB); the timeout table `packages/contracts/budgets.json` (`agentToolTimeoutMs` 120 s, `finCallTimeoutMs` 30 s, `finWaitDefaultMs` 90 s, `serverWaitMs.*`), read by `crates/fin/src/budget.rs`; the registry's `mutates` flag (read by the built-in tool's `isWrite`); a per-run deadline `FIN_DEADLINE_S` (default 300 s, `deadline.rs`). **7G implements none of this again: every new command declares `write`/`mutates` correctly and uses these helpers** (Decision 2).

**Architecture:**
- **`crates/fin`:** `commands/lines.rs` (new: a `{cmd, args}` line → the command's argv → the same clap parser → `Write`), `commands/apply.rs` and `apply_spec.rs` (new), `commands/workspace.rs`, `context.rs`, `note.rs`, `guide.rs` (new), `commands/asset.rs` (+ `update`, `--source-url`, `--licence`), `registry_agent.rs` (new table for the 7G groups), `mcp/{mod,server,tools,protocol}.rs` (new).
- **`crates/fin-core`:** `ops/asset_update.rs` (new op), `AssetProvenance` in `ops/defs.rs`, the next model version (Decision 9).
- **`apps/finisherd/src/agent/`:** `workspace/{place,list,gc,watch}.ts` (new; the spec's `workspace.ts` split), `context.ts`, `notes.ts`, `guide.ts` and `skills/<slug>.md` (new), `rules.ts` (`unlicensedDownload`, `minutesOver`), `credentials.ts` (mode scopes), `ledger.ts` (`renderMs`), `claude/launch.ts` and `codex/launch.ts` (the `fin` MCP server).
- **`packages/contracts/src/`:** `workspace.ts` (new), `agent-context.ts` (new), `scopes-agent.ts` (split out of `scopes.ts`, Task 1).

**Tech Stack:** as 7A–7F: Node 24, Effect 4.0.6, vitest, fast-check; Rust 2024, `serde_json`, `schemars`, `clap`. **One possible new crate**, `rmcp` (Apache-2.0), decided by measurement in Task 19 (Decision 22); if it is taken, Task 19 runs `cargo deny` and `pnpm check:dep-age`.

**Spec:** `docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md` §1.4 (7G row), §4.3 (`fin mcp`), §5.6 (client-side file arguments, MCP credentials), §6.1 (mode scopes), §7.2 (defaults: `ask asset.add` of an unlicensed download, `ask workspace.gc`, `ask render` over 10 minutes), §11 (all), §12.3 (`FIN_CALL`), §13.1 (render minutes), §15 (`APPLY_INVALID`, `ASSET_TOO_LARGE`, `ASSET_TYPE_UNSUPPORTED`), §17 (`rmcp`), §18 (`workspace.ts`; `crates/fin` "Later"), §26.5 and §28.5 ("For 7G"); arch §8.5, §9 (with the D3/D4 paragraph); sub-project 5 §6.3, §6.7 (the idempotency scope and the timeout table); sub-project 6 §3.4, §11.1–11.2 (template and SVG checks); sub-project 8 §3.x (the `skills` content kind: not consumed here, Decision 18). Plans: 8C (`2026-11-15-sub-project-8c-analysis-speech.md`: `analysis::words`, `compose::paper_edit`, `fin transcript cut|keep`), 7D (Decision 10/21: the `finisher` SDK server), 7E (Task 10's item rules).

**Batches, branches and order:**

| Batch | Tasks | Delivers | Needs | Branches | Parallel with |
|---|---|---|---|---|---|
| **7G-A** Groundwork | 1 | tracker, file splits, the new registry table, codes | integration | `sp7g-a1-groundwork` | — |
| **7G-B** Edits | 2, 3, 4, 5 | lines → `Write`, `fin batch` over every write, `fin apply`, paper edits | A; **Task 5: 8C Task 19 (`compose::paper_edit`) and its words module merged** | `sp7g-b2-lines`, `sp7g-b3-batch`, `sp7g-b4-apply`, `sp7g-b5-paper` | C, D, F |
| **7G-C** Session views | 6, 7, 8 | `fin context` + `fin budget`, `fin note`, `fin guide` and the skill texts | A | `sp7g-c6-context`, `sp7g-c7-note`, `sp7g-c8-guide` | B, D, F |
| **7G-D** Assets and the workspace | 9, 10, 11, 12, 13 | provenance and `asset.update` in the model, placing and limits, live rules, `fin workspace ls|gc`, the drafts bin | A | `sp7g-d9-model`, `sp7g-d10-place`, `sp7g-d11-rules`, `sp7g-d12-gc`, `sp7g-d13-drafts` | B, C, F |
| **7G-E** Media in sessions | 14, 15 | `jobs.submit` in modes, render minutes in the ledger and `fin budget`, perception e2e | A; Task 15: Task 14, Task 6 | `sp7g-e14-jobs`, `sp7g-e15-media` | B, C, D |
| **7G-F** `fin mcp` | 16, 17, 18 | the stdio server, CLI wiring and permissions, a person's MCP client | A (Task 2 for `args` schemas) | `sp7g-f16-mcp`, `sp7g-f17-wire`, `sp7g-f18-client` | B, C, D, E |
| **Close** | 19, 20, 21, 22 | the `rmcp` decision recorded, e2e, spec as built, cross-platform run | all | `sp7g-close` | — |

**Order inside batches:** B: 2 → 3 → 4 → 5. C: 6 → 7 (notes appear in context) ∥ 8. D: 9 → 10 → (11 ∥ 12) → 13. E: 14 → 15 (15 also after 6). F: 16 → 17 → 18; **Task 16 Step 0 (the `rmcp` measurement) runs first and its answer is recorded as Task 19** (numbered with the close so the record lands in the spec). Every branch starts from the integration branch after its predecessors merged; each batch is reviewed as one unit by a fresh reviewer (review fixes as `fix(<area>): 7G batch <X> review`) before it merges. Batches B, C, D, E and F touch disjoint files except the shared tables Task 1 prepares (`registry_agent.rs`, `output_codes.rs`, `console/exit-codes.ts`, `scopes-agent.ts`, `command-of.ts`, `TASKS.md`): each task adds rows only, and a merge conflict there is a union.

**What this plan closes in `TASKS.md`:**

| Tracker line | Where |
|---|---|
| "Follow-ups from 7B": **7G: `where.unlicensedDownload`; `fin guide` topics for the roles' `skills`** | Tasks 8, 11 |
| "Follow-ups from 7B": **Not built: `jobs.submit` in `draft`; `where.minutesOver` inert** | Tasks 11, 14 |
| "Follow-ups for 7B and 7C (from 7A)": **7B: add `jobs.submit` to `draft` …, render with 6E** | Task 14 |
| Sub-project 7 line "7G workspace and the full `fin`" | this plan; ticked by Task 21 |
| spec 7 §28.5 "For 7G": `fin mcp` into the `--mcp-config` slot | Task 17 |

**Out of scope, with the reason:**
- **`fin tx begin|commit|abort`** (cut by spec §11.2: `fin apply` commits an edit list atomically in one call).
- **Plugin `skills` content packs** feeding `fin guide` (sp8 §3.x lists `skills` as a kind with no consumer; consuming it needs a host API minor and the "agent-facing content is never auto-updated" path, sp8 §5.3): the bundled topics only (Decision 18, Owner question 9).
- **QA flags for unknown-licence assets** (sub-project 10 reads `provenance.licence`); 7G records it and makes the `ask` rule live.
- **Raw (non-template) Lottie** (arch §12.5: after v1); `fin gen`, `fin preset`, `fin check` (sub-projects 8/10).
- **Making `fin mcp` the default tool path** for a CLI (spec §4.3: only if 7H shows it better; Owner question 8).
- **The drafts bin UI** (sub-project 9): 7G serves the stream.
- **A transcript-free paper edit** (quotes resolved against captions): paper edits need 8C's transcript (Decision 8).

## Global Constraints

**Code**
- MIT. No GPL/LGPL/AGPL/SSPL/EUPL dependency in shipped code (`pnpm gates`). **At most one new crate** (`rmcp`, Apache-2.0, and only if Task 16 Step 0 takes it); no npm package.
- **No cloud-only imports.** **Primitive ops live only in `fin-core`, one module per op:** 7G adds `ops/asset_update.rs` and changes `asset.add`'s payload (Task 9); nothing else adds or edits an op. **TypeScript model types are generated, never hand-written:** `AssetProvenance` and `AssetUpdate` go through `crates/fin-core/src/schema.rs` → `@finisher/core-types` (`pnpm --filter @finisher/core-types generate`, drift gate `scripts/check-generated-types.mjs`). Control-plane schemas (`agent.context`, `agent.note`, `agent.guide`, `workspace.*`) are Effect Schemas in `@finisher/contracts`.
- **The model change is one version** (Decision 9): `SCHEMA_VERSION` 7 → 8 (or the next free number when Task 9 merges, "bump per change"), with the step declared an identity for client txs (`CLIENT_TX_IDENTITY_FROM`, CORE-3) since every new field is optional. **No backward-compatibility machinery** beyond that (no users).
- **File sizes:** non-test source ≤ 600 lines, tests ≤ 1,500 (`scripts/check-file-size.mjs`). **At or near the limit and touched here:** `packages/contracts/src/scopes.ts` **600**, `apps/finisherd/src/agent/store.ts` **600**, `agent/runtime.ts` **595**, `agent/runtime-engine.ts` 580, `apps/finisherd/src/handlers.ts` 577, `packages/contracts/src/rpc.ts` 567, `crates/fin/src/output_codes.rs` 555, `crates/fin/src/registry.rs` 542, `crates/fin/src/main.rs` 491, `crates/fin/src/commands/agent.rs` 451. **Task 1 makes room first** (named moves, no behaviour change); later tasks add call-site lines only to these files and put new code in new files.
- Errors are `{code, message, details, fix?}`; a new code goes into `crates/fin/src/output_codes.rs` (or `output_codes_agent.rs`, Task 1), `apps/finisherd/src/errors.ts` if typed there, and `console/exit-codes.ts` (the parity test in `console.test.ts:156`). **New codes (Task 1 reserves them all):** `ASSET_UPDATE_INVALID {asset, reason: kindChanged|tooShort|slotsMissing|sameContent, …}` (exit 3), `GUIDE_TOPIC_UNKNOWN {topic, topics}` (exit 3), `LICENCE_INVALID {value}` (exit 2, client-side syntax). `APPLY_INVALID {index, error}`, `ASSET_TOO_LARGE {size, max, kind}` and `ASSET_TYPE_UNSUPPORTED {path, detected?}` already exist and are now raised. `CONFLICT {reason: headMoved, expected, head}` (exit 4) is a detail on an existing code.
- **Every fix string names a full, real invocation** (`fin wait`, not `fin job wait`): Batch Q's CLI-5 test that parses every `fin …` in fix strings covers the new ones.
- **The repo is public:** no host, user, account or key names in tracked files or fixtures; skill texts and fixtures name no real people or channels.

**Testing and process**
- Real engine, real `control.db`, real `finisherd` in RPC tests; `fin` integration tests in `crates/fin/tests/` against a test server (`FIN_REQUIRE_SERVER=1` on the validation hosts), offline cases with `FIN_OFFLINE_SNAPSHOT`.
- **Before each commit, every task runs** `rtk cargo test --workspace`, `rtk pnpm test`, `rtk pnpm gates` and `rtk pnpm test:gates` (the four gates); tasks touching the runtime, RPCs, chain or console also `rtk pnpm e2e`. Rust tasks also run `rtk cargo clippy --workspace --all-targets -- -D warnings` and `rtk cargo fmt --all --check`. **If `nasm` is absent:** `FIN_DAV1D_CHECK_ONLY=1 FIN_SVT_CHECK_ONLY=1 rtk pnpm gates` and say so in the task's notes.
- **Registry drift:** every new command changes `packages/contracts/registry.json` (`scripts/check-registry.mjs --write`), fin-core `events/names.rs` `CLI_COMMANDS`/`CLI_FLAGS` (`crates/fin/src/diag/tests.rs:143,162`), and needs an RPC row (`registry_rpcs*.rs`) or an `RPC_ONLY` entry (`command-of.ts:23`, test `every_rpc_is_named_or_rpc_only`).
- **The map stays under 1.5k tokens** (`cli_offline.rs:151` and the three other map tests): new groups appear by name only; Task 1 records the margin.
- **Mutants:** each opus task lists mutants its tests must kill (7D practice); the reviewer runs each and records "killed by" in `TASKS.md`.
- Conventional Commits, author `mvhappy <333925574+mvhappy@users.noreply.github.com>`, trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Prefix shell commands with `rtk`.
- **Tracker:** each task ticks its line under a new "Sub-project 7G: workspace artifacts and the full `fin`" section in `TASKS.md` (Task 1 makes it), in the same commit.

## Decisions taken here (the spec fixes the shape; these fix the details)

### The contract every new command follows
1. **Flags from one table.** Each new registry row states `write` (a project write through `tx.commit`) and `mutates` (changes anything). `write`: `apply`, `asset.update`, every batch line's command. `mutates` but not `write`: `workspace.gc`, `note`, `mcp` (it runs writes on behalf of its caller; the row is `mutates: true` so the built-in tool never runs it in parallel, and the built-in tool refuses to run it at all, Decision 21). Neither: `context`, `budget`, `guide`, `workspace.ls`. A registry test (`new_7g_rows_flags`) pins these.
2. **D3 and D4, not again.** `--idem-key`/`FIN_CALL` is honoured exactly where `flag_guard::honours_idem_key` says (the `write` rows), with Batch Q's key scope and `IDEM_KEY_REUSED`; `--dry-run` is honoured by `apply`, `batch`, `asset.update` (they plan before committing) and `workspace.gc` (added to `PLANS_DRY_RUN`: it lists what it would delete), and refused elsewhere by the existing guard. No new command waits beyond `budgets.json`: `workspace.gc` answers `APPROVAL_PENDING` (exit 8) and the agent repeats it; `fin mcp`'s requests each get `finCallTimeoutMs` or their `budget::held` time (Decision 21). Any new server wait gets a row in `budgets.json` (`serverWaitMs`), never a literal.

### Lines, batches and `fin apply`
3. **One parser for every line** (`commands/lines.rs`): a line `{cmd, args}` is turned into the command's argv from its registry schema (positionals in order, `--flag value`, booleans as bare flags, arrays as repeated flags) and parsed by **the same clap definition** the command line uses, so a line and a shell call can never mean different things. `args` keys are the schema's property names (`fin schema <cmd>`), unknown keys are refused (`USAGE {line, field}`), global flags (`--project`, `--branch`, `--idem-key`, `--dry-run`) are refused inside a line (they belong to the outer call). A drift test parses a generated example of **every** `write` command through `lines.rs` and through the shell path and compares the planned ops.
4. **`fin batch` keeps one transaction for the whole input** (the code as built in 4C, against spec §11.2's "each line one transaction"; Owner question 1 (a)) and accepts every `write` command (`BATCHABLE` is replaced by "every row with `write: true` but `batch`, `apply` and the `NO_IDEM_KEY` review writes", a derived list with a test). Line bindings `$clipN`/`$assetN` extend to every command that creates an entity (the `Builder`'s `suffixed`).
5. **`fin apply <spec.json|->`** reads `{version: 1, edits: [{cmd, args} | {cmd: "paper", …}], expect?: {rev}}` (≤ 16 MiB, ≤ 4,096 edits; file path confined as `PATH_ARGS` `apply spec`). Every edit is parsed (Decision 3) and planned into **one `Builder`** before anything is sent; the first failure answers **`APPLY_INVALID {index, error}`** (exit 3, `error` the inner `{code, message, details}`), nothing is committed. `--dry-run` returns the planned delta. `fin batch` and `fin apply` share the planner; they differ in input (JSONL stream vs one document), `expect` and paper edits.
6. **`expect.rev`** is the branch head the spec was written against: the commit is sent with **`expectRev`** (a new optional `tx.commit` field) and the server refuses it with `CONFLICT {reason: headMoved, expected, head}` (exit 4) instead of rebasing onto a newer head. Without `expect`, the commit rebases as every commit does. `expectRev` is part of the args hash (a keyed retry with another `expect` is `IDEM_KEY_REUSED`), and a keyed retry of a commit that already landed answers the landed commit even if the head moved since (Batch Q's replay), not `headMoved`.
7. **Echoes:** the answer is the commit's delta plus `resolved: [{index, cmd, resolved}]` (as `batch`'s `{line, …}`), paper edits echo their word ranges and the quote's matched text (arch §9.2 "resolved values are always echoed").
8. **Paper edits** (`{cmd: "paper", clip, quotes: ["…"] | words: ["w:a..w:b"], mode: cut|keep, noFillers?}`) resolve through 8C's `fin_core::analysis::words::find_quote`/`parse_words` against the clip's transcript (fetched with 8C's `analysis.get`; never computed by `apply`) and plan through `compose::paper_edit` (8C Task 19). **`clip`, not the spec's `from: asset`** (8C's builder is per clip; a quote must resolve to one clip's span to cut a timeline). A clip with no transcript answers 8C's missing-transcript code inside `APPLY_INVALID` with a fix naming `fin transcript <clip>`; `apply` never starts an analysis or waits for one (D4).

### Assets and the workspace
9. **Provenance lives in the op, in part** (Owner question 2 (a)): `asset.add` and `asset.update` gain `provenance?: {origin: own | download, sourceUrl?, licence?}` (`licence` an SPDX expression or `unknown`; `sourceUrl` an `http(s)` URL ≤ 2 KiB, credentials and query strings with `token|key|sig` names stripped by `fin` before sending). **Who, which role, which tool call and which prompt** are not copied into the op: they are the commit's server-set `author` (the session, §5.2) and its `FIN_CALL` attribution, which the trace store already joins to the tool call and its prompt node (§12.3); `fin asset ls --provenance` shows the joined view (author, session, role, call) from `agent.session` data for agent-authored assets. An `asset.add` without `provenance` (a person's media) stays as today.
10. **`fin asset add` flags:** `--source-url <u>` sets `origin: download`; `--licence <spdx|unknown>` (`LICENCE_INVALID` on bad syntax, checked by a small expression grammar, no licence list shipped); with neither, an agent credential records `origin: own`, a person's call records no provenance. **A download without `--licence` records `licence: unknown`.**
11. **Placing:** `asset.probe` gains `place: true`; for a file under `workspace/` (a session's or `shared/`) the server **copies it into `assets/`** with `placeContentOnce` as `assets/<stem>-<blake3:16>.<ext>` (write-once, copied on Windows, arch §27.6; the same bytes always land on the same path, so retries, branches and rebases agree), records the placement (`asset_placements {path, blake3, session?, at}` in the agent store) and answers `placed`; the op's `path` is the placed path. A file elsewhere in the project folder (or a library root) is **not** copied (Owner question 4 (a)). **A commit whose `asset.add`/`asset.update` path lies under `workspace/` is refused** (`PATH_NOT_ALLOWED {reason: workspaceAsset}`, exit 7) so no asset points at a file `workspace gc` may delete. `placed` files are under `assets/`, which the `agent` profile cannot write: only `finisherd` places.
12. **Limits** (spec §11.1), checked by the server in `asset.probe` **before** probing or copying (stat, then the probe's type): 2 GiB per media file, 16 MiB per SVG or Lottie (and per image), types from `fin-probe`'s allow-list: `ASSET_TOO_LARGE {size, max, kind}`, `ASSET_TYPE_UNSUPPORTED {path, detected?}`. `fin` pre-checks the size with the same constants (shared through `budgets.json`'s sibling `packages/contracts/limits.json`, read at build time like `budget.rs`) so an agent gets the refusal without a round trip; the server stays the authority.
13. **`asset.update <asset> <file>`** (Owner question 3 (a)) is a new op on the same asset id: new `path`, `fingerprint` and probe fields, `provenance?`; the inverse restores the previous fields (undo, rebase). `fin-core` refuses a kind change (`kindChanged`), a media file shorter than the longest source range any item on the branch uses (`tooShort {needed, got}`), a Lottie template missing a slot an item sets (`slotsMissing {slots}`), and the same fingerprint (`sameContent`). Proxies, waveforms and thumbnails are keyed by fingerprint already, so the new version gets new ones.
14. **`fin workspace ls [--session <id>|--all] [--registered|--unregistered]`** lists files under `workspace/` with size, mtime, session and `registered` (its BLAKE3 equals a placement referenced by an asset on the project's main branch or the caller's branch). Agents see their own workspace and `shared/` by default, `--all` the project's (reach as today, §5.6).
15. **`fin workspace gc [--session <id>] [--older <dur>]`** (Owner question 5 (a)): the candidates are (i) unregistered files in workspaces of **ended** sessions, (ii) `workspace/shared/look/` and `workspace/shared/qa/` files older than 7 days, (iii) placements under `assets/` that no asset on any branch references, older than 24 h. **Never** `workspace/shared/exports/`, a live session's workspace, or anything an asset references. From an agent, the default rule `default.workspace-gc` asks: the card shows the list (count, bytes, the first 50 paths) and its hash; on approval the server deletes exactly that list (a file changed since the listing is skipped and reported). A person runs `finisherd workspace gc --project <id>` (console, y/N with the count, human-only like other deletes). The agent's own live workspace is cleared only by the agent itself (its own files).
16. **The drafts bin** (`workspace.watch {projectId}` stream, people principals and `project.read`): the unregistered files under `workspace/`, as a snapshot then `added|changed|removed|registered` items, from `fs.watch`/inotify as `library/watch.ts` does (2 s quiet period), **polling every 10 s on network and sync roots** (4A's storage kind), ≤ 4,096 entries per snapshot (`truncated: true` past it).

### Session views
17. **`agent.context`** (new RPC, `project.read`, any principal; a session sees its own) answers, for a session: project (id, name), branch (the session's default, head rev), session (id, mode, role, harness, model, parent?), budget left per kind, open approval cards (count + the 5 newest: id, kind, command), children (count + the 5 newest: id, role, status), the 5 newest notes (first 200 chars); for a person: project and branch (default branch, tries) only. **`fin context` prints it in ≤ 800 tokens** (chars/4, a test on a fixture with 300 approvals, 64 children and 1,000 notes: truncation with counts, never a cut mid-field). **`fin budget`** prints the budget part in full (tokens, money, render minutes, wall clock, model and tool calls of the run: `limit`, `used`, `reserved`, `left`) from the same RPC (`{only: "budget"}`), so there is one server view.
18. **`fin guide [<topic>]`**: without a topic, the caller's role's topics (slug + one-line summary), or every topic for a person; with one, its text. Topics are bundled Markdown files `apps/finisherd/src/agent/skills/<slug>.md` with a front matter `{slug, title, summary, version}` (≤ 1,200 tokens each, the topic set versioned with the server: `agent.guide` answers `serverVersion`), served by `agent.guide`; unknown topic: `GUIDE_TOPIC_UNKNOWN {topic, topics}`. **The role prompt also carries its skills** (spec §4.3; Owner question 7 (a)): every harness's role prompt appends the role's topic texts, capped at 4,000 tokens per role (a test per bundled role). Plugin `skills` packs are not read (Out of scope; Owner question 9).
19. **`fin note <text>|-`** (≤ 16 KiB): a session principal only (`agent.note`, `SESSION_OWN`; a person gets `SCOPE_DENIED {reason: noSession}`). The runtime appends a **`note` node** (new `NodeKind`) to the session's current run (or a run-less node when idle) and writes `workspace/<session>/notes/<seq>.md`; the answer is `{node, file}`. Notes are content, not markers: they show in `fin context` and `agent.watch`, and are journaled as the node's text through the existing node → trace path (no new `fin-core` event kind, Decision 25).

### Media in sessions
20. **Modes** (Owner question 6 (a)): `jobs.submit` joins `MODE_SCOPES.draft|auto`; a `plan` session gets **`jobs.submit` for read-only kinds only** (`media.look`, `media.listen`, `media.thumbs`, `media.wave`) through a kind check in `jobs.submit`'s reach (a refused kind answers the existing `MODE_FORBIDS {mode, command}`, exit 7, with `command` the kind's registry name), since perception is reading; `media.render` needs `draft`/`auto`. `SERVER_NAMED`'s stale `kind: "render"` becomes `media.render`.
21. **Render minutes** (Owner question 10 (a)) are the **output** duration of a `media.render` job owned by the session (the range, or the timeline), a new ledger kind `renderMs`, reserved at submit (refused `BUDGET_EXCEEDED {kind: renderMs}` before the job exists) and settled at the job's end to the duration encoded (a cancel or failure settles what was written); the limit is the role's `budget.renderMinutes` (default 60), carved for children like tokens. `where.minutesOver` reads the same number at submit.

### `fin mcp`
22. **`rmcp` or hand-written** is decided by measurement (Task 16 Step 0, spec §17): `rmcp` 3.9.x with a current-thread runtime is taken only if the release `fin` grows by ≤ 1.5 MiB on every OS and `cargo deny` passes; otherwise a hand-written stdio JSON-RPC server for the MCP subset Finisher needs (`initialize`, `notifications/initialized`, `tools/list`, `tools/call`, `ping`, `notifications/cancelled`), on the pinned protocol version. Either way `fin` stays synchronous outside `fin mcp`.
23. **Tools:** one MCP tool per command group (`fin_<group>`), input `{command: <enum of the group's commands>, args: <oneOf the commands' schemas>}`, output the same JSON document `fin` prints (as `structuredContent` and as text), an error as `isError: true` with the error document (exit class in `_meta.exitCode`, so `8` stays "wait, then repeat"). Groups with a human-only or streaming command list only the rest; `mcp` itself, `batch` (stdin) and `apply -` are not offered (`apply` takes the spec inline as `args.spec`). Each `tools/call` runs **in-process** through the same dispatch as `fin <argv>` (Decision 3's argv builder), under the per-request deadline (`finCallTimeoutMs` or the command's `budget::held` time), **not** the per-run `FIN_DEADLINE_S` (a server lives longer than one run).
24. **Attribution:** each request's `FIN_CALL` is the CLI's tool-use id when the request carries one in `_meta` (to be verified per CLI in Task 17 Step 0, "What must be verified"), giving `attribution: exact`; otherwise `fin mcp` mints `mcp-<16 hex>` and the runtime joins the CLI's tool-use (name, input hash, order) to it (`inferred`), as `cli/attribution.ts` does for shell words.
25. **Offering** (Owner question 8 (a)): settings `agents.claudeCode.finMcp` and `agents.codex.finMcp`, both **off** by default until 7H compares; on, Claude Code's `settings/mcp.json` gains a stdio server `fin` (`command`: the session's `fin`, `args: ["mcp"]`, the session env) beside `finisher`, and Codex's `mcp_servers.fin` replaces the empty table. `mcp__fin__*` tool calls are decided by `permissions.ts` **as a `Bash` call whose words are `fin <group> <command> …`** (one rule language, the server's rules still apply to the RPCs), and 7E's item rule accepts an `mcpToolCall` whose server is `fin` (any other server stays unexpected).
26. **A person's MCP client** (an `mcp` principal from `finisherd mcp setup`) gets the same `fin mcp`; `finisherd mcp setup` prints its configuration. No client-side path confinement for `mcp` credentials (spec §5.6, by design); the server's reach still checks every path.

### Records
27. **No new `fin-core` event kind and no `agent` migration beyond one:** the `note` node is a control-plane node kind; one `agent` migration (next free number at merge) adds `asset_placements` and, if `budgets.kind` is a closed check, `renderMs`. `asset.add`'s new field rides the model version of Decision 9 only.

## Frozen interfaces

```rust
// crates/fin-core/src/ops/defs.rs (Task 9)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetProvenance {
    pub origin: AssetOrigin,                 // own | download
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,          // http(s), ≤ 2048 bytes
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence: Option<String>,             // SPDX expression | "unknown"
}
// AssetAdd += `provenance: Option<AssetProvenance>` (skip when None).
// crates/fin-core/src/ops/asset_update.rs (Task 9)
pub struct AssetUpdate {                     // op "asset.update"
    pub id: String,
    pub path: String,
    pub fingerprint: String,
    // the probe fields of AssetAdd (duration?, video?, audio?, image?, lottie?, font?, lut?)
    pub provenance: Option<AssetProvenance>,
}
```

```ts
// packages/contracts/src/agent-context.ts (Task 6)
AgentContextPayload = { projectId, only?: "budget" }
AgentContextSuccess = {
  project: { id, name }, branch: { name, head },
  session?: { id, mode, role, harness, model, parent? },
  budget?: Record<"tokens"|"moneyMicros"|"renderMs"|"wallMs"|"modelCalls"|"toolCalls", { limit, used, reserved, left }>,
  approvals?: { open, newest: [{ id, kind, command? }] },
  children?: { count, newest: [{ id, role, status }] },
  notes?: { count, newest: [{ node, at, text }] },     // text ≤ 200 chars
  tries?: string[]
}
// agent.note {projectId, text} → {node, file}                      (Task 7)
// agent.guide {projectId, topic?} → {serverVersion, topics: [{slug, title, summary}]} | {serverVersion, topic: {slug, title, version, text}}  (Task 8)
// packages/contracts/src/workspace.ts (Tasks 10, 12, 13)
// asset.probe payload += { place?: true }; success += { placed?: { path, blake3, copied: boolean } }
// tx.commit payload += { expectRev?: number }                      (Task 4)
// workspace.list {projectId, session?, all?, registered?} → {files: [{path, session?, size, mtime, registered}], truncated}
// workspace.gc {projectId, session?, olderMs?, dryRun?} → {deleted: [...], skipped: [...], bytes} | APPROVAL_PENDING {approval}
// workspace.watch {projectId} → stream of {snapshot: [...]} | {added|changed|removed|registered: file}
```

```json
// fin apply spec v1 (Task 4; paper edits Task 5)
{ "version": 1,
  "expect": { "rev": 412 },
  "edits": [
    { "cmd": "clip.trim", "args": { "clip": "c12", "in": "+0.5s" } },
    { "cmd": "paper", "clip": "c3", "quotes": ["we never shipped it"], "mode": "cut" } ] }
```

## Review Focus

1. **A line means what the shell call means:** one clap parser for both, every write command round-trips. → Task 2 (`every_write_command_round_trips`).
2. **Nothing lands half:** `apply` and `batch` validate every edit before sending one transaction; `expect.rev` refuses rather than rebases. → Tasks 3, 4.
3. **No asset points into `workspace/`, and gc never deletes what an asset references or a live session uses.** → Tasks 10, 12 (`commit_refuses_workspace_path`, `gc_never_touches_referenced_or_live`).
4. **Only `finisherd` writes `assets/`;** placing is content-addressed and write-once. → Task 10.
5. **The rules see the real arguments:** `unlicensedDownload` and `minutesOver` hold exactly when they should, from the payload, not from what `fin` says about it. → Task 11.
6. **`plan` stays read-only:** only perception kinds reach `jobs.submit` from `plan`. → Task 14.
7. **`fin mcp` is the same `fin`:** same dispatch, same rules, same flags, attribution never claimed `exact` without the CLI's id. → Tasks 16, 17.
8. **D3/D4 hold for every new command** (no second contract). → Task 1's `new_7g_rows_flags` and each task's flag tests.

---

## Batch 7G-A: groundwork

### Task 1: Tracker, file splits, the 7G registry table and the new codes — tier: sonnet — branch `sp7g-a1-groundwork`

**Depends on:** nothing.

**Files:**
- Modify `TASKS.md`: a new section "Sub-project 7G: workspace artifacts and the full `fin`" with Tasks 1–22 and the batch table; point the 7B follow-ups ("7G: `where.unlicensedDownload` …", "Not built: `jobs.submit` in `draft` …") and §28.5's `--mcp-config` line at this plan.
- **Make room (moves only, behaviour unchanged, each with its tests green before and after):** `packages/contracts/src/scopes.ts` (600) → the agent RPC scopes (lines ~453–490) and the principal-kind sets into `scopes-agent.ts`; `apps/finisherd/src/agent/store.ts` (600) → the ledger rows into `store-ledger.ts`; `agent/runtime.ts` (595) → `appendNode`'s node builders into `runtime-nodes.ts`; `crates/fin/src/output_codes.rs` (555) → the agent codes into `output_codes_agent.rs` (the parity test reads both, as `output_codes_media.rs`); `crates/fin/src/registry.rs` (542) → create `registry_agent.rs` (empty `AGENT7G_COMMANDS`, chained in `commands()` before `LAST`).
- Reserve the codes of Global Constraints in `output_codes_agent.rs` and `console/exit-codes.ts`.
- Create `crates/fin/tests/cli_7g_flags.rs`.

- [ ] **Step 1: Failing tests:** `new_7g_rows_flags` (a table of the 7G commands with their expected `write`/`mutates`/`PLANS_DRY_RUN`/`honours_idem_key`; empty rows are skipped until each task adds its row, and a row not in the table fails); `codes_reserved` (the three new codes with their exit classes); the parity test with the new file; `map_margin_recorded` (prints the current map's chars/4 to the test log; the number goes into `TASKS.md`).
- [ ] **Step 2: Implement** the moves and reservations. **Step 3:** the four gates, clippy, fmt → PASS. **Commit** `refactor: make room for 7G (scopes, ledger rows, node builders, agent codes, registry table)`.

## Batch 7G-B: edits

### Task 2: One parser for lines: `{cmd, args}` → argv → clap → `Write` — tier: opus — branch `sp7g-b2-lines`

**Depends on:** Task 1.

**Files:** Create `crates/fin/src/commands/lines.rs` (≤ 350 lines), `crates/fin/src/commands/lines_tests.rs`. Modify `commands/mod.rs` (`Write` from a parsed `Cmd`, call-site lines), `main.rs` (expose the clap `Command` for re-parsing: `Cli::command()`), `TASKS.md`.

- [ ] **Step 1: Failing tests:** `positional_order_from_schema` (`clip.insert {asset, at, track}` → the same argv as the documented shell form); `booleans_are_bare_flags`, `arrays_repeat_flags`; `unknown_arg_refused` (`USAGE {line, field}`); `global_flag_in_line_refused` (`branch`, `idemKey`, `dryRun`, `project`); `non_write_command_refused` (`USAGE {line, cmd, reason: notWrite}`); **`every_write_command_round_trips`** (for each `write` row, a generated example from its schema is planned through `lines.rs` and through the shell argv against the same offline snapshot: identical ops and `argsHash`); `values_keep_their_grammar` (`+2s`, `w:3..w:9`, `after:c12` pass through untouched). Mutants: drop the unknown-key check; positional order reversed; global flag accepted.
- [ ] **Step 2: Implement.** **Step 3:** gates → PASS. **Commit** `feat(fin): parse batch and apply lines through the command-line parser`.

### Task 3: `fin batch` over every write command — tier: opus — branch `sp7g-b3-batch`

**Depends on:** Task 2. **Owner question 1** (the plan builds (a); (b) changes Step 2 as noted).

**Files:** Modify `commands/mod.rs` (`batch` uses `lines.rs`; `batch_step` and `BATCHABLE` removed), `registry.rs` (`batch_line()` schema: `cmd` enum derived from the `write` rows), `commands/builder.rs` (bindings for every entity-creating op), `crates/fin/tests/cli_batch.rs`, `packages/contracts/registry.json`, `TASKS.md`.

- [ ] **Step 1: Failing tests:** `batch_takes_4c_edits` (a `param.set`, `effect.add`, `caption.set-text` and `clip.trim` in one input: one commit); `batch_bindings_for_every_create` (`$trackN`, `$effectN`, `$captionN` …: each op kind that creates an id binds it); `batch_line_error_commits_nothing` (line 7 invalid: `details.line = 7`, the branch head unchanged); `batch_key_scope` (a retry with the same key and input answers the commit; with one line changed, `IDEM_KEY_REUSED`); `batchable_list_is_derived` (no hand list left: every `write` row but `batch`, `apply` and `NO_IDEM_KEY` is accepted); `batch_dry_run_delta`. Mutants: a non-write command accepted; partial commit on a late error.
- [ ] **Step 2: Implement.** *If Owner question 1 is answered (b):* each line is its own `Builder`/commit, the key becomes `<key>.<line>`, results gain `committed: true|false`, and the run stops at the first failure (`stoppedAt`); `$clipN` bindings across lines resolve from the earlier commit's echo. **Step 3:** gates → PASS. **Commit** `feat(fin): batch takes every write command`.

### Task 4: `fin apply` with `expect.rev` — tier: opus — branch `sp7g-b4-apply`

**Depends on:** Task 3.

**Files:** Create `crates/fin/src/commands/apply.rs`, `apply_spec.rs` (the spec type, `version: 1`, limits), `crates/fin/tests/cli_apply.rs`. Modify `registry_agent.rs` (row `apply`: `write`, `mutates`, `PATH_ARGS` `apply spec`), `agent_paths.rs` (`apply spec`), `packages/contracts/src/rpc.ts` and the `tx.commit` payload schema (`expectRev?`), `apps/finisherd/src/handlers.ts` (call-site: pass `expectRev`), `crates/fin-store/src/commit.rs` (refuse when `expectRev` ≠ head before rebasing; part of the dedupe key's args), `crates/fin-node` (the field through the binding), `TASKS.md`.

- [ ] **Step 1: Failing tests:** `apply_validates_all_before_sending` (an invalid edit 3 of 5: `APPLY_INVALID {index: 2, error}`, no RPC `tx.commit` sent: a counting backend); `apply_one_transaction` (5 edits, one commit, `resolved` per index); `apply_from_stdin_and_file` (file confined under an agent credential: a path outside → `PATH_NOT_ALLOWED`); `apply_limits` (4,097 edits, a 16 MiB + 1 spec: refused before parsing edits); `apply_version_required`; **`expect_rev_refuses_moved_head`** (`CONFLICT {reason: headMoved, expected, head}`, nothing committed); `no_expect_rebases`; `expect_rev_in_args_hash` (same key, other `rev` → `IDEM_KEY_REUSED`); `keyed_retry_after_landing_answers_commit` (the head moved after the first commit landed: the retry answers the landed commit, not `headMoved`); `apply_dry_run_delta`; fin-store `commit_expect_rev_*` (refusal, equality, absent). Mutants: send before the last edit is planned; `expectRev` ignored by the store; `expectRev` left out of the hash.
- [ ] **Step 2: Implement.** **Step 3:** gates and `rtk pnpm e2e` → PASS. **Commit** `feat(fin): apply a declarative edit list as one transaction`.

### Task 5: Paper edits in `fin apply` — tier: opus — branch `sp7g-b5-paper`

**Depends on:** Task 4; **8C Task 19 (`compose::paper_edit`) and 8C's `analysis::words` merged on the integration branch.** Until then this task does not start; the rest of 7G does not wait for it.

**Files:** Modify `apply_spec.rs` (the `paper` entry), `apply.rs` (resolve through 8C's `analysis.get` and `find_quote`/`parse_words`, plan with `paper_edit`), `crates/fin/tests/cli_apply_paper.rs`, `TASKS.md`.

- [ ] **Step 1: Failing tests** (8C's fixture transcript): `paper_quote_cut_echoes_words` (`resolved` holds `{words: "w:40..w:52", quote: "<matched text>"}`); `paper_words_keep`; `paper_and_trims_one_transaction` (a paper edit then a trim on the result's ids); `paper_quote_not_found_is_apply_invalid` (8C's quote code inside `error`); `paper_without_transcript_fix_names_fin_transcript` (no analysis started: no `jobs.submit` sent); `paper_no_fillers`. Mutants: a quote matched in another clip's transcript; analysis started from `apply`.
- [ ] **Step 2: Implement.** **Step 3:** gates → PASS. **Commit** `feat(fin): paper edits from quotes in apply`.

## Batch 7G-C: session views

### Task 6: `agent.context`, `fin context` and `fin budget` — tier: opus — branch `sp7g-c6-context`

**Depends on:** Task 1.

**Files:** Create `packages/contracts/src/agent-context.ts`, `apps/finisherd/src/agent/context.ts`, `crates/fin/src/commands/context.rs`, `apps/finisherd/test/agent-context.test.ts`, `crates/fin/tests/cli_context.rs`. Modify `contracts/src/rpc.ts`, `scopes-agent.ts` (`agent.context`: `project.read`), `agent/rpc.ts` (handler), `command-of.ts` (row), `registry_agent.rs` (`context`, `budget`), `TASKS.md`.

- [ ] **Step 1: Failing tests:** `context_for_session` (every field of the frozen shape for a `draft` editor session with a child, an open card and a note); `context_for_person` (project, branch, tries only); `context_reach` (a session asking for another project: `PROJECT_NOT_FOUND`; a child sees its own session, not its parent's cards); **`context_under_800_tokens`** (the fixture of Decision 17; chars/4 ≤ 800; counts shown when truncated); `budget_prints_every_kind` (`renderMs` present once Task 14 lands; before it, absent, and the test is written against the kinds the ledger has); `budget_only_answer_is_budget`; `context_is_read_only` (no `--idem-key`, no `--dry-run` accepted: the guard's refusal). Mutants: a child sees its parent's cards; the 800-token cut inside a field.
- [ ] **Step 2: Implement.** **Step 3:** gates and `rtk pnpm e2e` → PASS. **Commit** `feat(agent): fin context and fin budget`.

### Task 7: `fin note` and the `note` node — tier: sonnet — branch `sp7g-c7-note`

**Depends on:** Task 6.

**Files:** Create `apps/finisherd/src/agent/notes.ts`, `crates/fin/src/commands/note.rs`, tests. Modify `contracts/src/agent-events.ts` (`NodeKind += note`, its payload `{text}`), `contracts/src/rpc.ts`, `scopes-agent.ts` (`agent.note`: `SESSION_OWN`), `agent/runtime-nodes.ts` (Task 1's file), `agent/context.ts` (notes), `agent/journal-content.ts` (the node's text journaled as other node text is), `registry_agent.rs`, `TASKS.md`.

- [ ] **Step 1: Failing tests:** `note_appends_node_and_file` (`workspace/<s>/notes/0001.md` holds the text; `agent.watch` shows the node); `note_when_idle`; `note_size_limit` (16 KiB + 1: `INVALID_REQUEST {field: text}`); `note_from_person_refused` (`SCOPE_DENIED {reason: noSession}`); `note_in_plan_mode_allowed` (a note writes the session's own workspace through `finisherd`, which `plan` allows: the workspace write is the server's, not the agent's); `notes_in_context` (newest 5, 200 chars); `note_not_keyed` (`--idem-key` refused by the guard; documented). Mutants: the file written outside the session's workspace; a person allowed.
- [ ] **Step 2: Implement.** **Step 3:** gates and `rtk pnpm e2e` → PASS. **Commit** `feat(agent): fin note`.

### Task 8: `fin guide`, the skill texts and the role prompts — tier: opus — branch `sp7g-c8-guide`

**Depends on:** Task 1. **Owner questions 7, 9.**

**Files:** Create `apps/finisherd/src/agent/skills/<slug>.md` (the 20 topics the roles name: `timeline-basics`, `trim-and-ripple`, `undo-and-history`, `working-with-children`, `searching-media`, `transcripts-and-detections`, `choosing-clips`, `captions-and-styles`, `reading-speed-and-line-length`, `fonts-and-safe-areas`, `colour-matching`, `looks-and-effects`, `reading-scopes`, `reading-a-timeline`, `review-notes`, `history-and-diffs`, `fixing-from-review`, `levels-and-loudness`, `ducking-and-fades`, `dialogue-clarity`), `apps/finisherd/src/agent/guide.ts`, `crates/fin/src/commands/guide.rs`, tests. Modify `contracts/src/rpc.ts`, `scopes-agent.ts` (`agent.guide`: `project.read`), `agent/wiring.ts` (role prompt + skills, call-site lines), the harness prompt builders (`builtin/environment.ts`, `claude/launch.ts`, `codex/launch.ts`: the same composed text), `registry_agent.rs`, `TASKS.md`.

- [ ] **Step 1: Failing tests:** `every_role_skill_has_a_topic` and `every_topic_is_named_by_a_role` (no orphans); `topic_front_matter_valid` (slug = file name, summary ≤ 120 chars); `topic_under_1200_tokens`; **`every_fin_invocation_in_topics_parses`** (each `fin …` in a fenced block or backticks is parsed against `fin schema commands`, as Batch Q's CLI-5 test does for fix strings); `guide_lists_role_topics` (session) and `guide_lists_all` (person); `guide_unknown_topic`; `role_prompt_carries_skills_under_4000_tokens` (each bundled role, every harness); `guide_answers_server_version`.
- [ ] **Step 2: Write the topics.** Finisher's own text (D26, owner decision 2026-11-08: inspired by the craft, **not copied** from Uncut or any other product; the review greps for long verbatim runs as 7B Task 3 did). Each topic: when to use it, the commands with one worked example against the `fin` of this branch, what to check after, the usual mistakes. Topics that need commands not built yet (`transcripts-and-detections` before 8C, `searching-media` before 8E) say what exists and name the missing command as "not available yet" rather than inventing it. **Step 3:** implement the RPC and command; gates and `rtk pnpm e2e` → PASS. **Commit** `feat(agent): fin guide and the roles' skill topics`.

## Batch 7G-D: assets and the workspace

### Task 9: Provenance and `asset.update` in the model — tier: opus — branch `sp7g-d9-model`

**Depends on:** Task 1. **Owner questions 2, 3.**

**Files:** Modify `crates/fin-core/src/ops/defs.rs` (`AssetProvenance`, `AssetAdd.provenance`), create `crates/fin-core/src/ops/asset_update.rs` (+ registration in the op table, `events/names.rs` op names, `strict.rs` field lists), `model/mod.rs` (`SCHEMA_VERSION` → next, identity step for client txs), `crates/fin-core/src/schema.rs`, regenerate `@finisher/core-types` and `packages/contracts/src/generated/schemas.ts`; rebase/footprint tables for the new op (`rebase/footprint.rs`); tests `crates/fin-core/tests/asset_update.rs`, `asset_provenance.rs`; `TASKS.md`.

- [ ] **Step 1: Failing tests:** `provenance_round_trips_and_is_optional` (an `asset.add` without it keeps its bytes); `provenance_unknown_field_refused` (CORE-2's strict decoding); `licence_and_url_shapes` (fin-core validates length and `http(s)`; SPDX syntax is `fin`'s); `update_replaces_fields_keeps_id`; `update_inverse_restores` (undo); `update_kind_change_refused`; **`update_too_short_refused`** (an item using 0–12 s of a 10 s replacement: `tooShort {needed, got}`); `update_lottie_slots_missing`; `update_same_content_refused`; `update_rebase_footprint` (concurrent update and trim of an item using the asset: the conflict rules of CORE-1 hold); `schema_version_bumped_once`; `client_tx_at_7_accepted` (identity step); `generated_types_have_provenance`. Mutants: the inverse drops `provenance`; `tooShort` compares the asset's old duration.
- [ ] **Step 2: Implement.** **Step 3:** `rtk cargo test -p fin-core`, then the four gates (the 4C corpus re-blessed only if the version bump changes record bytes: it must not, the field is skipped when absent) → PASS. **Commit** `feat(core): asset provenance and asset.update`.

### Task 10: Placing workspace files, limits and `fin asset add|update` — tier: opus — branch `sp7g-d10-place`

**Depends on:** Task 9. **Owner question 4.**

**Files:** Create `apps/finisherd/src/agent/workspace/place.ts`, `packages/contracts/src/workspace.ts`, `packages/contracts/limits.json` (+ `crates/fin/src/limits.rs`, `include_str!` like `budget.rs`). Modify `apps/finisherd/src/handlers-asset.ts` (`place`, limits before probing), `media/probe.ts` (limits), `handlers.ts` (call-site: refuse workspace paths in `asset.add`/`asset.update` ops at commit), the agent migration (next free: `asset_placements`), `crates/fin/src/commands/asset.rs` (`update`, `--source-url`, `--licence`, provenance, size pre-check), `agent_paths.rs` (`asset.update file`), `registry_agent.rs`/`registry.rs` (`asset.update` row; `asset.add` flags), tests `apps/finisherd/test/asset-place.test.ts`, `crates/fin/tests/cli_asset_add.rs`, `TASKS.md`.

- [ ] **Step 1: Failing tests:** **`workspace_file_is_copied_into_assets`** (`assets/logo-<16 hex>.svg`, byte-equal, read-only; the op's `path` is it); `same_bytes_same_path` (two sessions, two names: one file, both ops agree; a retry copies nothing); `project_media_not_copied` (a file under `media/` keeps its path); **`commit_refuses_workspace_path`** (a hand-built `tx.commit` with `asset.add path: workspace/<s>/x.png`: `PATH_NOT_ALLOWED {reason: workspaceAsset}`); `limits_before_probe` (a 2 GiB + 1 media file and a 16 MiB + 1 SVG: `ASSET_TOO_LARGE`, no worker started; `fin`'s pre-check answers the same without an RPC); `type_not_allowed` (`ASSET_TYPE_UNSUPPORTED`); `svg_still_sanitised` and `lottie_still_checked` (the existing checks run on the placed copy, unchanged codes); `provenance_from_flags` (`--source-url` → `download`, no `--licence` → `unknown`; an agent's plain add → `own`; a person's → none); `licence_syntax` (`LICENCE_INVALID` for `MIT AND`, accepted `MIT OR Apache-2.0`, `unknown`); `source_url_scrubbed` (`?token=…` removed); `asset_update_places_and_commits` (`fin asset update a3 workspace/<s>/logo-v2.svg`); `placement_recorded`; Windows: `placed_by_copy_not_link`. Mutants: copy keyed by name; the commit check skipped for `asset.update`; the limit checked after probing.
- [ ] **Step 2: Implement.** **Step 3:** gates and `rtk pnpm e2e` → PASS. **Commit** `feat(asset): place workspace files into assets with provenance and limits`.

### Task 11: The rules read the arguments: `unlicensedDownload` and `minutesOver` — tier: opus — branch `sp7g-d11-rules`

**Depends on:** Task 10; Task 14 for the render-minute number (Step 2 reads the same helper; if Task 14 is not merged, this task adds the helper `renderOutputMs(payload)` itself and Task 14 uses it).

**Files:** Modify `apps/finisherd/src/agent/rules.ts` (`resolveFor`: `unlicensedDownload` from `tx.ops[asset.add|asset.update].provenance`; `minutes` from the `media.render` payload), `handlers.ts` (call-site: `commandRules` with the `minutes` source), `command-of.ts` (`SERVER_NAMED` `media.render`), `apps/finisherd/test/agent-rules-args.test.ts`, `TASKS.md`.

- [ ] **Step 1: Failing tests:** `unlicensed_download_asks` (an agent's `asset add --source-url u` in `draft`: `APPROVAL_PENDING`, card names the rule `default.asset-add`); `licensed_download_passes` (`--licence CC-BY-4.0`); `own_asset_passes`; `update_counts_too` (`asset.update` with a download and `unknown`); `batch_or_apply_with_one_download_asks` (one op in a 20-op commit holds the rule); **`minutes_over_asks_long_render`** (a 12-minute range in `draft`: `default.render-long-draft` asks; 9 minutes does not; `auto` mode does not, as the rule's `mode: draft` says); `render_named_from_media_render` (the stale `kind: "render"` row gone: a rule on `render` matches `media.render`); `where_reads_payload_not_flags` (a hand-built commit with `provenance.origin: download`, no licence, and no `fin` flags involved still asks). Mutants: `unlicensedDownload` true for `own`; `minutes` from the job's wall estimate.
- [ ] **Step 2: Implement.** **Step 3:** gates and `rtk pnpm e2e` → PASS. **Commit** `feat(agent): unlicensedDownload and minutesOver rules are live`.

### Task 12: `fin workspace ls|gc` and the console's gc — tier: opus — branch `sp7g-d12-gc`

**Depends on:** Task 10. **Owner question 5.**

**Files:** Create `apps/finisherd/src/agent/workspace/{list,gc}.ts`, `apps/finisherd/src/console/commands/workspace.ts`, `crates/fin/src/commands/workspace.rs`, tests. Modify `contracts/src/rpc.ts`, `scopes-agent.ts` (`workspace.list`: `project.read`; `workspace.gc`: `project.write`), `agent/credentials.ts` (gc not in `plan`), `command-of.ts` rows (`workspace.ls`, `workspace.gc`), `flag_guard.rs` (`workspace.gc` in `PLANS_DRY_RUN`), `registry_agent.rs`, `TASKS.md`.

- [ ] **Step 1: Failing tests:** `ls_own_workspace_and_shared` (default), `ls_all_project` (`--all`), `ls_registered_flag` (a placed-and-committed file is `registered`; placed-not-committed is not); `ls_never_lists_outside_workspace`; **`gc_asks_then_deletes_exact_list`** (agent: `APPROVAL_PENDING`; approve; repeat: deletes the card's list only, a file added after the listing stays, a file changed since is `skipped {reason: changed}`); **`gc_never_touches_referenced_or_live`** (a live session's workspace, `shared/exports/`, a placement referenced on any branch: never candidates); `gc_candidates_rules` (ended session's unregistered files; `shared/look` and `shared/qa` older than 7 days; unreferenced placements older than 24 h; `--older` raises the age, never lowers it below these); `gc_dry_run_lists`; `gc_from_plan_mode_refused` (`MODE_FORBIDS`); `console_gc_confirms` (y/N with the count; non-TTY refused as other human-only commands); `gc_audited` (one audit row with count and bytes, no paths). Mutants: a referenced placement deleted; the card's hash not compared at deletion.
- [ ] **Step 2: Implement.** **Step 3:** gates and `rtk pnpm e2e` → PASS. **Commit** `feat(agent): fin workspace ls and gc`.

### Task 13: The drafts bin: `workspace.watch` — tier: sonnet — branch `sp7g-d13-drafts`

**Depends on:** Task 12.

**Files:** Create `apps/finisherd/src/agent/workspace/watch.ts` (after `library/watch.ts` and `library/watch-stream.ts`), tests. Modify `contracts/src/rpc.ts` (stream), `scopes-agent.ts` (`workspace.watch`: people principals, `project.read`), `TASKS.md`.

- [ ] **Step 1: Failing tests:** `snapshot_then_events` (create, change, delete, then `fin asset add` → `registered`); `quiet_period_coalesces` (10 writes in 1 s: one `changed`); `network_root_polls` (a project whose recorded storage kind is network: no watcher, a poll every 10 s, a fake clock); `snapshot_truncates_at_4096`; `agent_principal_refused` (the stream is for the UI); `watch_ends_on_project_close`. 
- [ ] **Step 2: Implement.** **Step 3:** gates → PASS. **Commit** `feat(agent): the drafts bin stream`.

## Batch 7G-E: media in sessions

### Task 14: `jobs.submit` in the modes and render minutes in the ledger — tier: opus — branch `sp7g-e14-jobs`

**Depends on:** Task 1. **Owner questions 6, 10.**

**Files:** Modify `apps/finisherd/src/agent/credentials.ts` (`MODE_SCOPES`: `jobs.submit` in `draft|auto`, and in `plan` with the kind check), `apps/finisherd/src/jobs/submit.ts` or its reach hook (the per-mode kind allow-list; call-site lines), `agent/ledger.ts` and `store-ledger.ts` (`renderMs`: reserve at submit, settle at the job's end through `JobEngine.onDone`), `agent/budget.ts` (`renderMinutes` in `BudgetLimits`, default 60; carve), `agent/roles.ts` (the role budget field), `contracts/src/agent.ts` (`BudgetState.renderMs`), tests `apps/finisherd/test/agent-jobs-modes.test.ts`, `agent-render-budget.test.ts`, `TASKS.md`.

- [ ] **Step 1: Failing tests:** `draft_session_can_render` (and `auto`); **`plan_session_can_look_and_listen_not_render`** (`media.render` from `plan`: `MODE_FORBIDS {mode: plan, command: render}`); `plan_cannot_submit_other_kinds` (every kind not on the read list, from the job kind table: refused); `render_reserves_output_minutes` (a 3-minute range reserves 180,000 ms); `render_over_budget_refused_before_job` (`BUDGET_EXCEEDED {kind: renderMs}`; no job row); `render_settles_encoded_on_cancel`; `render_minutes_carved_for_children`; `render_budget_in_usage_updated`; `look_not_charged`. Mutants: `plan` gets `jobs.submit` for every kind; settle to the reserved amount on cancel.
- [ ] **Step 2: Implement.** **Step 3:** gates and `rtk pnpm e2e` → PASS. **Commit** `feat(agent): sessions look, listen and render; render minutes are a budget`.

### Task 15: Perception from a session, end to end — tier: sonnet — branch `sp7g-e15-media`

**Depends on:** Tasks 6, 14.

**Files:** Create `apps/finisherd/test/agent-media-session.test.ts`; modify the built-in tool's tests (`builtin/tools.test.ts`), `TASKS.md`.

- [ ] **Step 1: Tests** (the `fake` harness driving the built-in `fin` tool, and the Claude Code fake through `Bash(fin …)`): `session_look_writes_shared_look` (`plan` and `draft`: a `fin look --at 1s` returns its frame path inside `workspace/shared/look/`, readable by the agent; in `plan` the server writes it, the agent does not); `session_render_into_exports` (`draft`; `fin budget` shows the render minutes used); `render_out_confined` (`--out` outside the project: `PATH_NOT_ALLOWED`); `render_is_not_parallel_read` (the built-in tool runs a `render` serially, `isWrite` from `mutates`); `listen_from_plan`. **Step 2:** fix what they find (call-site only; anything larger is a finding for the batch review). **Step 3:** gates and `rtk pnpm e2e` → PASS. **Commit** `test(agent): perception and render from sessions`.

## Batch 7G-F: `fin mcp`

### Task 16: The `fin mcp` stdio server — tier: opus — branch `sp7g-f16-mcp`

**Depends on:** Task 2 (argv builder, schemas). Step 0's answer is recorded by Task 19.

**Files:** Create `crates/fin/src/mcp/{mod,server,tools,protocol}.rs` (each ≤ 400 lines), `crates/fin/tests/cli_mcp.rs`, `crates/fin/tests/fixtures/mcp/*.jsonl`. Modify `main.rs` (the `mcp` subcommand, exempt from `FIN_DEADLINE_S`), `registry_agent.rs` (`mcp` row), `deadline.rs` (a per-request deadline API), `Cargo.toml` (if `rmcp`), `TASKS.md`.

- [ ] **Step 0: Measure (archive spike, `archive/7g-mcp/`):** a release `fin` with `rmcp` (current-thread runtime, stdio transport) vs today's on Linux (and on the Mac and Windows when Task 22 runs; the Linux number decides now): size delta, `cargo deny`, dep count, cold start. Apply Decision 22; write the numbers into `TASKS.md`.
- [ ] **Step 1: Failing tests** (a scripted MCP client over the process's stdio): `initialize_and_list` (protocol version pinned; one tool per group, `fin_<group>`, no `mcp`/`batch`, human-only commands absent); **`tool_schema_is_fin_schema`** (each tool's `args` `oneOf` equals `fin schema <cmd>` for its commands); `call_equals_cli` (for a read, a write, a refused write and a pending rule: the `structuredContent` and `_meta.exitCode` equal `fin`'s stdout and exit for the same argv); `apply_spec_inline`; `per_request_deadline` (a held `look` uses its budget; a plain call `finCallTimeoutMs`; the server lives past 300 s); `cancelled_request_stops_follow` (`notifications/cancelled` during a render follow: the call ends, the job keeps running, as Ctrl-C does); `fin_call_from_meta` (a request with a tool-use id in `_meta`: that is `FIN_CALL`; without: `mcp-<16 hex>` and never reused); `agent_credential_confines_paths` (an `asset add` outside the roots: `PATH_NOT_ALLOWED`); `mcp_credential_not_confined` (spec §5.6); `stdout_is_protocol_only` (logs to stderr; a panic in one call answers an error and the server stays up). Mutants: the run deadline applies; a minted id reused; schema drift.
- [ ] **Step 2: Implement.** **Step 3:** gates, clippy, fmt → PASS. **Commit** `feat(fin): fin mcp, a stdio MCP server from the registry`.

### Task 17: Offering `fin mcp` to Claude Code and Codex — tier: opus — branch `sp7g-f17-wire`

**Depends on:** Task 16. **Owner question 8.**

**Files:** Modify `apps/finisherd/src/agent/settings.ts` (`agents.claudeCode.finMcp`, `agents.codex.finMcp`, default `false`), `claude/launch.ts` (`mcpConfig()` + the `fin` stdio server when on), `codex/launch.ts` (`mcp_servers.fin` when on), `agent/permissions.ts` (`mcp__fin__<group>` → `Bash`-equivalent `fin` words), `codex/` item rules (an `mcpToolCall` of server `fin` is expected), `cli/attribution.ts` (the join for minted ids), `crates/fin-agent-fakes` (`fake-claude` and `fake-codex` can call an MCP tool), tests `apps/finisherd/test/agent-fin-mcp.test.ts`, `TASKS.md`.

- [ ] **Step 0 (fakes, then real CLIs in Task 22):** record whether Claude Code and Codex send their tool-use id in `tools/call`'s `_meta` (what key) and how each names the tool in its permission request; the fakes copy what is recorded; the result goes into "What must be verified".
- [ ] **Step 1: Failing tests:** `off_by_default` (no `fin` server in either config); `on_adds_fin_server` (Claude Code's `settings/mcp.json` holds `finisher` and `fin`; Codex's `mcp_servers` holds `fin` only); **`mcp_tool_decided_like_bash_fin`** (a rule `ask tool:Bash(fin render *)` asks for `mcp__fin__render {command: render}`; `deny` denies; in `plan` a write tool call is refused the same way as `Bash(fin clip trim …)`); `codex_fin_mcp_item_expected` and `codex_other_mcp_item_still_kills`; `attribution_exact_with_meta` and `inferred_without`; `fin_mcp_env_is_session_env` (credential, `FIN_PROJECT_DIR`, no local key fallback). Mutants: another MCP server accepted by the item rule; the permission mapping skipped.
- [ ] **Step 2: Implement.** **Step 3:** gates and `rtk pnpm e2e` → PASS. **Commit** `feat(agent): offer fin mcp to Claude Code and Codex`.

### Task 18: `fin mcp` for a person's MCP client — tier: sonnet — branch `sp7g-f18-client`

**Depends on:** Task 16.

**Files:** Modify `apps/finisherd/src/console/commands/mcp.ts` (`finisherd mcp setup` prints a client configuration running `fin mcp` with the minted credential's environment), tests, `TASKS.md`.

- [ ] **Step 1: Failing tests:** `setup_prints_fin_mcp_config` (JSON with `command` the installed `fin`, `args: ["mcp"]`, env names only: the credential file path, never its contents); `mcp_principal_scopes_hold` (a write the credential lacks: `SCOPE_DENIED` through the tool); `mcp_principal_no_client_confinement`. **Step 2:** implement. **Step 3:** gates → PASS. **Commit** `feat(console): mcp setup configures fin mcp`.

## Close

### Task 19: The `rmcp` decision and dependency gates — tier: sonnet — branch `sp7g-close`

**Depends on:** Task 16 Step 0. **Files:** `docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md` §17 (the `rmcp` row: taken or rejected, with the numbers), `deny.toml` if taken, `TASKS.md`. **Step 1:** `rtk cargo deny check`, `rtk pnpm check:dep-age` (if taken) → PASS. **Commit** `docs(spec): fin mcp's MCP implementation`.

### Task 20: e2e `workspace` scenario — tier: sonnet — branch `sp7g-close`

**Depends on:** Tasks 2–18 (Task 5's steps are skipped with a recorded reason if 8C has not merged).

**Files:** Create `scripts/e2e/workspace.mjs` (+ `workspace-lib.mjs`, fixtures), register in `scripts/e2e.mjs`, `scripts/e2e/workspace.test.mjs`; `TASKS.md`.

The scenario (release `finisherd` and `fin`, the `fake` harness from a scripts file): a `draft` `editor` session (1) runs `fin context` and `fin guide timeline-basics`; (2) writes `logo.svg` with `workspace_write`, `fin asset add` places it into `assets/` with `origin: own`; (3) `fin asset add --source-url https://example.org/a.png` asks (`default.asset-add`), a person approves, it lands with `licence: unknown`; (4) `fin apply` of a 6-edit spec with `expect.rev`, then the same spec again: `CONFLICT {reason: headMoved}`; (5) `fin batch` with a 4C edit and an insert; (6) `fin note`; `fin context` shows it; (7) `fin look` and a 2-minute `fin render`; `fin budget` shows render minutes; (8) the drafts bin stream sees `logo.svg` registered; (9) after the session ends, the agent of a second session asks `fin workspace gc`, a person approves, the first session's unregistered files go, `assets/` keeps the placed files; (10) a Claude Code fake session with `agents.claudeCode.finMcp` on makes one write through `mcp__fin__clip` and its commit carries the call id. (11, after 8C) a paper edit by quote.

- [ ] **Step 1:** scenario and its unit test. **Step 2:** `rtk pnpm test:gates`, `rtk pnpm e2e workspace`, full `rtk pnpm e2e` → PASS. **Commit** `test(e2e): workspace and the full fin`.

### Task 21: Spec as built, cross-references and the tracker — tier: sonnet — branch `sp7g-close`

**Depends on:** Task 20.

**Files:** spec 7 (status line; §11 rewritten as built with each Decision of this plan as *As built* or *Deviation*; §1.4's 7G row; §4.3 `fin mcp` as built; §7.2 defaults now live; §13.1 render minutes; §15 the new codes; §18's `workspace.ts` → `workspace/`; a new §29 "7G as built"); arch §8.5 and §9 (items 3, 5, 10, 12: `fin batch` one transaction or per line as answered, `tx begin|commit` cut, `fin mcp`); sub-project 8 (the `skills` kind's consumer named as "not yet": Owner question 9); `TASKS.md` (7G section ticked; the 7B follow-up lines closed with pointers; residuals: the owner-question defaults as built, Task 5 status, `fin mcp` off by default until 7H).

- [ ] **Step 1:** write; a fresh reviewer checks each claim against the code. **Step 2:** four gates → PASS. **Commit** `docs: 7G workspace and the full fin as built`.

### Task 22: Cross-platform validation (controller-run; needs the hosts) — tier: opus (controller)

- [ ] 1. `FIN_REQUIRE_SERVER=1 cargo test --workspace`, `pnpm test`, `pnpm gates`, `pnpm test:gates`, `pnpm e2e` (all scenarios) on macOS (Apple silicon), Windows 11 (non-elevated) and the Linux VM.
- [ ] 2. Windows: placing is a copy (never a link) and survives a file held open by the agent; `workspace gc` deletes a file another process holds open only after it closes (reported `skipped {reason: busy}` meanwhile); case-folded workspace paths are refused at commit as on Linux.
- [ ] 3. Real CLIs (on the owner's sign-in, as 7D Task 18 and 7E Task 20 do): Claude Code and Codex each call one `mcp__fin__*` read and one write with `finMcp` on; record the `_meta` tool-use id key (or its absence) and the permission request's tool name per CLI and version; the fakes are updated if they differ. Release `fin` size with and without `fin mcp`'s dependency per OS (Decision 22's bound). Results and fixes as `fix(<area>): <os> validation`.

---

## Spec and code disagreements (resolved here; the code wins unless noted)

1. **`fin batch`: one transaction vs one per line.** Spec §11.2 says each line is one transaction; the code (4C) commits the whole input as one, with one key. The plan keeps the code (Decision 4) and asks (Owner question 1).
2. **Copy into `assets/`.** Spec §11.1 and arch §8.5 say `fin asset add` copies the file into `assets/`; the code records the file where it lies and copies only mattes. The plan copies **workspace** files only (Decision 11) and asks (Owner question 4): copying a person's camera originals would double their storage.
3. **Provenance fields.** Spec §11.1 lists `{author: session, role, tool: callId, prompt node, sourceUrl?, licence}` as the record; author and call are already on every commit (server-set author, `FIN_CALL`), so the op carries only what nothing else records (Decision 9; Owner question 2).
4. **`from: asset` in paper edits.** Spec §11.2's `{cmd: "paper", quotes, from: asset}` predates 8C, whose builder works per clip; the plan uses `clip` (Decision 8). **8C wins** (it builds the function).
5. **`fin asset update` "adds a version".** No asset versioning exists in the model; the plan adds an op that replaces the asset's file in place, with undo as the version history (Decision 13; Owner question 3).
6. **`expect: {rev}`.** The spec names it but `tx.commit` always rebases; the plan adds `expectRev` (Decision 6).
7. **Skills in the system prompt.** Spec §4.3 says the prompt carries the role's skills; today only `prompt.text` is sent. Task 8 builds it, with a cap (Owner question 7).
8. **`SERVER_NAMED` `kind: "render"`** (`command-of.ts:145-147`) names a kind that does not exist (`media.render`): fixed in Task 11.
9. **Spec §18's `workspace.ts`** is one file; it becomes `agent/workspace/{place,list,gc,watch}.ts` (the 600-line rule).
10. **`fin note` "a workspace file":** a `plan` session cannot write its workspace through the sandbox; the server writes the note file (Task 7), so `plan` sessions can note.

## What must be verified against the real CLIs (Task 17 Step 0, Task 22 Step 3)

- Whether Claude Code (≥ the 7D floor) and Codex (the 7E pin) send a tool-use id in `tools/call` `_meta`, and under which key; without it attribution is `inferred` (Decision 24).
- The tool name each CLI uses in its permission request for an MCP tool (`mcp__fin__clip` for Claude Code; Codex's approval shape for `mcpToolCall`), so Decision 25's mapping matches.
- That Codex with the user's own `config.toml` in force (§8.6) still accepts Finisher's `mcp_servers.fin` override beside the user's servers.
- That `--strict-mcp-config` with two servers (`finisher` SDK, `fin` stdio) starts both.

## Questions for the owner

The plan builds the recommended option (a) of each question; an answer of (b) or (c) changes only the named task.

**1. What does `fin batch` commit: one transaction for the whole input, or one per line?**
Today `fin batch` reads JSON lines and commits all of them as a single transaction: if line 7 is wrong, nothing lands, and one retry key covers the whole batch. The spec says each line should be its own transaction, which lets the first six lines land when the seventh fails. `fin apply` (new in 7G) already commits a whole edit list atomically, so the two commands would overlap if `batch` stays all-or-nothing; per-line commits make `batch` the "stream of independent edits" tool instead. Task 3 builds the answer.
- **(a, recommended)** Keep one transaction (the code as built). An agent never leaves a half-applied batch to clean up, and keys and undo stay simple (one undo step). Cost: `batch` and `apply` differ only in input format, `expect` and paper edits; the spec is changed to match.
- (b) One transaction per line, stopping at the first failure, with keys `<key>.<line>`. Independent edits land and the agent sees which line failed; undo is per line. Cost: partial results to reason about, and bindings like `$clip3` across lines must come from earlier commits' echoes.
- (c) Both, with a flag (`--atomic` default on). Most flexible, but two behaviours to test and document for every write command.

**2. Where does an asset's provenance live?**
The spec wants each agent-added asset to record who added it (session and role), which tool call and prompt produced it, and, for downloads, the source URL and licence. The commit that adds an asset already records its author (set by the server) and the tool call's id, and the agent trace joins those to the prompt. What nothing records today is whether the file was made by the agent or downloaded, from where, and under what licence. Sub-project 10's QA and the `ask` rule for unlicensed downloads both need those three facts. Task 9 builds the answer (a model change).
- **(a, recommended)** Put only `origin`, `sourceUrl` and `licence` in the `asset.add`/`asset.update` ops (one model version), and derive author, role, call and prompt from the commit and the trace. The facts travel with the project and its history (rebase, merge, export to another server), and rules can read them from the commit. Cost: one schema version bump; the "who" view needs the trace store, so it is empty for a project imported from another server.
- (b) Keep everything in the agent store (a `asset_provenance` table keyed by asset id and commit), no model change. Cost: the facts stay on this server, do not follow a merge into another branch's history in an obvious way, and the rule has to look them up instead of reading the commit.
- (c) Put every field (author, role, call, prompt node, URL, licence) in the op. Self-contained, but duplicates what the commit records and puts session ids into project files that may be shared.

**3. What does `fin asset update` mean?**
The spec says `fin asset update <asset> <file>` "adds a version", but the model has no asset versions. An agent that redraws a logo it already placed on the timeline wants every use of the old logo to show the new one; history can bring the old one back.
- **(a, recommended)** A new op that replaces the asset's file in place (same id, new file and fingerprint), refusing a change of kind, a media file too short for the ranges items use, or a template missing a slot in use. Every use updates at once; undo restores the old version. Cost: a new op and its rebase rules.
- (b) "Update" adds a new asset with a `supersedes` link and leaves the timeline alone; the agent then relinks the items it wants. No in-place change, but more commands per change and a timeline that can mix versions by accident.
- (c) Leave `asset update` out of 7G. Agents add a new asset and relink by hand, as today.

**4. Which files does `fin asset add` copy into `assets/`?**
The spec says `fin asset add` copies the file into `assets/`, write-once. Today nothing is copied: an asset points at its file wherever it lies. Files in a session's `workspace/` are scratch and may be garbage-collected, so an asset must not point at them. A person's camera originals under the project folder can be many gigabytes.
- **(a, recommended)** Copy only files under `workspace/` (content-addressed, so the same bytes land once), and refuse a commit that points an asset into `workspace/`. Other project and library files stay where they are. Scratch can be collected safely and originals are never duplicated. Cost: two rules to explain (workspace files are copied, others are not).
- (b) Copy every added file into `assets/`, as the spec reads. One rule and a self-contained `assets/` folder, but camera originals double the disk use and adding them gets slow.
- (c) Copy nothing; `workspace gc` refuses to delete any file an asset references. No copies, but scratch can never be cleaned once used, and a session's files become part of the project's media.

**5. What may `fin workspace gc` delete?**
Workspaces fill with frames from `fin look`, QA renders, drafts and downloads. The spec says gc deletes only after a person approves. The question is what gc may propose.
- **(a, recommended)** Unregistered files in workspaces of ended sessions, `fin look` and QA output in `workspace/shared/` older than 7 days, and copies in `assets/` that no asset on any branch uses, older than 24 hours. Never exports, live sessions' files, or anything an asset uses. A person approves the exact list. Cost: several rules, each with its own test.
- (b) Only whole workspaces of ended sessions. Simple to reason about, but shared look and QA output and orphaned copies grow forever.
- (c) Only paths the agent names explicitly, still approved by a person. Nothing is deleted by inference, but nothing gets cleaned unless an agent decides to.

**6. May a read-only (`plan`) session look and listen?**
No session mode may submit jobs today, so agents cannot use `fin look`, `fin listen` or `fin render` at all. `draft` and `auto` sessions should get all three. `plan` sessions are read-only: they may read the timeline but not change the project. Looking at a frame or listening to a range changes nothing in the project but uses compute and writes a frame file into `workspace/shared/look/` (the server writes it, not the agent).
- **(a, recommended)** `plan` may look and listen (and thumbnails and waveforms); only `draft` and `auto` may render. Planning an edit needs eyes and ears, and these jobs change no project state. Cost: a per-kind check in `jobs.submit` for `plan` sessions.
- (b) No jobs at all in `plan`. `plan` stays strictly "no work on the server", but a planning agent plans blind.
- (c) `plan` may also render to the workspace. Allows rendering previews to judge a cut, but a long render is real compute that a read-only mode was meant to avoid.

**7. Do the role's skill texts go into the system prompt?**
Each role names 3–4 skill topics (for example the editor's "timeline-basics" and "trim-and-ripple"). 7G writes those texts and serves them through `fin guide <topic>`. The spec also says the system prompt carries the role's skills. Inline texts are always in view but cost tokens on every session start; prompts are cached, so the cost after the first turn is small.
- **(a, recommended)** Put the role's topic texts in its prompt, capped at 4,000 tokens per role, and serve every topic through `fin guide`. The agent follows the craft without having to ask. Cost: a larger prompt (cached) and a cap to keep.
- (b) Put only the topic list (slug and one line each) in the prompt, and let the agent call `fin guide` for the text. Small prompts, but agents may not ask for a topic they need; 7H can compare the two.

**8. How is `fin mcp` offered to Claude Code and Codex?**
`fin mcp` exposes `fin` as MCP tools (one per command group), an alternative to the CLI agents typing `fin …` into their shell. The spec says it becomes the default only if the eval harness (7H) shows it does better. Claude Code already talks to Finisher through a built-in MCP server inside `finisherd` (for its shell and approval tools); `fin mcp` is a separate process the CLI starts.
- **(a, recommended)** Build `fin mcp` as a stdio server for both CLIs (and for a person's MCP client), behind a per-harness setting that is off by default until 7H compares it. One implementation for every client, no change to what agents do today. Cost: the setting stays off until 7H, so the MCP path gets little real use before then.
- (b) The same, but on by default for both CLIs. Agents get typed tools at once, but before any measurement, and the tool definitions cost tokens on every turn.
- (c) Serve the `fin` tools to Claude Code from `finisherd`'s existing MCP server, with `fin mcp` only for Codex and outside clients. No extra process for Claude Code, but two implementations of the same tools to keep identical.

**9. Should `fin guide` read skill packs from plugins in 7G?**
The plugin system (sub-project 8) defines a `skills` content kind, but nothing consumes it yet. Reading plugin skills means a host API minor version, showing them as agent-facing content at install, and never auto-updating them (a pack's text steers agents).
- **(a, recommended)** Not in 7G: `fin guide` serves the bundled topics only; plugin skills come when sub-project 8 makes the kind consumable. 7G stays focused, and no third-party text steers agents yet. Cost: users cannot add their own topics until then.
- (b) Consume plugin `skills` packs now. Users can teach agents house rules early, but 7G takes on install-time review, the version bump and the trust rules for agent-facing text.

**10. What do render minutes count, and what is the default limit?**
The spec lists render minutes among the budget kinds but does not say whether a minute is a minute of rendered output or a minute of the machine's time. The rule "ask before a render over 10 minutes" already counts output minutes. A session needs a default limit, which children share like tokens.
- **(a, recommended)** Output minutes, reserved when the render is submitted and settled when it ends (a cancel counts what was written), with a default of 60 per session. Predictable before the job starts, the same number the rule uses, and the same on fast and slow machines. Cost: a fast machine and a slow one charge the same for very different compute.
- (b) The render job's machine minutes, measured by the job engine. Charges real compute, but nothing can be checked before the job runs, and the same edit costs more on a slower machine.

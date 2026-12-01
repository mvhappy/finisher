# Sub-project 8L: Workflows and file commands — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer: `opus` for semantics (manifest and protocol contracts, the cold kind's staging and output checks, the import commit, publish's egress and approval, the expression form, the workflow runner, pins, the automation credential, triggers), `sonnet` for plumbing (SDK entry points, RPC and CLI wiring, conformance profiles, examples, e2e, menus, docs). **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.**

**Goal:** owner decision 8 (fc §14.0, 2026-11-18) splits 8L in two batches, planned here in one file, file commands first.
- **8L-F, file commands (a v1 feature, after 8C and 8G).** `fileCommands` becomes a consumable contribution kind: a plugin imports a file into a project (it returns a transaction, committed as a command's is), exports interchange files (subtitles, an EDL, another editor's project) into the shared exports folder, and publishes a finished export through brokered egress with its secrets. Each runs as a cold **`plugin.file` v1** job in 5C's `<server-data>/jobs/<jobId>/{in,out}/`, on 8C's `coldPluginKind`. Agents reach file commands as ordinary registry commands; publish always asks.
- **8L-W, workflows (designed, post-v1; not a v1 gate).** `workflows` become a contribution kind: named, declarative step lists over server-side commands with typed parameters, a closed expression form and ids-only data flow; `workflow.run` by a principal; human-enabled triggers that pin `{id, sha256}` and run under a server-minted `local:automation` agent credential on a new branch; the `workflow` conformance profile; workflows placed in menus once 8K's resolver exists.

**Spec:** `docs/specs/2026-11-15-plugins-first-class-design.md` revision 15 (*fc §n*): §3.1 (feature ids), §3.8 (commands, menus), **§3.9** (workflows), **§3.11** (file commands), §3.14 (feature ids, `preview`), §4.6 (per-project enablement), §4.7 (behaviour-changing content, pins), §5.15 (`audience`: `ui`-only excludes publish, file commands and `net`), §6.3 (M2 scrubbing, M5), **§6.4** (workflow limits), §7.3 (`workflow` profile), §8.1 row 8L, **§9** (codes), §11 (the `local:automation` amendment), §13 (the trigger residual), **§14.0** answers 8, 10, 11 and the 2026-11-28 decisions (fixed; not reopened). Plugins spec `docs/specs/2026-11-07-sub-project-8-plugins-design.md` (*pl §n*): §3.3, **§3.5** (cold kinds, `in/`/`out/`, the `fin-shm` rules, named handles), §3.6 (host calls), §3.8 (commands, transactions), §13 (codes), §24.4 (an empty transaction is a no-op). Agent spec (*agent §n*): §5.6 (workspace paths), §6.1 (modes), §7.2–§7.3 (rules, approvals), §9.1–§9.2 (hooks, the hook credential).

**Branch:** this plan on `p5-plan-8l`. Implementation: **one branch per task** from the integration branch `home/sp4c-edit-breadth` (read at `a6d91d11`, 2026-11-28 10:02 CET), named `sp8l-t<N>-<slug>`, merged back green on Linux x86_64 under the controller's rule; tasks of one batch that touch disjoint files run in their own worktrees and target directories.

**Depends on:**
- **8L-F:** 8C's cold kind and `job.submit` (built: `plugins/host/cold.ts`, `jobs/kinds/analyze.ts`, `plugins/host/job-submit.ts`); **8G** for Task 10 only (secret injection in the egress broker and approvals of kind `plugin`; **8G has no plan yet**, so Task 10 is the last task and waits for it). Not waiting for: 8I (until per-project enablement lands, a file command is served while its plugin is enabled server-wide, as every built kind is), 8J (M5's `default.plugin-egress` applies to file commands when it lands, with no change here), 8K.
- **8L-W:** 8L-F (Tasks 1, 4, 7 for the shared kind plumbing); 7B/7F as built (rules, hooks, `mintWithId`); 8I's behaviour-changing-content flag if it has landed (Task 11 adds `workflows` to it either way); **8K's menu resolver** for Task 18 only (planned in parallel as `docs/superpowers/plans/2026-11-28-sub-project-8k-headless-ui.md`).

**Builds on, as built** (read on integration at `a6d91d11`):
- **Contribution kinds** (`crates/fin-plugin-api/src/contribution.rs`, 188 lines): `ContributionKind::FileCommands` exists (`:77`, key `fileCommands` `:158`, in `ALL: [_; 36]` `:82`); **there is no `Workflows` variant**. `consumable(features)` filters `ALL` by the `kind:` id in `HOST_FEATURES` (`:183`). `agent_facing()` (`:169`) is the never-auto-updated set (skills, prompts, roles, rubrics). `HOST_API = (1, 6, 0)` is frozen for 1.x (`:13–19`): an additive step adds a feature id, never a minor (*the spec's "host API minor" wording for 8L is superseded by arch D39 as built*).
- **Feature table** (`features.rs`, 276 lines): `HOST_FEATURES` (`:182`), `DERIVED_FIELDS` (`:168`, every enforced `field:` id, with a use test in `validate::host_api::uses_field`), `PENDING_FEATURES` empty (`:241`), `RESERVED_METHODS = [media.frames, media.file, secret.grant]` (`protocol/calls.rs:223`).
- **Manifest** (`manifest/contributes.rs`, 273 lines): hand-written `Deserialize`; any key it does not type goes to `unsupported` (`:236`), refused at validation `PLUGIN_CONTRIBUTION_UNSUPPORTED` (`validate/content.rs:17,40`; `content.rs` is 367 lines). `CommandContribution {name, title, args: SchemaSubset, writes, timeoutS?, aliases}` (`:67`). The analyzer precedent: `manifest/analyzers.rs` (127) + `validate/analyzers.rs` (355).
- **Permissions** (`permission.rs:64`): `project:read|write`, `media:read`, `media:file`, `jobs:submit`, `gpu`, `net {origins}`, `secrets {names, mode}`, `fs`, `hooks:*`.
- **The cold kind** (`apps/finisherd/src/plugins/host/cold.ts`, 182 lines): `coldPluginKind(ColdKindSpec)` (`:133`) gives a `plugin`-family `KindSpec` with `in/` read and `out/` write (`:151–154`), `prepareCold` each attempt, extra read-only handles (`model:`, `runtime:`), `onOutput({job, result, outDir})` after the process group exited (`:175–180`), refusal never retried. Its header already names "8L's `plugin.file`" (`:3`).
- **The analyze kind** (`jobs/kinds/analyze.ts`, 248 lines): the pattern to copy: params validated by fin-node at every submit (`crates/fin-node/src/jobhost/plugin_params.rs`, 32 lines, `PLUGIN: &[KindParams]`), `prepare` re-checks the plugin's installed manifest by `job.via`, `onOutput` checks the answer (`analyzeResultCheck`) and commits from `out/` (`PLUGIN_OUTPUT_INVALID {reason}`). Registered in `plugins/host/wiring.ts:73` (99 lines). `fin_shm::write_input_from` (`crates/fin-shm/src/open/input.rs:20`) and `commit_output_no_replace` (`open/commit.rs:115`) exist.
- **Commands' commit path** (`plugins/host/command-run.ts`, 279 lines, header `:1–34`): snapshot held at submit (`HostCalls.hold`, `calls.ts:336`), `CommandOut::Tx` checked by fin-core against the held snapshot (`PLUGIN_TX_INVALID`), committed through the chain's `tx.commit` as the live invoker; an empty transaction is a no-op; `dryRun`.
- **Export destinations** (`apps/finisherd/src/media/destination.ts`): `EXPORT_DIR = workspace/shared/exports` (`:34`), `exportDestination` (never inside `.finisher/`, `assets/` or server data; links resolved, `(dev, ino)` compared), the commit-temporary record and sweep (`:14–17`).
- **Workspace files for agents** (`agent/workspace/place.ts`, header `:1–24`): a workspace file is opened confined beneath `workspace/` without following links (`PATH_NOT_ALLOWED`), staged bounded, then checked.
- **Egress** (`plugins/host/egress.ts`, 451 lines): `net.fetch` with a secret `grant` answers `SECRET_MISSING {name}` until 8G (`:4`, `:305`); a request body is inline in the call and at most 768,000 bytes (`EGRESS_TOO_LARGE`; `:9`, `EgressLimits.requestBytes` `:37`, the hop's `body: Buffer` `:144`), so a finished export cannot be sent through it as built (Task 10).
- **Approvals** (`agent/approvals.ts`, 598 lines): fin-core's `ApprovalKind` already has `Plugin` (`crates/fin-core/src/events/payloads/agent.rs:433`), but `Approvals.ask` takes only `rule | provider` (`approvals.ts:202`): 8G's.
- **Modes and jobs** (`agent/credentials.ts`, 522 lines): `MODE_SCOPES` (`:54`): `plan` **holds `jobs.submit`**, `draft = plan + project.write, agent.run, review.write` (`:58`). *Differs from fc §3.9/§11* ("`draft` holds no `jobs.submit` yet"): as built, every mode holds it and `agent/job-policy.ts` (93 lines; `PLAN_JOB_KINDS` `:31`) limits a `plan` session's kinds; "an agent credential that is not a session's has no mode: its scopes bound it" (`:21`). This plan follows the code: the automation credential holds `jobs.submit`, and its kinds are bounded in `job-policy.ts` (Task 15).
- **The hook credential** (`apps/finisherd/src/hooks/credential.ts`, 206 lines): `Credentials.mintWithId` (`auth/credentials.ts:225`) by maker `local:hooks` (`HOOK_MINTER`, `:48`), `HOOK_SCOPES` (`:37`), label prefix, 15-min idle and 1-h absolute expiry, revoked through `revokeCredential`, start sweep by maker and label, recursion guard `isHook`. 8L-W's `local:automation` copies it.
- **Events** (`protocol/hook.rs:36`): `HookEvent` has `BranchReady`, `PostRender`, `JobDone` among 13; `hooks/engine.ts` (582) dispatches them.
- **Feature modules and generated indexes:** RPC envelopes in `packages/contracts/src/rpc/<feature>.ts` (index `generated/rpc-index.ts`), handlers in any `rpc.ts`/`*-rpc.ts` exporting `rpcHandlers` (index `apps/finisherd/src/generated/handlers-index.ts`), `fin` rows in `crates/fin/src/registry/<feature>.rs` (index `registry/index_gen.rs`), error codes in `crates/fin-errors/src/codes/<feature>.rs` (+ `codes/plugins/{lifecycle,manifest,workers}.rs`, index `codes/index_gen.rs`); all regenerated by `rtk pnpm regen`.
- **Conformance** (`crates/fin-plugin-test/src/profiles/`): `command`, `hook`, `analyzer` (+ `judge.rs`, `output.rs`); `Profile` parse in `lib.rs:51–63`. SDKs: `crates/fin-plugin-sdk/src/analyzer.rs` (200), `files.rs` (231); `packages/plugin-sdk/src/{analyzer.ts,analyzer-io.ts,files.ts}`. Examples `examples/plugins/{rust-tools,ts-tools}`.
- **Files at or near the limit:** `apps/finisherd/src/jobs/kinds.ts` **600** (never touched: kinds register through `plugins/host/wiring.ts`), `hooks/config.ts` 589, `hooks/engine.ts` 582, `crates/fin/src/commands/plugin_out.rs` 582, `main.ts` 566, `agent/credentials.ts` 522, `plugin_cmd.rs` 499, `egress.ts` 451.

**Architecture (8L slice):**
- **`fin-plugin-api`**: `manifest/file_commands.rs`, `validate/file_commands.rs`, `protocol/file.rs` (`FILE_KIND = "plugin.file"`, `FileRun`, `FileResult`), `media_types.rs` (the closed media-type table); `manifest/workflows.rs`, `validate/workflows.rs`, `workflow/{expr,steps}.rs` (pure: the expression form and its evaluator, step outputs).
- **`fin-node`**: `jobhost/plugin_params.rs` gains `FILE_KIND`; `plugin_files/stage.rs` (copy the chosen file into `in/`) and `plugin_files/out.rs` (checked copies out of `out/`), beside `plugin_calls.rs` and `plugin_outcome.rs`.
- **finisherd**: `jobs/kinds/plugin.file.ts`; `plugins/files/{run,input,export,publish,rpc,journal}.ts`; `plugins/host/commit-tx.ts` (extracted from `command-run.ts`); `workflows/{catalogue,run,runner,enable,store,credential,triggers,rpc,status}.ts`; two control migrations, enablements then runs, each the next free `plugins/NNNN` at merge (8I and 8J add their own).
- **`fin`**: `commands/plugin_file.rs`, `registry/plugin_file.rs`; `commands/workflow.rs`, `registry/workflow.rs`.
- **SDKs**: Rust `crates/fin-plugin-sdk/src/file_command.rs` (`Plugin::file_commands`, a method of the `Plugin` trait in `lib.rs`, dispatched in `runtime.rs`), TS `packages/plugin-sdk/src/file-command.ts` (`defineFileCommands`, exported from `index.ts`, dispatched in `runtime.ts`); **`fin-plugin-test`**: profiles `file` and `workflow`.

## Global Constraints

- **Prefix shell commands with `rtk`.** Conventional Commits; never a `wip` commit (`scripts/check-commit-messages.mjs`).
- **File size:** non-test source ≤ 600 lines, tests ≤ 1,500; each task re-counts with `wc -l` before editing and splits first (the near-limit list above).
- **TypeScript model types are generated, never hand-written:** every new Rust type derives `JsonSchema`, is listed in `crates/fin-store/examples/export_schema.rs`, and is regenerated (`rtk pnpm --filter @finisher/core-types generate`); `check-generated-types.mjs` fails on drift. RPC envelopes are Effect schemas in `packages/contracts/src/rpc/<feature>.ts`.
- **A new RPC, job kind, error code or command goes in its feature module; never edit a generated index** (`rtk pnpm regen`; during a conflicted merge `rtk pnpm regen --merge`).
- **Primitive ops live only in `fin-core`:** 8L adds **no op and no model field**; an import's transaction uses existing ops, checked by fin-core. No `SCHEMA_VERSION` bump.
- **Feature ids** go in `crates/fin-plugin-api/src/features.rs` `HOST_FEATURES` **in the commit that makes the row consumable**, exactly one id per consumed kind or field (its test fails otherwise); a `field:` id a manifest can set also joins `DERIVED_FIELDS` with its use test. Nothing reserves an id ahead in `HOST_FEATURES`; a `field:` id may join `DERIVED_FIELDS` before it is served, so a manifest using the field must require it and is refused `PLUGIN_HOST_API {missing}` until it is (Task 7's publish direction).
- **Error codes** are rows in `crates/fin-errors/src/codes/plugins/files.rs` and `codes/plugins/workflows.rs` (new submodules of `plugins.rs`, fc §9), each with class and typed details, mapped in `fin`'s output codes and `console/exit-codes.ts` (the parity test) in the first task that raises it.
- **Dependencies:** none new are expected. Any new crate or npm package must be ≥ 7 days old at its locked version; run `rtk pnpm check:dep-age` before merging a dependency change.
- **No GPL-family dependency; no cloud-only import; no committed media** (fixtures are generated text files: SRT, VTT, EDL).
- **Tests:** `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace`, `rtk cargo clippy --workspace --all-targets -- -D warnings`, `rtk pnpm test`, `rtk pnpm gates`, `rtk pnpm e2e`. One `CARGO_TARGET_DIR` per worktree outside the checkout; `df -h` before a full build (clean under 25 GB).

## Batches

| Batch | Tasks | Needs | Can run beside |
|---|---|---|---|
| **A** File commands: contract and SDKs | 1–3 | integration (now) | — (3 after 2) |
| **B** File commands: the host, RPCs, agents, conformance | 4–9 | A | — (serial) |
| **C** Publish | 10 | B; **8G** (secret injection, `plugin` approvals) | D, E |
| **D** Workflows: contract and runner | 11–14 | B (Tasks 4, 7) | C |
| **E** Workflows: automation | 15–17 | D | C |
| **F** Workflows in menus | 18 | E; **8K** menu resolver | — |

**8L-F (file commands) is Batches A–C; 8L-W (workflows) is Batches D–F.** Task 10 (publish) is the last file-command task and waits for 8G.

**Shared files (serialise the commits that touch them):**
- `crates/fin-plugin-api/src/features.rs` (`HOST_FEATURES`, `DERIVED_FIELDS`): Task 7 (`kind:fileCommands`; `field:fileCommands[].direction.publish` in `DERIVED_FIELDS`), Task 10 (that field and `call:net.fetch.inBody` in `HOST_FEATURES`), Task 12 (`field:commands[].outputs`), Task 14 (`kind:workflows`). 8I, 8J, 8K and 8G edit the same table: rebase at merge, never renumber.
- `crates/fin-plugin-api/src/contribution.rs`: Task 11 adds `Workflows` (`ALL` becomes `[_; 37]`) and the behaviour-changing set; additive.
- `crates/fin-plugin-api/src/manifest/contributes.rs`: Task 1 (`fileCommands`), Task 11 (`workflows`); 8I/8J add their own keys.
- `apps/finisherd/src/plugins/host/wiring.ts`: Task 4 registers `plugin.file`; Task 13 the workflow service.
- `apps/finisherd/src/agent/job-policy.ts`: Task 8 (`plugin.file` is a `draft` kind), Task 15 (the automation credential's kinds).
- `apps/finisherd/src/plugins/host/command-run.ts`: Task 5 extracts the commit only (behaviour unchanged; its tests are the guard).

## Decisions taken here

1. **A file command is a registry command.** Its name is `plugin:<id>/<name>`, in the same namespace as the plugin's `commands` (a collision is `PLUGIN_MANIFEST_INVALID {reason: nameTaken}`), so command rules, M5 and approvals match it as they match commands. It is served by one RPC, `plugin.file.run`, not by `plugin.command.run`.
2. **Manifest:** `fileCommands: [{name, title, direction: import | export | publish, accepts?: [mediaType], produces?: [mediaType], args: SchemaSubset, timeoutS?}]`; `import` and `publish` need `accepts` and refuse `produces`, `export` the reverse; at most 16 media types; `timeoutS` 1–3,600, default 600. Media types come from a **closed host table** (`media_types.rs`: `text/vtt`, `application/x-subrip`, `text/x-edl`, `application/x-fcpxml`, `application/x-otio+json`, `video/mp4`, `video/quicktime`, `audio/wav`, `image/png`, `application/json`, …), each with its extensions; an unknown one is `PLUGIN_MANIFEST_INVALID {reason: mediaType}` (Decided here). Permissions: `import` needs `project:write`; `export` `project:read`; `publish` `net` (and `secrets` when it bills an account).
3. **`plugin.file` v1** is one cold kind for all three directions, on `coldPluginKind`: never RPC-submittable (8B Decision 6), batch of one, `maxAttempts: 1` (an import commits, a publish sends: never retried), pool `cpu`, the command's timeout, memory the plugin family's default. Params `FileRun {command, direction, args, input?: {name, mediaType, bytes, blake3}, snapshot?: {project, branch, rev, held}}` (`held`: the host's opaque handle on the snapshot it held at submit, by which `project.snapshot` serves the job's pages, as `CommandRun.snapshot`; Task 2), `deny_unknown_fields` (a new field is a new kind version); `input.name` matches `[A-Za-z0-9._-]{1,128}` (it names the file in `in/`); import carries `input` and `snapshot`, export `snapshot` only, publish `input` only. **Egress is publish's alone:** a `plugin.file` job whose direction is `import` or `export` gets no `net` origins and no secret names in its rights, whatever the plugin holds, so its `net.fetch` is `EGRESS_DENIED {origin}` and a secret grant is refused before any lookup. The answer `FileResult = Import {tx} | Export {files: [{name, mediaType, bytes}]} | Publish {receipt: {url?, id?, message?}}`.
4. **Import input** is copied by the host into `in/<name>` (`fin_shm::write_input_from`, declared length, hashed while copied) **before** the process starts, so the plugin never sees a source path (pl §3.6). The source is a server-side location (owner answer 1) resolved as `asset.probe` resolves its path (project folder, a library root, a linked folder) for a person; **for an `agent` principal only a file under its workspace** (`workspace/<session>/…` or `workspace/shared/…`), opened confined as `place.ts` step 1 does (`PATH_NOT_ALLOWED` otherwise). Its extension must map to one of `accepts` (`FILE_TYPE_REFUSED {accepts}`); at most 2 GiB (Decided here). **No job-only upload RPC** (owner answer 1): a remote client's path is **remote ingest** (arch §20, the chunked resumable upload into a project's `sources/`, planned separately in `docs/superpowers/plans/2026-11-28-remote-ingest.md`), then an import by that server-side location. Until remote ingest lands, import file commands are **hidden on phone and web clients**: `plugin.file.list` filters them out for a caller whose credential is a paired device of platform `ios`, `android` or `web` (`packages/contracts/src/devices.ts:15`, the client capability filter of Task 7), and `plugin.file.run` of an import from such a caller is `PLUGIN_NOT_FOUND` as for an unlisted command; export and publish stay listed.
5. **Import commit** reuses commands' path: the branch snapshot is held at submit (for export too, Task 4's `prepare`), the plugin reads it by `project.snapshot`, and `Import.tx` is checked and committed exactly as `CommandOut::Tx` (`commit-tx.ts`, extracted in Task 5): as the live invoker, through `tx.commit`, rebased by fin-core, empty = no-op, `dryRun` plans only.
6. **Export output** is the declared files in `out/`, each checked by `fin-shm` rule 1 after exit, each name `[A-Za-z0-9._-]{1,128}` with an extension of a declared `produces` type, at most 16 files and 1 GiB together; copied by `commit_output_no_replace` into `workspace/shared/exports/<plugin-local>/<name>` (`exportDestination`'s rules), a taken name gaining `-<n>`; the answer lists the placed paths relative to the project. A person may pass `--out <dir>` under the same rules; an agent may not leave the workspace.
7. **Publish** (Task 10): the input is a file under `workspace/shared/exports/` (an export or a render), copied into `in/` as for import; the plugin sends it with `net.fetch` and 8G's secret grants, naming the file as the body (`body: {in: "<name>"}`), which the broker streams from the job's own `in/` (opened confined, never following links; a name outside `in/` is `EGRESS_DENIED`) within the publish body budget (Decided here; feature `call:net.fetch.inBody`), instead of the inline 768,000-byte body; the receipt is data, scrubbed for agents (M2). For any `agent` principal it opens an approval of kind `plugin` every time (fc §3.11), never remembered. `audience: ui`-only surfaces cannot reach publish or file commands (fc §5.15; 8K enforces).
8. **Diagnostics:** `plugin.file` v1 journal entries (direction, outcome, the plugin named only when bundled, sizes as log₂ buckets, no file names, no receipt text), as `command-journal.ts` does.
9. **Workflows' expression form** is JSON, not string templates: an argument is a literal, `{"$ref": "params.<name>"}`, `{"$ref": "steps.<i>.<output>"}` (an earlier step's declared output, by index) or a comparison `{"$eq"|"$ne"|"$lt"|"$le"|"$gt"|"$ge": [a, b]}` of two of those; nothing else (no loops, no functions, no string building). Evaluated by `fin-plugin-api::workflow::expr`, pure.
10. **Steps and outputs:** a step names a command of the exported registry (`packages/contracts/registry.json`) whose work is the server's, or one of the same plugin's `commands` (`plugin:<same id>/<cmd>`); file commands and client-side `fin` commands are not steps. Outputs are **typed ids only** (`branch | item | asset | job`): kernel commands' from a closed table in `workflow/steps.rs`; a plugin command's from a new manifest field `commands[].outputs: [{name, id: branch|item|asset|job, pointer}]` read from its `data` by JSON pointer, resolved and reach-checked by the server (feature `field:commands[].outputs`, Task 12).
11. **Enablement** is a row `workflow_enablements {project, workflow, sha256, triggers (each with its `base`), enabledBy, enabledAt}` in `control.db` (the first of the two migrations); `sha256` is over the workflow's canonical JSON as installed. Runs are rows `workflow_runs` (the second) with `{id, workflow, sha256, project, branch, base?: {branch, rev, from: event | main, event?: {name, id}}, by, trigger?, credential?, state, steps}`.
12. **The automation credential** (Task 15) is an `agent` credential minted by `local:automation` per triggered run: scopes `draft` minus `agent.run` (as built, `draft` already holds `jobs.submit`), ∩ the enabler's current scopes, ∩ the plugin's grants for plugin steps; `projects: [project]`, `branches: [the run's branch]`; label `automation <workflow>`; idle 15 min, absolute 1 h; revoked at the run's end. Its job kinds are the pinned workflow's, held **in the run row**, and `job-policy.ts` refuses any other kind for a credential of that maker (`MODE_FORBIDS`), so no credential format changes (Decided here).
13. **A triggered run's base** (Fable judge, option a): the event's branch when it has one, else `main`. A trigger may set `base: event | main` (default `event`), shown at enable time and pinned with the workflow's `sha256`. Rules (Task 16): the base is **pinned to the event's revision** (`main` case: `main`'s head when the trigger fires), and the run branch `workflow/<name>/<runId>` is created at that revision, never a later head; the **enabler's read reach on the base** is checked at run time (`WORKFLOW_NOT_ENABLED {reason: baseReach}`); the base and its provenance (`{branch, rev, from, event: {name, id}}`) are **recorded on the run branch** (its creation record) and in the run row; the run branch is **trusted no more than its base** (it takes the base's protection and agent-made marks) and is **never auto-merged** (no `auto` merge path; a person merges it through review); a base that is gone at run time (branch deleted, revision unreachable) **refuses the run** with `WORKFLOW_BASE_GONE {branch}`. **`JobDone`'s payload** (as built `{jobId, kind, kindVersion, state, project?, owner, via?, error?}`, `hooks/jobs.ts:32`, carries no branch) gains `branch?: {name, rev}`: the branch and revision the job read, from the snapshot the server held at submit (a render's, a `plugin.file` export's), never from params; a job that read no branch (a library ingest kind) has none, so its trigger's base is `main`. `BranchReady` carries its branch and revision; `PostRender` its render's.

## Batch A: the file-command contract

### Task 1: `fileCommands` manifest type, media types and validation — tier: opus — A

**Depends on:** integration.
**Files:** `crates/fin-plugin-api/src/{manifest/file_commands.rs,validate/file_commands.rs,media_types.rs}`, `manifest/contributes.rs` (typed key, schema struct), `validate/mod.rs` (wire), `crates/fin-errors/src/codes/plugins/files.rs` (+ `plugins.rs` submodule line), `crates/fin-store/examples/export_schema.rs`, tests `crates/fin-plugin-api/tests/file_commands.rs`.
**Failing tests first:** `file_command_parses_and_round_trips`, `import_needs_accepts_and_refuses_produces`, `export_needs_produces`, `unknown_media_type_refused`, `name_collides_with_command_refused` (`nameTaken`), `import_without_project_write_refused`, `publish_without_net_refused`, `unsupported_without_feature` (against `HOST_FEATURES` the kind stays `PLUGIN_CONTRIBUTION_UNSUPPORTED` until Task 7 adds its id) paired with `consumable_with_feature` (the same manifest validates against a feature set holding `kind:fileCommands`, so Task 1's validation is exercised now), `media_type_table_extensions_unique`.
- [ ] Tests → FAIL; implement Decision 2 and the codes `FILE_TYPE_REFUSED {accepts}`, `FILE_INPUT_TOO_LARGE {max}`, `FILE_OUTPUT_INVALID {file, reason}` (rows only; raised in Tasks 4–6); → PASS. **Commit** `feat(plugins): fileCommands manifest type and validation`.

### Task 2: The `plugin.file` protocol — tier: opus — A

**Depends on:** Task 1.
**Files:** `crates/fin-plugin-api/src/protocol/{file.rs,mod.rs}`, `crates/fin-node/src/jobhost/plugin_params.rs` (`FILE_KIND` row), `export_schema.rs`, tests `crates/fin-plugin-api/tests/file_protocol.rs`, `crates/fin-node/tests/jobhost_params.rs`.
**Failing tests first:** `file_run_refuses_unknown_fields`, `run_fields_by_direction` (import needs `input` and a held `snapshot`, export a `snapshot` and no `input`, publish an `input` and no `snapshot`), `input_name_checked` (`[A-Za-z0-9._-]{1,128}`: `../x`, `a/b`, empty and 129 characters refused), `result_direction_must_match_run` (`FileResult::check(&FileRun)`), `export_file_names_and_extensions_checked`, `export_limits_16_files_1_gib`, `receipt_text_bounded_4_kib`, `jobhost_validates_file_params`.
- [ ] Tests → FAIL; implement Decision 3's types and `FileResult::check`; regenerate types; → PASS. **Commit** `feat(plugins): plugin.file v1 protocol`.

### Task 3: SDK entry points for file commands — tier: sonnet — A

**Depends on:** Task 2.
**Files:** `crates/fin-plugin-sdk/src/{file_command.rs,lib.rs,runtime.rs}`, `packages/plugin-sdk/src/{file-command.ts,runtime.ts,index.ts}`, tests beside them.
**Failing tests first:** Rust `file_handler_reads_in_and_writes_declared_out`, `import_handler_returns_tx`; TS `defineFileCommands_dispatches_by_name`, `export_writes_through_writeOutput_with_declared_size`, `unknown_command_is_plugin_error`.
- [ ] Tests → FAIL; implement (`Plugin::file_commands`, `defineFileCommands`; reuse `files.rs`' checked readers and declared-size writers); → PASS. **Commit** `feat(plugin-sdk): file command entry points`.

## Batch B: the host

### Task 4: The `plugin.file` cold kind and input staging — tier: opus — B

**Depends on:** Tasks 2, 3.
**Files:** `apps/finisherd/src/jobs/kinds/plugin.file.ts`, `apps/finisherd/src/plugins/files/input.ts`, `crates/fin-node/src/plugin_files/stage.rs` (+ napi export), `plugins/host/wiring.ts` (register), tests `apps/finisherd/test/plugin-file-kind.test.ts`, `crates/fin-node/tests/file_stage.rs`.
**Failing tests first:** `prepare_rechecks_command_in_installed_manifest`, `input_copied_into_in_before_spawn_with_hash`, `link_or_non_regular_source_refused`, `agent_source_outside_workspace_refused` (`PATH_NOT_ALLOWED`), `extension_not_in_accepts_refused` (`FILE_TYPE_REFUSED`), `input_over_cap_refused`, `snapshot_held_at_submit` (import and export), `egress_refused_outside_publish` (an import or export job's `net.fetch` is `EGRESS_DENIED`, its secret grant refused, though the plugin holds `net` and `secrets`), `never_retried_on_crash`, `kind_not_rpc_submittable`.
**From Task 2 (#935):** the run's snapshot is nested (`FileRun.snapshot.{project, branch, rev, held}`), so Task 4 must teach the readers in `apps/finisherd/src/plugins/host/calls.ts` to read it: `heldOfJob` (reads `params.snapshot` as a string), `revOfParams` and `branchOfJob` (top-level `params.rev` and `params.branch`). Unchanged, a `plugin.file` job silently reads the live branch instead of the held snapshot; `snapshot_held_at_submit` covers all three. The answer is read through a fin-node napi wrapper of the pure `FileResult::decode_checked(json, run, produces)` (`protocol/file.rs`, as `analyze_result_check` wraps `AnalyzeResult`): a decode failure is `PLUGIN_OUTPUT_INVALID {reason: schema, rule: decode}` without serde's text, then `FileResult::check`'s codes.
**From Task 3 (#936):** the host must stage the input as `in/<input.name>`, the file the SDK's `read_input` reads. `fin_shm::write_input_from` (`crates/fin-shm/src/open/input.rs:20`) does not hash, so Task 4 wraps the source in a hashing reader to fill `FileInput.blake3`; the SDK no longer re-verifies it (only the declared size). The SDK pins `snapshot.rev`: a `project.snapshot` page of another rev is refused (`snapshotRev`).
**Fixture manifests:** `fileCommands` is not consumable until Task 7, so Tasks 4–6 install their fixture plugins by writing the installed row and manifest straight into the control tables through the cold rig (`test/support/plugin-cold-rig.ts`), as the analyzer kind's tests do (`analysis-kind.test.ts`), not through install validation.
- [ ] Tests → FAIL; implement Decisions 3–4 on `coldPluginKind` (`prepareCold` stages the input; `onOutput` dispatches by direction to Tasks 5–6, refusing until then); → PASS. **Commit** `feat(plugins): plugin.file cold kind and input staging`.

### Task 5: Import commits as a command's transaction — tier: opus — B

**Depends on:** Task 4.
**Files:** `apps/finisherd/src/plugins/host/commit-tx.ts` (extracted from `command-run.ts`, behaviour unchanged), `command-run.ts`, `apps/finisherd/src/plugins/files/run.ts` (import half), tests `apps/finisherd/test/plugin-file-import.test.ts`; `plugins-command-run*.test.ts` unchanged and green.
**Failing tests first:** `import_tx_checked_against_held_snapshot` (`PLUGIN_TX_INVALID`), `import_commits_as_invoker_through_chain`, `import_rebased_after_concurrent_commit`, `empty_import_is_noop`, `dry_run_plans_only`, `import_without_project_write_grant_refused`.
- [ ] Tests → FAIL; extract the commit, then implement Decision 5; → PASS. **Commit** `feat(plugins): file import commits through the command path`.

### Task 6: Export outputs placed in the exports folder — tier: opus — B

**Depends on:** Task 5 (serial: it adds the export half of `plugins/files/run.ts`, which Task 5 creates).
**Files:** `apps/finisherd/src/plugins/files/export.ts`, `plugins/files/run.ts` (export half), `crates/fin-node/src/plugin_files/out.rs` (+ napi), tests `apps/finisherd/test/plugin-file-export.test.ts`, `crates/fin-node/tests/file_out.rs`.
**Failing tests first:** `export_reads_held_snapshot`, `outputs_checked_after_exit` (`FILE_OUTPUT_INVALID {reason: link|notRegular|linked|size|extension|undeclared}`), `placed_no_replace_with_suffix`, `out_dir_inside_finisher_or_assets_refused`, `agent_out_outside_workspace_refused`, `answer_lists_project_relative_paths`.
- [ ] Tests → FAIL; implement Decision 6 over `destination.ts`' rules; → PASS. **Commit** `feat(plugins): file export placement`.

### Task 7: `plugin.file.run`, `plugin.file.list`, `fin plugin file`, consumable — tier: sonnet — B

**Depends on:** Tasks 5, 6.
**Files:** `packages/contracts/src/rpc/plugin-files.ts`, `apps/finisherd/src/plugins/files/rpc.ts`, `crates/fin/src/{commands/plugin_file.rs,registry/plugin_file.rs}`, `crates/fin-plugin-api/src/features.rs` (`kind:fileCommands` in `HOST_FEATURES`; `field:fileCommands[].direction.publish` in `DERIVED_FIELDS` only, with its use test in `validate::host_api::uses_field`), `packages/contracts/registry.json` (regenerated), the client capability filter in `plugins/files/rpc.ts` (Decision 4: imports hidden for a paired device of platform `ios`, `android`, `web`), tests `apps/finisherd/test/plugin-file-rpc.test.ts`, `crates/fin/tests/plugin_file.rs`.
**From Task 1 (#934):** `kind:fileCommands` sits in `PENDING_FEATURES` (`features.rs`, so the manifest freeze admits its fields); this task moves it to `HOST_FEATURES`. File commands share the command namespace (Decision 1), so the host-side name history (`plugin_command_names`, `command_history`) takes their names here too. Import needs `project:read` as well as `project:write` (Task 1: it reads the held snapshot, Decision 5).
**Failing tests first:** `run_resolves_name_and_checks_args` (`PLUGIN_NOT_FOUND`, `PLUGIN_COMMAND_ARGS`), `list_shows_direction_and_types`, `publish_without_requires_is_feature_undeclared` (`PLUGIN_MANIFEST_INVALID {reason: featureUndeclared}`), `publish_refused_until_task_10` (a manifest requiring `field:fileCommands[].direction.publish` is `PLUGIN_HOST_API {missing: [field:fileCommands[].direction.publish]}`, the existing field-id mechanism; no new code or detail), `fin_plugin_file_import_export_round_trip`, `import_hidden_on_phone_and_web_clients` (`plugin.file.list` from an `ios`, `android` or `web` device omits import commands and keeps export; `plugin.file.run` of an import from one is `PLUGIN_NOT_FOUND`; a desktop device and a local `fin` see them), `exit_codes_parity`.
- [ ] Tests → FAIL; implement (scopes: import `project.write`, export `project.read`; both `jobs.submit`); `rtk pnpm regen`; → PASS. **Commit** `feat(plugins): file commands consumable with plugin.file.run`.

### Task 8: Agents, modes and diagnostics for file commands — tier: sonnet — B

**Depends on:** Task 7.
**Files:** `apps/finisherd/src/agent/job-policy.ts` (`plugin.file` needs `draft` or `auto`), `agent/command-of.ts` (registry name), `apps/finisherd/src/plugins/files/journal.ts`, `crates/fin-core/src/events/payloads/plugin_file.rs`, tests `apps/finisherd/test/agent-file-commands.test.ts`, `crates/fin-core/tests/events_plugin_file.rs`.
**Failing tests first:** `plan_session_file_command_mode_forbids`, `rule_matches_plugin_name_for_file_command`, `agent_import_names_workspace_file_only`, `agent_data_scrubbed` (M2), `journal_entry_has_no_file_names`, `events_off_builds_nothing`.
- [ ] Tests → FAIL; implement Decision 8 and the mode row; → PASS. **Commit** `feat(plugins): file commands for agents and diagnostics`.

### Task 9: The `file` profile, example, e2e and docs — tier: sonnet — B

**Depends on:** Task 8.
**Files:** `crates/fin-plugin-test/src/profiles/file.rs` (+ `lib.rs`), `examples/plugins/ts-tools/` (an SRT importer and a VTT exporter), `scripts/e2e/file-commands.mjs`, `docs/specs/2026-11-15-plugins-first-class-design.md` §3.11 "As built", its §3.1 Feature row, §9 (the `FILE_TYPE_REFUSED`, `FILE_INPUT_TOO_LARGE`, `FILE_OUTPUT_INVALID` rows), §6.4 (a file-commands row: Decided here's limits) and §11 (the pl §1.3/§4.2 amendment, `importers` replaced by `fileCommands`, marked applied with the commit; pl §1.3 and §4.2 edited to match).
**Failing tests first:** `file_profile_runs_import_on_fixture_snapshot`, `file_profile_flags_undeclared_output`, `example_passes_file_profile`; e2e: install the example, import an SRT as captions, export VTT, compare, an agent import from its workspace, a plan-mode refusal.
- [ ] Tests → FAIL; implement; `rtk pnpm e2e -- file-commands` → PASS. **Commit** `test(plugins): file profile, example and e2e`.

## Batch C: publish

### Task 10: Publish targets — tier: opus — C

**Depends on:** Task 9; **8G**: secret injection served by `net.fetch` (today `SECRET_MISSING`, `egress.ts:305`) and `Approvals.ask` accepting kind `plugin`. Last task of the file-command batches.
**Files:** `apps/finisherd/src/plugins/files/publish.ts`, `plugin.file.ts` (publish branch), `features.rs` (`field:fileCommands[].direction.publish` and `call:net.fetch.inBody` in `HOST_FEATURES`), `apps/finisherd/src/plugins/host/egress.ts` (or a new `egress-in-body.ts` beside it, `egress.ts` being 451 lines: the `{in}` body, streamed), `crates/fin-plugin-api/src/protocol/calls.rs` (`NetFetch.body` gains the `{in}` form; `export_schema.rs`, regenerated types), the SDKs' `net.fetch` helpers, `examples/plugins/ts-tools/` (a publish target against `fin-plugin-test`'s `fake_https`), tests `apps/finisherd/test/plugin-file-publish.test.ts`.
**Failing tests first:** `publish_input_must_be_under_exports`, `publish_streams_in_file_body` (a body of `{in: <name>}` larger than 768,000 bytes reaches `fake_https` byte for byte, streamed, within the publish budget; over it `EGRESS_TOO_LARGE`), `body_outside_in_refused` (`{in: "../x"}`, a link in `in/`, or a name not staged: `EGRESS_DENIED`, nothing sent), `in_body_requires_feature`, `agent_publish_always_asks_plugin_approval` (never remembered), `session_less_agent_publish_is_approval_required`, `secret_injected_never_seen_by_plugin`, `receipt_scrubbed_for_agents`, `publish_requires_feature_in_requires`, `egress_limits_apply`.
- [ ] Tests → FAIL; implement Decision 7; update §3.11 "As built"; → PASS. **Commit** `feat(plugins): file command publish targets`.

## Batch D: workflows, contract and runner (post-v1)

### Task 11: The `workflows` contribution and expression form — tier: opus — D

**Depends on:** Task 7.
**Files:** `crates/fin-plugin-api/src/{contribution.rs,manifest/workflows.rs,validate/workflows.rs,workflow/{mod,expr}.rs}`, `manifest/contributes.rs`, `crates/fin-errors/src/codes/plugins/workflows.rs` (`WORKFLOW_UNKNOWN`, `WORKFLOW_STEP_FAILED {step, code}`, `WORKFLOW_NOT_ENABLED {reason?}`, status `WORKFLOW_CHANGED {id}`), tests `crates/fin-plugin-api/tests/workflows.rs`.
**Failing tests first:** `workflow_parses_and_round_trips`, `at_most_32_steps`, `ref_to_later_step_refused`, `ref_to_undeclared_output_refused`, `expression_outside_closed_form_refused` (a string template, `$fn`, nesting beyond a comparison), `comparison_types_checked`, `step_naming_other_plugin_refused`, `content_pack_workflow_needs_kernel_steps_only`, `trigger_base_is_event_or_main` (default `event`; another value refused), `workflows_are_behaviour_changing` (never auto-updated, update shows the diff; with 8I's flag if landed, else beside `agent_facing`).
- [ ] Tests → FAIL; implement Decision 9 and the manifest `workflows: [{name, title, params, steps: [{run, args, on?: {fail: stop|continue}}], triggers?: [{event, match?, base?: event | main}]}]` (Decision 13); → PASS. **Commit** `feat(plugins): workflows contribution and expression form`.

### Task 12: Steps and their declared outputs — tier: opus — D

**Depends on:** Task 11.
**Files:** `crates/fin-plugin-api/src/workflow/steps.rs` (kernel output table), `manifest/contributes.rs` (`commands[].outputs`; `crates/fin-store/examples/export_schema.rs` and regenerated types for `CommandContribution.outputs`), `features.rs` (`field:commands[].outputs`, `DERIVED_FIELDS` + use test), `scripts/registries/` check that every kernel step is a server-side registry row, tests `crates/fin-plugin-api/tests/workflow_steps.rs`, `scripts/registries/workflow-steps.test.mjs`.
**Failing tests first:** `client_side_command_not_a_step` (a path-argument `fin` command), `file_command_not_a_step`, `kernel_outputs_are_typed_ids`, `plugin_output_pointer_must_name_id_kind`, `outputs_field_needs_requires`, `step_table_matches_registry`.
- [ ] Tests → FAIL; implement Decision 10; → PASS. **Commit** `feat(plugins): workflow steps and typed outputs`.

### Task 13: `workflow.run` for a principal — tier: opus — D

**Depends on:** Task 12.
**Files:** `apps/finisherd/src/workflows/{catalogue,run,runner}.ts`, `workflows/rpc.ts`, `packages/contracts/src/rpc/workflows.ts`, `plugins/host/wiring.ts`, `agent/command-of.ts` (`workflow:<id>/<name>`), tests `apps/finisherd/test/workflow-run.test.ts`.
**Fixture manifests:** `kind:workflows` is consumable only at Task 14, so the tests install their fixture packs through the cold rig's direct table write, as Tasks 4–6 do.
**Failing tests first:** `each_step_runs_as_caller_through_chain`, `plugin_workflow_steps_intersect_plugin_grants` (a plugin without `project:write` cannot write, kernel steps included), `only_server_resolved_ids_flow`, `unreachable_output_id_fails_step`, `ask_fails_step_for_sessionless_agent` (`WORKFLOW_STEP_FAILED {code: APPROVAL_REQUIRED}`), `on_fail_continue_records_and_goes_on`, `two_runs_per_project_then_busy`, `dry_run_plans_every_step`, `rule_matches_workflow_name`, `agent_run_is_within_its_rules`.
- [ ] Tests → FAIL; implement; `rtk pnpm regen`; → PASS. **Commit** `feat(workflows): workflow.run`.

### Task 14: Enablement and pins — tier: opus — D

**Depends on:** Task 13.
**Files:** `apps/finisherd/src/workflows/{enable,store,status}.ts`, two migrations `apps/finisherd/src/control/migrations/plugins/NNNN.ts` (the next free numbers at merge), `workflows/rpc.ts` (`workflow.enable|disable|list`), `server-rpc.ts` status line, `features.rs` (`kind:workflows`), tests `apps/finisherd/test/workflow-enable.test.ts`.
**Failing tests first:** `enable_is_human_only_and_audited`, `enable_pins_id_and_sha256`, `enable_shows_and_pins_trigger_base` (the enable answer lists each trigger's `base`; a changed `base` changes the `sha256`), `steps_and_kinds_read_from_pin`, `changed_content_stops_firing_with_workflow_changed`, `reenable_shows_difference`, `unknown_is_workflow_unknown`.
- [ ] Tests → FAIL; implement Decision 11; → PASS. **Commit** `feat(workflows): human enablement with content pins`.

## Batch E: automation

### Task 15: The `local:automation` credential — tier: opus — E

**Depends on:** Task 14.
**Files:** `apps/finisherd/src/workflows/credential.ts` (on `hooks/credential.ts`' pattern), `agent/job-policy.ts`, `agent/reach.ts` (if the chain needs the maker), tests `apps/finisherd/test/workflow-credential.test.ts`.
**Failing tests first:** `minted_by_local_automation_with_label`, `scopes_are_draft_minus_agent_run_cap_enabler`, `never_human_only_scope`, `branch_reach_is_run_branch_only`, `job_kinds_limited_to_pinned_steps` (`MODE_FORBIDS`), `revoked_at_run_end`, `start_sweep_ends_leftovers`, `enabler_lost_rights_refuses_run` (`WORKFLOW_NOT_ENABLED {reason: enabler}`).
- [ ] Tests → FAIL; implement Decision 12; → PASS. **Commit** `feat(workflows): automation credential`.

### Task 16: Triggers — tier: opus — E

**Depends on:** Task 15.
**Files:** `apps/finisherd/src/workflows/{triggers,base}.ts`, `hooks/wiring.ts` (subscribe; `engine.ts` at 582 is not edited), `hooks/jobs.ts` (56 lines: `JobDone`'s `branch?`), `crates/fin-errors/src/codes/plugins/workflows.rs` (`WORKFLOW_BASE_GONE {branch}`), tests `apps/finisherd/test/workflow-triggers.test.ts`.
**Failing tests first:** `unenabled_trigger_ignored`, `binds_only_server_resolved_ids`, `payload_text_never_reaches_args`, `run_writes_to_new_branch_never_main_or_protected`, `once_a_minute_per_trigger_and_project`, `workflow_never_triggers_workflow` (events whose principal the automation maker minted fire nothing), `hooks_run_for_automation_principal` (hooks default to `principals: agent`), `library_stage_is_jobdone_of_library_kind` (a trigger `{event: JobDone, match: {kind: media.proxy}}` fires on that kind's `JobDone`, matched on the job's server-resolved kind id, never payload text), `audited_with_enabledBy`; the base (Decision 13): `base_is_event_branch_else_main`, `base_main_option_ignores_event_branch`, `base_pinned_to_event_revision` (a commit to the event's branch after the event is not in the run branch), `base_reach_checked_at_run_time` (the enabler loses read reach on the base: `WORKFLOW_NOT_ENABLED {reason: baseReach}`, no branch made), `base_and_provenance_recorded_on_run_branch` (creation record and run row hold `{branch, rev, from, event}`), `run_branch_trusted_no_more_than_base` (a protected or agent-made base's marks carry over), `run_branch_never_auto_merged`, `base_gone_refuses_run` (`WORKFLOW_BASE_GONE {branch}`), `jobdone_payload_carries_read_branch` (a render's `JobDone` has `branch: {name, rev}` from the held snapshot; a `media.proxy` job's has none; params never set it).
- [ ] Tests → FAIL; implement (events `JobDone`, `BranchReady`, `PostRender` of `HookEvent`, `protocol/hook.rs:36–49`; "a library stage finishing" is a `JobDone` whose job is a library ingest kind (`media.probe`, `media.proxy`, `media.thumbs`, `media.waveform`, …), matched by `match.kind` against the job's server-resolved kind; the run's branch `workflow/<name>/<runId>` from Decision 13's base); → PASS. **Commit** `feat(workflows): human-enabled triggers`.

### Task 17: The `workflow` profile, `fin workflow`, e2e and docs — tier: sonnet — E

**Depends on:** Task 16.
**Files:** `crates/fin-plugin-test/src/profiles/workflow.rs`, `crates/fin/src/{commands/workflow.rs,registry/workflow.rs}`, `examples/plugins/ts-tools/` (a content workflow), `scripts/e2e/workflows.mjs`, fc §3.9 "As built".
**Failing tests first:** `profile_flags_unknown_command`, `profile_flags_open_expression`, `profile_dry_runs_on_fixture`, `fin_workflow_ls_run_enable`; e2e: enable a `JobDone` workflow, render, see the run on its own branch, change the pack, see `WORKFLOW_CHANGED`.
- [ ] Tests → FAIL; implement; `rtk pnpm e2e -- workflows` → PASS. **Commit** `test(workflows): workflow profile, CLI and e2e`.

## Batch F: menus

### Task 18: Workflows in menus and the palette — tier: sonnet — F

**Depends on:** Task 17; **8K**'s menu and keybinding resolver and `plugin.ui.contributions`.
**Files:** 8K's resolver module (an entry naming `workflow:<id>/<name>`), `workflows/catalogue.ts`, tests beside 8K's resolver tests.
**Failing tests first:** `menu_entry_names_workflow`, `unknown_workflow_entry_refused_at_install`, `ui_only_audience_cannot_reach_workflow_writes` (U7: a workflow stays agent-callable), `palette_lists_enabled_workflows`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(workflows): workflows in menus`.

## Decided here (2026-11-28)

Implementation choices inside fc §3.9, §3.11 and §6.4, taken as recommended:

- **Media types:** a closed host table with extensions, grown by host feature ids (checks are predictable and nothing is sniffed).
- **File command limits** (starting values, confirmed by Task 9's measurements like every §6.4 number): import input 2 GiB, export 16 files and 1 GiB together, timeout 600 s by default and 3,600 s at most, receipt 4 KiB, `input.name` `[A-Za-z0-9._-]{1,128}`.
- **Publish body:** `net.fetch` takes `body: {in: "<name>"}`, a file of the job's own `in/` streamed by the broker, in a `plugin.file` job of direction `publish` only (feature `call:net.fetch.inBody`); budget 2 GiB a request (the publish input's cap; at most one such body in flight per job), the inline body staying 768,000 bytes. Import and export jobs get no egress.
- **The `plugin.file` job kind** is one kind for the three directions, `plugin.file` v1 (Decision 3).
- **The automation credential's job kinds** live in the run's row, checked by `job-policy.ts` for the `local:automation` maker; the credential format does not change.

## Owner and judge answers (2026-11-28)

1. **Import from a remote client** (owner): no job-only upload RPC. A remote client uploads through remote ingest (arch §20's chunked resumable upload into a project's `sources/`, planned in `docs/superpowers/plans/2026-11-28-remote-ingest.md`), then imports by the server-side location. Import file commands are hidden on phone and web clients until remote ingest lands (Decision 4; Task 7's `import_hidden_on_phone_and_web_clients`).
2. **A triggered run's base branch** (Fable judge, option a): the event's branch when it has one, else `main`, with an optional per-trigger `base: event | main` shown at enable time and pinned with the workflow; the base pinned to the event's revision, the enabler's read reach on it checked at run time, base and provenance recorded on the run branch, the run branch trusted no more than its base and never auto-merged, a gone base refusing the run (`WORKFLOW_BASE_GONE`), and `JobDone`'s payload carrying the branch the job read (Decision 13; Tasks 11, 14, 16).

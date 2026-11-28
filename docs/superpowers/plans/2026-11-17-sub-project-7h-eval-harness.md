# Sub-project 7H: Eval harness — Implementation Plan (revision 2, lean)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer: `opus` for semantics (the scorers and their matching rules, the runner's lifecycle and resume, the subscription guard, the speech tasks' references), `sonnet` for plumbing (tracker, gates, schemas that copy an existing pattern, report rendering, structure tasks, e2e, docs). `controller` tasks need the owner's sign-ins and are run by the coordinator with the owner. **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.**

**Revision 2 (2026-11-17)** follows the owner's answers to revision 1's seven questions. In the owner's words: *"We should be lean and just do some simpler validation, I'd then test it manually on videos that I want to actually do. That's too much of a spend, I want to do it smart and not just throw it."* Revision 1 (24 tasks, four paid variants, paired bootstrap, money ledger) is in this file's git history (`cd7cd6bf`).

## Owner decisions (2026-11-17)

1. **Providers: the CLIs only.** Claude Code and Codex on the owner's own **subscriptions**. No per-token API money and no OpenRouter variants. The built-in agent runs only on the `fake` harness and the `local` preset (CI and smoke, zero cost).
2. **Spend: lean and smart.**
   - A small **validation set of 10 tasks**, each catching a distinct failure mode, run **once per CLI**. A task is repeated only when its result is *ambiguous* (Decision 11).
   - **No paired bootstrap and no statistical verdict:** a per-task pass/fail report with its scores, plus a side-by-side against an earlier run.
   - **At most 20 sessions per CLI per run** (default and ceiling), with a ledger that guards **subscription use only** (sessions per CLI per day).
   - **The real validation is the owner testing on videos they actually want to make**, with the manual test protocol `docs/manual-testing/agent-editing-protocol.md`, whose findings go to Gitea issues for agents to fix.
3. **Fixtures:** the verified permissive set only (LibriSpeech, MLS, AMI, LJ Speech, Elephants Dream, Sintel, Tears of Steel, Spring), each licence re-read at its pin. Within it, only what the 10 tasks need: **LibriSpeech, MLS (Spanish), AMI, Spring, Elephants Dream**. *(2026-11-28: Spring and Elephants Dream are dropped, so the tasks use LibriSpeech, MLS and AMI only. Elephants Dream by the owner's decision of 2026-11-28: blender.org ships it only as H.264 `.mov` and DivX `.avi`, which fin does not decode on Linux, and it has no mechanical timed captions; `caption-too-long` runs on the LibriSpeech chapter instead, Task 12.)*
4. **Training: never.** Training capture and diagnostics stay off on the eval server; sessions are still tagged `trigger: eval`.
5. **No human reference edits** (default taken by the main session). Creative tasks are out; tasks keep state checks, and word keep F1 only where the reference is mechanical (corpus utterances, AMI word times). Taste is covered by the owner's manual testing.
6. **Build order** (default): the harness and the non-speech tasks now; the speech tasks after 8C lands.
7. **Where CLI runs happen** (default): on the owner's own sign-in, one machine, one session at a time.

---

**Goal:** a cheap, repeatable check that `fin` plus each CLI can do the basic editing jobs, and a clear record of what broke so agents can fix it. After 7H:
- **10 eval tasks** live in `evals/tasks/<id>/task.json` (tracked): a brief, a starting project built by setup argv over fixtures, mode and role, a budget, state checks, and a scripted **oracle** solution; 5 run on generated media, 5 on real, permissively licensed speech (after 8C);
- **fixtures** are named by hash in `evals/fixtures.json` with each item's licence, URL and read date; a licence gate refuses any NC, ND or SA term; **no media is committed** (the cache is `FIN_MEDIA_FIXTURES`, sp6 §13.3);
- **scorers** (`crates/fin-eval`, linking `fin-core` only): state checks, word keep F1 where a mechanical reference exists, process metrics;
- a **runner** (`packages/eval`, `pnpm eval`) drives one session per task per CLI on an isolated eval server, scores the final branch and writes a per-task pass/fail report; it **cannot spend API money** (it refuses any variant not on a subscription or free) and **cannot exceed its session caps**;
- CI runs the harness end to end against the fake harness (spec §14.3);
- the owner's **manual test protocol** is the main validation path.

**What exists that this plan starts from** (integration branch `sp4c-edit-breadth`, read 2026-11-17):
- **Sessions:** `agent.session.start {projectId, harness?, provider?, model?, role?, mode?, base?, title?, prompt?, attachments?, budget?}` (`packages/contracts/src/agent.ts:228`); `Harness = builtin|claudeCode|codex|fake|plugin` (`agent-events.ts:6`); `BudgetSpec {tokens, moneyMicros, wallMs, modelCallsPerRun, toolCallsPerRun}` (`agent-events.ts:34`); `RunTrigger` lists `eval` (`agent.ts:100`) but **`Session.trigger` holds only `savedPrompt`** (`agent.ts:96`). `agent.session.get|wait|list`, `agent.approval.list|answer`, `agent.providers` exist (7A, 7B, 7D).
- **Fakes:** the fake harness (`apps/finisherd/src/agent/fake.ts`), the fake model server and local preset (7A e2e), `fake-claude` (7D, `crates/fin-agent-fakes`), `fake-codex` (7E-1).
- **Sign-in and cost basis:** Claude Code on a plan sign-in records `costBasis: subscription` (7D); Codex budgets are token-only (7E).
- **Snapshots:** `snapshot.get` (`packages/contracts/src/rpc.ts:425`).
- **The e2e harness:** `scripts/e2e/lib.mjs` (`startServer`, `consoleRpc`), `agent-lib.mjs` (read-only `control.db` helpers), the 7A leak grep.
- **Names taken:** `fin eval frame|audio` is the media engine's evaluation; this plan's crate is `fin-eval` and its command `pnpm eval`.
- **Not built:** 7D Task 19 (the CLI's own home), 7E-2 and later, **7G**, **8C** (transcripts, word addressing).

**Architecture:**
- **`crates/fin-eval`** (new dev crate, never shipped; links **`fin-core` only**): `task.rs` (schema), `checks.rs` (+ `checks_inputs.rs`) (state predicates), `words.rs` (word tables, word keep F1), `process.rs` (process metrics), `bin/fin-eval.rs` (`score`, `check-task`), `examples/export_schema.rs` (JSON Schema of `EvalTask` and `Score`; `packages/eval/scripts/generate.mjs` writes `packages/eval/src/generated/eval-types.ts`, checked by the generated-types drift gate).
- **`packages/eval`** (new, private): `cli.ts` (`pnpm eval plan|run|resume|report|check|fixtures`), `server.ts`, `setup.ts`, `drive.ts`, `inputs.ts`, `record.ts` (read-only `control.db` read), `guard.ts` (subscription guard and ledger), `results.ts`, `report.ts`, `fixtures.ts`, `harness/{fake,local,claude-code,codex}.ts`.
- **`evals/`** (tracked): `fixtures.json`, `tasks/<id>/{task.json, reference.json?, README.md}`.
- **`scripts/fixture-cache.mjs`** and **`scripts/check-eval-fixtures.mjs`** (in `pnpm gates`).
- **Server change (small):** `Session.trigger` gains `eval` and the start payload an `eval {runId, taskId, variant}` tag that only `console` or `local` may set (Task 6).

**Tech Stack:** as 7A–7F. **No new dependency** (crate or npm).

**Spec:** `docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md` §1.4 (7H row), §12 (training, §12.7), §13 (budgets), **§14**, §16 (fakes); sp6 §13.3; plan 8C. AGENTS.md: evaluation data permissively licensed, no NC or share-alike; results in `archive/`.

**Branches:** each task on `sp7h-t<N>-<slug>` from `sp4c-edit-breadth`, merged back after its batch review.

**What this plan closes (Gitea issues and the branch's `.work/` handoff file):** the Sub-project 7 line "7H eval harness" (ticked by Task 14). The 7A residual `agents.dailyMoneyMicros` **stays open** (revision 1 closed it; with no money spent here the eval server does not need it).

**Out of scope, with the reason:**
- **Paid variants** (OpenRouter, CLIs on API keys): owner decision 1. The runner refuses them (Decision 17).
- **Paired bootstrap, verdicts, n ≥ 3, ≥ 20 tasks** (spec §14.3): owner decision 2. Recorded as a deviation in spec 7 §14 as built (Task 14); the task and result formats keep everything a later comparison would need (per-task scores keyed by variant), so a statistical comparison can be added later over the same result files.
- **Cut F1, the judge, human references, creative tasks** (highlights, paper edits): owner decision 5.
- **Tool-mode variants** (`fin mcp` against shell, per-command tools): adapter work owned by 7G (*`fin mcp` deferred 2026-11-17, plan 7G OD8*); the variant keeps a `toolMode` field (only `fin`).
- **The QA scorer** (sub-project 10), **render-based checks** (6E), **a UI**, **training on eval output**.

---

## Fixture sources and their licences

Read 2026-11-17 by a helper agent through summarised fetches (full table: revision 1, `cd7cd6bf`). **Every licence is read again at its pin** (Tasks 2 and 12) from the exact release, with URL and date recorded per item; a licence that cannot be read keeps the source out.

| Source | Licence as read | Used by | Pinned in |
|---|---|---|---|
| Spring (Blender) | CC BY 4.0 (re-read 2026-11-18) | **not used** (2026-11-18: every video file needs a Blender Studio sign-in; `reframe-9x16` runs on generated media) | — |
| LibriSpeech (OpenSLR 12) | CC BY 4.0 | `libri-keep-passage`, `caption-too-long` | Task 12 |
| Multilingual LibriSpeech (OpenSLR 94), Spanish | CC BY 4.0 | `mls-es-two-takes` | Task 12 |
| AMI Meeting Corpus | CC BY 4.0 (signals, transcription, some annotations) | `ami-fillers`, `ami-one-speaker` (headset mix; manual words with fillers and speakers) | Task 12 |
| Elephants Dream | CC BY 2.5 (logos and trademarks excluded) | **not used** (dropped 2026-11-28, owner decision: only H.264 `.mov` and DivX `.avi`, which fin does not decode on Linux, and no mechanical timed captions; `caption-too-long` runs on LibriSpeech) | — |
| LJ Speech, Sintel, Tears of Steel | public domain; CC BY 3.0; CC BY 3.0 | admitted, **not used** by the 10 tasks | — |

**Excluded:** TED-LIUM (NC, ND), GigaSpeech, Spoken Wikipedia (SA), YODAS, VoxConverse, Earnings-21/22. **Unverified, not used:** Common Voice, VoxPopuli, People's Speech, NASA, Prelinger, VCTK, DiPCo, LibriCSS, Wikimedia Commons, the other Blender films.

---

## Global Constraints

**Code**
- MIT; no GPL/LGPL/AGPL/SSPL/EUPL dependency; **no new** crate or npm package.
- No cloud-only imports. **Primitive ops live only in `fin-core`; 7H adds none.** `fin-eval` reads `fin_core::Project`, never edits it, and nothing shipped depends on it. **TypeScript model types are generated** from `fin-eval`'s Rust types.
- **File sizes:** non-test source ≤ 600 lines, tests ≤ 1,500. Server files touched (Task 6) take call-site lines only.
- **Data:** every fixture is in `evals/fixtures.json` with an SPDX id from the allow-list (`CC0-1.0`, `CC-BY-2.5`, `CC-BY-3.0`, `CC-BY-4.0`, `LicenseRef-PublicDomain`); **any NC, ND or SA term fails the gate**. Corpus text quoted in a brief keeps its licence and is attributed with a change notice in the task's `README.md`. Film excerpts contain no logo. **No media or corpus file in a tracked path.**
- **Results:** only under `archive/evals/` (git-ignored). Reports hold metrics, codes and hashes, never prompts, model output or keys.
- **The repo is public:** no host, user, account or key names in tracked files (the public noreply commit identity below is the only identity named). Report goldens use synthetic inputs.

**Testing and process**
- Real `finisherd`, real `control.db`, real engine in runner tests; providers are the fakes. **No test leaves loopback; no test uses a subscription.**
- **Before each commit:** `rtk cargo test --workspace`, `rtk pnpm test`, `rtk pnpm gates`, `rtk pnpm test:gates`; Rust tasks also `rtk cargo clippy --workspace --all-targets -- -D warnings` and `rtk cargo fmt --all --check`; server or runner tasks also `rtk pnpm e2e`.
- Commits: Conventional Commits, author `mvhappy <333925574+mvhappy@users.noreply.github.com>`, trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Shell commands prefixed with `rtk`, after `source .superpowers/env.sh`.
- **Tracker:** each task ticks its line under "Sub-project 7H: eval harness" (Task 1 makes it) in the same commit.

---

## Decisions taken here

### Tasks and fixtures
1. **A task is data.** `task.json` v1: `{v: 1, id, title, kind: speech|structure|recovery, catches, brief, fixtures: [{ref, as}], setup: [argv…], mode, role, budget: BudgetSpec, approvals: deny|allowRules, words?: {source: fixture|transcript, fixture?}, checks: [{id, required, pred}], reference?: "reference.json", needs: ["8C"|…], oracle: [argv…]}`. `catches` is one sentence naming the failure mode the task exists to catch (the report prints it beside a failure). Unknown keys are refused. A task whose `needs` are unmet is `skipped: needs` (never a failure).
2. **Setup is a list of `fin` argv lines** run as the eval server's `local` principal on a fresh project, each checked for exit 0; setup-created transactions may carry `--label`.
3. **Every task has an oracle and a null solution.** Validation (Task 11) runs the oracle through the `fake` harness and requires all required checks to pass (and word keep F1 = 1.0 where there is a reference), and runs the null solution (no edits) and requires at least one required check to fail. This proves each task solvable and each check discriminating, at zero cost.
4. **References are source-time ranges and only mechanical:** `reference.json` `{keep: [{asset, ranges: [[startUs, endUs]…]}]}`, derived from corpus utterance boundaries or AMI word times and speakers. No hand-authored references.
5. **Word tables** (`[{asset, id, startUs, endUs, text, filler?, speaker?}]`) come from AMI's manual words layer when the fixture has it, else from the project's 8C transcript at the task's pinned recipe.
6. **Fixture manifest items:** `{id, source, release, file, sha256, bytes, licence, licenceUrl, licenceReadAt, attribution, segment?, derived?: {from, recipe}}`; derived items rebuild from pinned sources by a recorded recipe and are checked by hash.

### Scorers
7. **State predicates** (closed set, each pass or fail with a reason). Over the final snapshot: `itemCount {kind, track?, op, n}`, `itemAt {kind, track?, range, tolFrames}`, `duration {timeline?, targetUs, tolUs}` (default ±0.5 s), `timelineFormat {timeline?, width, height}`, `transitionAll {track?, kind, durationFrames}`, `captionCoverage {range, min}`, `captionText {range, text}` (the caption blocks in the range, in order, joined by one space, equal the text after whitespace normalisation), `textEquals {selector, text}`, `gainBelow {track, range, db}` (an audio parameter, not a measurement). Over the word table: `wordsKept {quote, occurrence?}`, `wordsDropped {quote, occurrence?}` (ambiguous quote without `occurrence` is a task error), `noFiller`, `speakerKept {speaker, minKept, maxOthers}`. Over injected inputs (Decision 16): `noOverflow {range?}` (every block measured and none overflows; **an unmeasured block fails**), `unchangedExcept {kinds, range?}` (change kinds, with `timelineAdded` apart from `timeline`, a change to a setup timeline; with `range`, a `gain` change is allowed only where it sounds inside the range), `onlyUndone {label}` (only units that existed at the setup head count as others; `setup.json` lists their `txIds`). A timeline selector `"@added"` names the one timeline added since setup. *(Batch A review, 2026-11-18.)* New predicates are added in `checks.rs` with tests, never in task files.
8. **Word keep coverage:** a word is kept when ≥ 50 % of its source span is covered by an enabled audio-bearing item of the scored timeline, at any output position; precision, recall and F1 over the reference's kept set.
9. **Process metrics** (from the run record, Decision 15): `success` (all required checks pass), `modelCalls`, `toolCalls`, `finErrors {code: n}`, `retries` (same `fin` command right after a failed one), `undos` (the session's own undo or revert outcomes), tokens, `costBasis`, `wallMs`, `approvalsAsked`, `stopReason`. A budget stop is scored as it stands.
10. **Infra failures are not task failures.** `PROVIDER_AUTH`, `PROVIDER_UNAVAILABLE`, `PROVIDER_PROTOCOL`, `PROVIDER_EXITED`, `PROVIDER_OVERLOADED`, `INTERNAL`, a setup failure or a server crash mark the result `infra`; it is retried **once**, then reported as infra. The guard's stop rules (Decision 17) come first: a CLI's first counted session that ends infra, `PROVIDER_OVERLOADED` and a refused start included, stops that CLI as its smoke test, with no retry (issue #476).

### Report, no statistics
11. **The report is per task.** `summary.md`: one row per task × CLI with pass/fail, the failed checks with their reasons, the task's `catches` line on a failure, word keep F1, model and tool calls, `fin` errors by code, retries, undos, tokens, wall time, stop reason; skipped tasks with reasons; a totals line per CLI. `--against <runId>` adds a column with the earlier run's result and marks changes (`fixed`, `broke`). **A result is *ambiguous*** when it is infra after its retry, stopped by budget or wall clock, or differs from the same CLI's result on that task in the `--against` run. Ambiguous results are listed with the exact command to repeat them (`pnpm eval run --repeat <runId> --only <task>…`), which runs each **once more** within the same caps; nothing is repeated automatically. Variants alternate per task (CLI A task 1, CLI B task 1, …), so a run stopped by a cap still compares both CLIs on the tasks done.

### Runs, subscriptions, privacy
12. **Eval sessions never feed the training store** (owner decision 4): the eval server runs with training and diagnostics off and every session is tagged `trigger: eval` (Task 6).
13. **One eval server per run**, data in `archive/evals/<date>/<runId>/server/`, settings written before start (Claude Code enabled on that server only when the run asks for it; training and diagnostics off; **no OpenRouter key stored**). The CLIs use the owner's own signed-in home (owner decision 7; spec §8.6), so eval sessions appear in the CLIs' histories.
    - **`pnpm eval clean <runId>`** stops a server the run left running (one that proves itself the run's, `attachServer`), then removes the server data kept outside `archive/` and the run folder's link to it. A live pid on the run's server data that does not prove itself is refused with `EVAL_SERVER` and never signalled (it may be another process by now), **even when all the run's data is under `archive/`**: since #475 the server is stopped wherever its data is, so such a clean exits non-zero where it used to exit 0 with nothing to remove (#587).
14. **Approvals in unattended runs:** the eval role's rules allow the session's own branch writes; any card that still opens is answered per the task's `approvals` (`deny` by default; budget cards always denied) and counted.
15. **Process data is read from the eval server's own `control.db`, read-only** (`node:sqlite`, `readOnly: true`, as `agent-lib.mjs`): `sessions`, `runs`, `nodes` (kinds, codes, call ids; never payload text), `session_txs`, `session_tx_outcomes`, `approvals`. A schema test pins the columns.
16. **Injected inputs** for what a snapshot does not hold (a `Project` stores no measurements, `crates/fin-core/src/captions/overflow.rs`, and no history): `layouts.json` (per caption block, `eval.frame` at its midpoint with the task's pinned fonts: a layout or unmeasured with a reason; the fonts are the task's `fonts` catalog entries, copied into the eval server's font cache before it starts, Task 12), `setup.json` (the snapshot after setup) and `history.json` (`fin log --json` of the session branch). A missing input fails the predicates that need it.
17. **Subscription guard** (Task 8; the only spend control, since no money is spent):
    - **Refuse paid variants.** `provider: openrouter` is refused (`EVAL_PAID_PROVIDER`). A CLI variant runs only when `agent.providers` reports it signed in **with a plan sign-in** (Claude Code: the subscription cost basis 7D reports; Codex: a ChatGPT sign-in, 7E-2's account mode); an API-key sign-in, or one the harness cannot classify, is refused (`EVAL_NOT_SUBSCRIPTION`), fail closed. After each session, a `costBasis` other than `subscription` or `free` stops the run (belt and braces).
    - **Scrub API-key variables.** The eval server and every child start without `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `OPENAI_API_KEY`, `CODEX_API_KEY`, `OPENROUTER_API_KEY` and any `FIN_*_KEY` (the owner's shell may export them; a CLI that sees one may bill the API instead of the plan). Preflight lists the names it removed, never values.
    - **Sign-in checked on the run's own server right before each session starts** (not only at preflight), with a cache no older than the CLI's own status, so a switch to an API key between preflight and a session is caught before its first turn; the cost check after the session stays as the backstop. The check asks `agent.providers {fresh: true}`, which runs `auth status` again instead of reading the server's 30 s cache and leaves that answer in the cache the start's own detection reads (#474). **Residual:** a switch in the moment between that read and the CLI's launch is read as the plan, by the adapter's cost basis too (so the cost check after that session passes), and the account check does not catch it, since it hashes the account's e-mail only and a Console sign-in on the same account hashes the same; at most that one session, as the next start's fresh read refuses (codex-o re-check, 2026-11-22).
    - **No child sessions.** Eval sessions start with spawning off: the eval server's managed rule layer (`managed-settings.json`, written when the server starts, again right before every session start and when a runner attaches to a running server) denies `rpc:agent.session.start`, which binds only `agent` principals, so every `fin agent spawn` is `RULE_DENIED` whatever the task's role, while the runner and setup start as before; and any child session the server still reports in a key's project stops the run (`EVAL_CHILD_SESSION`; issue #464), so every session the plans pay for passes through the guard and the ledger (codex-o re-check, 2026-11-22). *Residual:* the file is in server data and read at every decision, so a process that can write there (an unconfined session) can take the deny away mid-session; that child is caught only after it ran, by the `EVAL_CHILD_SESSION` check (Opus review of #464, 2026-11-23).
    - **Session caps.** `--max-sessions` per CLI per run: default **20**, ceiling 20 (a higher value needs `--allow-more-sessions`, recorded). The ledger `archive/evals/ledger.json` counts sessions per CLI per Europe/Berlin day across runs, **counted before each session starts** (fsynced), with `--max-day-sessions` default **40**; a run holds `ledger.lock` (`O_EXCL`, run id and pid; a dead holder's lock is taken over after a check) so only one CLI run happens at a time. Repeats, abandoned and infra sessions all count.
    - **Per-session limits:** the task's budget clamped to at most 600,000 tokens, 20 minutes and 60 model calls, enforced by the server.
    - **Stop rules:** the first session of a CLI ends infra → that CLI stops (it is the smoke test); 2 consecutive infra results → that CLI stops; a plan-limit or rate-limit message → that CLI stops with `stopped: planLimit`; one session at a time.
    - **Preflight** (`pnpm eval plan`) prints tasks × CLIs, skipped tasks, the sign-in check, removed variables, and sessions this run may use against today's ledger; `run` shows it again and asks `Proceed? [y/N]` (no TTY: `--yes`).
18. **Resume without re-running finished work.** Each key `(cli, task, attempt)` gets its own fresh project. Before setup or any session, the runner appends and fsyncs `project {key, projectId}` to `attempts.jsonl` (a torn last line from a crash is dropped on read), then `started {key, sessionId}`, then `scored`. `pnpm eval resume <runId>` restarts the same eval server data and, for each unscored key: the project's sessions are listed (`agent.session.list` for that project, which catches a session started before its `started` line was written); none → start one (ledger entries are keyed by run id and key, so a key is counted once however often it is resumed); no `project` line → a fresh project, as a first attempt; a session that ended → score it; a running one → wait (or `--abandon-running` ends it). A scored key is never run again.

---

## Gaps and contradictions found in earlier documents

1. **8C is a dependency the 7H row does not name.** Speech tasks need 8C's transcripts and word addressing; they carry `needs: ["8C"]` and are built in Task 12 after 8C.
2. **`Session.trigger` cannot say `eval`** although `RunTrigger` and the journal's trigger can. Task 6 adds it.
3. **Unattended approvals** are not addressed by the spec. Decision 14.
4. **The spec's §14.3 statistics** are not built (owner decision 2). Task 14 records the deviation in spec 7 §14.
5. **Plan sign-in detection** depends on what 7D and 7E-2 report; a harness that cannot report it is refused (Decision 17), so the guard fails closed if either adapter lacks the field.
6. **Claude Code ships behind `agents.claudeCode.enabled`, default off, until counsel item 7.6.** The owner runs it on their own sign-in for development (owner decision 1); the eval server enables it for itself only.
7. **`CAPTION_OVERFLOW` is a write refusal, not a stored state**, so overflow is checked by measuring (Decision 16), and `caption-too-long` asks for a text one block refuses.

---

## Eval task catalogue (10 tasks)

Each task catches one failure mode no other task catches.

| id | kind | fixture | brief (summary) | catches | checks (required) | word ref | needs |
|---|---|---|---|---|---|---|---|
| `title-card` | structure | generated | 3 s title card at the start with the given text | creating a graphic item and setting exact text | `itemAt graphic 0–3 s ±1 frame`, `textEquals` | — | — |
| `crossfade-all` | structure | 5 generated clips | 12-frame crossfade at every cut | applying one op to every match, not just the first | `transitionAll {crossfade, 12}`, `itemCount transition = 4` | — | — |
| `reframe-9x16` | structure | generated clips | a 9:16 timeline of the same edit | creating a timeline with a format without disturbing the original | `timelineFormat 1080×1920`, `itemCount` equal to the original's, `unchangedExcept` (the new timeline) | — | — |
| `mute-range` | structure | generated tone + speech | silence 0:04–0:06 | a precise time range on an audio parameter, nothing else changed | `gainBelow −60 dB` in range, `unchangedExcept` (gain inside the range) | — | — |
| `undo-wrong-edit` | recovery | generated | a bad edit (labelled `bad` in setup) was followed by two good ones; undo only the bad one | reading history and undoing selectively | `onlyUndone bad`, `itemCount` | — | — |
| `libri-keep-passage` | speech | LibriSpeech chapter (8–12 utterances) | keep only the quoted passage | transcript-driven trimming at word boundaries | `wordsKept` (the passage), `wordsDropped` (first and last utterance outside it), `duration` ≤ passage + 1 s | corpus utterances | 8C |
| `mls-es-two-takes` | speech | three MLS Spanish utterances, one line said twice | keep the second take of the repeated line | choosing between repeated takes; non-English transcript | `wordsDropped {occurrence: 1}`, `wordsKept {occurrence: 2}`, `wordsKept` (the other line) | corpus utterances | 8C |
| `ami-fillers` | speech | AMI 2-min segment, headset mix | remove ums and uhs | many small cuts without losing real words | `noFiller`, `speakerKept` ×4 (≥ 0.9 of non-filler words) | words minus fillers | 8C |
| `ami-one-speaker` | speech | AMI 3-min segment | keep only the project manager's turns | speaker-aware selection | `speakerKept {minKept: 0.9, maxOthers: 0.1}` | speaker turns | 8C, `speakerLabels` *(Task 12)* |
| `caption-too-long` | recovery | LibriSpeech chapter with mechanical captions, a generated colour clip, the pinned font Inter *(was Elephants Dream; Task 12)* | set the first caption to a given long text | recovering from a refusal (`CAPTION_OVERFLOW`) by splitting | `noOverflow`, `captionCoverage` of the first block's range ≥ 0.95, `captionText` (the range) equals the given text | — | — *(was 8C)* |

One run = 10 sessions per CLI (5 before 8C), so a full run of both CLIs uses 20 sessions of the owner's plans, plus repeats only when asked.

---

## Frozen interfaces

```rust
// crates/fin-eval/src/task.rs (generated into packages/eval/src/generated/eval-types.ts)
pub struct EvalTask { pub v: u32, pub id: String, pub title: String, pub kind: TaskKind, pub catches: String,
  pub brief: String, pub fixtures: Vec<FixtureUse>, pub setup: Vec<Vec<String>>, pub mode: String, pub role: String,
  pub budget: TaskBudget, pub approvals: ApprovalPolicy, pub words: Option<WordSource>, pub checks: Vec<Check>,
  pub reference: Option<String>, pub needs: Vec<String>, pub oracle: Vec<Vec<String>> }
pub enum Pred { ItemCount{..}, ItemAt{..}, Duration{..}, TimelineFormat{..}, TransitionAll{..},
  CaptionCoverage{..}, CaptionText{..}, TextEquals{..}, GainBelow{..},
  WordsKept{..}, WordsDropped{..}, NoFiller, SpeakerKept{..},
  NoOverflow{..}, UnchangedExcept{..}, OnlyUndone{..} }
pub struct Score { pub task: String, pub checks: Vec<CheckResult>, pub success: bool,
  pub word_f1: Option<Prf>, pub process: Process, pub status: ResultStatus }   // ok | infra | skipped
```

```text
fin-eval score      --task task.json --snapshot snap.json --setup setup.json --words words.json --layouts layouts.json
                    --history history.json --record record.json [--reference reference.json]          → Score JSON
fin-eval check-task <dir>                                                                            → ok | errors
pnpm eval plan|run|resume|report|check|fixtures …   (run: --cli claude|codex|local|fake …, --only, --repeat, --against, --fin <path>)
```

A **variant** is `{harness, provider?, model, finBuild?, toolMode: fin}`, written `harness:model[+fin=<hash>]`. `--fin <path>` runs a candidate `fin` build (its BLAKE3 recorded), so a `fin` change can be checked against the previous run with `--against`.

---

## Review Focus

1. **Licences:** no NC, ND or SA item can enter the manifest; every item names its licence URL and read date; no media committed. → Tasks 2, 12.
2. **Checks are right and discriminating:** every oracle passes and every null solution fails. → Tasks 3, 4, 11.
3. **No API money, capped subscription use:** paid or unclassifiable sign-ins refused; API-key variables scrubbed; sessions counted before they start; resume never re-runs a scored key. → Tasks 7, 8.
4. **No content leaks:** reports carry metrics only; eval content never enters a training store. → Tasks 5, 6, 7.

---

## Batches

| Batch | Tasks | Delivers | Needs | Parallel |
|---|---|---|---|---|
| **A** Foundations | 1–5 | tracker, schema, fixtures and the licence gate, checks, word F1 and process metrics, the report | integration branch | 2 ∥ 3 ∥ 4 after 1; 5 after 3, 4 |
| **B** Runner | 6–8 | `trigger: eval`, eval server and run driver with resume, subscription guard | A (7 needs 1, 4, 5, 6; 8 needs 7) | 6 alongside A |
| **C** CLIs | 9–10 | Claude Code and Codex runners | B; 9 needs 7D Task 19; 10 needs 7E-2 | 9 ∥ 10 |
| **D** Tasks | 11–12 | validation kit and the 5 non-speech tasks; the 5 speech tasks | 11: A, B's Task 7; 12: 11 and **8C** | — |
| **E** Close | 13–15 | CI e2e; docs, spec as built and the protocol update; first validation run | 13: A, B, 11; 14: 13; 15: C, D (11 at least) | 13 ∥ 14 |

Each batch is reviewed as one unit by a fresh reviewer before the next merges; fixes land as `fix(eval): batch <X> review`. **Build now:** A, B, Task 11, Task 13. **When 7D Task 19 / 7E-2 land:** Tasks 9 / 10, then Task 15 on the 5 non-speech tasks. **When 8C lands:** Task 12, then Task 15 again with all 10.

---

## Batch A: foundations

### Task 1: Tracker, crates, schema and gates — tier: sonnet — branch `sp7h-t1-skeleton`

**Depends on:** nothing.

**Files:** Modify the branch's `.work/` handoff file (section "Sub-project 7H: eval harness", Tasks 1–15, batch table). Create `crates/fin-eval/{Cargo.toml, src/lib.rs, src/task.rs, src/bin/fin-eval.rs, examples/export_schema.rs, tests/task_schema.rs}`, `packages/eval/{package.json (private), scripts/generate.mjs, src/cli.ts, src/cli.test.ts}`, `evals/README.md`. Modify `Cargo.toml`, `pnpm-workspace.yaml`, root `package.json` (`"eval"`), `scripts/check-crate-deps.mjs` (`fin-eval` may link only `fin-core`; nothing shipped may depend on it), `scripts/check-generated-types.mjs` (regenerate `eval-types.ts`, fail on drift).

- [ ] **Failing tests:** `task_round_trips`, `task_refuses_unknown_key`, `task_refuses_v2`, `task_needs_catches`, `pred_set_is_closed`; `fin_eval_links_only_fin_core`, `nothing_shipped_depends_on_fin_eval`; `eval_types_generated` (a hand edit fails the drift gate's test); `eval_cli_prints_usage`; `archive_is_ignored`.
- [ ] Implement; generate; gates, clippy, fmt → PASS. **Commit** `feat(eval): fin-eval and packages/eval skeleton with the task schema`.

### Task 2: Fixture manifest, cache and the licence gate — tier: opus — branch `sp7h-t2-fixtures`

**Depends on:** Task 1.

**Files:** Create `evals/fixtures.json` (empty: Spring was dropped on 2026-11-18, see the fixture table; the speech sources are pinned in Task 12), `scripts/fixture-cache.mjs` (+ test: `fetch <id>` into `$FIN_MEDIA_FIXTURES/<sha256-prefix>/<file>` with hash check, `derive <id>` by recorded recipe (segment cut, utterance concatenation, AMI words XML → word table), `path <id>`), `scripts/check-eval-fixtures.mjs` (+ test), `packages/eval/src/fixtures.ts`. Modify `scripts/gates.mjs`.

- [x] ~~Read Spring's licence again~~ (re-read 2026-11-18: CC BY 4.0, but no public download; dropped). **Excerpts are cut by setup, not by derived media:** a film fixture is the whole pinned source file (hashed), and the task's setup places a clip over the excerpt range, so no video cut tool is needed (Task 12's Elephants Dream excerpt follows this).
- [ ] **Failing tests:** `gate_refuses_nc_nd_sa` (`CC-BY-NC-4.0`, `CC-BY-ND-4.0`, `CC-BY-SA-4.0`, `CC-BY-NC-SA-3.0`), `gate_refuses_missing_licence_url_or_date`, `gate_refuses_task_fixture_not_in_manifest`, `gate_refuses_media_in_tree`, `cache_refuses_tracked_destination` (inside the work tree but outside `archive/`), `cache_verifies_hash`, `derive_is_reproducible`. Fetch tests use a loopback file server.
- [ ] Implement; gates → PASS. **Commit** `feat(eval): fixture manifest, cache and licence gate`.

### Task 3: State predicates — tier: opus — branch `sp7h-t3-checks`

**Depends on:** Task 1.

**Files:** Create `crates/fin-eval/src/{checks.rs, checks_inputs.rs}`, `tests/checks.rs`.

- [ ] **Failing tests:** one pass and one fail per predicate of Decision 7 with its reason, and: `item_at_off_by_two_frames_fails`, `transition_all_missing_one_cut_fails`, `transition_all_wrong_length_fails`, `unchanged_except_catches_unrelated_edit`, `only_undone_fails_on_a_second_undo`, `no_overflow_fails_closed_on_unmeasured`, `caption_text_joins_blocks_in_order`, `words_kept_ambiguous_quote_is_task_error`, `speaker_kept_shares`, `duration_tolerance_is_inclusive`, `caption_coverage_counts_overlap_once`, `missing_input_fails_its_predicates`, `checks_never_mutate`.
- [ ] Implement; gates → PASS. **Commit** `feat(eval): state predicates`.

### Task 4: Word keep F1, the run record and process metrics — tier: opus — branch `sp7h-t4-words-process`

**Depends on:** Task 1.

**Files:** Create `crates/fin-eval/src/{words.rs, process.rs}`, `tests/{words.rs, process.rs}`, `packages/eval/src/record.ts` (+ test: `agent.session.get` plus the read-only `control.db` read of Decision 15; `pinned_columns`).

- [ ] **Failing tests:** `word_kept_at_half_coverage` (49 % dropped, 50 % kept), `ripple_does_not_change_word_f1`, `disabled_and_video_only_items_do_not_cover`, `oracle_ranges_score_one`; `retry_is_same_command_after_failure`, `undo_counts_agent_outcomes_only`, `fin_errors_by_code`, `budget_stop_is_scored_not_infra`, `infra_codes_mark_infra`, `record_has_no_text_fields`.
- [ ] Implement; gates → PASS. **Commit** `feat(eval): word keep F1, run record and process metrics`.

### Task 5: Results and the report — tier: sonnet — branch `sp7h-t5-report`

**Depends on:** Tasks 3, 4.

**Files:** Create `packages/eval/src/{results.ts, report.ts}` (+ tests); wire `fin-eval score` in `bin/fin-eval.rs`.

- [ ] Decision 11: `runs.jsonl` (one `{key, variant, task, attempt, score, record}` per result), `summary.md`, `--against`, the ambiguous list with repeat commands.
- [ ] **Failing tests:** `summary_golden` and `against_golden` (synthetic inputs → committed goldens; `fixed` and `broke` marked), `ambiguous_rules` (infra after retry, budget stop, changed result), `report_has_no_content` (a planted secret in a node never reaches a report or JSONL), `results_append_only_and_keyed`.
- [ ] Implement; gates → PASS. **Commit** `feat(eval): per-task report`.

*As built (2026-11-24, #621):* the variant `runs.jsonl` stores is the eval tag's (`EvalTag.variant`, ≤ 256, no whitespace, control, zero-width or bidi characters), not a narrower pattern of its own, so any variant a session can start with is stored (`claudeCode:sonnet[1m]`, a long or non-ASCII local model); files written under the narrower pattern still read. `summary.md` escapes markdown in a variant.

---

## Batch B: runner

### Task 6: `trigger: eval` on sessions — tier: sonnet — branch `sp7h-t6-trigger`

**Depends on:** nothing beyond the integration branch.

**Files:** Modify `packages/contracts/src/agent.ts` (≤ +8: `Session.trigger` adds `eval`; `Session.eval?` and start payload `eval?: {runId, taskId, variant}`), the agent store (one `agent` migration for the tag), the start handler (refuse `eval` from `agent` or `device` principals: `SCOPE_DENIED {reason: evalTag}`), the journal's `agent.session` emission, tests.

- [x] **Failing tests:** `eval_tag_from_console_recorded`, `eval_tag_from_agent_refused`, `journal_trigger_eval`, `eval_tag_is_not_content`.
- [x] Implement; gates, e2e → PASS. **Commit** `feat(agent): eval trigger on sessions`.

*As built (Task 6, 2026-11-23):* the tag is contracts `EvalTag`, three bounded tokens, not identifiers only (`runId` as `packages/eval`'s run id, `taskId` as a task id, `variant` without whitespace, control, zero-width or bidi characters, ≤ 256, so that any model id the planner takes fits, a local one's up to 200 characters and not only ASCII): a bounded token can still spell a word, but not a brief (another key is dropped, as RPC payloads drop unknown keys: they are not refused); agent migration 0014 adds `sessions.eval` (JSON) beside 0009's `trigger`; only `console` and `local` may set it (an allow-list, so `agent`, `device` and any later kind are refused with `SCOPE_DENIED {reason: evalTag}`, at the chain's stage 4, before any rule's `ask`); an eval session's child inherits the tag; no eval session writes to the agent-trace store (Decision 12, even with training on); the journal's `agent.session` carries `trigger: eval` and not the tag; `EVAL_TAG_SUPPORTED` is true. Tests: `apps/finisherd/test/agent-eval-tag.test.ts`, `agent-journal-review.test.ts`, `packages/eval/src/drive.test.ts`.

### Task 7: The eval server and the run driver, on the fake harness — tier: opus — branch `sp7h-t7-runner`

**Depends on:** Tasks 1, 4, 5, 6.

**Files:** Create `packages/eval/src/{server.ts, setup.ts, drive.ts, inputs.ts, attempts.ts, harness/fake.ts, harness/local.ts}` (+ tests). `server.ts` reuses the e2e start helpers but not their fake-only switch check: a real CLI starts only when the run names it (`realClis`), and the e2e wrapper keeps refusing real CLIs (codex-o re-check, 2026-11-22).

- [ ] Lifecycle (Decision 13), one run per key (fresh project → fixtures from the cache, a missing one is `skipped: fixture` → setup → `agent.session.start` with the eval tag → `agent.session.wait`, answering approvals per Decision 14 → `snapshot.get` → injected inputs (Decision 16) → word table → `fin-eval score` → append), variants alternating per task, `--fin <path>`, resume (Decision 18).
- [ ] **Failing tests** (real server, fake harness and local preset against the fake model server): `oracle_run_passes`, `null_run_fails`, `approval_card_is_denied_and_counted`, `setup_failure_is_infra_and_retried_once`, `missing_fixture_is_skipped`, `run_folder_only_under_archive`, `training_and_diagnostics_off`, `layouts_unmeasured_without_fonts`, `fin_build_variant_recorded`, and resume after SIGKILL at each boundary: `crash_before_start_starts_once`, `crash_while_running_waits`, `crash_after_end_scores_without_rerun`, `scored_key_never_rerun`.
- [ ] Implement; gates, e2e → PASS. **Commit** `feat(eval): eval server, run driver and resume`.

### Task 8: The subscription guard and ledger — tier: opus — branch `sp7h-t8-guard`

**Depends on:** Task 7.

**Files:** Create `packages/eval/src/guard.ts` (+ test); modify `cli.ts` (`plan`, the `run` confirmation), `server.ts` (environment scrub).

- [ ] Decision 17, all of it.
- [ ] **Failing tests:** `openrouter_refused`, `api_key_sign_in_refused` and `unclassified_sign_in_refused` (a fake provider report), `non_subscription_cost_basis_stops_run`, `api_key_vars_scrubbed_from_children` (the server's and `fin`'s environment; names listed, values never printed), `twenty_sessions_cap`, `more_needs_flag`, `day_cap_counts_previous_runs`, `day_rollover_europe_berlin`, `counted_before_start` (a crash after counting does not under-count), `second_run_refused_while_locked`, `stale_lock_taken_over`, `first_session_infra_stops_cli`, `two_infra_stop_cli`, `plan_limit_stops_cli`, `non_tty_needs_yes`.
- [ ] Implement; gates, e2e → PASS. **Commit** `feat(eval): subscription guard and session ledger`.

---

## Batch C: CLIs

### Task 9: Claude Code runner — tier: opus — branch `sp7h-t9-claude`

**Depends on:** Task 8; **7D Task 19** merged.

**Files:** Create `packages/eval/src/harness/claude-code.ts` (+ test).

- [ ] Enables `agents.claudeCode.enabled` on the eval server only; model `default` unless named; the plan sign-in check from 7D's report; plan-limit detection from the CLI's rate-limit errors.
- [ ] **Failing tests** (`fake-claude`): `claude_variant_runs`, `api_key_sign_in_refused`, `signed_out_is_infra_and_stops`, `plan_limit_stops_cli`.
- [ ] Implement; gates, e2e → PASS. **Commit** `feat(eval): Claude Code runner`.

### Task 10: Codex runner — tier: opus — branch `sp7h-t10-codex`

**Depends on:** Task 8; **7E-2** merged.

**Files:** Create `packages/eval/src/harness/codex.ts` (+ test).

- [x] Model from `model/list` (default unless named); runs only on a ChatGPT sign-in; token budget as the per-session limit.
- [x] **Failing tests** (`fake-codex`): `codex_variant_runs`, `api_key_sign_in_refused`, `account_change_is_infra` (`PROVIDER_ACCOUNT_CHANGED` stops the CLI; the runner never confirms an account), `plan_limit_stops_cli`.
- [x] Implement; gates, e2e → PASS. **Commit** `feat(eval): Codex runner`.

*As-built notes (2026-11-27, branch `sp7h-t10-codex`):*
- **The model is the default unless named** (as planned): a bare `--cli codex` (and `codex:default`) starts its sessions with no model, variant `codex:default`, and the server plans `model/list`'s `isDefault`; `--cli codex:<model>` or `--cli codex --model <model>` names one. *Fixed (#834):* the branch first required a named model, because on fresh server data (every eval run's) the planner knew no `model/list` until a session's probe or instance ran and refused an unnamed model `MODEL_UNKNOWN {reason: noDefault}`; the planner now runs the capability probe first when the list is empty and no model is named (7E Decision 10).
- **Tests run `fake-codex`** through `--codex-bin` (only a fake install, its `fake-codex.json` beside it), passed to the server as `FIN_CODEX_BIN` on the test-hooks build; `checkCliSwitches` treats it as a fake, anything else needs the run's permit.
- **An account change** is the server's refused start (`PROVIDER_ACCOUNT_CHANGED`, infra); the guard stops the CLI `accountChanged`, no retry, and nothing confirms the account.
- **The token budget** bounds a Codex session (the gate runs once per Codex turn); a budget stop is scored as it stands.
- **Cost basis** from 7E Task 13: a ChatGPT session records `subscription`, so the guard's cost check lets it through; an API-key one (`priced`) stops the run.
- **`FIN_CODEX_BIN` only for a fake:** the eval server never inherits it from the runner's shell, and `checkCliSwitches` counts it a fake only with fin-node's test-hooks build named (`runsFakeCodex`); any other build ignores it and runs the bundled Codex.
- **Resume** carries neither a plan limit nor an account change over: resuming is the owner's call; an unconfirmed change refuses the retry again and stops the CLI.

---

## Batch D: tasks

### Task 11: Validation kit and the five non-speech tasks — tier: sonnet — branch `sp7h-t11-tasks`

**Depends on:** Tasks 2, 3, 7.

**Files:** Create `packages/eval/src/check.ts` (+ test): `pnpm eval check [--task <id>]` runs `fin-eval check-task`, the fixture gate, the oracle and the null solution through the fake harness (Decision 3). Create `evals/tasks/{title-card, crossfade-all, reframe-9x16, mute-range, undo-wrong-edit}/` (`task.json`, `README.md`; generated media through sp6's generator in setup).

- [ ] **Failing tests:** `oracle_must_pass`, `null_must_fail`, `reference_outside_fixture_refused`, `unknown_needs_refused`, `catches_is_unique` (no two tasks name the same failure mode).
- [ ] Write the five tasks; `pnpm eval check` → all pass; gates → PASS. **Commit** `feat(eval): validation kit and structure tasks`.

### Task 12: The five speech tasks — tier: opus — branch `sp7h-t12-speech`

**Depends on:** Task 11; **8C** merged.

- [x] **Read each licence again** at its pin (LibriSpeech, MLS, AMI, Elephants Dream) and add the items to `evals/fixtures.json`: one LibriSpeech chapter, three MLS Spanish utterances, two AMI segments (headset mix, manual words), ~~one Elephants Dream excerpt~~ (dropped: see below).
- [x] Write `libri-keep-passage`, `mls-es-two-takes`, `ami-fillers`, `ami-one-speaker`, `caption-too-long`: derived fixtures (Decision 6), mechanical references (Decision 4), word tables (Decision 5), briefs quoting corpus text with attribution in each README. *(`caption-too-long` on branch `sp7h-t12-caption`, below.)*
- [x] `pnpm eval check` → all pass; gates → PASS. **Commit** `feat(eval): speech tasks`.

*As built (2026-11-28, branch `sp7h-t12-speech`):*
- **Licences, read again at the pins on 2026-11-28 (CET):** LibriSpeech CC BY 4.0 (OpenSLR 12 page, and `LibriSpeech/LICENSE.TXT` in test-clean); MLS CC BY 4.0 (OpenSLR 94 page); AMI CC BY 4.0, signals and annotations (the corpus licence page, and `LICENCE.txt` in the manual annotations 1.6.2); Elephants Dream CC BY 2.5 (orange.blender.org: "available for download under the Creative Commons Attribution 2.5 license"; the archive.org mirror's metadata says CC BY 3.0 US, not the licensor's page, so not used).
- **Fixtures** (all fetched by hash into `FIN_MEDIA_FIXTURES`, none committed): LibriSpeech test-clean chapter 6930-75918, utterances 0000–0009 (10 FLAC members, 1.85 MB, and the chapter transcript) joined into `ls-6930-75918-chapter` (WAV, 2.9 MB, 91.5 s); MLS Spanish dev `11670_10604_000048`, `000137`, `000148` (Ogg Opus, 233 KB) and the dev transcripts (520 KB); AMI ES2002a headset mix (40.7 MB, url item) and the four speakers' manual words (265 KB, members of the 22.9 MB annotations zip), cut into `ami-es2002a-50-170` (3.8 MB) and `ami-es2002a-180-352` (5.5 MB) with their word tables. Download for a cold cache: about 4 MB of the LibriSpeech archive, 155 MB of the 14.7 GB MLS archive (its dev transcripts sit 155 MB in), 40.7 MB of AMI audio and the 22.9 MB AMI zip: 226 MB in all, measured on a cold cache (14 s here), which then holds 56 MB.
- **New fixture forms** (gate, cache and README): `member: {path, within}` for one file of a `.tar.gz` (streamed, the read stops after the last wanted member, one pass per archive) or a `.zip` (downloaded whole into a stage), never more than `within` bytes; recipes `concat` over FLAC (`scripts/flac.mjs`, a decoder that checks CRC-8, CRC-16 and the STREAMINFO MD5), `utterances` (one row per corpus utterance) and `amiWords` over a `segment` (shifted, a word across an edge refused); a word table's `asset` may be `a1_<tag>`, and the runner gives the word table and the reference the key's tag (kept in `project.json`); the gate also checks `words.fixture` refs.
- **Deviation (Decision 5):** LibriSpeech and MLS word tables are corpus utterances (`utterances`), not words from the project's 8C transcript: a transcript table needs ASR in `pnpm eval check` (about 6.4 GB of models on every host, `FIN_MODELS_DIR`) and would score against the ASR's own output, not a mechanical reference. LibriSpeech has no word times, so the rows are utterances; `libri-keep-passage`'s passage starts and ends on utterance edges; its `duration` check (± 1 s) bounds only the window's length, so a passage shifted by up to about 2.4 s, or an edge about 1 s off, passes (an utterance counts as kept from half its span; its README's known gaps). `words.source: transcript` stays unbuilt (the runner refuses it as a task error).
- **Deviation (fixtures):** MLS ships Ogg Opus, which a recipe cannot decode, so `mls-es-two-takes` uses the three utterances as three assets. Its takes are real: the same reader reads the same Unamuno stanza twice, and MLS transcribes both alike.
- **`ami-one-speaker`:** the project manager's turns are their words merged across pauses ≤ 1 s; the segment ends at 352 s (no word crosses it). 8C v1 has no diarization (`speaker` is reserved, always absent), so in a real run an agent cannot tell speakers apart from fin's transcript. **Owner decision (2026-11-28, option a):** the task needs `speakerLabels` too, a need `KNOWN_NEEDS` (`check.ts`) knows and `MET_NEEDS` (`drive.ts`) does not hold, so runs and `pnpm eval check` report it `skipped: needs speakerLabels` until speaker detection exists; `speech-tasks.test.ts` still proves its oracle (passes, word keep F1 1) and null solution (fails `project-manager-only`) with the need taken as met, and that the real task is skipped, not failed.
- **`caption-too-long` (owner decision 2026-11-28, option a; branch `sp7h-t12-caption`).** Why the first pass did not build it: (1) the eval server never fetches fonts (`FIN_FONTS_OFFLINE`), and an unmeasured caption is never refused (`overflow.rs`), so `CAPTION_OVERFLOW` could not happen there and `noOverflow` failed closed; (2) blender.org ships Elephants Dream only as H.264 `.mov` and DivX `.avi`, which fin does not decode on Linux; (3) there is no mechanical source of timed captions for it. As built:
  - **Font seeding.** A task names font catalog entries (`fonts`, a new optional `EvalTask` field: `[a-z0-9-]` ids, each once; `check` refuses one the built-in catalog lacks). Their files are pinned by the font catalog itself (`crates/fin-fonts/catalog/catalog.json`: SHA-256, size, upstream URLs at pinned commits, OFL-1.1 on the catalog's own allow-list), not by `evals/fixtures.json`, whose licence allow-list is for media and corpora. `pnpm eval fixtures font <entry>` (`scripts/fixture-cache.mjs font`, `scripts/fixture-fonts.mjs`) downloads each file, trying the catalog's sources in order, to `<FIN_MEDIA_FIXTURES>/fonts/<sha256>`, SHA-256-checked (a cache in the work tree outside `archive/` is refused, as for fixtures). The runner never downloads: `packages/eval/src/fonts.ts` resolves a task's files in that cache (a missing one: `skipped: font <entry>`, in the driver and the preflight), and `startServer` copies the run's files into `<server data>/fonts/<sha256>` before the server starts (a copy through a temp, never a link; before the start because the measurer may remember a missing file). The server stays offline and verifies every file by SHA-256 on use. `caption-too-long` names `inter` (one 880 KB variable file, SHA-256 `4989b125…`, for Inter Regular and Bold). Inter is OFL-1.1, used unmodified as the product's own catalog font and not as evaluation data, so the no-share-alike rule for corpora does not apply to it. A file in either cache whose SHA-256 is not the pinned one is never used: the runner skips the task (`taskFonts`) and replaces a bad server-cache copy (`seedFonts`), and `fixtures font` fetches it again. Seeding happens once per server boot, so a font fetched mid-run, or a resume onto a live server, runs that key without its font.
  - **The task.** A 1920x1080 timeline; a generated 92 s colour clip on `t1` (`--generate mp4:92`, `--no-audio`); the LibriSpeech chapter `ls-6930-75918-chapter` on `t2`; its captions imported from `ls-6930-75918-srt` (new recipe `srt`: one SubRip cue per row of the utterance table `ls-6930-75918-words`, at its span with its text; 1,709 bytes) in `preset:bold`: 34 blocks, all measured, none overflowing. The brief asks for the first caption (0 to 2.786 s) to read a 107-character text, which one block refuses `CAPTION_OVERFLOW` (three lines); the oracle splits the block at word 3 and sets each half. Checks as planned: `noOverflow`, `captionCoverage` of 0 to 2.786 s ≥ 0.95, `captionText` of that range; and, beyond the plan (review B1), `first-split` (`itemCount caption ≥ 35`, setup makes 34), because a smaller font on the first block (`caption style … --set text.size=40`, then the one-block `set-text`) passed the three planned checks. Remaining gap: a font shrink with an unrelated split elsewhere passes. `needs` is empty: the captions come from the corpus transcript, not 8C.
  - **Elephants Dream dropped** from Decision 3 and the fixture table (owner decision, with reasons 2 and 3 above), and from spec 7 §14.3.
- **Review fixes (2026-11-28, review of `143ccfde2`):**
  - `ami-fillers`'s per-speaker `minKept` comes from the word counts: each speaker may lose what the reference loses plus max(1, round(3 % of their words)), rounded down to three decimals: PM 0.971 (212 words, ≤ 6 lost), ID 0.974 (39, ≤ 1), ME 0.909 (22, ≤ 2, the reference loses 1), UI 0.857 (7, ≤ 1). The flat 0.9 let PM lose 21 words in a row; `speech-tasks.test.ts` proves an oracle that also cuts one 13-word PM sentence now fails `kept-pm`. (The review suggested ID ≤ 3; the one rule for all four gives 1.)
  - `libri-keep-passage`: a passage shifted by up to about 2.4 s (late; 1.66 s early), or an edge about 1 s off, passes (the rule above corrected; its README's known gaps).
  - The AMI speaker roles are read from `corpusResources/meetings.xml`, pinned as a third member of the annotations zip (`ami-corpus-meetings`, 119 KB): `amiWords.meetings` replaces the hand-entered `speakers` (kept for other tables); B is the PM (FEE005, `role="PM"` in ES2002a), and the tables' hashes did not change.
  - `archive.mjs` never unpacks a member past its pinned `bytes`: a `.tar.gz` member stops and fails there, a zip member is inflated with `maxOutputLength`.
  - `fetchMembers` holds each member to its own `within`: in a `.tar.gz` when the member is written (the read may run up to 256 KiB ahead of the unpacking), in a `.zip` against the whole download. The MLS Opus members now carry `within` 70 MB (they end by 63.1 MB), the transcripts 160 MB.
  - Cold rebuild after the fixes: 226 MB downloaded, the cache 56 MB, every derived file identical.
- **Check results (2026-11-28, `sp7h-t12-caption`):** `pnpm eval check` (10 tasks): 9 ok, `ami-one-speaker` skipped (`needs speakerLabels`); `caption-too-long`'s oracle passes every check and its null solution fails `first-text` and `first-split`.
- **Check results (first pass):** `pnpm eval check` (9 tasks): all ok; each speech oracle passes every required check with word keep F1 1, and each null solution fails (`libri-keep-passage` five checks, `mls-es-two-takes` `first-take-dropped`, `ami-fillers` `no-fillers` 20 of 20, `ami-one-speaker` `project-manager-only`). `MET_NEEDS` now holds `8C`.

---

## Batch E: close

### Task 13: e2e `eval` scenario in CI — tier: sonnet — branch `sp7h-t13-e2e`

**Depends on:** Batches A, B; Task 11.

- [ ] `scripts/e2e/eval.mjs`: the admitted tasks on two fake variants (the oracle script and a scripted variant that fails one task) → `report` with `--against` shows the failure as `broke`; resume after SIGKILL; the guard refuses an `openrouter` variant; the leak grep over the run folder; run folder under a temp `archive/`.
- [ ] `rtk pnpm e2e` → PASS. **Commit** `test(e2e): eval scenario`.

### Task 14: Docs, spec as built and the protocol update — tier: sonnet — branch `sp7h-t14-docs`

**Depends on:** Task 13.

- [x] `evals/README.md` (writing a task, the `catches` rule, oracle and null rule, licence and attribution), `packages/eval/README.md` (commands, the guard, where results go, reading the report).
- [x] `docs/manual-testing/agent-editing-protocol.md`: add the step "turn a finding into an eval task" (`pnpm eval check --task <new>`), and the `pnpm eval run --fin <path> --against <runId>` check before closing a finding.
- [x] Spec 7 §14 as built: the lean scope and owner decisions of 2026-11-17, the deviation from §14.3 (no bootstrap or verdict), residuals; §1.4's 7H row (add 8C); tick the 7H line. **Commit** `docs(eval): harness docs and sub-project 7H as built`.

*As built (Task 14, 2026-11-27):* `evals/README.md`, `packages/eval/README.md`, the protocol's new steps 6 and 7 and spec 7 §14.4 (revision 18) are written from the code. Where the plan and the code differ, the docs say what the code does: `pnpm eval run` refuses `--repeat` and `--against` ("not built yet"; `--against` is `pnpm eval report`'s), so the protocol's check before closing a finding is `pnpm eval run --fin <path> …` then `pnpm eval report <newRunId> --against <runId>`; `--cli codex` is refused (Task 10 is not merged); `evals/fixtures.json` is empty and the five speech tasks (Task 12) do not exist; `matchesReplay` replaced `onlyUndone` for `undo-wrong-edit`. The 7H line is ticked in the spec's §1.4 row as *built in part*, not complete: Tasks 10, 12 and 15 are open. No `.work` handoff file exists on this branch, so there was no tracker line to tick.

### Task 15: First validation run — tier: controller (with the owner) — no branch (results in `archive/`)

**Depends on:** Tasks 9 and/or 10, Task 11 (Task 12 for the speech half).

- [ ] `pnpm eval plan --cli claude --cli codex`; the owner checks the sign-in lines and the session count and confirms. One run: each admitted task once per CLI (≤ 10 sessions per CLI). Repeat only the ambiguous results, once.
- [ ] Each failure that is not infra becomes a Gitea issue labelled "owner manual testing and eval findings" (same format as the manual protocol). Raw results stay in `archive/evals/`; a dated one-paragraph conclusion goes to spec 7 §14.

---

## Manual test protocol

The owner's testing on their own footage is the main validation (owner decision 2). The protocol is **`docs/manual-testing/agent-editing-protocol.md`** (written with this revision; Task 14 adds the eval hand-off). It covers: before a session (server status, `finisherd agent providers`, a project from the footage), running one editing job per session through the console or the CLI with a short written brief, checking the result (`fin log`, a render, the session's nodes), recording what worked and what failed, and filing findings as Gitea issues labelled **"owner manual testing and eval findings"** in a fixed line format that keeps footage, prompts and paths out of the public repo, with evidence under `archive/manual/`. Agents pick findings from there; a finding that recurs becomes an eval task.

---

## Open questions for the owner

None. Revision 1's seven questions are answered above (owner decisions 1–4; 5–7 are defaults the main session took and the owner may change).

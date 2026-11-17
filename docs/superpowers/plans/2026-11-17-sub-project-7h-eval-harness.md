# Sub-project 7H: Eval harness — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer: `opus` for semantics (the scorers and their matching rules, the paired statistics and the verdict, the runner's lifecycle and resume, the spend controls, the reference edits of speech tasks), `sonnet` for plumbing (tracker, gates, schemas that copy an existing pattern, report rendering, structure tasks, e2e, docs). `controller` tasks need the owner's keys, sign-ins or labels and are run by the coordinator with the owner. **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.**

**Goal:** Finisher can measure whether a change to `fin`, a model or a harness makes agents edit better, and say so only when the evidence holds. After 7H:
- **at least 20 eval tasks** live in `evals/tasks/<id>/task.json` (tracked): a brief, a starting project built by a setup script over fixtures, the mode and role, a budget, a scorer spec and a scripted **oracle** solution; at least 12 of them run on **real, permissively licensed speech** (spec §14.1), the rest on sp6's generated media;
- **fixtures** are named by hash in a tracked manifest (`evals/fixtures.json`) with each item's licence, source URL and the date the licence was read; a licence gate refuses any NC, ND or SA term; **no media is committed**: fixtures resolve through the local fixture cache (`FIN_MEDIA_FIXTURES`, sp6 §13.3);
- **scorers** (`crates/fin-eval`, linking `fin-core` only) give state checks, word keep F1, cut F1 and process metrics for one finished run (spec §14.2);
- a **runner** (`packages/eval`, `pnpm eval`) drives sessions per harness (`builtin` with the `openrouter` and `local` presets, `claudeCode`, `codex`, and `fake` for CI) and per model on an isolated eval server, scores each final branch and appends JSONL; it **never spends money it was not allowed to spend** (the "Cost and budget controls" section);
- **paired comparisons** of two variants over ≥ 20 tasks × n ≥ 3 runs, with a seeded bootstrap (10,000 resamples of tasks, percentile 95 % intervals) and the spec's verdict rule; fewer than 20 paired tasks give a report marked *descriptive*;
- **reports** (JSONL plus Markdown summaries) in `archive/evals/<date>/<runId>/` (git-ignored); only conclusions reach a spec;
- CI runs the harness end to end against the scripted fake providers (spec §14.3), which tests runners and scorers, not models.

**What exists that this plan starts from** (integration branch `sp4c-edit-breadth`, read 2026-11-17):
- **Sessions:** `agent.session.start {projectId, harness?, provider?, model?, role?, mode?, base?, title?, prompt?, attachments?, budget?}` (`packages/contracts/src/agent.ts:228`); `Harness = builtin|claudeCode|codex|fake|plugin` (`agent-events.ts:6`); `BudgetSpec {tokens, moneyMicros, wallMs, modelCallsPerRun, toolCallsPerRun}` (`agent-events.ts:34`); `RunTrigger` already lists `eval` (`agent.ts:100`) and the journal's `agent.session.trigger` lists `eval` (spec §12.2), but **`Session.trigger` holds only `savedPrompt`** (`agent.ts:96`) and nothing sets `eval`. `agent.session.get`, `agent.session.wait`, `agent.approval.list|answer` exist (7A, 7B).
- **The fake harness** (`apps/finisherd/src/agent/fake.ts`), the loopback fake model server and the local preset (7A e2e `scripts/e2e/agent*.mjs`), `fake-claude` (7D, `crates/fin-agent-fakes`), `fake-codex` (7E-1).
- **Budgets and the ledger** (spec §13): defaults 2,000,000 tokens, 10 USD, 60 min; 50 USD per server per UTC day for OpenRouter; **`agents.dailyMoneyMicros` and `agents.defaultBudget` are not read from settings** (7A deviation, §13.4; `runtime-deps.ts:254`). Claude Code on a plan sign-in is `costBasis: subscription` (money recorded, not charged unless `agents.claudeCode.chargePlanMoney`); 7E's budgets are token-only (TASKS 7E).
- **Snapshots:** the `snapshot.get` RPC (`packages/contracts/src/rpc.ts:425`) answers a branch's `Project` at a rev; `fin_store::Store::snapshot(branch)` (`crates/fin-store/src/lib.rs:347`).
- **The e2e harness:** `scripts/e2e/lib.mjs` (`startServer`, `consoleRpc`), `agent-lib.mjs` (`nodesOf`, `txsOf`, `outcomesOf` over a read-only `control.db`), the leak grep of the 7A e2e scenario.
- **Fixtures:** sp6 §13.3 (`FIN_MEDIA_FIXTURES`, `FIN_REQUIRE_MEDIA=1`; generated media in code). 8C's plan (`2026-11-15-sub-project-8c-analysis-speech.md`, Task 1) plans `testdata/speech-fixtures.json` and a fetch-by-hash script for LibriSpeech, MLS and Common Voice; **8C is not built**.
- **Names already taken:** `fin eval frame|audio` (`crates/fin/src/commands/eval.rs`) and the diagnostics `eval.stats` kind are the media engine's evaluation, not this harness. This plan's crate is `fin-eval` and its command `pnpm eval`; neither touches `fin eval`.
- **Not built:** 7E-2 and later (sessions, approvals, usage), 7D Task 19 (the CLI's own home), **7G** (no plan yet: `fin apply`, `fin batch` over every write, `fin mcp`, `fin context`, `fin look/listen` wiring), **8C** (transcripts, word addressing `w:a..w:b`).

**Architecture:**
- **`crates/fin-eval`** (new; library and a dev binary `fin-eval`, never shipped): `task.rs` (the task schema), `examples/export_schema.rs` (prints the JSON Schema of `EvalTask`, `Score`, `Comparison`; `packages/eval/scripts/generate.mjs` turns it into `packages/eval/src/generated/eval-types.ts`, checked by the generated-types drift gate; `@finisher/core-types` and `fin-store`'s exporter are not touched), `checks.rs` (state predicates over a `fin_core::Project`), `words.rs` (word tables and word keep F1), `cuts.rs` (cut F1), `process.rs` (process metrics from a run record), `stats.rs` (pairing, bootstrap, verdict; a seeded xoshiro256** written here, no new dependency), `bin/fin-eval.rs` (`score`, `compare`, `check-task`; JSON in and out). Links **`fin-core` only** (a rule in `scripts/check-crate-deps.mjs`).
- **`packages/eval`** (new; private, never shipped): `cli.ts` (`pnpm eval plan|run|resume|compare|report|check|fixtures`), `server.ts` (the eval server's lifecycle), `setup.ts` (projects from setup scripts), `drive.ts` (one run: start, wait, answer approvals, snapshot), `harness/{builtin,claude-code,codex,fake}.ts`, `spend.ts` (the spend controls), `record.ts` (the run record and process extraction: a read-only, WAL-safe read of the eval server's own `control.db`, as `scripts/e2e/agent-lib.mjs` does, Decision 19), `results.ts` (append-only JSONL and resume), `report.ts` (Markdown), `fixtures.ts` (manifest, cache).
- **`evals/`** (new, tracked): `fixtures.json` (manifest, no media), `tasks/<id>/task.json`, `tasks/<id>/reference.json` where a task has a reference edit, `tasks/<id>/README.md` (one paragraph: what the task measures).
- **`scripts/fixture-cache.mjs`** (new): fetch by hash into the cache, refuse a destination inside the work tree except `archive/`; 8C's `speech-fixtures.mjs` delegates to it when 8C lands (a note on 8C's tracker line).
- **`scripts/check-eval-fixtures.mjs`** (new, in `pnpm gates`): the licence gate over `evals/fixtures.json` and every task's fixture references.
- **Server changes (small):** `Session.trigger` gains `eval` and the start payload an `eval {runId, taskId, variant, i}` tag that only a `console` or `local` principal may set (Task 10); `agents.dailyMoneyMicros` is parsed from settings and wired into the runtime's budget defaults (Task 9, closing a 7A deviation the spend controls rely on).

**Tech Stack:** as 7A–7F: Node 24, Effect 4.0.6, vitest, fast-check; Rust 2024, `serde_json`, `schemars`, `proptest`. **No new dependency** (crate or npm): the PRNG and the percentile are written here; the reports are plain Markdown.

**Spec:** `docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md` §1.4 (7H row), §4.3 (`fin mcp` against shell is an eval variant; generated per-command tools are an eval variant), §4.7 (pricing), §12 (diagnostics, provenance, §12.7 the counsel gate), §13 (budgets), **§14 (all)**, §16 (fake providers); arch §9.13, §22 ("Agents" row); sp6 §2.8, §13.3 (fixtures); sp8 plan 8C (corpora, word addressing). AGENTS.md: evaluation data must be permissively licensed, no NC or share-alike corpora; spikes and results in `archive/`.

**Branches:** each task on `sp7h-t<N>-<slug>` from the integration branch (`sp4c-edit-breadth`), merged back after its batch review. The branch of each task is in its heading line.

**What this plan closes in `TASKS.md`:**

| Tracker line | Where |
|---|---|
| Sub-project 7 line "7H eval harness" | this plan; ticked by Task 21 |
| 7A residual: `agents.dailyMoneyMicros` not read from settings (spec §13.4) | Task 9 (the daily money cap only; `agents.defaultBudget` stays open) |

**Out of scope, with the reason:**
- **Tool-mode variants: generated per-command tools for the built-in agent, and `fin mcp` against shell for the CLIs** (spec §4.3 names both eval variants). Neither is a runner change: the built-in adapter has no per-command tool mode, Claude Code's launch hardcodes its SDK MCP server (`apps/finisherd/src/agent/claude/launch.ts:162`) and Codex's launch disables MCP loaders (`codex/launch.ts:193`). The variant record keeps a `toolMode` field (only `fin` now); the adapter work belongs to 7G (`fin mcp` into both adapters' MCP slots) and to a later built-in adapter task, each of which adds its value to `toolMode` with its own tests.
- **The QA scorer** (sub-project 10's deterministic gate): reported once 10 exists (a `qa` slot in the score record stays empty).
- **Training on eval output, or uploading it:** eval content never enters the trace store (Decision 14); the counsel gate (§12.7) is untouched.
- **Render-based checks** (loudness, picture): no render job kind until 6E lands; predicates read the model, not pixels.
- **A UI:** reports are Markdown files.
- **Leaderboards across machines:** a comparison holds only for runs of one eval server version, one fixture manifest revision and one task set (recorded per run).

---

## Fixture sources and their licences

Read 2026-11-17 from primary sources by a helper agent (summarised fetches; quotes are the fetcher's). **Every licence is read again at Task 2's pin**, from the exact release, with the date and URL recorded per manifest item, as spec §14.1 requires; a source whose licence cannot be read at the pin does not enter the manifest.

| Source | Licence as read | Covers | Video | Speech | Use here | Status |
|---|---|---|---|---|---|---|
| LibriSpeech (OpenSLR 12) | CC BY 4.0 | audio and text (from public-domain LibriVox) | no | read, single speaker | utterance-structured tasks (exact boundaries from the corpus) | **admit** |
| Multilingual LibriSpeech (OpenSLR 94) | CC BY 4.0 | audio and text | no | read, de/es/fr/pt | non-English captions and trims | **admit** |
| AMI Meeting Corpus (Edinburgh) | CC BY 4.0, "all of the signals and transcription, and some of the annotations" | audio **and video** (low-resolution web video) | yes | meetings, 4 speakers, disfluencies in the manual words with times | fillers, speaker selection, pauses, paper edits, highlights | **admit** |
| ICSI Meeting Corpus (Edinburgh copy only) | CC BY 4.0 (the LDC release is not permissive) | "corpus and its annotations" (audio not named explicitly) | no | meetings | spare meeting audio | **unverified**: confirm the page covers the audio |
| LJ Speech | public domain, "no restrictions on its use" | audio and text | no | read, one speaker | assembly from a script | **admit** |
| Elephants Dream | CC BY 2.5 (orange.blender.org) | film files | yes | scripted dialogue, sparse | caption and scene tasks | **admit** (logos and trademarks excluded) |
| Sintel | CC BY 3.0 (durian.blender.org/sharing); credit "© copyright Blender Foundation" with a link | film files | yes | scripted dialogue, sparse | captions over dialogue | **admit** (logos excluded) |
| Tears of Steel | CC BY 3.0 (mango.blender.org/sharing); credit "(CC) Blender Foundation \| mango.blender.org" | film files | yes, live action | scripted dialogue | scene cuts at words | **admit** (logos excluded) |
| Spring | CC BY 4.0 | film files | yes | almost no dialogue | structure only | **admit** |
| Sprite Fright | the page reads "Creative Commons Attribution 1.0" and marks edits of the shorts as copyrighted | — | yes | dialogue | — | **unverified** (odd version; not used until confirmed) |
| Charge, Wing It!, Cosmos Laundromat, Agent 327 | no film-specific text; the site terms say "CC BY 4.0 unless notified otherwise" | — | yes | some dialogue | — | **unverified** (not used until a film-specific licence is read) |
| Common Voice | CC0 per listings, but read only through search snippets; datasets now sit behind Mozilla Data Collective with an account and terms (no re-identification, no re-hosting) | audio | no | read, short clips | — (8C uses it with terms the owner accepts) | **unverified** for 7H; Owner question 3 |
| VoxPopuli | data CC0 by Meta over European Parliament recordings; models CC BY-NC | derived audio | no | speeches | — | **unverified** (rights basis is the Parliament's notice) |
| People's Speech | `clean`, `dirty`: CC BY; `*_sa`: CC BY-SA; some splits unspecified | per item, from archive.org | no | mixed | — | **unverified** (items' audio rights not stated); `*_sa` excluded |
| NASA media | generally not subject to US copyright; credit NASA; no logos, no endorsement, likeness limits for commercial use | NASA-produced items only | yes | press conferences | — | **conditional per item**; Owner question 3 |
| Prelinger Archives | per item; no collection licence read | — | yes | narration | — | **unverified** |
| Wikimedia Commons video | per file; SA accepted on Commons, so SA files are frequent; `extmetadata` licence fields "currently unreliable" for multi-licensed files | per file | yes | varies | — | **not used** (per-file licence cannot be trusted mechanically) |
| VCTK 0.92, DiPCo, LibriCSS | licence files could not be read (LibriCSS's OpenSLR directory may be CC BY-SA) | — | no | — | — | **unverified**; LibriCSS excluded if SA is confirmed |
| TED-LIUM 3 | CC BY-NC-ND 3.0 | — | — | — | — | **excluded** (NC, ND) |
| GigaSpeech | access limited to non-commercial research; audio rights not held | — | — | — | — | **excluded** |
| Spoken Wikipedia | CC BY-SA 4.0 | — | — | — | — | **excluded** (SA) |
| YODAS/YODAS2, VoxConverse | audio is YouTube uploaders'; licences uploader-asserted or annotations only | — | — | — | — | **excluded** (rights not held by the publisher) |
| Earnings-21/22 | no licence stated; third-party company calls | — | — | — | — | **excluded** |

**What the plan uses:** LibriSpeech, MLS, AMI (audio and video), LJ Speech, and Elephants Dream, Sintel, Tears of Steel and Spring, plus sp6's generated media. That is enough for every task in the catalogue below with no unverified source. Sintel's and Tears of Steel's published subtitle files are part of the same releases and give line times; whether they are under the film's licence is checked at the pin (if not, line times come from 8C).

---

## Global Constraints

**Code**
- MIT. No GPL/LGPL/AGPL/SSPL/EUPL dependency; this plan adds **no** crate or npm package (`pnpm gates`, `check:dep-age` unaffected).
- **No cloud-only imports. Primitive ops live only in `fin-core`: 7H adds none.** `fin-eval` reads `fin_core::Project` and never edits it. **TypeScript model types are generated, never hand-written:** the task schema, the score record and the comparison are Rust types exported by `fin-eval`'s own `export_schema` example and generated into `packages/eval/src/generated/eval-types.ts` (a new entry in `scripts/check-generated-types.mjs`); `packages/eval` uses the generated types. `fin-eval` stays a dev crate: nothing shipped depends on it.
- **File sizes:** non-test source ≤ 600 lines, tests ≤ 1,500 (`scripts/check-file-size.mjs`). Server files touched here take call-site lines only: `packages/contracts/src/agent.ts`, `apps/finisherd/src/agent/runtime-deps.ts`, `budget.ts`; each task states its line budget.
- **Data:** every fixture is in `evals/fixtures.json` with an SPDX id from the allow-list (`CC0-1.0`, `CC-BY-2.5`, `CC-BY-3.0`, `CC-BY-4.0`, `LicenseRef-PublicDomain`, `CDLA-Permissive-2.0`); **any NC, ND or SA term fails the gate**. Text written for the project (briefs, READMEs, owner-authored references) is CC0 to the project; **excerpts of corpus text** (a quoted sentence in a brief, AMI or subtitle wording) keep their source's licence and are attributed with a change notice in the task's `README.md` (`attribution` field of the manifest item, plus "excerpt, unchanged" or "excerpt, trimmed"). Film excerpts are pinned segments chosen to contain no Blender, film, sponsor or CC logo (logos are outside the films' licences). **No media and no corpus file in a tracked path**; the cache lives under `FIN_MEDIA_FIXTURES` (outside the repository, or under `archive/`).
- **Results:** only under `archive/evals/` (git-ignored). Reports hold metrics, codes and hashes, never prompts, model output or keys; session content stays in the eval server's own data directory under the same `archive/` run folder.
- **The repo is public:** no host names, user names, account names or key names in tracked files, fixtures or goldens (the repository's public noreply commit identity below is the only identity named). Tracked report goldens (Task 7) are rendered from **synthetic** inputs; measured results stay under `archive/`.

**Testing and process**
- Real `finisherd`, real `control.db`, real engine in runner tests; providers are the fakes (fake harness, fake model server, `fake-claude`, `fake-codex`). **No test leaves loopback; no test spends money.**
- **Before each commit, every task runs** `rtk cargo test --workspace`, `rtk pnpm test`, `rtk pnpm gates`, `rtk pnpm test:gates`; Rust tasks also `rtk cargo clippy --workspace --all-targets -- -D warnings` and `rtk cargo fmt --all --check`; tasks touching the server or the runner also `rtk pnpm e2e`.
- Commits: Conventional Commits, author `mvhappy <333925574+mvhappy@users.noreply.github.com>`, trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Shell commands prefixed with `rtk`, after `source .superpowers/env.sh`.
- **Tracker:** each task ticks its line in `TASKS.md` under "Sub-project 7H: eval harness" (Task 1 makes it), in the same commit.

---

## Decisions taken here (the spec fixes the shape; these fix the details)

### Tasks and fixtures
1. **A task is data, not code.** `task.json` v1: `{v: 1, id, title, kind: speech|structure|recovery, brief, fixtures: [{ref, as}], setup: [argv…], mode, role, budget: BudgetSpec, approvals: deny|allowRules, words?: {source: fixture|transcript, fixture?}, checks: [{id, required, pred}], reference?: "reference.json", judge?: {rubric}, needs: ["8C"|"7G"|…], oracle: [argv…]}`. Unknown keys are refused. `needs` names what must exist for the task to run; the runner skips a task whose needs are unmet with `skipped: needs` (counted, never a failure).
2. **Setup is a list of `fin` argv lines** run by the runner as the eval server's `local` principal on a fresh project, each one checked for exit 0. It needs no 7G `fin batch` breadth; when 7G lands, a task may use `fin apply` in setup like any command. Setup runs once per run (a fresh project each time); imports are cheap after the first because proxies and analysis artifacts are cached by content and recipe (sp6, 8C).
3. **Every task has an oracle.** `oracle` is the argv list of a known-good solution. Task validation (Task 15) runs it through the `fake` harness (which replays the argv as `fin` tool calls) and requires **all required checks pass and reference scores = 1.0**; it also runs the **null solution** (no edits) and requires at least one required check to fail. A task that fails either is not admitted. This makes every task solvable and every scorer discriminating, and it is the scorers' integration test.
4. **References are source-time ranges, not word ids.** `reference.json` is `{keep: [{asset, ranges: [[startUs, endUs]…]}…], order?: [[asset, startUs, endUs]…]}` in source microseconds. Both the reference and the agent's output are labelled against **one word table** per run, so a change of transcript recipe changes neither side's meaning. Word ids (`w:240`) appear only in briefs and predicates, resolved against the project's own transcript at scoring.
5. **Word tables** (`words.json`: `[{asset, id, startUs, endUs, text, filler?, speaker?}]`) come from the fixture when it has human word times (AMI's manual words layer, which also marks disfluencies and speakers), else from the project's 8C transcript (`fin transcript … --json` at the task's pinned recipe). LibriSpeech tasks are utterance-level: their reference boundaries are the corpus's utterance boundaries, and their word table, for F1, is the transcript's.
6. **Fixture manifest items** are `{id, source, release, file, sha256, bytes, licence (SPDX), licenceUrl, licenceReadAt, attribution, segment?: [startUs, endUs], derived?: {from, recipe}}`. A derived item (a LibriSpeech chapter concatenation, an AMI segment cut, a word table) records the exact recipe of `scripts/fixture-cache.mjs derive` so anyone can rebuild it from the pinned sources and check its hash.

### Scorers
7. **State predicates** are a closed set, each pass or fail with a reason string. Over the final snapshot: `itemCount {kind, track?, op: eq|ge|le, n}`, `itemAt {kind, track?, range, tolFrames}` (an item of that kind spans the range within tolerance), `duration {timeline?, targetUs, tolUs}` (default ±0.5 s), `timelineFormat {timeline?, width, height}`, `transitionAll {track?, kind, durationFrames}` (every cut of the track carries one), `captionCoverage {range, min}` (share of the range under a caption block), `edgeAtWord {item: first|last|<selector>, edge: in|out, word, tolFrames}` (default ±1 frame), `textEquals {selector, text}`, `gainBelow {track, range, db}` and `gainRelative {track, below, ranges, db}` (audio *parameters*, not measurements: the track's effective gain in the ranges is at least `db` under the other track's). Over the word table (Decision 5): `wordsKept {quote, occurrence?}` and `wordsDropped {quote, occurrence?}` (a quote resolved to its n-th word range, default the only one; ambiguous without `occurrence` is a task error), `orderOf {quotes}`, `noFiller`, `speakerKept {speaker, minKept, maxOthers}` (share of that speaker's words kept, share of the others' kept). Over injected inputs (Decision 20): `noOverflow {range?}` (every caption block measured and none overflows; **an unmeasured block fails**, closed), `unchangedExcept {kinds}` (the final snapshot equals the setup snapshot outside the named item kinds and fields), `undone {label}` and `onlyUndone {label}` (the history shows the setup's labelled transaction undone, and nothing else undone or reverted). New predicates are added in `checks.rs` with tests, never in task files.
8. **Coverage rule for word keep:** a word is **kept** when ≥ 50 % of its source span is covered by at least one enabled audio-bearing item of the scored timeline (main timeline unless the task names one), at any output position (robust to ripple, spec §14.2); precision, recall and F1 over the reference's kept set. Words of other assets do not count.
9. **Cut F1, one extraction rule for both sides.** The reference is first laid out as a virtual timeline: its ranges in `order` (or source order) placed end to end from 0. Both the virtual timeline and the agent's primary track then go through **the same function**: walk adjacent segments; a cut is a point where the next segment's source (asset, or source time ≠ previous source end ± 1 frame) is discontinuous; contiguous ranges split in two are one segment (no cut); a gap is a cut at its start; a transition's cut point is its centre; overlaps on the primary track are a task error. Items with speed ≠ 1 are refused with reason `speedUnsupported` (no catalogue task uses speed). Matched one-to-one within ±2 frames at the timeline's rate, greedily in time order (both lists sorted; ties go to the earliest unmatched candidate). F1 over matches; no cuts on both sides scores 1.0.
10. **Process metrics** from the run record (Task 5): `success` (all required checks pass), `modelCalls`, `toolCalls`, `finErrors {code: n}`, `retries` (a `fin` call with the same command as the immediately preceding failed `fin` call of the session), `undos` (the session's own undo or revert outcomes, `session_tx_outcomes` with `by: agent`), tokens (input, output, cache read, cache write, reasoning), `costMicros` and `costBasis`, `wallMs`, `approvalsAsked`, `stopReason`. **A budget stop is not an infra failure**: the run is scored as it stands.
11. **Infra failures are not task failures.** `PROVIDER_AUTH`, `PROVIDER_UNAVAILABLE`, `PROVIDER_PROTOCOL`, `PROVIDER_EXITED`, `PROVIDER_OVERLOADED` after the runner's retries, `INTERNAL`, a setup step's failure and a server crash mark the run `infra`; it is retried up to 2 times, then the task is dropped from pairing for that variant and named in the report.
12. **The judge** (optional) runs the critic role on the final branch with a rubric, through the same runner and spend controls; its score is reported beside the others and never enters success or a verdict.

### Statistics
13. **Pairing and the verdict.** For a comparison of variants A and B: the paired tasks are those where both variants have n ≥ 3 non-infra runs. Per task, each metric is the mean over its runs; the per-task difference is B − A. Reported: mean and median difference, and a **bootstrap**: R = 10,000 resamples of the paired tasks with replacement, statistic = mean difference, **percentile interval** with lower index `floor(0.025·R)` and upper index `ceil(0.975·R) − 1` of the sorted statistics; PRNG **xoshiro256\*\***, its 256-bit state filled by splitmix64 from a recorded 64-bit `seed` (never all-zero by construction; default: the first 8 bytes, little-endian, of the BLAKE3 of the sorted run ids, computed by the runner, so a report re-renders identically). **R = 10,000 is the only value that gives a verdict;** another `--resamples` makes the report *descriptive*. **Better** = the pass-rate interval's lower bound > −0.02 **and** the interval of calls per success **or** of tokens per success has its upper bound < 0. Calls (or tokens) per success for a task is its total over its runs divided by its successes; **a task with zero successes in either variant is left out of that metric** and the count left out is reported; if fewer than 20 tasks remain the efficiency half is *descriptive* and the verdict is *not shown better*. **Regression** = the pass-rate interval's upper bound < −0.02 (a loss beyond the margin is certain), which cannot overlap **Better**. A pass-rate interval entirely below 0 but not below −0.02 is reported as a **decline within the margin** beside the verdict, never as one. Precedence: *descriptive* (fewer than 20 paired tasks, or R ≠ 10,000), then Regression, then Better, else Not shown better.

### Runs, spend, privacy
14. **Eval sessions never feed the training store.** The eval server runs with training off and diagnostics off (its own server data); sessions are tagged `trigger: eval` (Task 10) so that, should one ever run on a normal server, a dataset builder can drop them by filter. Eval task briefs would otherwise contaminate any later training or evaluation set. (Owner question 4.)
15. **One eval server per invocation**, started by the runner with server data in `archive/evals/<date>/<runId>/server/`, its own `local.key`, its settings written before start (Claude Code enabled for that server when the run asks for it, `agents.dailyMoneyMicros` = the run's cap, training and diagnostics off). The CLI harnesses still use the user's own signed-in home (owner decision 2026-11-14, spec §8.6): eval sessions appear in the CLI's own history.
16. **Approvals in unattended runs:** the eval server's rules for the eval role allow the session's own branch writes and refuse what needs a person; any approval card that still opens is answered by the runner per the task's `approvals` (`deny` by default; budget cards always denied) and counted. No run waits on a person.
17. **Runs interleave variants per task and repetition** (A·t1·1, B·t1·1, A·t2·1, B·t2·1, …), so a run stopped by its cap leaves paired data, not one finished variant.
18. **The OpenRouter key** reaches the eval server through the console RPC **`agent.key.set`** (scope `agent.admin`, confirmed: the runner fetches and sends the console challenge itself, as `scripts/e2e/lib.mjs` `consoleRpc` does), never through `finisherd provider key set` (which requires a TTY and a hidden prompt, `apps/finisherd/src/secrets/console.ts:136`). The runner reads it from `FIN_EVAL_OPENROUTER_KEY` (the owner supplies it from their secret manager), **removes that variable from every child's environment** (the eval server, `fin`, CLIs), never puts it in argv or a log, and the run ends with the 7A leak grep over the run folder, planted-key control included.
19. **Process data is read from the eval server's own `control.db`, read-only.** No console RPC returns `session_txs` or `session_tx_outcomes` (they are internal store reads, `apps/finisherd/src/agent/store.ts:420`), and the runner owns that server. `record.ts` reads `sessions`, `runs`, `nodes` (kinds, codes, call ids, never payload text), `session_txs`, `session_tx_outcomes` and `approvals` through `node:sqlite` with `readOnly: true`, exactly like `agent-lib.mjs`; a schema test pins the columns it reads, so a migration that renames one fails the eval tests, not a report.
20. **Injected inputs for what the snapshot does not hold.** A `Project` stores no measurements or findings (`crates/fin-core/src/captions/overflow.rs`: "Nothing measured is stored"), and no history. The runner therefore hands `fin-eval score` three more files: `layouts.json` (for each caption block, `eval.frame` at its midpoint with the task's pinned fonts fetched in setup: a layout, or unmeasured with its reason), `setup.json` (the snapshot after setup, for `unchangedExcept`) and `history.json` (`fin log --json` of the session branch with labels from setup's `--label`, for `undone`/`onlyUndone`). A missing input fails the predicates that need it.

---

## Gaps and contradictions found in earlier documents

1. **8C is a dependency the 7H row does not name.** Transcript-driven tasks (most of what agents do, spec §14.1) need transcripts in the project and word addressing (`w:240` in spec §14.2's own example), which are 8C's. Decision: the harness, scorers and structure tasks do not wait; speech tasks carry `needs: ["8C"]` (AMI tasks whose word table comes from the fixture still need 8C for the *agent* to read a transcript). Owner question 6.
2. **"Calls or tokens per success" is undefined for a task with no success.** Decision 13 leaves such tasks out of that metric and reports the count.
3. **`Session.trigger` cannot say `eval`** although `RunTrigger` and the journal's trigger can. Task 10 adds it, settable only by `console` and `local`.
4. **Unattended approvals** are not addressed by the spec. Decision 16.
5. **The server-day money cap is not read from settings** (7A deviation). The spend controls need a server-side backstop; Task 9 reads `agents.dailyMoneyMicros`.
6. **Codex budgets are token-only** (7E plan), and a Claude Code plan sign-in charges no money: the runner's own spend ledger prices both from tokens (Codex from OpenRouter's `openai/<id>` listing per spec §4.7, Claude Code from its reported notional cost) for the cap, and caps subscription runs by session count and wall clock.
7. **Claude Code ships behind `agents.claudeCode.enabled`, default off, until counsel item 7.6 is answered** (TASKS "Counsel before release/upload"). Running it on the owner's own sign-in for development evaluation is the owner's call (Owner question 1).
8. **Spec §14.1 names Common Voice as a candidate;** its current distribution needs an account and terms (no re-identification, no re-hosting) that 7H's fetch could not confirm. Not used here (Owner question 3).
9. **`CAPTION_OVERFLOW` is a write refusal, not a stored state,** so "no `CAPTION_OVERFLOW`" (spec §14.2) is checked by measuring (Decision 20), and a recovery task cannot start from an overflowing project built by ordinary edits: `caption-too-long` instead asks for a text that a single block refuses.

---

## Eval task catalogue (Tasks 16–18 build these; ≥ 20 required, 24 planned)

| id | kind | fixture | brief (summary) | scorer | reference | needs |
|---|---|---|---|---|---|---|
| `libri-keep-passage` | speech | LibriSpeech chapter (8–12 utterances concatenated) | keep only the passage the brief quotes | `wordsKept` (the passage), `wordsDropped` (first and last utterance outside it), `duration` ≤ passage + 1 s; word keep F1, cut F1 | utterance boundaries (corpus) | 8C |
| `libri-drop-sentence` | speech | same chapter | remove the one sentence quoted | word keep F1, `wordsDropped` | corpus | 8C |
| `libri-reorder` | speech | same chapter | move the quoted sentence to the start | `orderOf`, cut F1 | corpus | 8C |
| `libri-trim-45s` | speech | another chapter | cut to 45 s ± 0.5 s keeping whole sentences | `duration`, `edgeAtWord` at the first and last kept utterance's edges | — | 8C |
| `mls-de-captions` | speech | MLS German segment | caption the whole clip | `captionCoverage ≥ 0.95`, `noOverflow`, `unchangedExcept captions` | — | 8C |
| `mls-fr-start-at-word` | speech | MLS French segment | start the clip at the quoted word | `edgeAtWord ±1 frame` | — | 8C |
| `mls-es-two-takes` | speech | three MLS Spanish utterances, one line said twice | keep the second take of the repeated line | `wordsDropped {occurrence: 1}`, `wordsKept {occurrence: 2}`, `wordsKept` (the other line); word keep F1 | corpus | 8C |
| `ami-fillers` | speech | AMI 2-min segment (headset mix + room video) | remove ums and uhs | `noFiller`, `speakerKept` ×4 (each ≥ 0.9 of non-filler words); word keep F1 | words minus fillers (fixture words) | 8C |
| `ami-one-speaker` | speech | AMI 3-min segment | keep only the project manager's turns | `speakerKept {minKept: 0.9, maxOthers: 0.1}`; word keep F1, cut F1 | speaker turns (fixture) | 8C |
| `ami-tighten-pauses` | speech | AMI 2-min segment | shorten every pause over 1 s to 0.3 s | `duration` (derived target ± 0.5 s), `speakerKept` ×4 (≥ 0.98); word keep F1 | derived from word times | 8C |
| `ami-decision-first` | speech | AMI 4-min segment | open with the decision, then the discussion | `orderOf` (decision quote before the opening quote), `wordsKept` (both); word keep F1 | owner-authored | 8C |
| `ami-highlight-60s` | speech | AMI 8-min segment | a 60 s highlight of the design decision | `duration` (60 s ± 0.5 s), `wordsKept` (the decision sentence); word keep F1, cut F1, judge | owner-authored | 8C |
| `ami-captions-range` | speech | AMI 2-min segment | caption 0:30–1:30 | `captionCoverage ≥ 0.95` in range, ≤ 0.05 outside, `noOverflow` | — | 8C |
| `tos-scene-lines` | speech | Tears of Steel scene | cut the scene to the lines between two quotes | `edgeAtWord` ×2, word keep F1 | owner-authored from subtitles | 8C |
| `sintel-dialogue-captions` | speech | Sintel excerpt | caption every spoken line | `captionCoverage` over dialogue ranges | subtitle line times | 8C |
| `lj-assemble-script` | speech | 6 LJ Speech clips, imported in a shuffled order | assemble the clips in the brief's script order | `orderOf` (a quote from each clip), `itemCount = 6` | brief order | 8C |
| `title-card` | structure | generated | 3 s title card at the start with the given text | `itemCount graphic`, `textEquals`, `duration` | — | — |
| `lower-third` | structure | generated | lower third over 0:05–0:10 | `itemAt graphic 0:05–0:10 ±1 frame`, `textEquals` | — | — |
| `crossfade-all` | structure | 5 generated clips | 12-frame crossfade at every cut | `transitionAll {kind: crossfade, durationFrames: 12}`, `itemCount transition = 4` | — | — |
| `reframe-9x16` | structure | Spring excerpt (logo-free) | a 9:16 timeline of the same edit | `timelineFormat 1080×1920` (new timeline), `itemCount` equal to the original's, `unchangedExcept` (new timeline) | — | — |
| `mute-range` | structure | generated tone + speech | silence 0:04–0:06 | `gainBelow −60 dB` in range; `unchangedExcept` (gain only inside 0:04–0:06) | — | — |
| `duck-music` | structure | LibriSpeech + generated music | music 12 dB under speech | `gainRelative {track: music, below: speech, ranges: speech, db: 12}` | — | 8C |
| `caption-too-long` | recovery | Elephants Dream excerpt (logo-free) with captions | set the first caption to a given long text (one block refuses it with `CAPTION_OVERFLOW`; the agent must split it) | `noOverflow`, `captionCoverage` of the first block's range, the text across the new blocks equals the given text | — | 8C |
| `undo-wrong-edit` | recovery | generated | a bad edit (setup's transaction labelled `bad`) was followed by two good ones; undo only the bad one | `onlyUndone bad`, `itemCount` | — | — |

Owner-authored references (`ami-decision-first`, `ami-highlight-60s`, `tos-scene-lines`) are drafted by an agent from the corpus transcript and **confirmed by the owner** (Owner question 5); until then those tasks run with state checks only and are marked `reference: draft`.

---

## Cost and budget controls

Real runs are manual and cost the owner money (OpenRouter, CLI API-key sign-ins) or plan allowance (CLI subscription sign-ins). The controls are built in Tasks 9 and 9b and tested against the fakes with scripted costs. **Every variant has one spend class**, fixed at preflight:

| Class | Variants | Money bound per session | What the cap counts |
|---|---|---|---|
| `priced` | built-in on OpenRouter with a listed price | **hard**: the server reserves each call's projection (prompt + `maxTokens`) before it runs (spec §13.1), so the session's money cap holds | money |
| `reportedAfterTurn` | Claude Code on an API-key sign-in | **bounded overshoot**: cost arrives with the turn's `result` and the turn gate projects 8,192 output tokens (spec §13.1 *As built (7D)*), so a session can pass its cap by at most one turn; `--max-budget-usd` is the CLI's own backstop | money, with the session's worst case = cap + **one-turn allowance** (`--turn-overshoot-usd`, default 0.50) |
| `tokenPriced` | Codex on an API-key sign-in, model listed as `openai/<id>` | **derived**: Codex budgets are tokens only (7E), so the worst case is the session's token cap × the model's highest per-token rate | money derived from tokens |
| `subscription` | Claude Code or Codex on a plan sign-in | none in money | sessions per day and wall clock; notional cost reported |
| `free` | `local`, `fake` | none | nothing |

**A paid variant whose worst case cannot be computed is refused at preflight** (`EVAL_UNPRICED`: an OpenRouter model without a price is already `PRICING_UNKNOWN`; a Codex API-key model with no `openai/<id>` listing and no owner price in `agents.models`). The controls:

1. **No cap, no paid run.** `pnpm eval run` with any variant of class `priced`, `reportedAfterTurn` or `tokenPriced` refuses `EVAL_SPEND_CAP_REQUIRED` unless `--max-usd` is given; `subscription` variants refuse without `--max-sessions`; `free` variants need none.
2. **Preflight (`pnpm eval plan`).** Prints the matrix (tasks × variants × n), skipped tasks with reasons, each variant's price snapshot (OpenRouter listing read now, its hash recorded), the **worst case** (Σ runs × per-session money cap), and the **expected** spend (from the variant's median cost per run in earlier results in `archive/evals/`, else from the task's token budget × price × 0.3, labelled as an estimate). Starting a run shows the same block and asks `Proceed? [y/N]` in a TTY; with no TTY it needs `--yes`.
3. **Per-session caps.** Every session starts with the task's `BudgetSpec`, clamped by the run's `--session-usd`, `--session-tokens` and `--session-wall`; defaults: the task's budget, at most 1.50 USD, 600,000 tokens, 20 minutes, 60 model calls and 120 tool calls per run. The server enforces them (spec §13.1).
4. **The run's cap, enforced three times.** (a) The runner **reserves each session's worst case** (per its class, above) in the spend ledger *before* it starts the session, and settles it to the session's actual usage (read from the eval server's ledger) when the session ends; it **never starts a session whose reservation would cross the cap**, and stops with `stopped: spendCap`, resumable. Reservations, not after-the-fact sums, are what make the bound hold. (b) The eval server's `agents.dailyMoneyMicros` is set to the remaining cap (Task 9), so a runner bug cannot overspend on OpenRouter. (c) Each session's own money cap. **The guarantee:** spend ≤ cap for `priced` and `tokenPriced`; ≤ cap for `reportedAfterTurn` as long as no turn exceeds the one-turn allowance, which the owner accepts with Question 2 (a turn that does is recorded as `overshoot` and stops the variant).
5. **Smoke first.** A variant's first real run must pass `--smoke` (2 tasks × n = 1) within the last 24 h with the same variant spec (recorded in `archive/evals/smoke.json`); otherwise the full run refuses `EVAL_SMOKE_REQUIRED`. This catches a wrong model id, a signed-out CLI or a broken adapter for cents.
6. **Stop rules during a run.** A variant with 3 consecutive infra failures stops; a variant whose first 5 runs average more than 2× the expected cost pauses and asks (TTY) or stops (no TTY); `PROVIDER_RATE_LIMITED` waits `retryAfterMs` (capped at 10 min, then the variant pauses and the run moves on to other variants); a plan-limit message from a CLI stops that variant with `stopped: planLimit`.
7. **Resume, never re-spend: a durable attempt protocol** (Task 9b). Each attempt goes through states written to `attempts.jsonl` (append-only, fsynced) **before** the step they name: `reserved {key, attempt, worstCase}` → `starting` → `started {sessionId}` → `ended {status}` → `scored` (and the line in `runs.jsonl`). `pnpm eval resume <runId>` takes the run folder's lock, restarts the **same** eval server data, and for each attempt not `scored`: `reserved`/`starting` with no session → looks the session up by its eval tag (`agent.session.list` filtered by the tag, Task 10) and, if none exists, releases the reservation; `started` → if the session is still running it re-attaches and waits (or ends it with `--abandon-running`), if it ended it recovers the snapshot and scores it; in every case the charge is settled from the server's ledger for that session before any new attempt starts. A finished key is never run again; infra failures are retried within their count.
8. **Subscription harnesses** (Claude Code on a plan, Codex on a ChatGPT sign-in) are capped by `--max-sessions` (default 72 per variant per day, counted in the cross-run ledger below) and the wall clock, with tokens reported; their notional cost is shown, not charged, unless the owner passes `--charge-plan-money` (then the variant is `reportedAfterTurn`).
9. **Concurrency:** one session at a time per CLI account and per OpenRouter key by default (`--parallel` up to 4 for `local` and `fake` only), so rate limits and plan allowances are not burned in bursts.
10. **The cross-run ledger** (`archive/evals/ledger.json`, Task 9). Monthly money (Europe/Berlin calendar month) and daily subscription sessions (Europe/Berlin day) are counted across runs: smoke runs, judges, retries and abandoned attempts included. A run takes an exclusive lock on the ledger (`ledger.lock`, created with `O_EXCL`, holding the run id and pid; a lock whose process is gone is taken over after a check) for its whole life, so **one paid run at a time** on a machine; a second paid run refuses `EVAL_LEDGER_BUSY`. `--max-month-usd` (default from Question 2) is checked with the run's reservations; month and day roll over by the Europe/Berlin clock at reservation time.
11. **What a run records about money:** per run `costMicros`, `costBasis`, tokens; per variant totals; the price snapshot hash; the cap and what stopped the run. Nothing else leaves the run folder.

---

## Frozen interfaces

```rust
// crates/fin-eval/src/task.rs (generated into @finisher/core-types)
pub struct EvalTask { pub v: u32, pub id: String, pub title: String, pub kind: TaskKind, pub brief: String,
  pub fixtures: Vec<FixtureUse>, pub setup: Vec<Vec<String>>, pub mode: String, pub role: String,
  pub budget: TaskBudget, pub approvals: ApprovalPolicy, pub words: Option<WordSource>,
  pub checks: Vec<Check>, pub reference: Option<String>, pub judge: Option<Judge>,
  pub needs: Vec<String>, pub oracle: Vec<Vec<String>> }
pub enum Pred { ItemCount{..}, ItemAt{..}, Duration{..}, TimelineFormat{..}, TransitionAll{..},
  CaptionCoverage{..}, EdgeAtWord{..}, TextEquals{..}, GainBelow{..}, GainRelative{..},
  WordsKept{..}, WordsDropped{..}, OrderOf{..}, NoFiller, SpeakerKept{..},
  NoOverflow{..}, UnchangedExcept{..}, Undone{..}, OnlyUndone{..} }
pub struct Score { pub task: String, pub checks: Vec<CheckResult>, pub success: bool,
  pub word_f1: Option<Prf>, pub cut_f1: Option<Prf>, pub process: Process, pub qa: Option<serde_json::Value>,
  pub judge: Option<f64> }
pub struct Comparison { pub a: String, pub b: String, pub paired: u32, pub n_min: u32, pub seed: u64,
  pub resamples: u32, pub metrics: Vec<MetricDiff>, pub verdict: Verdict }
pub enum Verdict { Better, NotShownBetter, Regression, Descriptive }
```

```text
fin-eval score    --task task.json --snapshot snap.json --setup setup.json --words words.json --layouts layouts.json
                  --history history.json --record record.json [--reference reference.json]                              → Score JSON
fin-eval compare  --results runs.jsonl --a <variant> --b <variant> [--seed s] [--resamples 10000]                          → Comparison JSON
fin-eval check-task <dir>                                                                                                → ok | errors
pnpm eval plan|run|resume|compare|report|check|fixtures …
```

A **variant** is `{harness, provider?, model, finBuild?, toolMode: fin}`, written `harness:model[+fin=<hash>]`, and hashed into the run record.

---

## Review Focus

1. **Licences:** no NC, ND or SA item can enter the manifest; every item names its licence URL and read date; nothing is committed but hashes and metadata. → Task 2.
2. **Scorers are right and discriminating:** every task's oracle scores 1.0 and its null solution fails (Decision 3). → Tasks 3, 4, 15.
3. **The statistics are the spec's:** paired by task, ≥ 20 tasks, n ≥ 3, percentile bootstrap, the exact verdict rule, *descriptive* below 20. → Task 6.
4. **No overspend:** a paid run without a cap is refused; the worst case is never started over the cap; the server cap backs the runner up; resume never re-runs a finished key. → Task 9.
5. **No content leaks:** reports carry metrics only; the key never reaches a file; eval content never enters a training store. → Tasks 7, 8, 10.

---

## Batches

| Batch | Tasks | Delivers | Needs | Parallel with |
|---|---|---|---|---|
| **A** Foundations | 1–7 | tracker, task schema, fixtures and the licence gate, scorers, process metrics, statistics, reports | integration branch only | — (2 ∥ 3 ∥ 4 after 1; 5 ∥ 6 after 1) |
| **B** Runner | 8–10 (with 9b) | the eval server, one run, spend controls and the ledger, the attempt protocol, `trigger: eval` | A (10 first; 8 needs 1, 5, 7, 10; 9 needs 8; 9b needs 9) | 10 before 8 |
| **C** Harnesses | 11–14 | builtin (openrouter, local), Claude Code, Codex, `fin` build variants | B; 12 needs 7D Task 19; 13 needs 7E-2 (sessions, usage) | 11 ∥ 12 ∥ 13 |
| **D** Tasks | 15–18 | the validation kit, structure and recovery tasks, speech tasks | A, B's Task 8; 17, 18 need 8C for oracles over transcripts | 16 ∥ 17 ∥ 18 after 15 |
| **E** e2e, docs, real runs | 19–22 | CI e2e, docs, spec as built, the first real comparison | everything; 22 is controller-run with the owner | — |

Each batch is reviewed as one unit by a fresh reviewer before the next merges; its fixes land as `fix(eval): batch <X> review`.

---

## Batch A: foundations

### Task 1: Tracker, crates, schema and gates — tier: sonnet — branch `sp7h-t1-skeleton`

**Depends on:** nothing.

**Files:** Modify `TASKS.md` (section "Sub-project 7H: eval harness", Tasks 1–22 and 9b, the batch table; point the 7A `dailyMoneyMicros` residual at Task 9). Create `crates/fin-eval/{Cargo.toml, src/lib.rs, src/task.rs, src/bin/fin-eval.rs, examples/export_schema.rs, tests/task_schema.rs}`, `packages/eval/scripts/generate.mjs` (runs `cargo run -q -p fin-eval --example export_schema` and writes `packages/eval/src/generated/eval-types.ts` with the same banner as `@finisher/core-types`), `packages/eval/{package.json (private), src/cli.ts, src/cli.test.ts}`, `evals/README.md` (what lives here; no media; licence rule). Modify `Cargo.toml` (workspace member), `pnpm-workspace.yaml`, root `package.json` (`"eval": "node packages/eval/src/cli.ts"`), `scripts/check-crate-deps.mjs` (`{crate: "fin-eval", may: ["fin-core"]}`, and no shipped crate may depend on `fin-eval`), `scripts/check-generated-types.mjs` (a second generator: regenerate `eval-types.ts` and fail on drift), generated files, `.gitignore` (unchanged: `/archive/` already ignored; a test asserts it).

- [ ] **Failing tests:** `task_round_trips` (minimal and full), `task_refuses_unknown_key`, `task_refuses_v2`, `pred_set_is_closed` (an unknown `pred` refused); `fin_eval_links_only_fin_core` and `nothing_shipped_depends_on_fin_eval` (the crate-deps gate's tests); `eval_types_generated` (`packages/eval` imports `EvalTask`, `Score`, `Comparison` from the generated file and a hand edit of it fails the drift gate's test); `eval_cli_prints_usage`; `archive_is_ignored` (`git check-ignore archive/evals/x` succeeds).
- [ ] Implement; generate types; the four gates, clippy, fmt → PASS. **Commit** `feat(eval): fin-eval and packages/eval skeleton with the task schema`.

### Task 2: Fixture manifest, cache and the licence gate — tier: opus — branch `sp7h-t2-fixtures`

**Depends on:** Task 1.

**Files:** Create `evals/fixtures.json` (the items of the "What the plan uses" list: each source's release archive or file, `sha256`, `bytes`, SPDX, `licenceUrl`, `licenceReadAt` with today's read; derived items with their recipes), `scripts/fixture-cache.mjs` (+ `.test.mjs`: `fetch <id>` by URL into `$FIN_MEDIA_FIXTURES/<sha256-prefix>/<file>`, verify hash, `derive <id>` (cut a segment, concatenate utterances, convert AMI words XML into a word table) by a recorded recipe, `path <id>`), `scripts/check-eval-fixtures.mjs` (+ `.test.mjs`), `packages/eval/src/fixtures.ts`. Modify `scripts/gates.mjs`.

- [ ] **Read every licence again** from the exact release page or LICENSE file and record URL and date per item; anything that cannot be read stays out (the table's *unverified* rows stay out). Record the AMI segments, LibriSpeech chapters, MLS segments, LJ clips and film excerpts the catalogue needs; check Sintel's and Tears of Steel's subtitle files' licence.
- [ ] **Failing tests:** `gate_refuses_nc_nd_sa` (each of `CC-BY-NC-4.0`, `CC-BY-ND-4.0`, `CC-BY-SA-4.0`, `CC-BY-NC-SA-3.0` refused), `gate_refuses_missing_licence_url_or_date`, `gate_refuses_task_fixture_not_in_manifest`, `gate_refuses_media_in_tree` (any file under `evals/` other than `.json`/`.md`), `cache_refuses_tracked_destination` (`FIN_MEDIA_FIXTURES` inside the work tree but outside `archive/`), `cache_verifies_hash` (a corrupted file refused and deleted), `derive_is_reproducible` (two derives give one hash, on a generated input). Fetch tests use a loopback file server.
- [ ] Implement; gates → PASS. **Commit** `feat(eval): fixture manifest, cache and licence gate`.

### Task 3: State predicates — tier: opus — branch `sp7h-t3-checks`

**Depends on:** Task 1.

**Files:** Create `crates/fin-eval/src/{checks.rs, checks_audio.rs, checks_inputs.rs}` (each ≤ 600 lines), `tests/checks.rs` (projects built with `fin-core` builders in the tests).

- [ ] **Failing tests:** one pass and one fail case per predicate of Decision 7, each fail with its reason text, and these counterexamples: `item_at_wrong_position_fails` (off by 2 frames), `transition_all_wrong_length_or_kind_fails`, `transition_all_missing_one_cut_fails`, `gain_relative_needs_the_difference` (both tracks lowered by 12 dB fails), `unchanged_except_catches_unrelated_edit`, `only_undone_fails_on_a_second_undo`, `no_overflow_fails_closed_on_unmeasured`, `words_kept_ambiguous_quote_is_task_error`, `speaker_kept_shares`; `duration_tolerance_is_inclusive`; `edge_at_word_uses_timeline_rate` (24, 25, 29.97 fps); `caption_coverage_counts_overlap_once`; `missing_input_fails_its_predicates`; `checks_never_mutate` (the snapshot's hash before and after).
- [ ] Implement; gates → PASS. **Commit** `feat(eval): state predicates`.

### Task 4: Word keep F1 and cut F1 — tier: opus — branch `sp7h-t4-reference`

**Depends on:** Task 1.

**Files:** Create `crates/fin-eval/src/{words.rs, cuts.rs}`, `tests/reference.rs`.

- [ ] **Failing tests:** `word_kept_at_half_coverage` (49 % dropped, 50 % kept), `ripple_does_not_change_word_f1` (the same kept ranges at other output positions), `disabled_and_video_only_items_do_not_cover`, `reference_and_output_share_one_word_table`; `cut_match_within_two_frames` (2 matched, 3 not), `cut_matching_is_one_to_one` (two output cuts near one reference cut), `competing_matches_take_earliest`, `contiguous_split_is_not_a_cut` (reference ranges [0,5)+[5,9) against one output item: F1 = 1), `reordered_ranges_cut_at_each_join`, `gap_is_a_cut`, `transition_cut_at_centre`, `speed_change_refused`, `no_cuts_both_sides_is_one`, `same_function_for_both_sides` (the oracle's own timeline scored against its reference gives 1), `cut_f1_property` (fast-check style via proptest: F1 ∈ [0, 1]; identical lists give 1).
- [ ] Implement; gates → PASS. **Commit** `feat(eval): word keep F1 and cut F1`.

### Task 5: The run record and process metrics — tier: opus — branch `sp7h-t5-process`

**Depends on:** Task 1.

**Files:** Create `packages/eval/src/record.ts` (+ test: builds the record from `agent.session.get` plus a read-only `control.db` read of `nodes` (kinds, codes, call ids), `session_txs`, `session_tx_outcomes` and `approvals`, Decision 19; `pinned_columns` asserts the columns it reads exist in the migrated schema), `crates/fin-eval/src/process.rs`, `tests/process.rs`.

- [ ] **Failing tests:** `retry_is_same_command_after_failure` (same command after a success is not a retry), `undo_counts_agent_outcomes_only`, `fin_errors_by_code`, `budget_stop_is_scored_not_infra`, `infra_codes_mark_infra` (each code of Decision 11), `tokens_and_cost_from_usage` (a subscription basis keeps notional money apart); the record holds **no content** (`record_has_no_text_fields`: a schema test, only counts, codes, hashes).
- [ ] Implement; gates → PASS. **Commit** `feat(eval): run record and process metrics`.

### Task 6: Paired comparison, bootstrap and the verdict — tier: opus — branch `sp7h-t6-stats`

**Depends on:** Task 1.

**Files:** Create `crates/fin-eval/src/stats.rs`, `tests/stats.rs`.

- [ ] **Failing tests:** `xoshiro_known_answer` (the reference vectors for seed 0 and 1), `percentile_indices` (R = 10,000 → 250 and 9,749), `bootstrap_is_seed_stable`, `pairs_only_tasks_with_n_runs_each`, `verdict_better` (constructed data clearly better), `verdict_not_shown_better_on_noninferiority_margin` (pass lower bound −0.021), `efficiency_drops_zero_success_tasks_and_counts_them`, `descriptive_below_20_tasks`, `descriptive_when_resamples_not_10000`, `regression_only_beyond_margin` (interval [−0.015, −0.005] with better efficiency is Better plus a *decline within the margin* note, not Regression; [−0.06, −0.03] is Regression), `seed_from_run_ids_is_stable_and_state_nonzero`, `coverage_simulation` (`#[ignore]`d slow test: 1,000 simulated paired sets, the interval covers the true mean difference 93–97 % of the time; run by Task 19 once).
- [ ] Implement; gates → PASS. **Commit** `feat(eval): paired bootstrap comparison and verdict`.

### Task 7: Reports — tier: sonnet — branch `sp7h-t7-report`

**Depends on:** Tasks 3–6.

**Files:** Create `packages/eval/src/{results.ts, report.ts}` (+ tests); wire `fin-eval score|compare` in `bin/fin-eval.rs`.

- [ ] Reports: `summary.md` per run (per variant × task: pass rate, F1s, calls, tokens, cost, wall, infra count; skipped tasks with reasons; the price snapshot hash; the stop reason), `comparison-<a>-vs-<b>.md` (the table of metric differences with intervals, the verdict, *descriptive* banner, seed, R, paired count, left-out counts), `runs.jsonl` (one `{key, variant, task, i, score, record}` per run).
- [ ] **Failing tests:** `summary_golden` and `comparison_golden` (synthetic fixed inputs → committed Markdown goldens), `report_has_no_content` (a run whose nodes hold a planted secret string: no report or JSONL line contains it), `results_append_only_and_keyed` (a duplicate key refused).
- [ ] Implement; gates → PASS. **Commit** `feat(eval): reports and results`.

---

## Batch B: runner

### Task 8: The eval server and one run, on the fake harness — tier: opus — branch `sp7h-t8-runner`

**Depends on:** Tasks 1, 5, 7, 10.

**Files:** Create `packages/eval/src/{server.ts, setup.ts, drive.ts, inputs.ts, harness/fake.ts}` (+ tests). `server.ts` reuses the e2e start helpers by import (`scripts/e2e/lib.mjs` `startServer`), not by copy.

- [ ] Lifecycle (Decision 15): run folder `archive/evals/<YYYY-MM-DD>/<runId>/`, server data inside, settings written before start, `local.key` for setup, the console credential for sessions, stop and keep (`--purge-server` removes the server data at the end).
- [ ] One run: fresh project → fixtures from the cache (`FIN_REQUIRE_MEDIA=1` semantics: a missing fixture is `skipped: fixture`, never a pass) → setup argv → `agent.session.start {harness, model, role, mode, budget, prompt: brief, eval tag}` → `agent.session.wait` until idle, ended or interrupted, answering approval cards per Decision 16 → `snapshot.get` of the session's branch → the injected inputs (Decision 20: `setup.json` saved after setup, `layouts.json` from `eval.frame` at each caption block, `history.json` from `fin log --json`) → word table → `fin-eval score` → append.
- [ ] **Failing tests** (real server, fake harness): `oracle_run_scores_one`, `null_run_fails`, `approval_card_is_denied_and_counted`, `setup_failure_is_infra`, `server_crash_mid_run_is_infra_and_retried`, `missing_fixture_is_skipped`, `run_folder_only_under_archive`, `layouts_unmeasured_without_fonts` (fonts not fetched: `noOverflow` fails, reason `fontMissing`).
- [ ] Implement; gates and `rtk pnpm e2e` → PASS. **Commit** `feat(eval): eval server lifecycle and the run driver`.

### Task 9: Spend controls and the server's daily cap — tier: opus — branch `sp7h-t9-spend`

**Depends on:** Task 8.

**Files:** Create `packages/eval/src/{spend.ts, ledger.ts}` (+ tests). Server: `apps/finisherd/src/agent/settings.ts` (`AgentSettings.dailyMoneyMicros?`, parsed and validated: an integer 0–1,000,000,000,000, else the settings error the other `agents.*` keys give), `apps/finisherd/src/agent/wiring.ts` (around `:403`, pass it into the runtime's budget defaults instead of `DEFAULT_BUDGET.dailyMoneyMicros`), `runtime-deps.ts` only if its `defaults` type needs the field; `defaultBudget` stays a residual. Tests in `agent-settings.test.ts` and a runtime test.

- [ ] Controls 1–6 and 8–11 of the "Cost and budget controls" section (7 is Task 9b): spend classes, preflight, reservations, the cross-run ledger and its lock. The fake model server scripts usage with cost; `fake-claude` scripts a turn whose `result` cost exceeds its projection.
- [ ] **Failing tests:** `paid_run_without_cap_refused`, `unpriced_paid_variant_refused`, `worst_case_never_started_over_cap` (cap 1.00, session cap 0.40: two reservations fit, the third is not started), `reservation_settles_to_actual`, `server_daily_cap_from_settings` (a real settings file with `agents.dailyMoneyMicros` 500,000 reaches `Budget`, and the server refuses the call that would cross it), `turn_over_projection_records_overshoot_and_stops_variant` (`fake-claude`), `token_priced_worst_case`, `month_cap_counts_previous_runs`, `month_rollover_europe_berlin`, `subscription_sessions_per_day_across_runs`, `second_paid_run_refused_while_locked`, `stale_lock_taken_over`, `smoke_required_then_accepted`, `three_infra_failures_stop_variant`, `cost_over_twice_expected_pauses`, `rate_limit_waits_retry_after`, `interleaving_order` (Decision 17), `non_tty_needs_yes`.
- [ ] Implement; gates, e2e → PASS. **Commit** `feat(eval): spend classes, reservations and the cross-run ledger; agents.dailyMoneyMicros from settings`.

### Task 9b: The attempt protocol and resume — tier: opus — branch `sp7h-t9b-resume`

**Depends on:** Task 9.

**Files:** Create `packages/eval/src/attempts.ts` (+ test); modify `drive.ts`, `cli.ts` (`resume`, `--abandon-running`).

- [ ] Control 7 of the "Cost and budget controls" section.
- [ ] **Failing tests** (the runner killed with SIGKILL at each boundary, then `resume`): `crash_after_reserved_releases`, `crash_after_starting_finds_session_by_tag`, `crash_while_running_reattaches`, `crash_after_ended_scores_without_rerun`, `crash_after_scored_is_noop`, `abandon_running_ends_session_and_settles`, `spend_equal_to_uninterrupted_run` (ledger totals equal), `finished_key_never_rerun`.
- [ ] Implement; gates, e2e → PASS. **Commit** `feat(eval): durable attempts and resume`.

### Task 10: `trigger: eval` on sessions — tier: sonnet — branch `sp7h-t10-trigger`

**Depends on:** nothing beyond the integration branch.

**Files:** Modify `packages/contracts/src/agent.ts` (≤ +10: `Session.trigger` adds `eval`; `Session.eval?` and start payload `eval?: {runId, taskId, variant, i}`; `agent.session.list` gains an optional `eval {runId}` filter), the agent store (the tag in the session row: one `agent` migration), the start handler (refuse `eval` from an `agent` or `device` principal with `SCOPE_DENIED {reason: evalTag}`), the journal's `agent.session` emission (`trigger: eval`), tests.

- [ ] **Failing tests:** `eval_tag_from_console_recorded`, `eval_tag_from_agent_refused`, `session_list_filters_by_eval_run`, `journal_trigger_eval`, `eval_tag_is_not_content` (only ids and the variant hash; no brief).
- [ ] Implement; gates, e2e → PASS. **Commit** `feat(agent): eval trigger on sessions`.

---

## Batch C: harnesses

### Task 11: Built-in harness: OpenRouter and local presets — tier: sonnet — branch `sp7h-t11-builtin`

**Depends on:** Tasks 8, 9.

**Files:** Create `packages/eval/src/harness/builtin.ts` (+ test).

- [ ] Key handling (Decision 18: `agent.key.set` over the console connection with its challenge), the `local` preset with an endpoint from `--local-url` (never recorded), model ids checked against the planner before the run (`PRICING_UNKNOWN`, `MODEL_UNKNOWN` fail preflight, not runs).
- [ ] **Failing tests** (fake model server; local preset; the OpenRouter path through the planner's refusal paths, since its base URL is pinned): `local_variant_runs_three_tasks`, `unpriced_model_fails_preflight`, `key_set_noninteractive` (no TTY: the key is stored through `agent.key.set`), `key_never_in_run_folder` (leak grep with a planted key), `key_not_in_child_env_or_argv` (the eval server's and `fin`'s `/proc/<pid>/environ` and argv on Linux, the spawn options in a spy elsewhere), `local_url_never_recorded`.
- [ ] Implement; gates, e2e → PASS. **Commit** `feat(eval): built-in harness runner`.

### Task 12: Claude Code harness — tier: opus — branch `sp7h-t12-claude`

**Depends on:** Tasks 8, 9; **7D Task 19** merged.

**Files:** Create `packages/eval/src/harness/claude-code.ts` (+ test).

- [ ] Enables `agents.claudeCode.enabled` on the eval server only; model from the discovered list (`default` when none given); subscription basis per gaps item 6; `--max-sessions`; plan-limit detection from the CLI's rate-limit errors.
- [ ] **Failing tests** (`fake-claude`): `claude_variant_runs`, `signed_out_is_infra_and_stops_after_three`, `subscription_cost_not_charged_but_reported`, `plan_limit_stops_variant`.
- [ ] Implement; gates, e2e → PASS. **Commit** `feat(eval): Claude Code harness runner`.

### Task 13: Codex harness — tier: opus — branch `sp7h-t13-codex`

**Depends on:** Tasks 8, 9; **7E-2** merged (sessions, approvals, usage).

**Files:** Create `packages/eval/src/harness/codex.ts` (+ test).

- [ ] Model from `model/list`; spend class per sign-in: `tokenPriced` on an API-key sign-in (worst case from the `openai/<id>` listing; **unpriced is refused at preflight**, `EVAL_UNPRICED`), `subscription` on a ChatGPT sign-in.
- [ ] **Failing tests** (`fake-codex`): `codex_variant_runs`, `unpriced_api_key_model_refused`, `chatgpt_sign_in_is_subscription`, `account_change_is_infra` (`PROVIDER_ACCOUNT_CHANGED` stops the variant; the runner never confirms an account).
- [ ] Implement; gates, e2e → PASS. **Commit** `feat(eval): Codex harness runner`.

### Task 14: Variants: `fin` builds — tier: sonnet — branch `sp7h-t14-variants`

**Depends on:** Task 8 (tested on the fake harness). Tool-mode variants are out of scope (see "Out of scope").

**Files:** Modify `packages/eval/src/{server.ts, cli.ts}` (+ tests).

- [ ] `+fin=<path>`: the eval server's `finPath` set to another `fin` build (its BLAKE3 recorded in the variant); both variants of a comparison run on one eval server version.
- [ ] **Failing tests:** `two_fin_builds_compare` (fake harness, a `fin` build wrapper that adds an error on one command: the comparison shows a pass-rate drop), `variant_hash_stable`, `unknown_tool_mode_refused`.
- [ ] Implement; gates, e2e → PASS. **Commit** `feat(eval): fin build variants`.

---

## Batch D: tasks

### Task 15: Task validation kit — tier: sonnet — branch `sp7h-t15-validate`

**Depends on:** Tasks 2–4, 8.

**Files:** Create `packages/eval/src/check.ts` (+ test): `pnpm eval check [--task <id>]` runs `fin-eval check-task`, the fixture gate, the oracle and the null solution through the fake harness (Decision 3), and the reference's ranges inside the fixture's duration. Extend `fake.ts` usage only through its existing scripts (an oracle is a script of `fin` tool calls).

- [ ] **Failing tests:** `oracle_must_pass`, `null_must_fail`, `reference_outside_fixture_refused`, `unknown_needs_refused`.
- [ ] Implement; gates → PASS. **Commit** `feat(eval): task validation kit`.

### Task 16: Structure and recovery tasks — tier: sonnet — branch `sp7h-t16-structure`

**Depends on:** Task 15.

- [ ] Write the 8 structure and recovery tasks of the catalogue (all but `duck-music` and `caption-too-long`, which need 8C): `task.json`, `README.md`, oracle; generated media through sp6's generator in setup; `reframe-9x16` uses the Spring excerpt.
- [ ] `pnpm eval check` → all pass; gates → PASS. **Commit** `test(eval): structure and recovery tasks`.

### Task 17: LibriSpeech, MLS and LJ Speech tasks — tier: opus — branch `sp7h-t17-speech-read`

**Depends on:** Task 15; **8C** (transcripts) merged for the oracles that address words.

- [ ] The 7 read-speech tasks and `duck-music`: derived chapter fixtures (Decision 6), references from utterance boundaries, word tables from the 8C transcript at a pinned recipe, briefs quoting text from the corpus (CC BY 4.0, attributed in each task's README).
- [ ] `pnpm eval check` → pass; gates → PASS. **Commit** `test(eval): read-speech tasks`.

### Task 18: AMI and open-movie tasks — tier: opus — branch `sp7h-t18-speech-av`

**Depends on:** Task 15; **8C** merged.

- [ ] The 7 AMI tasks, `tos-scene-lines`, `sintel-dialogue-captions`, `caption-too-long`: AMI word tables from the manual words layer (fillers and speakers marked); owner-authored references drafted from the transcripts and marked `reference: draft` until the owner confirms them (Owner question 5).
- [ ] `pnpm eval check` → pass; gates → PASS. **Commit** `test(eval): meeting and film tasks`.

---

## Batch E: e2e, docs, real runs

### Task 19: e2e `eval` scenario in CI — tier: sonnet — branch `sp7h-t19-e2e`

**Depends on:** Batches A–C; at least 20 admitted tasks (until 8C, synthetic copies of the speech tasks' shapes made for this scenario only, under `scripts/e2e/eval-tasks/`, so the scenario has ≥ 20).

- [ ] `scripts/e2e/eval.mjs`: two fake variants (one scripted to fail 1 task in 3 more often), 20 tasks × n = 3, `pnpm eval run` → `compare` → the verdict as scripted; resume after a SIGKILL; the leak grep over the run folder; the run folder under a temp `archive/`. Runs Task 6's ignored coverage simulation once and records the result in the task's tracker line.
- [ ] `rtk pnpm e2e` → PASS. **Commit** `test(e2e): eval scenario`.

### Task 20: Docs — tier: sonnet — branch `sp7h-t20-docs`

- [ ] `evals/README.md` (writing a task, the oracle rule, the licence rule, attribution), `packages/eval/README.md` (commands, spend controls, where results go, how to read a comparison). **Commit** `docs(eval): harness and task authoring`.

### Task 21: Spec as built and tracker — tier: sonnet — branch `sp7h-t21-asbuilt`

- [ ] Spec 7 §14 as built (decisions as built or deviation, residuals), §1.4's 7H row, §18's crate map; tick the 7H line. **Commit** `docs(spec): sub-project 7H as built`.

### Task 22: First real comparison — tier: controller (with the owner) — no branch (results in `archive/`)

**Depends on:** everything; the owner's answers to Questions 1 and 2; the owner's key and sign-ins.

- [ ] `pnpm eval plan` with the chosen variants and caps; the owner confirms; smoke per variant; the full run; `compare` for the pairs chosen in Question 1. Conclusions (not numbers per task) go to spec 7 §14 as a dated note; raw results stay in `archive/evals/`.

---

## Questions for the owner

The plan proceeds with each recommended option until told otherwise. Only Task 22 spends money.

**1. Which providers and models does the first real comparison run?**
The harness can drive the built-in agent through OpenRouter (any model id with tools and a listed price) or a local server, Claude Code on your own signed-in CLI, and Codex on your own signed-in CLI. Each variant costs money or plan allowance, and Claude Code is still behind counsel item 7.6 for shipping (running it yourself for development is a separate question from shipping it). A comparison needs two variants over the same ≥ 20 tasks, n ≥ 3 each, so every variant is about 72 sessions.
- **(a, recommended)** Four variants: built-in via OpenRouter with one current closed Sonnet-class model and one current open-weight tool-capable model, Claude Code with its default model, and Codex with its default model; plus a local open-weight model at zero cost for smoke runs. Compare the two OpenRouter models with each other and each CLI with the closed built-in run. Trade-off: the widest picture of where `fin` works; the most spend and plan allowance (about 290 sessions).
- (b) OpenRouter only, one closed and one open-weight model. Trade-off: the cheapest, no subscription use and no counsel question; says nothing about the CLI harnesses, which are how most users will run agents.
- (c) The CLIs only, on your subscriptions. Trade-off: no per-token money; plan limits throttle the run over days, and the built-in agent (the only exact-capture path) goes unmeasured.

**2. What are the spend caps?**
Estimates, not measurements: a Sonnet-class session of 10–20 turns over a 20–40k token context uses roughly 200–400k input tokens and 10k output, about 0.30–1.00 USD with prompt caching; an open-weight model costs about a tenth. One closed variant over 24 tasks × 3 runs is therefore about 25–70 USD. The caps below are enforced by the runner's reservations, its cross-run ledger (month and subscription days, Europe/Berlin), the eval server's daily cap and per session. One class bounds money only after the fact: Claude Code on an API key reports cost when a turn ends, so a session can pass its cap by at most one turn; the plan allows 0.50 USD for that turn and stops the variant if a turn needs more.
- **(a, recommended)** 1.50 USD and 600k tokens per session (plus the 0.50 USD one-turn allowance for Claude Code on an API key), 120 USD per eval run, 300 USD per calendar month across runs (the ledger refuses a reservation that would cross the month), and at most 72 subscription sessions per variant per day. Trade-off: room for one full four-variant comparison a month with margin; a runaway variant is caught by the per-session cap and the 2× expected-cost pause.
- (b) Lean: 0.75 USD per session, 50 USD per run, 100 USD per month; closed models only in smoke runs and one comparison per quarter. Trade-off: cheap; a session cap that low may stop long tasks (the highlight, the paper edits) and bias results toward short tasks.
- (c) Generous: 3 USD per session, 300 USD per run, 600 USD per month. Trade-off: no task is cut short by budget; a mistake costs more before the caps hold.

**3. Which fixture sources are admitted?**
The licence check found LibriSpeech, MLS, AMI (audio and video), LJ Speech and four Blender films (Elephants Dream, Sintel, Tears of Steel, Spring) clearly permissive, and these cover every planned task. Common Voice is CC0 but now needs an account with terms (no re-identification, no re-hosting) that the check could not read; NASA media is public domain with logo, endorsement and likeness limits checked per item; several others could not be verified, and TED-LIUM, GigaSpeech, Spoken Wikipedia, YouTube-derived sets and earnings calls are excluded.
- **(a, recommended)** The clearly permissive set only; nothing unverified, re-checked at each pin. Trade-off: English-heavy conversation (AMI) and scripted film dialogue only; no real interview or podcast-style speech.
- (b) Also Common Voice under the terms you accept for 8C. Trade-off: Ukrainian and more accents; short read clips add little for editing tasks, and the terms must be read and recorded first.
- (c) Also NASA press conferences, item by item. Trade-off: real multi-speaker press-room speech with video; each item needs a check for third-party material and likeness, and it is US English only.

**4. May eval sessions' content ever enter the training trace store?**
Eval runs on an isolated server with training capture off (Decision 14). The alternative is to capture them, tagged `trigger: eval`, for later use. Eval tasks in a training set would contaminate any later evaluation on the same tasks, and closed-model outputs as training targets wait on counsel (§12.7).
- **(a, recommended)** Never: training off on the eval server; `trigger: eval` recorded anyway. Trade-off: eval transcripts are not reusable as data; they stay in the run folder for inspection.
- (b) Capture, tagged, excluded from targets by default. Trade-off: data for later study of failure modes; contamination risk and more counsel scope.

**5. Who writes the briefs and the human reference edits?**
Most tasks have references derived mechanically (corpus utterances, AMI word times, subtitle lines). Three (`ami-decision-first`, `ami-highlight-60s`, `tos-scene-lines`) need a person's judgement about what a good edit is.
- **(a, recommended)** An agent drafts all briefs and the three references from the transcripts; you confirm or correct the three references (about an hour) and skim the briefs. Trade-off: fast; the references carry one person's taste, which is acceptable because references are scored by F1 beside state checks, never alone.
- (b) You write the three references from scratch. Trade-off: no agent bias in references; a few hours of your time.
- (c) Drop human references: those three tasks keep state checks and the judge only. Trade-off: no human time; the creative tasks lose their strongest score.

**6. Build order against 8C and 7G?**
The harness, scorers, structure tasks and CI scenario need neither 8C nor 7G. Speech tasks need 8C's transcripts for the agent to read. Tool-mode variants (`fin mcp` against shell) need adapter work that 7G owns, so they are out of this plan.
- **(a, recommended)** Build Batches A–C and Task 16 now; speech tasks (17, 18) when 8C lands; Task 22 after 8C. Trade-off: the harness is tested early; the first real comparison waits for 8C.
- (b) Start 7H only after 8C and 7G. Trade-off: one pass; nothing tested until then.
- (c) Give agents the corpus's own transcript as a text asset to run speech tasks before 8C. Trade-off: earlier real numbers; agents would not use the product's transcript path, so the results would not measure Finisher.

**7. Where do the CLI runs happen?**
Claude Code and Codex now run on the user's own signed-in home (owner decision 2026-11-14), so eval sessions appear in your CLI history and draw on your plan.
- **(a, recommended)** On your own sign-in, on one machine, one session at a time. Trade-off: no setup; your CLI history fills with eval sessions.
- (b) A separate OS user signed in to the same accounts, used only for eval. Trade-off: a clean history; one more sign-in to maintain per CLI.

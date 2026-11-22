# Architecture decisions, stream F: agent and plugin follow-ups — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.**

**Scope.** Follow-ups filed by the streams that landed #324 (ModelGateway, image tool results) and #310 (plugin data keys), one Gitea issue per task, each on its own branch from the integration branch, landed before the next starts:

| Task | Issue | Area | Branch | Kind |
|---|---|---|---|---|
| 1 | #342 | agent rules | `arch-342-rules-no-reopen` | code |
| 2 | #334 | agent resume | `arch-334-*` | code |
| 3 | #336 | plugin data | `arch-336-*` | code |
| 4 | #333 | `agent.providers` | `arch-333-*` | code |
| 5 | #332 | agent audit | `arch-332-*` | code |
| 6 | #330 | model catalogue | `arch-330-*` | code |
| 7 | #329 | agent journal | `arch-329-*` | code (journal.ts is on parked `u2-s1`) |

Not in this stream: #331 (changes the `fin` contract; owner question), #337 (Windows only), #341 (the `fin` crate is on parked 7G branches).

**Global constraints.** `AGENTS.md`; parked branches are not touched (only the smallest additive edit in a file on their list, named in the handoff).

---

## Task 1: command rules open no engine for a call no branch rule can decide (#342)

**Problem.** `commandRules` (`apps/finisherd/src/agent/rules.ts`) hands every loaded rule to `resolveFor`, which resolves each `where.branch` reference with `projects.resolveBranch` (the registry's `on`: it opens the engine on demand) before `RuleSet.decide` checks which rules match the call. An agent session whose project is closed reopens it with any RPC, `project.list` included, which then reports the project `open` because the call opened it.

**Files.** `apps/finisherd/src/agent/rules.ts` (`resolveFor`, `commandRules`); test `apps/finisherd/test/agent-rules.test.ts`; agent spec §6 (command rules) design note.

**Open design points** (recommendation first):

1. **How the policy avoids the engine.** (a) *Recommended:* two filters, both in `resolveFor`: only rules that can decide the call count (not `allow`, their `command` glob matches one of the call's names), and branch references resolve only when the call names a branch (`resolveWrites` or a `from`/`branch` field gave an id): with none, no `where.branch` can hold (`holds` needs the ref's id among the call's branches), so the outcome is the same. A call that names a branch needs that branch resolved by its handler anyway. (b) Resolve references without an engine (the index or a closed-store read): a new store read path in Rust and the registry for a cosmetic gain over (a).

   - Decided (design review, 2026-11-20): (a). `Resolved` is read only by `holds`, which `evaluate` reaches only for a rule that is not `allow` and whose glob matches the name (`#covered` and `harnessLift` read only `where`-less allows), so filtering by one shared predicate is exact; `bytesOver`/`minutesOver` use the same filtered rules (a matching `bytesOver` still fails closed on an unknown size). Inside `resolveFor`: filter the rules, then the call's branches (still only when a deciding rule has `where.branch`), then the references only when the call named a branch. Residual, stated in the spec: a call with a `from`/`branch`/`writes`/`targets` field under a deciding `where.branch` rule still opens the engine, even where its handler would not. (b) adds a store read path for no change in outcome.

   - Review (Codex, 2026-11-20): a relative `asset.add` in a closed project was sized only after an unrelated branch lookup had reopened it; `addedPaths` now reads a closed project's folder from the index while it names the project (`chain/resolve.ts` `indexedProjectDir`, shared with `rootsOf`). Accepted residual (re-review): a manifest over `projectIdIn`'s 64 KiB bound gives no folder, so the size is unknown and fails closed, as `rootsOf` already treats it.

- [ ] **Step 1 (failing test).** In `agent-rules.test.ts`, a `ChainProjects` whose `resolveBranch` counts its calls: `project.list` under `deny * where branch review` and `snapshot.get` without a branch resolve nothing; `allow ** where branch review` alone on a checkpoint resolves nothing; `deny checkpoint where branch review` on `snapshot.get {branch: br2}` resolves nothing; `deny * where branch review` with a branch that does not resolve resolves no reference and allows; on `branch: review` it is still `RULE_DENIED`; a `bytesOver` rule that does not match the name never calls `sizeOf`.
- [ ] **Step 2.** Implement (a); run the rules tests, `pnpm --filter finisherd typecheck`.
- [ ] **Step 3.** Design note in the agent spec; full set before landing.

---

## Task 2: a resumed conversation keeps each call's own result (#334)

**Problem.** `historyFromNodes` (`apps/finisherd/src/agent/builtin/loop-history.ts`) kept tool results in a map keyed by the provider call id and wrote tool messages only at the run's next prompt, steer, summary or end. `uniqueIds` makes ids unique within one reply only, so two replies of one run calling `c1` both got the second result in the rebuild while the live conversation had each its own. #324 fixed the same case for frames.

**Files.** `apps/finisherd/src/agent/builtin/loop-history.ts`; test `apps/finisherd/test/agent-builtin-images.test.ts` (`nodesOf` stores call ids as the runtime does; the reused-id describe); agent spec §3 (Resume) design note.

**Open design points** (recommendation first):

1. **How a result finds its call.** (a) *Recommended:* the newest slot with its provider id that has no result and is not locally answered, as frames bind. (b) Key results by (reply ordinal, id): the node does not carry the reply.
   - Decided (design review, 2026-11-20): a result binds to its call by the stored `callId` (toolCall and toolResult nodes both carry the runtime's per-call ULID, `store.ts` appendNode requires it); when either node lacks one, the newest slot with its provider id in the result's own run that has no result and is not locally answered. The `results` map goes; `Slot` gains `callId?` and `result?`; write uses `content ?? result ?? INTERRUPTED_RESULT`; a result with no slot is dropped. Frames keep "newest slot with the id" (the notice has no callId and follows its result); one shared newest-first slot walker with a predicate serves both. (a) alone is ordering-dependent; (b) needs a reply ordinal the node lacks.
   - Tests (real loop two replies both `c1` -> rebuild equals live third request; pure nodes with distinct callIds; pure nodes without callId (fallback); first c1 interrupted + later run c1 answered; #324 frames test still passes. `nodesOf` sets callId per toolStarted, reused on toolCompleted.)
   - Out of scope: renderResult's cut note names only the provider id (ambiguous on reuse; live and rebuild agree).

- [x] **Step 1 (failing test).** The live loop with two replies calling `c1` (the rebuild equals the third request's messages); pure nodes with call ids, an interrupted call before a later run's answered one; the #324 test without call ids also checks each result.
- [x] **Step 2.** Implement; history, loop and compaction tests pass (85).
- [ ] **Step 3.** Full set, review, land.

---

## Task 3: plugin data of ended holders, removed at the start only (#336)

**Problem.** Since #310 an ended holder's `pluginData` is refused at once but removed only by the start's sweep (`plugins/host/plugin-data.ts` `sweepHolderData`, from `processes.ts` `sweepOnce`); a server that runs for weeks keeps every ended session tree's and MCP credential's data until it restarts. To decide: a runtime removal, a periodic quiesced sweep, or a size report in `plugin.list`.

**Files.** `apps/finisherd/src/plugins/host/plugin-data.ts` (`sweepHolderData`'s report, `sweepReport`), `processes.ts` (*parked file: one changed call and its import*), tests `apps/finisherd/test/plugins-data.test.ts`, `plugins-authority.test.ts`; plugins spec §5.1.

**Open design points** (recommendation first): (a) runtime removal once every process granted the holder has exited (a per-process grant record); (b) a periodic quiesced sweep; (c) a size report in `plugin.list`; (d) keep start-only removal, accept the cost, log what the start removes.

- Decided (design review, 2026-11-20): (d) keep start-only removal; the cost is accepted and the start logs what its sweep freed (`removed N plugin data directories of ended holders (X MiB)`; Codex review: logged as a warning, since the server's log adapter turns `info` into `debug` and `main.ts` is a parked file at its cap; names counted as raw bytes). (a) is the per-process grant record built and removed in #310's fourth review round; (b) cannot prove no plugin process exists (an abandoned worker, one the watchdog has not killed yet) and needs a dispatch hold in the engine; (c) widens `plugin.list` for an unmeasured cost. Bounded: only plugins granted `fs pluginData`, only session/credential holders; a restart frees it. Reopen only on measured evidence, as a quiesced design with an engine-level proof that no plugin process exists. No escalation (D53 fixes the keying, not the lifetime).

- [x] **Step 1 (failing test).** The sweep reports `(2, 35)` (30 off Linux) for two ended holders' directories of 10 and 20 bytes and, on Linux, 5 bytes under a name that is not UTF-8, not a kept `owner` or live holder, not a linked file outside; nothing removed, or an unknown view, reports nothing; an unremovable holder is not counted; the host's `register` logs the line once and `watch` does not again.
- [x] **Step 2.** Implement; plugin data, authority and host family tests pass (57).
- [ ] **Step 3.** Full set, review, land; close #336 as decided.

---

## Task 4: `agent.providers` reports a `managed` basis (#333) — blocked

- Decided (design review, 2026-11-20): defer, no code now. Spec §10 (Design 2026-11-19, #324) already records "a `managed` field in `agent.providers` would be a contracts change, left to the cloud work"; doing it now widens a public contract beyond the spec. Shape stays open until the hosted gateway exists (status is per project, agent.providers server-wide). LocalModelGateway yields only userKey|none, which keySet/projects express. Candidate: `openrouter.basis?: "userKey"|"managed"|"none"` (optional, additive); touch points contracts agent.ts L468-475, agent/admin.ts providers(), agent/console.ts L464-475. Blocked on the cloud work.

---

## Task 5: audit the local preset's first use per session (#332)

**Problem.** Agent spec §10 says the local endpoint's first use per session is audited like a grant; `LocalModelGateway` (#324) passes the `local` preset through with no audit.

**Files.** `apps/finisherd/src/secrets/gateway.ts`, `apps/finisherd/src/agent/wiring.ts` (the audit sink), test `apps/finisherd/test/secrets.test.ts`; agent spec §10.

**Open design points** (recommendation first): where first use is tracked (the gateway, which owns `granted` and `forget`; or the loop); what counts as a use (a request about to be sent; or a successful one); the row's shape without a contract change.

- Decided (design review, 2026-11-20): tracked in LocalModelGateway (owns per-session `granted` and `forget(sessionId)`): a second set `localUsed`, cleared by forget. A use = a request about to be sent (inside the local key source, `(f) => { auditOnce(); return f(""); }`, as withKey audits before f(key)); client() alone is not a use; a missing endpoint (thrown in wiring.ts before the gateway) is not audited. No running check, no denied rows. No contract edit: grant kind exists; row `value: "local"`, projectId, credentialId: sessionId (no host/port/URL). Steps: gateway.ts GrantAudit.provider "openrouter"|"local", set + record, header comment; wiring.ts ~L326 sink value: g.scope ?? (g.provider === "local" ? "local" : undefined); spec §10 L880/L884 drop "still not built", state row shape. Tests (test/secrets.test.ts): two local streams one session -> one granted row; forget then stream -> second row; client() w/o stream -> none; openrouter rows unchanged; wiring row decodes against audit schema, holds no address. Check renderers that print `value` as a key scope.

- [x] **Step 1 (failing test).** Two local streams in one session give one `granted` row naming `local`; `forget` then a stream gives a second; a client alone gives none; the row (`grantAuditRow`) holds `value: "local"`, no address, and its details are valid for `grant`; OpenRouter rows unchanged.
- [x] **Step 2.** Implement; secrets tests pass.
   - Review (Codex, 2026-11-20): a request whose signal is already aborted no longer counts as the first use (the transport still asks for its key); `forget` has no production caller, for `granted` since 7A too: follow-up #399.
- [ ] **Step 3.** Full set, land.

## Task 6: image input for local and owner-listed models (#330) — tier: sonnet

**Why.** The catalogue marked a model as taking images only from OpenRouter's `input_modalities`:
local-preset models (Ollama, LM Studio) and `agents.models` entries always had `images: false`,
so since #324 the built-in loop never showed them frames, even vision models.

**Files.** `apps/finisherd/src/agent/catalogue/{catalogue.ts,models.json}`,
`apps/finisherd/test/agent-catalogue.test.ts` (+ its fixture); agent spec §4.7.

**Decided (stream F design review, 2026-11-20; issue #330):**
1. `images?: boolean` on `ExtraModel` (`agents.models`) and on a family, as `tools?`; the settings
   types stay hand-written in `catalogue.ts`.
2. Precedence: the owner's entry, then OpenRouter's listing, then the family, else `false`. An
   `agents.models` entry without the field keeps the listing's or family's value (before, it
   forced `false`). A local model with no owner entry and no bundled vision name is `false`.
3. The bundle marks only local families that are vision models throughout, ahead of the broader
   prefixes (the first match wins): `llama3.2-vision`, `llava`, `bakllava`, `moondream`,
   `minicpm-v`, `qwen2.5vl`, `qwen3-vl`; not `gemma`, `mistral`, `llama`, `qwen`. No Ollama
   `/api/show` probe.
4. A non-boolean `images` is `CATALOGUE_INVALID`.
5. Review (2026-11-22, Codex): a family's `images` applies to the model of exactly its name
   (with at most one `:tag`, no `/` or `:` in it), not to a model whose name only starts with it; `llava-phi3` and
   `llava-llama3` are listed; `moondream` and `llava-phi3` keep their smaller windows, and a
   family's output limit stays within its window. Without an
   owner entry, a listing or a known vision name, `images` is `false` (other spellings need an
   owner entry).

**Steps.**
- [x] Tests first (agent-catalogue.test.ts: 2 fail before the implementation, 13/13 after).
- [x] Fields, checks, precedence in `describe`, bundled families, spec §4.7 note. The loop's frame
  gate reads `capabilities.images` only, which agent-builtin-images.test.ts covers.

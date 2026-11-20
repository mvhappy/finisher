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

# Architecture streams B and E: same-branch agents — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use
> checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer.

*Stream E's tasks (2026-11-20, CET). Stream B's tasks (#305, #304, #339, #340) are on their own
branches and join this file when they land; neither stream edits the other's sections.*

**Spec:** `docs/specs/2026-11-01-finisher-architecture-design.md` §2 (rows D42, D43); sub-project 4
§4.5, §4.9.3; sub-project 5 §8.1–§8.2; sub-project 7 §4.6, §5.1, §5.3, §5.4, §6.3, §6.5, §8.6.

## Task #343: integration clippy clean again (fin-node `read_beneath`) — tier: sonnet

Landed 2026-11-20. Cause: `read_beneath` was the one napi export not re-exported from
`crates/fin-node/src/lib.rs`; napi-derive registers nothing under `cfg(test)`, so the lib-test
lint saw it as dead. Fix: the `pub use` its siblings have (no lint allowance; the lib has
`test = false`, so no native unit test).
- [x] `cargo clippy -p fin-node --all-targets -- -D warnings` fails before, passes after; the
  workspace run is clean.

## Task #345: split `packages/fin-node/index.js` — tier: sonnet

Landed 2026-11-20. The journal (its runtime counterpart of `journal.d.ts`), font manager,
private files and server lock, probe and job commit, and test hooks move to modules beside it;
`index.js` re-exports them. The export header that parked branches add to stays untouched.
- [x] Guard `test/exports.test.ts`: every pre-split export keeps its name and kind (new ones
  may appear); `journal.js` exports what `journal.d.ts` declares.

## Task #306: branch writer membership (arch D42) — tier: opus

**Why.** Arch D42: a branch has a set of writer sessions; a parent can add a child as a
co-writer of its branch instead of forking (forking stays the default); `BRANCH_IN_USE` becomes a
membership check. Today a session has one `rootBranch`; `claimRoot`
(`apps/finisherd/src/agent/credentials.ts`) refuses any second live session on a root, and
nothing reaches `openSession`'s `root` path (`agent.session.start` has no such field, a child's
`ChildOpen` always gets a new branch). Review items, auto-merge gates and archiving per author
are #307, not this task.

**What exists to build on.** `openSession` opens a session on an existing branch
(`OpenSession.root`, `claimRoot` before and again after the record). Branch reach
(`agent/reach.ts` `#reach`) already keeps a co-rooted session's subtree: it skips another live
session whose `rootBranch` equals its own. Every write carries its own session's author
(`agent:<role>:<sessionId>`, `authorOf`); rollback undoes that author's units only, from
`session_txs` rows of that session (`rollback.ts`). `session_txs` rows carry the writer's
`sessionId` and a snapshot of its `rootBranch`. Budgets are per session, a child's carved from
its parent's (`carve.ts`). `session_state.defaultBranch` starts at `rootBranch`.

**Files.** `agent/credentials.ts` (`claimRoot` → membership check, `branchInUse` text);
`agent/subagents.ts` (`childOf(parent, coWriter)`, `ChildOpen.root`); `agent/runtime.ts` (one
argument at the `childOf` call: smallest additive edit, the file is on parked `sp7g-b3-batch` and
`sp7g-d9-model`); `packages/contracts/src/agent.ts` (`AgentSessionStartPayload.coWriter`),
generated types if the payload is generated; `agent/planner.ts` or the start handler (refusals
below); `agent/review-link.ts` (decision 6); `crates/fin/src/commands/agent.rs`
(`fin agent spawn --co-writer`); tests `apps/finisherd/test/agent-cowriter.test.ts` (new),
`agent-credentials.test.ts` (`branch_in_use`), `agent-reach.test.ts` (co-rooted reach, which no
test covers today), a `fin` arg test; spec sub-project 7 §5.1, §6.3, sub-project 4 §4.5 and
§4.9.3 "Design (2026-11-20, #306)" notes.

**Steps.**
- [x] Test first (`agent-cowriter.test.ts`, the runtime harness `agent-subagents.test.ts` uses):
  a running parent spawns `{role, prompt, coWriter: true}`; the child's `rootBranch` is the
  parent's root, no branch is created, `fin agent ls`/`ChildResult.branch` name the root; both
  write the root, each as its own author; each one's rollback undoes only its own units; the
  parent's other (forked) child's subtree is still refused to both; a third session started by a
  person on that root (`OpenSession.root`) is `BRANCH_IN_USE`; after the parent ends, the
  co-writer (interrupted by the cascade, not ended) still holds the branch; once every writer has
  ended, the root is free again. Run: fails (`coWriter` unknown).
- [x] Reach test (`agent-reach.test.ts`): two co-rooted live sessions both reach the root and
  each other's tries; a forked child's subtree is subtracted for both.
- [x] `claimRoot(projectId, root, joiner)` → the membership check (decision 3); `openSession`
  passes the joiner's `parent`; the second look after the record runs the same rule.
- [x] `ChildOpen.root` and `childOf(parent, coWriter)`; contracts `coWriter`; refusals
  (decision 2); `runtime.ts` passes `req.coWriter === true`.
- [x] `fin agent spawn --co-writer` → `coWriter: true`; `fin` test of the payload.
- [x] ~~Decision 6 (review-link end)~~: dropped by decided item 6 (b); the interim auto-merge guard
  (decided item 9) instead, with its test.
- [x] Spec notes; doc comments (`credentials.ts` header "One live session per root branch",
  `claimRoot`, `ChildOpen`, the payload).
- [x] `pnpm vitest run apps/finisherd/test/agent-*`, `cargo test -p fin`, typecheck, clippy;
  then the full set and `pnpm e2e` (the server path changed).

**Open design points.**
1. *The membership record.* (a) Implicit: a branch's writers are the sessions, not ended, whose
   `rootBranch` is that branch; a co-writer is a session whose `parent` has the same
   `rootBranch` (derivable, no column). No migration; reach, `liveRoots`, rollback and
   `session_txs` already key the right way. (b) An explicit `branch_writers {projectId, branch,
   sessionId, addedBy, addedAt, leftAt}` table (agent migration 0013), the source of truth for
   `claimRoot`, reach and #307's archive check. **Recommend (a)**: the session row already is the
   record; (b) duplicates `rootBranch` and can disagree with it.
2. *How a co-writer is added.* `agent.session.start {coWriter: true}` from a session principal
   for its own child only (the spawn path; depth, live and `maxChildren` limits count it; budget
   carved as for any child; mode at most the parent's; same harness and provider). It joins the
   parent's **root** (not the parent's current default, which may be a try: a co-writer rooted at
   a try would be subtracted from the parent's own reach). Refusals: `coWriter` from a person or
   a non-session agent `SCOPE_DENIED {reason: noSession}` (as spawn); with `base`
   `INVALID_REQUEST` (as spawn); a `plan` child `INVALID_REQUEST {field: coWriter, reason:
   planMode}` (it would have no branch); a critic child on a root under review keeps
   `openSession`'s existing `underReview` refusal. Alternatives: (b) also let a person add a
   co-writer (`root` on the payload); (c) a separate `agent.session.share {child}` that moves an
   existing child onto the parent's branch. **Recommend 2 as stated**: D42 names the parent
   adding a child; (b)/(c) widen the contract.
3. *`BRANCH_IN_USE` as a membership check.* Joining branch R is allowed only when the joiner's
   parent is a live member of R (not ended, `rootBranch === R`); otherwise `BRANCH_IN_USE`
   naming a live member (details unchanged). Both looks (before and after the record) apply it,
   so a parent that ended in between leaves the join refused. A new root cannot be in use.
4. *How a co-writer is removed.* (a) By its session's end only (`fin agent stop`, its own
   `briefDone`, a cascade, a person's end); interrupted is still live, so still a member.
   (b) An explicit `agent.session.leave` that ends its write reach without ending it. **Recommend
   (a)**: a session with no branch has nothing to do; ending is the existing removal.
5. *`session_txs` per branch.* Rows already carry the writer `sessionId` and the `rootBranch`
   snapshot, so "per author within a branch" is `(projectId, rootBranch, sessionId)`.
   (a) No schema change here; #307 adds an index if its queries need one. (b) Add an index on
   `(projectId, rootBranch, sessionId)` now. **Recommend (a).**
6. *A co-writer's end and `branchReady`.* `review-link.ts` `sessionEnded` emits `branchReady` for
   the root when a session with records of its own ends; for a co-writer that fires while the
   parent still writes the branch. (a) Suppress it while another writer of the root is live
   (the branch is not ready while someone writes it); the last writer's end emits as today.
   (b) Leave it to #307 (per-author review). **Recommend (a)**, small and in line with D42's
   "archived only when no writer session is live".
7. *Visibility.* (a) No new field: `Session.rootBranch` is the shared branch and `parent` says
   who added it; `fin agent ls` shows the branch. (b) A `coWriter: true` on the session view and
   the journal's `agent.session`. **Recommend (a)** (the journal module is on a parked branch).

**Decided (design review, 2026-11-20):**
1. Implicit membership: a branch's writers are the sessions, not ended, whose `rootBranch` is
   it; no table, no migration (reach, `liveRoots`, `session_txs.rootBranch` and
   `unmergedOfRoot` already key on it, so a second record could only disagree). `claimRoot`
   reads `store.tree.liveRoots(projectId)`, the query reach uses, not a paged `store.list` that
   stops at the first holder.
2. As planned: `agent.session.start {coWriter: true}` from a session for its own child only; it
   joins the parent's root (also its base), never the parent's current default; limits, carve,
   mode ceiling and harness/provider rule as for any child; no person-side `root`, no
   `agent.session.share`. A person's `coWriter: true` is `INVALID_REQUEST {field: coWriter,
   reason: noParent}` in `rpc.ts` (a person holds `agent.run`: not a scope matter; mirrors
   `{field: base, reason: subagent}`); a non-session agent is already `SCOPE_DENIED {noSession}`
   (`childCheck`). The plan-mode refusal `INVALID_REQUEST {field: coWriter, reason: planMode}`
   tests the planned mode (`childOf`, after `planner.plan`). `coWriter` with `base` is the
   existing `base` refusal; `coWriter: false` is a fork.
3. `claimRoot(projectId, root, joiner {id?, parent?})`: M = live sessions with `rootBranch ===
   root` less the joiner; pass when M is empty or the joiner's parent is in M, else
   `BRANCH_IN_USE {branch, sessionId}` naming M's lowest id; both looks apply it (a parent that
   ended in between with M empty passes; `subagents.adopt` then stops the child and fails the
   spawn). Message "branch X has a live writer session Y"; fix adds "or have a writer of it add
   a co-writer (`fin agent spawn --co-writer`)". Code, exit and details unchanged.
4. A co-writer leaves by ending only; interrupted is still a member. D42 names no leave
   operation, and an ended session is never resumed, so membership is never re-claimed.
5. No `session_txs` change: `(projectId, rootBranch, sessionId)` is on every row; #307 adds an
   index if its queries need one.
6. (b): `review-link.ts` `sessionEnded` unchanged in #306. (a) loses the parent's emit when a
   root's end ends its co-writer that wrote nothing, and #307's per-author items would reverse
   it; the early event has no `reviewId`, so auto-merge answers `noReview`.
7. No new field: `rootBranch` plus `parent` identify a co-writer; the journal stays untouched.
8. Co-writers share the whole subtree (each reaches the others' tries: the existing co-rooted
   exception); isolation stays per author (rollback) and by forking. Recorded in §5.1.
9. Added to #306: a fail-closed interim guard in `agent/auto-merge.ts` `sessionSide`:
   `notOwnBranch` also when the root has another live writer or unmerged records of another
   session (#306 breaks the "own root" premise; latent while `AUTO_MERGE_AVAILABLE` is false);
   #307 replaces it with per-author gates.
10. No escalation: `coWriter`/`--co-writer` are the surface D42 names; no person-side join or
   leave; `BRANCH_IN_USE` keeps code, exit and details; the guard is narrower than D42.
**Changed after the independent review (2026-11-20):** decision 3: a co-writer joins only while
its parent is a live writer (both looks); with its parent ended and no writer left it is
`SESSION_ENDED`, not admitted (else the spawn's failure leaves an interrupted orphan holding the
root). Decision 9: the guard refuses any `session_txs` record of another session on the root,
whatever its outcome (a record merged elsewhere is still on the root and would go into `main`).
Archiving a root while a writer is live (a person's or the policy's merge) is #307's rule.
After the re-review: a co-writer spawn that fails because its parent ended or was deleted after
the record ends the child (`Subagents.adopt`, which tells a co-writer by its row: its base is its
root), never leaves it interrupted holding the root. Not changed: a co-writer interrupted for any
other reason (a first turn that fails to start, a provider exit) whose mid-level parent then
ends stays a member until a person resumes or ends it, as decided (decision 4: interrupted is
still a writer; the same as after a successful spawn).
Plan changes: drop the review-link step; tests split the cascade case (a root parent's end
ends its co-writer and frees the root; a mid-level parent's end interrupts its co-writer, which
still holds the root against a third start); add tests for a co-writer's failed record not
archiving the root, a co-writer adding a co-writer (depth still applies), a co-writer's fork
named `<root>.<role>-<n>` and subtracted for all writers, a parent on a try (child's root and
default are the parent's root), plan-mode refusal (explicit and defaulted), the person refusal,
the parent's rollback with a live co-writer `SESSION_BUSY {liveChildren}`, the auto-merge guard.
`fin` artefacts: `packages/contracts/registry.json` (`scripts/check-registry.mjs`),
`crates/fin/tests/fixtures/registry-samples.txt`, the `SpawnArgs` literal in `agent.rs`'s test,
`packages/contracts/src/agent.test.ts`, README's `fin agent spawn`. Spec: sub-project 4 §4.9.3
(no session binding is built, nothing to do), sub-project 7 §5.4 (a co-writer's branch is the
parent's: nothing to merge), §6.5 (the interim guard). Sequencing note: D41 `seenRev` is not
built, so co-writers write at head with no stale-read refusal (a person can already write a
session's root concurrently); D41 should land before co-writing is advertised in role prompts.

## Task #307: review, rollback, budgets and gates per author within a branch (arch D42) — tier: opus

**Why.** Arch D42: "Review items, rollback, budgets and auto-merge gates are per author within a
branch. A branch is archived only when no writer session is live." #306 lets several sessions
write one root (co-writers, each its own author `agent:<role>:<sessionId>`). Today 5E treats a
branch as one author's work: one open `branchReview` per `(projectId, source, target)` over every
record of the source (`reviews_open_pair`, `ReviewStore.findOpen`); a merge includes every
accepted origin of the source; `review.close {rejected}` drops every open origin;
`archiveIfFinished` (`reviews/merge.ts`) archives an agent-created source after a merge whatever
session still writes it; `agent/review-link.ts` `sessionEnded` checks any author's open entry;
the session-side auto-merge trigger fails closed on a shared root (#306's interim `sharedRoot`).

**What is per author already.** Rollback (`agent/rollback.ts`: `txsOfSession` plus undo by
`sessionAuthor`), budgets (per session, a child's carved from its parent's), the critic and
approval gates (per session). Each `ReviewEntry` carries its record's `author` (fin-core
`history/review.rs`; a merge or pick copy carries the merging author). `Store::merge`'s
`include` already restricts a merge to any set of origins (`MergeLimits`), and an included
record depending on a non-included one is `DEPENDS_ON_SKIPPED` (a conflict for a review merge).
So per-author merges need no Rust change.

**Parked overlap.** `crates/fin-core/src/history/*` (sp7g-d9-model), `apps/finisherd/src/main.ts`
(sp6f-int), and the test files `reviews-workflow.test.ts`, `reviews-conflicts.test.ts`,
`agent-review-link.test.ts`, `crates/fin/tests/cli_review.rs` (u2-s1): no edits there; new tests
go in new files.

**Files (expected).** `control/migrations/reviews/0003.ts` (an `author` column and the open-pair
index with it), `reviews/store.ts` (registration, `findOpen`/`open` keyed with the author),
`reviews/workflow.ts` (request, view, decide, close by author), `reviews/merge.ts` (include and
pending by author; the archive check), `reviews/plan.ts` (an author filter helper),
`reviews/rederive.ts` (decision 6), `agent/auto-merge.ts` (per-author gate replaces
`sharedRoot`), `agent/review-link.ts` (`sessionEnded` by author), the wiring that builds the
workflow (a `liveWriters(projectId, branch)` port from the agent store), contracts
`reviews.ts` (`ReviewItem.author?`), `fin review ls|show` output if it lists items' fields;
tests `apps/finisherd/test/reviews-authors.test.ts`, `agent-cowriter-review.test.ts` (new);
spec sub-project 5 §8.1, §8.2, agent spec §6.5, sub-project 4 §4.5 "Design (2026-11-20, #307)".

**Open design points.**
1. *The item key.* (a) `reviews.author TEXT NULL` (migration 0003); the open-pair index becomes
   `(projectId, kind, source, target, COALESCE(author, ''))`. An item with an author covers
   only that author's records on the source; one without covers every record (today's item).
   (b) No column; one item per pair and per-author views computed from `ReviewEntry.author`
   (decisions and merges still pair-wide). **Recommend (a).**
2. *Which requests are per author.* (a) A session's `review.request` (an agent principal that is
   a session) opens or answers the item of **its** author (the chain-stamped
   `agent:<role>:<sessionId>`, `Caller.author`); a person's, an MCP credential's and a re-derived
   one have no author (the whole branch, as today). (b) Per author only when the source has, or
   had, another session writing it (`session_txs` of another session on the root); a sole
   writer's item stays whole-branch, so records a person or a merge put on an agent's branch
   stay in its review. (c) Every request per author, a person's too (one item per author with
   open records). **Recommend (b)** if it can be read cheaply at request time, else (a): (a)
   changes what a sole writer's review covers (a person's own commit on the agent's branch, or
   another author's copied records, would no longer be in it); (c) widens what a person sees.
3. *The change list of an author's item.* (a) `review.get`'s `plan` keeps every entry, and the
   ones of other authors are `excluded` with reason `NOT_INCLUDED` (no new status; the merge
   would leave them), so a reader sees the whole branch and which part is this review's;
   decisions on them are `notInSnapshot`. (b) Only the author's entries (others hidden).
   **Recommend (a).**
4. *Dependencies across authors.* An author's record that depends on another author's unmerged
   record (a rebase or an undo unit) is `DEPENDS_ON_SKIPPED` at merge (`REVIEW_HAS_CONFLICTS`).
   (a) Leave it to the merge (the plan, planned without limits, does not show it; the person
   merges the other author's item first or reviews the whole branch); the error's fix says so.
   (b) Plan the author's item with `include` (a `review_plan` that takes limits: a fin-store and
   fin-node change) so the list shows `dependsOnSkipped` up front. **Recommend (a)** now, (b) a
   follow-up issue.
5. *Decide, merge and close by author.* `decide`'s decidable origins, `merge`'s listed, pending,
   `requireReview` and `include`, and `close {rejected}`'s drops are all limited to the item's
   author's origins (an origin is the author's when its entry's `author` is the item's); an
   author-less item stays whole-branch. Drops record the reviewer as today.
6. *Re-derivation.* (a) Unchanged: one author-less item per agent-created branch with open
   records (a person's catch-all). (b) One per author with open records. **Recommend (a).**
7. *Archive after merge.* `archiveIfFinished` also requires that no writer session of the source
   is live (the sessions, not ended, whose root it is: a `liveWriters` port the agent side gives
   the review workflow); the plan condition (nothing of any author left `willMerge`,
   `dependsOnSkipped`, `conflict`) stays. When the last writer ends later, nothing archives it
   automatically. (a) Leave it (a later merge, a person's `branch set --archived`, or
   re-derivation's next item handles it). (b) Archive at the last writer's end when a merged
   item left nothing. **Recommend (a).**
8. *Auto-merge per author.* `sessionSide`'s `notOwnBranch` becomes: the item's source is the
   session's root **and** the item's author is the session's author; #306's `sharedRoot` goes.
   An author-less item on a shared root is never the session's. The verdicts stay per item
   (an item is one author's).
9. *The review link.* `sessionEnded`'s open-entry check counts only the session's own author's
   entries; `requested` is unchanged (the item it gets back is its author's).
10. *Reopen.* `#reopens` also reopens an item for a caller whose stamped author is the item's
   author (today it compares the branch's `createdBy` with `authorOf(principal)`, `kind:id`,
   which never matches a session's `agent:<role>:<sessionId>`).
11. *Contract.* `ReviewItem.author?: string` (additive; absent = whole branch); `review.list`
   unchanged; `fin review ls|show` show it when present.
12. *Rollback and budgets.* Already per author (per session); recorded in the spec, no change.

**Decided (design review, 2026-11-20):**
1. Item key (a): reviews migration 0003 adds `reviews.author TEXT`; `reviews_open_pair` is
   recreated on `(projectId, kind, source, target, COALESCE(author, ''))` with the same `WHERE`;
   the chain registers `{formatVersion: 3, minReaderVersion: 3}` (a format-2 server would read an
   author item as whole-branch and merge every author's records). `mergeConflict` items stay
   author-less.
2. A stateless form of (b): a session's `review.request` whose source is its own `rootBranch`
   opens or answers its author's item; the author is derived server-side
   (`sessionAuthor(reach.sessionOf(principal))` through a `sessionOf` port on `reviewHandlers`;
   `Caller.author` of a read RPC is `agent:<id>`, not the record author), never from the
   payload. Every other request is author-less (whole branch, as today): a person's, an MCP or
   non-session agent credential's, a re-derived one, a session's for another branch of its
   subtree. An author item's scope: its author's records, and, while the source branch holds no
   record of another session (no source-branch entry whose author is another
   `agent:<role>:<id>`), every other entry too, so a sole writer's item is today's; once another
   session's record is on the source, strictly its author's (a person's commit on a shared
   branch then reaches the target through an author-less item). Scope is read from the item's
   snapshot list. Open pre-0003 items stay author-less.
3. Change list (a), from the engine: `review.get` keeps every entry; those outside the scope are
   `excluded`/`NOT_INCLUDED`; a decision on one is `notInSnapshot`. Scope is by entry author,
   not status.
4. (b), in this item: the engine's `reviewPlan` takes an optional `include`
   (`Store::review_plan` passes it as `MergeLimits.include`, the merge's `MAX_INCLUDE` check);
   an author item is planned unlimited to learn the scope, then with `include` = the scoped
   origins not `alreadyPresent`, so cross-author dependencies show as `dependsOnSkipped` or
   `conflict` up front and the list and the merge agree (§8.4); heads that moved between the
   two plans retry up to 3 times, then `REVIEW_STALE {reason: replan}`. An author item's
   `REVIEW_HAS_CONFLICTS` fix adds "merge the other author's review first, or review the whole
   branch".
5. One helper `scopeOf(item, plan)` (`reviews/plan.ts`) for `decide`'s decidable origins,
   `mergeReview`'s listed (live, pending, `requireReview`, accepted, include,
   `nothingAccepted`) and `close {rejected}`'s drops; author-less is whole-branch; decisions on
   origins that left the scope are ignored; drops record the reviewer as today.
6. Re-derivation (a) with a coverage check: one author-less item per agent-created branch;
   `seen` counts only author-less items of the pair; one is opened only when some open
   source-branch entry is outside the scope of every open or dismissed author item of the pair.
7. Archive: the plan condition stays; a **shared** source (two or more distinct session authors
   among the fresh plan's source-branch entries and the live writers, a `liveWriters(projectId,
   branch)` port from `store.tree.liveRoots`) also needs no live writer; a single-writer source
   keeps today's rule (archived while its session is idle: sp5 §8.2's "single-author rule");
   an unbound port is no writers; the retry path and the policy actor use the same function.
   Nothing archives at the last writer's end (a follow-up issue).
8. `notOwnBranch`: `item.source === s.rootBranch === ev.branch` and `item.author ===
   sessionAuthor(s)`; `sharedRoot` and its deps go; an author-less item is never a session's.
   `tryAutoMerge` unchanged.
9. `sessionEnded`'s open-entry check adds `e.author === sessionAuthor(s)`; `requested` unchanged.
10. `#reopens` also true for a `changesRequested` item whose `author` is the caller's session
   author (request and refresh pass it); the author-less `createdBy` mismatch is a follow-up.
11. Contract: `ReviewItem.author?: string` only; no request field, list filter, status or code;
   no CLI change (`fin review ls|show` are generic registry rows).
12. Rollback and budgets: already per session; recorded in the specs.
13. No escalation: sole-writer flows keep what a review covers and the archive rule; the only
   public addition is `ReviewItem.author?`. (Owner question only if 2(a), 2(c) or a blanket
   live-writer archive rule were wanted: "does D42's per-author review and live-writer archive
   rule apply to a branch with a single writer session?")
Plan changes: files add `crates/fin-store/src/history_ops/review_plan.rs`,
`crates/fin-node/src/history.rs` (`include`), `apps/finisherd/src/history.ts` / `reviews/plan.ts`
(`ReviewEngine.plan(…, include?)`), `reviews/rpc.ts` (`sessionOf`), `handlers.ts` (pass
`sessionOf`; bind `liveWriters` with a late setter as `ReviewLink.bind` does); drop CLI and
fin-core edits; scope logic in `plan.ts` (store.ts 497, workflow.ts 423 lines). Regression gate:
`reviews-workflow.test.ts`, `reviews-conflicts.test.ts`, `agent-review-link.test.ts`,
`crates/fin/tests/cli_review.rs` pass unedited.
**Steps (test-first).**
- [x] Engine include: new `crates/fin-store/tests/review_plan_include.rs` (no include = today's
  plan; a subset marks the rest `excluded`/`NOT_INCLUDED`; an included record needing a
  non-included one is `dependsOnSkipped` with `blame`, and `Store::merge` with the same include
  reports the same conflict; `include: []` excludes all; over `MAX_INCLUDE` is `INVALID_OP
  {field: include}`); then fin-store and fin-node.
- [x] Store and migration (`reviews-store.test.ts`): 0003 keeps open items author-less; a
  format-2 reader refuses the migrated db; one open item per `(pair, author)` beside an
  author-less one; a second open with the same author answers the first; `findOpen(…, author)`
  never returns another's; `mergeConflict` uniqueness unchanged.
- [x] Scope and workflow (new `reviews-authors.test.ts`): `scopeOf` cases (sole session author
  plus a person's record covers all; a second session's record makes it strict; an ancestor's
  record of another session does not); request per key; `get` shows others
  `excluded`/`NOT_INCLUDED` and a cross-author dependency `dependsOnSkipped`; `decide` on
  another's origin `notInSnapshot`; merge include, `requireReview`, `acceptPending` scoped;
  `close {rejected}` drops only scoped; after A's merge B's and the author-less items still
  work; heads moved between plans retry then `REVIEW_STALE {replan}`; reopen by the author, not
  a co-writer; archive cases (sole writer live archives; shared with a live writer
  `archived: false`; shared with none archives; unbound port archives).
- [x] Re-derivation (`reviews-rederive.test.ts`): covered by an open author item, nothing (twice);
  another session's uncovered records give one author-less item; a dismissed author-less item
  blocks; a dismissed author item covers.
- [x] Agent side (new `agent-cowriter-review.test.ts`): parent and co-writer get two items with
  their own author; a sole session's item lists a person's commit as its own; a request for a
  try is author-less; a forged payload `author` is ignored or refused; `sessionEnded` per
  author both ways; a person's merge of the parent's item with the co-writer live gives
  `archived: false`; `sessionAuthor` shape matches.
- [x] Auto-merge (`agent-auto-merge.test.ts`): replace #306's interim test: on a shared root each
  writer's own item passes and merges only its records (inject `available`); an author-less
  item on a session's root is `notOwnBranch`; writer A's event with B's item is `notOwnBranch`.
- [x] Specs: "Design (2026-11-20, #307)" in sp5 §8.1, §8.2, §8.4, agent §5.4, §6.5, sp4 §4.5;
  #306's `sharedRoot` note marked replaced.
- [ ] Full set + `pnpm e2e`. Follow-up issues: archive a shared fully merged branch at its last
  writer's end; `#reopens` never matches a session as `createdBy`; an author item for an ended
  co-writer that never asked; adopting pre-0003 author-less items.
**Changed after implementation (2026-11-20):** `liveWriters` is bound in `agent/wiring.ts`
beside `reviewLink.bind` (so `handlers.ts` changes by one line); a forged payload `author` is
dropped by the schema (ignored, not refused); an author's item whose branch keeps moving while
`tryAutoMerge` plans it again is `replanNeeded`, not a trigger failure; a rejection on an author's
item whose heads keep moving keeps its drops and leaves the snapshot (the item reads stale).
**Changed after the independent review (2026-11-20):** strictness also reads the agent store
(`session_txs` session ids of the root, a late-bound port; unbound = none), one rule for every
reader, the plan side cut at the snapshot; a fresh-plan check makes a decision, rejection or merge
whose origins now carry another author's entry `REVIEW_STALE {reason: scopeChanged}`; the archive
re-reads live writers after its `branchSet` and un-archives when one joined, and a co-writer join
refuses an archived root (`BRANCH_ARCHIVED`); a read that cannot be planned again answers
`stale: true` without a plan. Follow-up: re-derivation re-checks coverage right before opening.

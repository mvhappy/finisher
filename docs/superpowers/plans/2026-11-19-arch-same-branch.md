# Architecture streams B and E: same-branch agents — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use
> checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer.

*Stream E's tasks (2026-11-20, CET) come first; stream B's (#305, #304, #339, #340; written
2026-11-19) follow and join this file as each lands; neither stream edits the other's sections.
Stream B's spec sections: arch §2 row D41; sub-project 4 §3.10–§3.11, §4.1; sub-project 5 §3.8;
sub-project 7 §7.3.*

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

## Task #305: the txId dedupe scope includes the principal — tier: sonnet

**Why.** Owner decision D3 (sub-project 5 §3.8, sub-project 4 §3.10–§3.11) binds an idempotency key
to *principal + project + branch + kind + args hash*. `commit::same_scope`
(`crates/fin-store/src/commit.rs`), the one check for commits and every history write, compares
the branch and, when both carry one, the `argsHash`; it never compares the principal. Two
writers on one branch that reuse a key get each other's record back, and through the
`argsHash` refusal's `committedOps` the other writer's ops.

**What the principal is at the store.** The store has no principal; it has each record's
author. The server stamps the author of every credential principal (`agent`, `mcp`, `device`,
`plugin`: `chain/chain.ts` `stampAuthor`, `chain/policy.ts` `stampsAuthor`), an agent session's
as its own `agent:<role>:<session>` (`agent/reach.ts` `authorOf`); a local principal's author
is what it sent (`$FIN_AUTHOR`, else `fin`). So the author is the principal as far as a store
can tell, and with arch D42's per-session authors it stays per writer.

**Files.** `crates/fin-store/src/commit.rs` (`same_scope`, `same_args`); its callers in
`history_ops/{undo,checkpoint,merge,drop,pick}.rs` and `branch/create.rs`; new test
`crates/fin-store/tests/idem_principal.rs`; `crates/fin/src/commands/builder.rs` (fin's own
replay, if decided below); spec sub-project 4 §3.11 and §4.1, sub-project 5 §3.8.

**Steps.**
- [ ] Test first (`tests/idem_principal.rs`): a commit by `ann` under key `k`; the same key and
  branch by `bob` is `IDEM_KEY_REUSED` with `details {txId, rev, author, requestedAuthor}`
  (decided below), with and without an `argsHash`, also when the `argsHash` differs (no
  `committedOps` in the answer); the head does not move; `ann`'s retry still answers the
  commit. One representative history write per kind (undo, checkpoint, merge, drop, pick,
  branch create, branch set), as `idem_scope_history.rs` does for the branch. Run: fails.
- [ ] `same_scope` takes the request's author; the principal check runs first, then the
  `argsHash`, then the branch. A record or request with an empty author (a local client that
  sent none: `check_shape` does not require one) is not compared.
- [ ] Every caller passes its request's `author`: both `same_args` paths in `commit.rs` (the
  normalise-error one too: a schema-1 retry by another author is tested), `create_branch` and
  `set_branch` in `branch/create.rs`, undo/redo, checkpoint, merge, revert, drop, pick.
  `recover` dedupes on its own `request_hash`, which already holds the author: no change.
- [ ] fin's own replay (`builder.rs`): per decisions 4 and 5. Tests: a Local retry after
  `$FIN_AUTHOR` changed is `IDEM_KEY_REUSED`; an Mcp-credential and an agent-session retry
  still replay; the lost-answer path both ways (our own commit replayed, another writer's key
  `IDEM_KEY_REUSED`).
- [ ] finisherd: two agent sessions sharing a key on one branch (the second is
  `IDEM_KEY_REUSED`), if the e2e or handler harness reaches it cheaply; else the store test
  covers it.
- [ ] Doc comments: `same_scope`, `Store::commit`, wherever `IDEM_KEY_REUSED` details are
  listed.
- [ ] Spec: §3.11 and §4.1's defect notes get "Design (2026-11-19, #305)"; sub-project 5 §3.8
  names the author as the store's principal and the credentialed dry-run limit (decision 5).
- [ ] Follow-up issue: a dry-run `tx.commit` through fin, so a credentialed keyed `--dry-run`
  is held to the principal too.
- [ ] `cargo test -p fin-store`, `-p fin`, clippy; then the full set.

**Open design points.**
1. *What stands for the principal.* (a) The record's author, as above. (b) A separate
   `principal` field in the record (a format step; the author already is the stamped
   principal). **Recommend (a).**
2. *Order and details.* (a) Principal first, `IDEM_KEY_REUSED {txId, rev, author,
   requestedAuthor}`, fix "use a new idempotency key"; the other principal's ops never appear.
   (b) After the `argsHash` check (leaks `committedOps` of another principal). **Recommend (a).**
3. *An empty author* on either side: (a) skip the comparison, as for a missing `argsHash`;
   (b) refuse. **Recommend (a).**
4. *fin's local replay* (`Builder::finish` answers a committed key from `tx.get` without
   sending; `history.rs` and `try_cmd.rs` look up but still send, so the store decides).
   (a) Compare the record's author with `commands::author()` when fin knows its author (no
   agent session); under an agent session (fin sends `agent`, the server stamps the session's)
   do not answer locally: send, and the store's dedupe answers. (b) Ask `auth.whoami` for the
   stamped author (an extra round trip, and whoami does not return an author today).
   (c) Leave fin as is and file a follow-up. **Recommend (a).**

**Decided (design review, 2026-11-19):**
1. The record's author stands for the principal: every caller has a request author and every
   record is written with it; a separate field would be a format step for no gain.
2. Principal first, `IDEM_KEY_REUSED {txId, rev, author, requestedAuthor}`, fix "use a new
   idempotency key"; today's `argsHash` refusal would hand over the other writer's ops.
3. Skip when either author is empty (a local client that sent none; credential principals are
   always stamped, so skipping opens nothing).
4. fin compares the record's author with `commands::author()` only under a Local credential
   (or none); under any Agent or Mcp credential it does not answer a key locally on a real run
   but sends, and the store's dedupe answers (an Mcp credential has no session, so comparing
   `mcp:<id>` with `fin` would refuse a legitimate retry).
5. A credentialed keyed `--dry-run` is still answered from the `tx.get` record (the §3.11
   contract holds; a dry run writes nothing; the real run is held by the store). The limit is
   written into sub-project 5 §3.8, and a dry-run `tx.commit` through fin is #339.
6. The lost-answer path (`IN_FLIGHT_CODES`, then `tx.get`): Local compares `author()`; under a
   credential fin resends the same tx (same `txId` and generation) once; a second in-flight
   failure returns the original error; `fresh` stays false, so the echo is rebuilt.
7. No escalation: all of this implements D3 as recorded; the new details are additive.

**Decided (design review after the independent review, 2026-11-19):** decisions 4–6 are
replaced. The credentialed resend is dropped: it could commit another writer's ops under the
caller's author after a rewind between `tx.get` and the send, and it ran the whole chain
(command rules, approvals, media checks) before the store's dedupe, so a legitimate retry could
ask again or fail. Under an agent or MCP credential fin's replay of an edit key stays as it was
before #305; the fix is `auth.whoami` naming the stamped author (one shared function with
`chain.ts`'s stamp, asked once per run when a keyed lookup found a record, a missing field
meaning the old answer), which adds a field to a public RPC D3 does not mandate: **escalated
to the owner on #339**. Also in #305: `asset.reprobe`'s `fromLog` compares the author; every
history handler checks the author before the record's kind; fin never swaps its own
validation error for the store's `IDEM_KEY_REUSED`. Follow-up issue: `tx.commit`'s missing
kind check and reprobe's missing branch check (D3 gaps other than the principal).

## Task #304: approval grants without the base rev (arch D41) — tier: sonnet

**Why.** An approval's `argsHash` (`apps/finisherd/src/agent/approvals.ts`, `requestArgs`)
keeps of `tx.commit`'s `tx` the fin-core fields `branch`, `baseRev`, `schemaVersion`, `ops`
(`TX_FIELDS`), and of the payload every field its RPC declares but the volatile ones
(`txId`, `author`, `idemKey`, `argsHash`, `challenge`), so also `generation`. With co-writers
on a branch the head moves between an ask and its retry; `fin` re-plans at the head, the
retry carries a new `baseRev`, hashes differently, finds no grant and opens a new card: an
ask-gated write can starve. Arch D41: grants no longer hash the base rev; a retried write
reuses its approval. Agent spec §7.3's superseded note names the gap.

**What the card and the hash cover.** One function (`requestArgs`) makes both the card's
`args` and the hash input, so whatever leaves the hash leaves the card too ("what is not on
the card is not in the hash").

**Files.** `apps/finisherd/src/agent/approvals.ts` (`TX_FIELDS`, module docs at the head),
`apps/finisherd/test/agent-approvals.test.ts`; spec sub-project 7 §7.3 (the superseded note
becomes built), arch §2 row D41 unchanged.

**Steps.**
- [ ] Test first (`agent-approvals.test.ts`): two `tx.commit` subjects that differ only in
  `tx.baseRev` hash the same (and `generation` per decision 1); the card's `args.tx` holds no
  `baseRev`; the existing "card holds the fin-core Tx fields only" expectation changes to
  match. An end-to-end grant case: a session's ask on `tx.commit` at base N is allowed, the
  retry at base N+1 (another writer committed between) consumes the grant and commits; a
  second identical retry asks again (one-time grants stay one-time). Run: fails.
- [ ] `TX_FIELDS` loses `baseRev` (decision 5: the only code change; `generation` stays).
- [ ] Module docs: "A moved base (`baseRev`, `generation`) is another request" becomes what
  is decided.
- [ ] Spec §7.3: the superseded note gets "Design (2026-11-19, #304)" and says it is built.
- [ ] `pnpm --filter finisherd test agent-approvals`, typecheck, lint; then the full set.

**Open design points.**
1. *`generation`.* It is the database incarnation plus the branch's rewind count, sent with
   every commit. It moves only on a rebuild or an import rewind, never on another writer's
   commit. (a) Keep it in the hash: a rebuild or rewind between ask and retry opens a new
   card; the person approved ops planned on a history that is gone. (b) Drop it too: it is a
   freshness token like `baseRev`; the store refuses a stale one with `HISTORY_REWOUND`
   anyway, and the card shows ops, not state, so the approval was of the ops on the branch.
   **Recommend (b)**: one rule, "the hash covers what the write does, not when it was
   planned", and it matches D41's intent (a retry reuses its approval).
2. *Ops planned at a moved head.* A retry re-planned at a newer head may carry other ops
   (relative addresses resolve elsewhere: `--at end`), and then hashes differently and asks
   again. (a) Accept: the person approved those ops; other ops are another request.
   (b) Hash the command input (`fin`'s `argsHash`) instead of the ops: client-made, so
   not trustworthy as the approval subject (the module docs leave it out for that reason).
   **Recommend (a)**, recorded in the docs.
3. *`seenRev`* (arch D41, #303, not built): when it joins `Tx`, it changes per retry like
   `baseRev`. `TX_FIELDS` is a whitelist, so it stays out without a change. **Recommend:**
   say so in the module docs and add a test that an unknown `tx` field is not hashed (it
   exists: `note`).

**Decided (design review, 2026-11-19):**
1. `generation` stays in the hash: it moves only on a rebuild or an import rewind, never on a
   co-writer's commit, so it cannot cause the starvation; D41 names only the base rev, and a
   rewound history is a discontinuity where asking again is right.
2. Ops re-planned at a moved head are another request (a client-made hash cannot be the
   approval subject). The residual goes into §7.3: a relative-address write (`--at end`) can
   still ask again under co-writers.
3. `seenRev` stays out through the `TX_FIELDS` whitelist; the module docs say so, and the
   existing unknown-field test (`note`) gains a `seenRev` field.
4. Card and hash stay one function (`requestArgs`): the card loses `baseRev` too (§7.3: the
   hash is of the arguments the card showed).
5. Plan changes: no per-RPC exclusion step (none exists or is needed); the change is
   `TX_FIELDS` only, plus its comment and the module docs line 17. Tests: line 209 keeps
   `generation` and drops `baseRev`; line 430 asserts no `args.tx.baseRev`; a differing
   `generation` hashes differently; a retry at base N+1 while the card is open answers the
   same card (no second row or node); the grant end-to-end case goes in `agent-grants.test.ts`
   beside `grant_is_once_and_exact`. Spec: the §7.3 "As built (7B)" paragraph too. Commit
   message notes that cards and grants open at upgrade re-ask once. Checked: no other RPC
   a rule asks on carries a rev (`provider.request`, history writes, `plugin.command.run`).
   Checked while implementing: `fin` keeps new-entity placeholders as written (`builder.rs`
   `push`), so a re-plan mints no new ids.
6. No escalation.

## Task #340: D3's kind and branch in the remaining replays — tier: sonnet

**Why.** Owner decision D3 binds a key to principal + project + branch + kind + args hash
(sub-project 5 §3.8). Two replays still skip a part (found by #305's review):
`commit::same_args` (`crates/fin-store/src/commit.rs`) never checks the record's kind, so an
ordinary edit sent under a key a checkpoint, an undo or a branch record holds gets that record
back as a successful commit; `asset.reprobe`'s server-side replay
(`apps/finisherd/src/media/reprobe.ts` `fromLog`) compares op, asset, `argsHash` and (since
#305) the author, but not the branch, so the same command with the same key on another branch
answers the first branch's record. The matte encode's replay
(`apps/finisherd/src/jobs/kinds/media.matteEncode.ts` `matteFromLog`, used by
`media/matte.ts` and the job's commit step) has the same branch gap.

**Files.** `crates/fin-store/src/commit.rs`; `crates/fin-store/tests/idem_principal.rs` (or a new
`idem_kind.rs`); `apps/finisherd/src/media/reprobe.ts`, `media/idem-author.ts` (a shared branch
check beside the author one), `media/matte.ts`, `jobs/kinds/media.matteEncode.ts`;
`apps/finisherd/test/asset-reprobe.test.ts`, `test/media-matte.test.ts`; spec sub-project 5
§3.8, sub-project 4 §3.11.

**Steps.**
- [ ] Test first (store): an edit (`tx.commit`) under a key that a checkpoint, an undo and a
  branch create hold is `IDEM_KEY_REUSED` (the `key_reused` shape history writes use), head
  unchanged; another author's record of another kind still answers the author error first.
  An edit's own retry, and a legacy edit record (link `None`), still answer from the log.
- [ ] Test first (server): `asset.reprobe` with a key committed on `main`, sent on another
  branch: `IDEM_KEY_REUSED {txId, rev, branch, requestedBranch}`; a reference that names no
  branch any more answers from the log. The same for `media.matte.encode`.
- [ ] `same_args`: after the author check, a record whose link is not an edit (`None` or
  `Link::Edit`) is `key_reused`, then the `argsHash` and branch checks as today.
- [ ] `fromLog` / `matteFromLog`: after the author check, the record's branch against the
  request's branch resolved as the store resolves it; unresolvable: no refusal.
- [ ] Spec notes ("Design (date, #340)"), plan steps ticked.

**Open design points.**
1. *Order in `same_args`.* (a) author, kind, `argsHash`, branch (the history handlers' order
   since #305). (b) kind last. **Recommend (a).**
2. *What an edit record is.* (a) link `None` (as stored: `committed_link` maps `Link::Edit` to
   `None`) or `Some(Link::Edit)`; every other link is another kind. **Recommend (a).**
3. *Branch in the server replays.* (a) Resolve `req.branch` with the registry before the log
   lookup's answer; a reference that names no branch any more leaves the record's branch
   standing (the store's `same_branch` rule), details `{txId, rev, branch, requestedBranch}`.
   (b) Compare the raw reference with the record's id (refuses a retry by name). **Recommend (a).**
4. *Matte too.* The issue names reprobe only; the matte replay has the same gap.
   (a) Fix both in #340. (b) A separate issue. **Recommend (a).**

**Decided (design review, 2026-11-20):**
1. Order in `same_args`: author, kind, `argsHash`, branch (the history handlers' order).
2. An edit record is `link` `None` (`committed_link` maps an edit to `None`; `Some(Link::Edit)`
   is accepted, harmlessly unreachable). No legitimate `tx.commit` retry meets a non-edit
   record: `commit.rs` `plan` is the only edit writer; merge and recover copies get their own ids.
3. Server replays resolve the branch as the store does; only `BRANCH_NOT_FOUND` means "answer
   from the log", other errors propagate; resolve lazily (only when a record is found and the
   raw reference differs from the record's branch). Check how the registry's `resolveBranch`
   treats an archived id against the store's `index::resolve`, with a test.
4. Matte too, through the shared helper.
5. Plan changes: the TS replays also check the kind (`c.link === undefined` after the author
   check: a pick or merge copy of a reprobe or matte edit carries the same op under its own
   key), with a test; `matteFromLog` takes the branch as an optional parameter: none at the
   job's own commit answer (`media.matteEncode.ts` ~342, already checked by the store), the
   resolved id at `matte.ts`, the job's `p.branch` at the replayed step (~316); store tests
   add the dry-run commit and the normalise-failure path, details `{txId, rev, branch, kind}`
   (as `key_reused` gives) and no `committedOps`; doc comments of `Store::commit`,
   `same_scope` and the reprobe/matte error lists. Out of scope, a separate issue: the matte
   job's dedupe key `[kind, projectId, txId]` ignores the branch for an in-flight job.
6. No escalation.

## Task #351: the matte job's dedupe key holds the key's whole scope (D3) — tier: sonnet

**Why.** `media.matte.encode` submits a `media.matteEncode` job whose `dedupe` is
`[kind, projectId, txId]` (`apps/finisherd/src/jobs/kinds/media.matteEncode.ts`). The engine
answers a submit with the owner's own active job of that key (`jobs/submit.ts`; owner = the
principal's `{kind, id}`). While a job of a `txId` runs, the same key sent by the same owner for
another branch, or under another stamped author (local runs share the `local` owner; several
agent sessions may share one credential's owner), is answered by that running job: the second
caller gets the first branch's or author's commit. The log replays hold the author, the kind
and the branch since #305 and #340 (the source and records made before #351: decision 7); the
in-flight job holds none of them.

**Files.** `apps/finisherd/src/jobs/kinds/media.matteEncode.ts` (`dedupe`, module docs);
`apps/finisherd/src/media/matte.ts` (docs); `apps/finisherd/test/media-matte.test.ts`; spec
sub-project 5 §3.8, sub-project 6 matte (6D Task 17).

**Steps.**
- [ ] Test first (kind): `dedupe` of params that differ only in `branch`, or only in `author`,
  differ; equal params give equal keys; no `txId`: none.
- [ ] Test first (RPC, real engine and workers): two `media.matte.encode` calls with one `txId`
  sent together, one on `main` and one on another branch (then: one under another author): two
  jobs run; exactly one commits; the other is `IDEM_KEY_REUSED` in the store's shapes
  (`{txId, rev, branch, requestedBranch}` or `{txId, rev, author, requestedAuthor}`); one matte
  asset, no orphan file. The same scope twice together still shares one job.
- [ ] `dedupe`: `[kind, projectId, txId, branch, author]` (decision 1).
- [ ] Docs, spec notes "Design (2026-11-20, #351)", plan ticked.

**Open design points.**
1. *Where the scope is held.* (a) The dedupe key carries the resolved branch and the stamped
   author: only a same-scope request shares the running job; another scope runs its own job and
   is refused at its commit by the log replay (`matteFromLog`, `anotherBranch`) or by the store,
   in the store's shapes with the winner's `rev`. Costs a second encode for a misused key. If the
   first job fails, the second one commits (the key was never bound). (b) Keep the key; after
   the submit answers another job of the `txId` (`taken` false), compare its `params.branch` and
   `params.author` with the request's and refuse at once: no second encode, but no `rev` in the
   details (nothing committed yet), the producer has already run, and a first job that later
   fails has refused a request that could have committed. (c) Both. **Recommend (a)**: the job's
   identity is the request's scope, and the existing two-owner path (two jobs, one record) is
   already the race this falls into.
2. *Keys of jobs in flight at upgrade.* An unfinished job keeps its old three-part key; a same
   scope request after the upgrade runs a second job, which the log replay answers with the
   first one's record (same author and branch) or which commits first and the old job's commit
   is answered from it. **Recommend:** accept, no migration.

**Decided (design review, 2026-11-20):**
1. (a): `dedupe` is `[kind, projectId, txId, branch ?? "main", author ?? ""]`; the loser is
   refused in the store's shapes with the winner's `rev`; (b) would refuse a request whose rival
   later fails. Whichever job reaches its commit first binds the key.
2. In-flight jobs at upgrade: accepted, no migration.
3. Key values verbatim (`dedupe` is synchronous): the RPC always passes the resolved branch id;
   the public `jobs.submit` refuses the kind (`JOB_KIND_UNKNOWN`, no `rpc: true`), and an internal
   submit without `host` fails `prepare`.
4. An absent author is `""`: an empty and a named author run two jobs; the second is answered from
   the log (`anotherAuthors` skips an empty side, as the store does). One extra encode, the same
   answer.
5. Plan changes: the kind test's old key updated, with `branch` absent = `"main"` and `author`
   absent = `""`; the RPC test gates the first job's commit until the second job is submitted (two
   job ids); a hook-level test: a record on `main`, a job for another branch fails
   `{txId, rev, branch, requestedBranch}` before placing a file; a first job that fails lets the
   other scope commit; empty vs named author: two jobs, one record, one asset; both producers'
   stagings gone. Docs: `matte.ts` "another job of this key's scope", the kind's header, the spec
   note says a misused key costs a producer run and an encode (and counts against the owner's job
   limit). No change to `matteFromLog`, `onSucceeded` or `submit.ts`.
6. No escalation.

**Decided (design review of the code review, 2026-11-20):**
7. The scope is branch, author and args hash: another `source` under the same key joined the
   running job and was answered with the first matte (the `asset.add` names no source). The
   server makes the hash (`matteArgsHash(source)`: `blake3:` of `{cmd: "media.matte.encode",
   args: {source}}`, the store's form), from `p.source` at the commit and `req.source` in the
   RPC's replay; not a job param (`MatteEncodeParams` is closed and carries `source`), no
   payload field. The commit carries it, so the store's `same_args_hash` refuses a racing
   commit; `matteFromLog` compares it after the shape (`anotherArgs`, `{txId, rev,
   committedOps}`); a record without one answers as before. `dedupe` gains `source`.
8. A replayed job answered or refused from the log leaves its pre-crash file: follow-up #363.
9. The RPC test's commit gate waits for both matte submits to return and fails on a timeout;
   author and source pairs run under it.

## Task #353, #354, #356: review authors follow-ups (arch D42) — tier: sonnet

**Why.** Three follow-ups of #307 (merge 2e67ce746) in the 5E review workflow, sharing
`reviews/workflow.ts`/`rederive.ts`, one branch and one landing.
- #353: `ReviewWorkflow.#reopens` reopens a `changesRequested` item for the source branch's
  author by comparing `branch.createdBy` with `authorOf(principal)` (`agent:<sessionId>`). A
  session's root is created with `author: sessionAuthor` of that session (`openSession` calls the
  registry directly), and a session's own branches carry the chain's stamp `sessionAuthor(s)`, so
  for a session only the requester rule reopens.
- #354 (2): an open author-less item a session requested for its own root before reviews
  migration 0003 stays author-less; since #307 `notOwnBranch` requires `item.author ===
  sessionAuthor(s)`, so auto merge never takes it (even on an unshared root), and the session's
  next `review.request` for its root finds no open author item and opens a second item beside it.
- #354 (1): a co-writer that ends without asking for a review has no author item; its records
  reach the target only through an author-less item a person asks for or re-derivation opens
  (at project load). An item naming another author needs `review.request {author}` (a contract
  addition) or a server-side open.
- #356: `rederive` reads the project's items once before its loop; an author item opened while
  it plans an earlier branch is unseen, so it can open a redundant author-less item.

**Files.** `apps/finisherd/src/reviews/workflow.ts` (`#reopens`, `request`),
`reviews/store.ts` (an `adopt` / `setAuthor` write, if decision 2a), `reviews/rederive.ts`;
tests `test/reviews-authors.test.ts`, `test/reviews-rederive.test.ts`,
`test/reviews-workflow.test.ts`; spec sub-project 5 §8.1/§8.2 "Design (2026-11-20, #353/#354/#356)".

**Open design points.**
1. *#353 reopen by the branch's author.* (a) `createdBy` matches `authorOf(p)` **or**
   `c.session?.author` (keeps today's parent-reopens-child match, adds the session itself).
   (b) Only `c.session.author` for a session (drops the parent match). **Recommend (a)**: the
   parent match is existing behaviour and a parent may already merge its child's branch (7B).
2. *#354 (2) pre-0003 author-less items.* (a) **Adopt:** on `review.request` from a session for
   its own root, when the author has no open item but the pair has an open author-less item
   whose `requestedBy.principal` is this caller (`principalKey`), set its `author` (one store
   write, the unique open-pair index allows it as no open author item exists) and replan it
   (`#replan`, reopening it per `#reopens`); answer `existing: true`. Comments, accepts and the
   id survive. After 0003 a session never asks author-less for its own root, so only a pre-0003
   item (or one asked before a co-writer joined, i.e. none in a release) matches. (b) Supersede
   it at the session's next request and open the author item (loses comments and accepts).
   (c) Adopt in a migration 0004 (requestedBy is JSON and the principal is not the session's
   author: the server cannot map it without the agent store, so not in SQL). **Recommend (a).**
   Auto merge's `notOwnBranch` stays strict (an author-less item is never the session's).
3. *#354 (1) an ended co-writer's records.* (a) No contract addition: record in the spec that
   such records are reviewed through a whole-branch item (a person's request, or re-derivation),
   and that the parent's strict author item excludes them; close the part as documented.
   (b) At a writer's end with open records of its own and no review of its own (the
   `sessionEnded` check), when the root has another recorded writer, the server opens that
   author's item (`requestedBy: system:finisherd`, as re-derivation) so it shows up in the
   inbox; a sole writer keeps today's behaviour. (c) `review.request {author}` for a person and
   for a live writer of the root (contract addition: owner). **Recommend (a)**; (b) is the
   no-contract alternative if the gap matters before an owner call on (c).
4. *#356 re-check.* (a) In `rederive`, re-read the pair's items and recompute `seen`/coverage
   in the same synchronous step as `store.open` (one `Effect.sync`: nothing interleaves on the
   event loop, the plan is the one already made). (b) A store-level `openUnlessCovered` inside
   the store transaction. **Recommend (a)**: the coverage needs the planner's scope (agent store
   reads), not SQL; a sync step is atomic in-process.

**Steps.** Test first for each: a top-level session's `changesRequested` author-less item on
its root reopens on its own request (#353); a pre-0003 author-less item (written directly with
no author) is adopted by the session's request, keeps its comments, and then passes
`notOwnBranch` (#354); an author item opened during re-derivation's plan of the branch makes it
skip that branch (#356, a planner whose `now` opens the item before answering). Then the
fixes, spec notes, the full set.

**Decided (design review, 2026-11-20):**
1. #353: `#reopens` matches the source's `createdBy` against `authorOf(p)` (non-session
   credentials) **or** `c.session?.author`, for **author-less items only**; an author's item stays
   reopenable by its author or requester. No parent-reopens-child match exists or is added (a
   co-writer's root was made by its parent, which must not reopen the co-writer's item).
2. #354 (2): adopt. `request` looks up the author item first (it wins; the orphan is left);
   else `store.adopt(id, author, by)` in one store transaction re-checking open, `branchReview`,
   `author IS NULL`, `requestedBy.principal === by` and no open author item of the pair (else
   that item); recorded as a `refreshed` event `{reason: "adopted"}` (no new event kind); the
   cached whole-branch plan evicted; then `#replan` (reopening per `#reopens`). Accepts on a
   co-writer's origins stay recorded but inert (scope filters them).
3. #354 (1): documented, no contract addition: an ended co-writer's records are reviewed by an
   author-less item (a person's request, or re-derivation on a credential-made root; a root on a
   person's branch is never re-derived). `review.request {author}` filed for the owner.
4. #356: re-read the pair's items after the plan and recompute both `seen` and the coverage
   right before `store.open`, with no yield between (synchronous `node:sqlite` calls); this also
   stops reporting an author-less item opened during the plan as `made`.
Plan changes: tests per the review (refresh by the root's session reopens a person's/re-derived
author-less item; a try's request reopens a person's item; the parent does not reopen a
co-writer's author item nor a child's root's item; adoption negatives: a person's, a re-derived,
another session's item, a non-root source; author item wins; adopted item open, same id and
comments, `adopted` event; an accept on a co-writer's origin is not merged; then `notOwnBranch`
passes; rederive: an author-less item opened during the plan is neither duplicated nor in
`made`). Spec: sub-project 5 §8.1/§8.2, sub-project 7 §6.5. Follow-up issue: `rederive`'s outer
`catchDefect` answers `[]` after items were made.

## Task #352: archive a shared, fully merged branch at its last writer's end (arch D42) — tier: sonnet

**Why.** Since #307 (merge 2e67ce746) a review merge archives a **shared** source (two or more
session authors among the fresh plan's source records, the agent store's recorded writers and
its live writers) only when none of its writer sessions is live (`reviews/merge.ts`
`archiveIfFinished`, sub-project 5 §8.2). When the last writer ends later, nothing archives the
branch although nothing is left to merge; it stays active until a person archives it.

**What exists.** `archiveIfFinished(w, c, item, idemKey, retry)`: source made by a credential
(`agent:`/`mcp:`), not archived; a fresh plan of `item.source` into `item.target`, not
truncated, no entry `willMerge|dependsOnSkipped|conflict`; not shared-with-a-live-writer;
`branchSet {archived: true}` (txId `<idemKey>.archive`, the merger's author); re-reads live
writers and un-archives for one that joined; `observeArchived`. The agent runtime calls
`ReviewLink.sessionEnded(s)` for every end (`runtime.ts`); it already plans the root into its
fork parent for `branchReady`. `ReviewWorkflow.liveWriters`, `planner.recorded` are bound.
A co-writer joins only through a live writer of the root (#306), and an archived root refuses a
join (`BRANCH_ARCHIVED`, both looks), so after the last writer's end no writer can appear.

**Files.** `apps/finisherd/src/reviews/merge.ts` (the plan condition shared), a new
`reviews/archive.ts` if merge.ts grows (it is 235 lines), `reviews/workflow.ts` (a method the
agent side calls), `agent/review-link.ts` (`ReviewPort.archiveFinished`, `sessionEnded` calls
it), tests `test/agent-cowriter-review.test.ts`, `test/reviews-authors.test.ts`; spec
sub-project 5 §8.2 (replace "Nothing archives ... (a follow-up issue)"), sub-project 7 §5.1.
`runtime.ts` untouched (parked branches).

**Open design points.**
1. *Trigger.* (a) `ReviewLink.sessionEnded`, for every end reason including `deleted` (the
   condition is the branch's, not the session's work), after the `branchReady` check, in the
   same tracked task. (b) Only non-deleted ends. **Recommend (a).**
2. *Which target.* (a) The target of the root's newest `merged` `branchReview` item (author or
   not), and only when the root has no open `branchReview` item (an open one archives at its
   own merge, or a person decides); a root that was never merged by a review is left alone (no
   review, no archive: as for a sole writer today). (b) The fork parent, whatever was reviewed
   (the issue's wording): archives a branch nobody reviewed when its records happen to be on the
   parent. **Recommend (a)**: it completes exactly the archive the merge deferred.
3. *Scope.* (a) Any root whose last writer ended and that meets 2 (shared or not; a sole
   writer's merge already archived it unless records were left, which still block). (b) Only
   shared roots (two or more recorded writers). **Recommend (a)**: one rule, "archived when
   fully merged and no writer is live"; (b) differs only in an edge (a sole writer whose left
   records were later dropped), where archiving is also right.
4. *Who and idempotency.* `branchSet {archived: true}` with author `system:finisherd`, txId
   `<sessionId>.end.archive` (one per ended session; a replay answers the stored record);
   `observeArchived(projectId, branch, "system:finisherd")`. No restore step: no writer can
   join a root with no live writer (see What exists). The live-writer read happens after the
   session's end is applied, so the ending session is not counted.
5. *Two writers ending together.* Both ends run the check; each sees no live writer once both
   are ended; the second `branchSet` on an archived branch: skip when already archived (as the
   merge's retry does). No lock needed: a duplicate archive is a no-op.
6. *Failure.* Best effort, never fails the end; a warning on stderr (the link's `#quiet`).

**Steps.** Test first (`agent-cowriter-review.test.ts`): parent and co-writer write the root;
the parent's author item merges while the co-writer is live (not archived, as today); the
co-writer's records reviewed and merged by the whole-branch item; the co-writer ends → root
archived, conflict items superseded; variants: an open item left → not archived; a record left
→ not archived; never merged → not archived; deleted end → archived. Then the code, spec notes,
the full set and `pnpm e2e`.

**Decided (design review, 2026-11-20):**

1. Trigger: (a), every end reason including `deleted`. Verified: `runtime-engine.ts` `apply` runs `store.apply` (status `ended`) before `after`, and `runtime.ts:442` calls `sessionEnded(applied.session)` from `after`; `liveRoots` is `status != 'ended'`, so the ending session is never counted. The delete path also goes `#endIn("deleted")` -> `apply` -> `after`, so `sessionEnded` is reached before `store.delete`. The plan's "after the branchReady check, same tracked task" is wrong as written, see plan change A.
2. Target: (a), the newest `merged` `branchReview` item with `source == root` (order by `closedAt`, tie by id), and only when no `branchReview` item of that source is in `REVIEW_OPEN_STATES` (any target, any author). The fork parent is wrong for a root reviewed into another target, and would archive a never-reviewed branch. A root merged only by plain `history.merge` is left alone.
3. Scope: (a), one rule. Reuse merge.ts's conditions without the `shared` test: created by `agent:`/`mcp:`, state `active`, fresh plan not truncated, no `LEFT` entry, `liveWriters` empty.
4. Who and idempotency: author `system:finisherd`, txId `<sessionId>.end.archive`. This is sound: `ended` is final, so there is one end and one root per session, and `same_scope` binds a `branchSet` key to its author and branch. No restore step is needed. Verified: the only `openSession` caller is `runtime.ts:261`, and `root` is set only by `subagents.childOf` with `coWriter`, which needs a parent that is not ended and is itself a writer (`claimRoot`: `writers.includes(joiner.parent)`); `rpc.ts` refuses `coWriter` from a non-session; `ended` absorbs every event, so no resume. A joiner recorded before the last end counts as live (`starting`), so no archive. A joiner recorded after it fails its second `claimRoot` (`SESSION_ENDED`) and `rootNotArchived`.
   - Correct the plan's wording: `claimRoot` itself admits a parentless joiner on a root with no writers; the guarantee comes from no caller passing `root` without a parent. Say so in the spec note.
   - The plan omits the `CallMeta`. Use actor `{kind: "system", session: s.id}` with a guard `allowBranches: [root]` and `denyBranches` the policy's protected ids, as `reviews/auto-merge.ts:159` builds its guard. A refusal means not archived.
5. Two writers ending together: as planned. Each check reads `liveWriters` after an await, so the later end sees none. Skip when the state is already `archived`, and call `observeArchived` only after this call's own archive (as the merge retry does not claim a person's archive).
6. Failure: best effort through `#quiet`, never failing the end. The archive step must have its own catch so a failed branchReady plan does not skip it, and the reverse.

Plan changes:
- A. `sessionEnded` restructure (blocker for the main test). It returns early today for `deleted`, for a session with a review of its root recorded (the plan's main scenario: the co-writer asked for a review), for no `session_txs` rows, and for a root that is not open into its parent. The archive check must be a separate step run for every end with a `rootBranch`, not placed behind those returns. It should take `projectId`, `rootBranch` and `id` from the `Session` argument only, because after a delete the session's rows are gone when the async task runs.
- B. Put the rule in `reviews/archive.ts` (`archiveAtLastEnd(w, projectId, branch, sessionId)`), sharing `CREDENTIAL_AUTHOR`, `LEFT` and the plan condition with merge.ts. Expose it as `ReviewWorkflow.archiveFinished` and `ReviewPort.archiveFinished`. `review-link.ts` is 260 lines, so there is room.
- C. Known gap, to document in the §8.2 note rather than fix here: `openSession`'s failure path (`credentials.ts:470`) ends a recorded session with `store.apply` directly, so `after` and `sessionEnded` never run. If the last real writer ends while a co-writer is recorded but its open then fails, that end sees a live writer and nothing checks again. The same holds for a crash between an end and its check. The branch stays active for a person, as today. Closing it needs `runtime.ts` or a load-time sweep; file a Gitea follow-up rather than widen #352.
- D. Extra tests:
  - the ending session had requested a review of its root (early-return path) -> archived;
  - two merged items with different targets -> the newest one's target decides;
  - an open author item of another writer -> not archived;
  - root already archived by a person -> no write, no `observeArchived` attributed to the system;
  - a deleted end whose own unmerged records remain -> not archived (the plan has `willMerge`);
  - both writers ending in one tick -> archived once;
  - protected source -> refused, the end succeeds, warning only;
  - the `branchSet` record carries author `system:finisherd`, and fin-store accepts it. No existing log record with that author was found (auto-merge writes `policy:autoMerge`; `system:finisherd` is so far only a review-item principal), so this must be asserted, not assumed;
  - a sole-writer root with nothing left after a later drop -> archived at its end (scope a).
- E. Spec: in sub-project 5 §8.2 (the #307 note at line 1273) replace "Nothing archives ... (a follow-up issue)" with the rule, the txId, the actor, the "no restore" argument as corrected in 4, and gap C. In sub-project 7 §5.1 and the `review-link.ts` header, say the end also runs the archive check, for `deleted` too.

Escalation: none. All points are decidable from the code and the existing owner decisions. Gap C is a documented residual with a follow-up issue, not an owner decision.

**Decided (design review, 2026-11-20, #352 round 2):** A, B, C, D accepted with amendments.
1. A: drop compensation, the `.end.unarchive` key and the `stillDone` re-plan. Keep one post-write read of the root's state, for the answer only: archived → `observeArchived(SYSTEM)` and `true`; not archived → `false`, no observe (a replay of the key after a person's restore: fin-store's dedupe answers the stored record before `plan_set`). A failing read fails without observing (the link's `#quiet` warns); nothing to undo.
2. B: error `CONFLICT` with `details {reason: "headMoved", branch, expectHead, head}`, no `conflicts` list, fix "read the branch again" (no stale-head refusal to reuse; `CONFLICT` + `details.reason` is the convention; no new code: `output_codes.rs` and `console/exit-codes.ts` are on u2-s1).
3. B edit: `#[serde(default)] pub expect_head: Option<u64>` on `BranchSet`; in `plan_set` after `ctx.guarded(&info)?` and the `main` refusal, before "nothing to change": `if let Some(e) = r.expect_head && ctx.head(&info.id)?.rev != e` → CONFLICT. The root's own head (the record lands on the parent's log, so an archive/restore never moves it). u2-s1 touches only the `id_number` import and the `try-<n>` name lines in create.rs. ~15 `BranchSet { .. }` literals in `crates/fin-store/tests/*.rs` and `fin-node/src/tasks.rs` get `expect_head: None` (u2-s1 edits `tests/write_outcome.rs`: one line there). One line in the doc comment's error order.
4. B TS: `BranchSet` is not generated; `BranchSetPayload` (`packages/contracts/src/history.ts`) stays unchanged (no public `expectHead`). `archive.ts` passes `expectHead: plan.source.seq` through `w.engine.write`, returns `false` before writing when `root.head !== plan.source.seq`; on failure `CONFLICT {headMoved}` → `false`, `INVALID_OP` with `details.archived === true` → `false` (no re-read), else fail.
5. C: shared/exclusive per `projectId\0sourceId` on `ReviewWorkflow` (in-process, like `#busy`): requests shared (a count), the archive exclusive (a flag plus a `Deferred`). Request waits, never refuses early: after `resolveBranch`, in one sync step: archiving → await its `Deferred` and re-check; else count++; release in `acquireUseRelease`; then its existing archived check answers exactly (a failed archive never yields a spurious "archived"). Wrap the public `request` only (the recursive `self.request` is count-reentrant; no deadlock: the flag is set only at count 0). Archive refuses, never waits: one final sync step with no yield after the plan and `liveWriters`: re-read the root's items (none open, same newest merged target), count 0, set the flag; write; clear the flag and resolve the `Deferred` in `ensuring`. Count > 0 → `false`, no write.
6. New residual (document): a request in flight at the end that then opens nothing (its plan failed) leaves the root active with nothing checking again — same class as gap C (#367; a load-time sweep closes both).
7. `rederive` must be covered: wrap each branch's plan-and-open in the same request mark and re-read the branch's state under it (skip if archived). `store.adopt`/`#replan`'s reopen act only on open items (already blocking). `mergeConflict`/`pluginSuggestion` opens are out of scope.
8. D accepted, plus a documented residual: `expect_head` covers the root only; an undo/revert of the merge on the target between the plan and the write leaves an archived root with records left (as `archiveIfFinished` today); no expected target head (a busy `main` would refuse spuriously).
Tests: fin-store `tests/branches.rs`: expect_head equal archives; a commit first → CONFLICT/headMoved, no record; None as today; a replayed txId with a stale expect_head answers the stored record; archive and restore do not move the head. finisherd: a commit to the root between plan and write (gate the planner) → not archived, no unarchive record; a request gated mid-plan while the end runs → archive `false`, item opens on an active root; a request starting during the archive write waits then gets `INVALID_REQUEST {reason: archived}`; the same with the write failing → the request proceeds and opens; an item opened between the first read and the final step → not archived; a rederive gated mid-plan across the archive opens no item on the archived root; a person archives then restores before a replay of the end → `false`, no observe, conflict items still open; a failing post-write read → the end succeeds, a warning, the root stays archived; the mark is released after a failed or interrupted request (a later end archives). Delete the round-1 compensation tests.
Escalation: none.

## Task #349: a spawn racing its parent's end carves from the ended parent — tier: sonnet

**Why.** `Subagents.childOf` checks the parent is live before `openSession`; the transaction
that records the child and carves (`AgentStore.createSession` → `ledger.carve(parent, child,
carve)`) does not. A parent's end settles its carve in the same transaction that writes
`ended` (`store.ts` `apply`: `settleCarve` then `setState`); its settle passes the carves it
holds for children recorded **before** it to its parent (`carve.ts` `settleIn` → `pass`), so
only a child recorded **after** the parent's end leaks. The top loses nothing (the parent's settle
already returned its reservation); the late child's carve is reserved on the ended parent's
ledger, nobody settles it again, and the child's spend is charged there, outside the root's
accounting. `subagents.adopt` then stops the child and the spawn fails, but it only interrupts a
forked child, so a person could resume it and it would spend outside the root's budget. `agent/store.ts` is exactly 600 lines and changed by parked branches
(sp7g-b3-batch, sp7g-d9-model); `store-tables.ts` (`DbLedger`) and `carve.ts` are not.

**Options.**
1. *Where.* (a) `DbLedger.carve` (`store-tables.ts`), inside the same `control.db`
   transaction (`createSession`'s, nesting as a savepoint): read the parent's `sessions.status`;
   `ended` or missing → `SESSION_ENDED {sessionId: parent}` "the parent session ended before its
   child was recorded", fix "start a new session"; the throw rolls back the child's row
   (`openSession` then archives the branch made for it, `unmade`). `MemoryLedger` has no sessions
   and keeps no check (tests only). (b) In `AgentStore.createSession` (the issue's wording):
   over the line cap, on a file the parked branches change. **Recommend (a).**
2. *Interrupted or idle parents* are live: only `ended` refuses (an interrupted parent may be
   resumed and settle later, passing the child's carve as today).
3. *Every child carves* (`childOf` always passes a carve), so the check covers forks and
   co-writers; a child with no carve (none in this server) is not checked.

**Steps.** Test first: a spawn paused before its record (a deferred `createSession` or a store
hook), the mid-level parent ended meanwhile (its carve settled to the top), the child's record
fails `SESSION_ENDED`, no `budget_carves` row for it, the top's `reserved` back to before; the
spawn answers the error and its branch is archived. Then the code, spec sub-project 7 §13.1
note, the full set.

**Decided (design review, 2026-11-20):**

1. **(a) The check goes in `DbLedger.carve`.** Verified in code:
   - `createSession` runs the insert and `ledger.carve` in one synchronous `cs.tx`; `apply` runs `settleCarve` then `setState` in another. Neither can interleave with the other, so reading `sessions.status` inside `carve`'s nested tx is atomic with the child's record.
   - The throw rolls back the child's row; `openSession`'s `tapError` then runs `unmade`.
   - `store.ts` line 99 is the only caller of `carve`.
   - Put the read in `DbLedger.carve` before `carveIn`, as a prepared `SELECT status FROM sessions WHERE id = ?`. `carve.ts` stays unchanged. `store-tables.ts` is 425 lines, so the cap is not at risk.
   - Error: `SESSION_ENDED {sessionId: parent}`, the same details shape as `credentials.ts` line 292.
2. **Agreed: only `ended` or missing refuses.** An interrupted, idle or in-memory "ending" parent settles later, and `settleIn`'s `pass` hands the child's carve up.
3. **Agreed.** A child without a carve is not checked.

**The plan's claim holds, with one correction to its "Why".**
- A child recorded before the parent's end is passed up by `pass`; only one recorded after it leaks.
- The top does not lose anything: the parent's settle already returned its reservation.
- The actual leak is that the child's carve is reserved on the ended parent, and the child's spend is charged there at its settle, never to the top. `adopt` only interrupts a forked child (`parentEnded`), so a person can resume it and it spends outside the root's budget.
- A deleted parent takes the same refusal: today it fails `BUDGET_EXCEEDED`, or passes with a carve of 0 and writes a `budgets` row for a gone session.

**Plan changes:**
- Reword the "Why" as above.
- Test assertions: besides no `budget_carves` row, assert no `sessions` or `budgets` row for the child, the ended parent's `reserved` unchanged, and the top's `used`/`reserved` equal to after the parent's settle. The plan's "top's reserved back to before" holds even without the fix, so on its own it proves nothing.
- Add tests for: a deleted parent gives `SESSION_ENDED`; an interrupted parent still carves; a co-writer child (no branch made, nothing to archive, the root's claim unaffected).
- Spec: a note in sub-project 7 §13.1, and one line in `carve.ts`'s header ("Reserved with the child's record: … an ended or gone parent is `SESSION_ENDED`").

**Escalation:** none.

## Task #339: `fin` learns its stamped author from `auth.whoami` (D3) — tier: sonnet

**Why.** Under an agent or MCP credential the server stamps the author of every record
(`chain.ts` `stampAuthor`, `authorOf` / the agent runtime's `agent:<role>:<session>`), so `fin`
cannot compare the record a key names with its own author: a keyed replay `fin` answers from
`tx.get` (a real run, a `--dry-run`, a lost answer) is answered without the principal check
(sub-project 5 §3.8 known limit). **Owner decision (2026-11-20): option (a)** — `auth.whoami`
gains an optional field naming the author the server stamps for this caller; `fin` asks once,
only when a keyed lookup finds a record, and refuses a replay of a record that is not the
caller's own.

**Files.** `packages/contracts/src/auth.ts` (`AuthWhoamiSuccess`); `apps/finisherd/src/chain/chain.ts`
(one function for the stamped author), `apps/finisherd/src/handlers.ts` (`auth.whoami`);
`crates/fin/src/backend.rs` (`Backend::stamped_author`, `Online`), `crates/fin/src/commands/mod.rs`
(`another_authors`), `crates/fin/src/commands/builder.rs`; tests
`apps/finisherd/test/` (whoami), `crates/fin/src/commands/idem_author_tests.rs`,
`crates/fin/tests/agent_session.rs`; spec sub-project 5 §3.8, sub-project 4 §3.11, the
`auth.whoami` contract notes (sub-project 5 §4.x).

**Steps.**
- [ ] Test first (server): `auth.whoami` as an agent session answers `author` equal to the
  author its commits carry (`agent:<role>:<session>`); as an MCP / plain agent credential
  `agent:<id>` / `mcp:<id>`; as `local` and `console`: no `author`.
- [ ] Test first (fin unit): stamped, the backend names an author: another author's record is
  `IDEM_KEY_REUSED {txId, rev, author, requestedAuthor}` (real run, dry run, lost answer), nothing
  sent; its own record answered; a backend that names none (older server) answers the record as
  today; `auth.whoami` asked at most once per run, and not at all when no record is found.
- [ ] Test first (fin integration, `agent_session.rs`): an edit key committed by another
  principal, retried by a session (and with `--dry-run`): refused, head unchanged.
- [ ] Contract: `author: optionalKey(String)`; server: shared `stampedAuthor(principal, hooks)`
  used by the chain's stamp and by `auth.whoami`.
- [ ] fin: `Backend::stamped_author()` (default `None`; `Online` asks `auth.whoami` once, cached);
  `another_authors` takes the author to compare with: `self.author` without a credential, the
  stamped one under one, none (skip) when the server does not name it.
- [ ] Spec notes "Design (2026-11-20, #339)"; the §3.8 known limit becomes built.

**Open design points.**
1. *A failing `auth.whoami`* (connection lost, refused) after a record was found. (a) Fail with
   that error (fail closed: the replay is not answered unchecked). (b) Answer the record as
   before. **Recommend (a)**, except in the lost-answer path where the original in-flight error is
   kept (the outcome is unknown either way).
2. *Older server* (no `author` in the answer). (a) Answer the record as today. (b) Refuse.
   **Recommend (a)** (owner decision: additive, D39).
3. *Where the author comes from on the server.* (a) One function shared with the chain's stamp, so
   whoami can never name another author than the records get. **Recommend (a).**

**Decided (design review, 2026-11-20):**
1. A failing `auth.whoami` after a record is found fails closed with its error; in the
   lost-answer path the original in-flight error is kept.
2. An older server (no `author` in the answer) answers the record as today (additive, D39).
3. One `stampedAuthor(principal, hooks): string | undefined` in `chain/policy.ts`, `undefined`
   unless `stampsAuthor(p)`, used by the chain's stamp (`chain.ts`), `auth.whoami` and the plugin
   command host (`plugins/host/command-rpc.ts`), so whoami can never name another author.
4. Present for every stamped kind (`agent`, `mcp`, `device`, `plugin`).
5. `fin` asks only under a credential (`author_stamped()`); without one it compares its own
   author with no RPC, and never falls back to its own author under a credential.
6. `Backend::stamped_author() -> Result<Option<String>, CoreError>` (default `Ok(None)`);
   `Online` caches a successful answer only.
7. `requestedAuthor` is the stamped author (the store's shape).
8. `fin whoami` unchanged (it prints the handshake's principal, never calls `auth.whoami`).
9. Other `tx.get` users (`history.rs`, `try_cmd.rs`) unchanged: they resend with the key and the
   store's `same_author` decides; the spec note says so.
10. Plan changes: server tests compare whoami's `author` with the `tx.author` a caller's real
    commit carries (session, plain agent credential, mcp; `device` named; `local` and `console`
    absent); fin unit tests for a failing whoami (first lookup, real and dry; lost answer), no
    whoami unstamped, `TX_SET_ASIDE` first, an empty-author record skipped, an error not cached,
    the nameless-server case; fin integration with an mcp credential (own key answered, another
    principal's refused, `--dry-run` too) and a session's own keyed dry run answered. A
    credential without `server.read` gets `SCOPE_DENIED` from whoami: its keyed replays fail
    closed (documented, the error's fix names `server.read`). Docs: sub-project 5 §3.8 and its
    RPC table, the `AuthWhoamiSuccess` comment, sub-project 4 §3.11 note, stale "#339 asks"
    comments. `handlers.ts` is near the 600-line cap: about one line there.
11. No escalation. Note for the owner (not blocking): a credential minted without `server.read`
    loses keyed-replay answers (fail closed).

## Task #355: review merges pin the source generation — tier: sonnet

**Why.** `review.merge` (`reviews/merge.ts` `mergeReview`) checks a fresh plan
(`Planner.standing`, and for an author's item `ownOrigins` → `REVIEW_STALE {scopeChanged}`),
then calls the store's merge with `include` (origin roots) and `sourceUpTo`
(`fin-store` `history_ops/merge.rs` `MergeReq`, `fin-core` `history/limits.rs` `MergeLimits`).
Between the fresh check and the store's write transaction (two awaits; another RPC or an
imported sync pass can run) a rewind can replace a listed record with another of the same
origin (another author's, or other content), and the merge copies it. A rejection's `drop`
(`close {rejected}`) has the same window. Applies to whole-branch items too. Second, smaller
part: in `archiveIfFinished`, a failed restore followed by a failed branch read answers
`archived: false` and skips `observeArchived` (a double failure). Recorded in sub-project 5
§8.2 Design (#307) as an accepted limit.

**Options.**
1. *Fix or document.* (a) Fix in the store (below). (b) Close as documented: the window is an
   in-process gap between two awaits; a rewind needs an imported sync pass (sub-project 4 §3.6)
   that rewrites the source's records exactly then; every earlier read (view, decide, the fresh
   check) already refuses a swap. **Recommend (a) only if small** (see 2a); else (b).
2. *How the store pins.* (a) `MergeLimits.expect: Option<&BTreeSet<String>>` — the txIds of the
   source-branch records the review's fresh plan listed under `include` (`ReviewEntry.tx_id`):
   a candidate of the source branch itself whose txId is not in it is left out
   (`notIncluded`, so a dependent is `DEPENDS_ON_SKIPPED`, a conflict, and nothing is written:
   `REVIEW_HAS_CONFLICTS`); ancestors' candidates unaffected. Same for `drop` (`DropReq.expect`).
   Plumbed through fin-node `merge`/`drop` (`expect?: string[]`, at most `MAX_INCLUDE`) and the
   TS engine port. Covers author and whole-branch items. (b) `MergeLimits.author` (only
   candidates by the item's author): author items only, and a merge that silently leaves a
   swapped record out. (c) Per-origin record hashes: no hash on `ReviewEntry`; more plumbing.
   **Recommend (a).**
3. *A left-out swapped record.* (a) As any `notIncluded` with dependents: a conflict, the
   merge writes nothing; without dependents it is left on the source and the merge lands the
   rest (the item merged, the record reviewed later: re-derivation / a new item). (b) Refuse the
   whole merge with `REVIEW_STALE {scopeChanged}` when any expected-mismatch candidate exists
   (needs a new store error or report field). **Recommend (a)**: no new error, safety holds
   (nothing unreviewed is copied).
4. *The double failure.* (a) Leave it, noted in the spec (both a `branchSet` and a branch read
   must fail; the item's merge succeeded; a person's next `branch.set` or the next merge's
   archive observes it). (b) On a failed read after a failed restore, answer `archived: true`
   and call `observeArchived` (may supersede conflict items of a branch that is not archived).
   **Recommend (a).**

**Decided (design review, 2026-11-20):**

1. **Fix in the store, but not with txId pinning: pin the source branch's generation.** The window is close to unreachable: a rewind needs an `AppliedLineLost` import pass (sub-project 4 §3.6.2 step 6a; leased folders only, never a sync folder) landing between the fresh plan's read and the merge's write transaction, and the winning line must put a record of the same origin root at or below `sourceUpTo`. That alone would justify closing as documented. But an exact pin already exists and costs about 50 lines, so fix it.
2. **Better option (d): `sourceGeneration`.** Every rewind, diverged tail and cascade bumps the branch's generation, and `history::check(conn, branch, expected, base_rev)` in `crates/fin-store/src/history.rs` already refuses `HISTORY_REWOUND` (`REWOUND` / `REBUILT`). Design:
   - `ReviewHead` (`crates/fin-store/src/wire.rs`) gains optional `generation: Generation`, read in `plan_capped`'s own transaction (`history::generation(&txn, &from)`), so entries and generation are one read.
   - `MergeReq` and `DropReq` gain `source_generation: Option<Generation>`. Each `plan()` in `history_ops/merge.rs` and `history_ops/drop.rs` calls `history::check(txn, &from, gen, base)` right after resolving `from`, inside the write transaction. Merge uses `base = source_up_to.unwrap_or(u64::MAX)`; drop uses `u64::MAX` (any rewind since refuses).
   - TS: `engineMerge` and `writeDrops` pass `sourceGeneration: fresh.source.generation` from `Planner.standing`'s plan; the same-`mergeId` retry path passes none.
   - Why it beats (a): no change in fin-core at all (`merge.rs` and `limits.rs` untouched, so no clash with sp7g-d9-model). No napi change, because fin-node parses `MergeReq`/`DropReq` with serde. One small field instead of up to 10,000 txIds per call. It also catches what txIds miss: a winner's record under the same txId, and a rebuilt database.
   - Ancestors are covered, not "unaffected": a candidate on an ancestor can only be lost with the source's own `branch` record, which cascades and bumps the source's generation from rev 0 (`import/cascade.rs`). Read from the module docs, not run; see the test below.
   - (b) and (c) rejected for the plan's reasons.
3. **Refuse the whole call; nothing is written** (a refused merge; a refused drop writes nothing in that record, and with more than 4,096 ids the earlier records stay, recorded as the review's own: round 2 below). The store answers the existing `HISTORY_REWOUND`, so no new store error or report field. `mergeReview` and `close {rejected}` map it to `REVIEW_STALE {reason: "rewound", itemId}` with the fix "Refresh the review, check what it lists, then decide or merge again", exit 4 as today. This replaces the plan's 3(a): no silent partial merge of a branch that was rewound mid-merge.
4. **(a) Leave the double failure, noted in the spec.** Both the `branchSet` and the branch read must fail, which means the engine is down. Answering `archived: true` blind could supersede conflict items of a live branch.

**Plan changes:**
- Replace the `MergeLimits.expect` / `DropReq.expect` steps with the design in item 2. Regenerate the TS model types (`ReviewHead.generation`); never hand-write them.
- `packages/contracts/src/review-rpcs.ts` line 106: add `rewound` to the documented `REVIEW_STALE` reasons.
- `engineMerge`'s `tapError` hands every error to `observeMerge`. Check that a `HISTORY_REWOUND` is not recorded there as a conflict observation.
- fin-store tests (`history::record` fakes a rewind, as the existing tests in `history.rs` do):
  - merge with a stale generation and a rewind at or below `sourceUpTo` is `HISTORY_REWOUND` and writes nothing;
  - a rewind above `sourceUpTo` merges;
  - no `sourceGeneration` behaves as today;
  - another incarnation is `REBUILT`;
  - drop with a stale generation is refused;
  - a deduped retry still answers from the log;
  - one import test: an ancestor rewound below the source's fork bumps the source's generation (if an existing cascade test already shows this, cite it instead).
- finisherd tests: a rewind injected between `standing` and the engine write (an engine port stub answering `HISTORY_REWOUND`) gives `REVIEW_STALE {rewound}`, the item stays open, no `mergeId`; the same for `close {rejected}`; the retry path sends no generation.
- Spec: sub-project 5 §8.2 and §8.4 (replace "a follow-up issue" in the #307 limits with the pin; note the double-failure limit), and sub-project 4 §3.6.3 (merge and drop take a generation).
- Tier: sonnet is enough for this shape.
- If the generation cannot be read in `plan_capped` for a reason not seen in review, fall back to closing as documented, not to txId pinning.

**Escalation:** none.

**Decided (design review, 2026-11-20, #355 round 2):**
1. Keep chunking (records of at most 4,096 ids) and fix the bookkeeping, in #355. A later record refused (a rewind since the plan, a lease loss, read-only, a guard change) keeps the earlier records: each was valid under the pin when written; only the review's own record of them was wrong.
2. Raising `MAX_DROP_IDS` is rejected: it is enforced at decode (`fin-core` record link), so it is a record-format change.
3. One store transaction for all records is a follow-up (#375): a new fin-store entry point, fin-node op, `HistoryOp`, engine-port plumbing and multi-record dedupe rules.
4. Fix inside `writeDrops`, once: when record n>0 fails, append one item event carrying the `dropTxs` of the records that committed (drop lists only, as `decide` records them), then fail with the same error; no event when nothing committed. Best effort: when `control.db` refuses the event too, a warning on stderr, and those records count as another's (a later `pending` leaves them dropped). *Re-review:* an accept's cancellation audit rows (`auditCancelled`) are written as each record commits, not after the whole call, so a later refusal loses none. `reviewDrops` (`reviews/undrop.ts`) reads `dropTxs` from every event of the item, so `decide` and `close {rejected}` are both covered.
5. After a partial failure no decision is stored and the item stays open; a retried decide re-drops through the existing `dropped(d.txId)` path; a `pending` lifts the committed record as the review's own; a retried close drops only the origins still open, then sets `rejected`.
6. Docs: qualify "nothing is written": a refused merge writes nothing; a refused drop writes nothing in that record, and with more than 4,096 ids the earlier records stay, recorded as the review's own (sub-project 5 §8.2 #355 note, this plan's Decided item 3, the `writeDrops` doc comment).
7. Tests (fake engine port as in `reviews-rewound.test.ts`, the plan stubbed to 4,097 open origins): decide rejecting 4,097 with the second drop write failing `HISTORY_REWOUND`: two writes (4,096 + 1) with the same `sourceGeneration`, `REVIEW_STALE {rewound}`, no decision stored, one event with the first record's txId; then `pending` on a first-record origin sends an `undrops` naming it; `close {rejected}` with the same failure: open, event recorded, a retried close sends only the remaining origin and the item becomes `rejected`; the first record failing: no event; exactly 4,096 ids: one write.
8. The reviewer's non-blocking point, in #355: give the cached plan and the fresh plan (`Planner.standing`/`planner.now`) distinct generation tokens and assert the fresh one is sent (not the cached) for merge, close and decide.
Escalation: none (the follow-up #375 asks the owner whether the limit is accepted for good).

## Task #357: specialist co-writers may run `auto` (arch D42) — tier: sonnet

**Why.** After #306/#307 no shipped child role could run `auto` (only `editor`, which no role may
spawn), so a co-writer never auto-merged its own item and the per-author auto-merge gates applied
to the parent only.

**Decided (owner, 2026-11-20, decision comment on #357):** `caption-stylist`, `colourist` and
`mixer` get `modeCeiling: auto`; their `defaultMode` stays `draft`, and a child never exceeds its
parent's mode. As co-writers they then auto-merge their own work through the per-author gate.
`fixer`, `clip-finder` and `critic` stay capped at `draft`. No design review: the owner decided
the design; the change is the three role files, the spec's role list and tests.

**Files.** `apps/finisherd/src/agent/roles/{caption-stylist,colourist,mixer}.json`; sub-project 7
§6 roles "As built (7B)" ceilings line ("Design (2026-11-20, #357)"); tests: the roles test's
ceilings, and a co-writer specialist in `auto` that auto-merges its own author item and never the
parent's or another co-writer's (`notOwnBranch`), plus a `draft` parent's specialist child capped
at `draft`.

## Task #363: a replayed matte job answered or refused from the log leaves no pre-crash file — tier: sonnet

**Why.** `media.matteEncode`'s `onSucceeded` (`apps/finisherd/src/jobs/kinds/media.matteEncode.ts`)
places `out/matte.mp4` into `assets/` under its content name, then commits. A run that dies after
placing and before committing leaves the file; its replay (`ctx.rerun`) reads the log first, and
when the log answers (another attempt's record) or refuses (another scope's, #351) it returns
before placing, so the cleanup (`removeUnreferenced`, which runs only after a placement) never
learns the file's name and the file stays.

**Files.** `apps/finisherd/src/jobs/kinds/media.matteEncode.ts`; `apps/finisherd/test/media-matte.test.ts`;
spec sub-project 6 matte (6D Task 17), sub-project 5 §3.8 (the #351 note's known gap).

**Steps** (superseded by design review 2 below)**.**
- [ ] Test first (hook level): a record of another attempt under the `txId`, this job's own bytes
  already in `assets/` under their content name (the run that died), `rerun: true`: answered from
  the log, and its file is gone; the same with a refusal (another branch's record): refused, file
  gone; `rerun: false`: the file is left (a file this attempt did not create, review B1); a replay
  answered by its own earlier commit keeps the file the record names.
- [ ] On `ctx.rerun`, when the log answers or refuses, learn the file's name and remove it unless
  an asset on any branch names it (`removeUnreferenced`).
- [ ] Spec notes "Design (date, #363)", the #351 gap note resolved, plan ticked.

**Open design points.**
1. *How the replay learns the name.* (a) Place `out/matte.mp4` again (`placeMatte`: the
   content-addressed write-once chain answers the existing file's name, `created: false`, or
   writes it), then `removeUnreferenced` (it keeps a file any asset names). Costs one copy, only on
   a replay that the log answers. (b) Hash `out/matte.mp4` in JS (`blake3Hex` takes a whole
   buffer; a matte can be large) to get the name without writing. (c) Persist the placed name
   before the commit (the job's checkpoint or `extra`) so the replay reads it. **Recommend (a)**:
   no new API or state, streams in Rust.
2. *A replay answered by its own earlier commit.* The record names the same content path, so
   `removeUnreferenced` keeps it. **Recommend:** no special case.

**Decided (design review, 2026-11-20):**
1. (a): the replay places `out/matte.mp4` again to learn its name (a hook cannot persist state;
   `restart.ts` keeps a `phase: hooks` job's folder, so the file is there).
2. On `ctx.rerun`, every exit that did not place (the log's answer or refusal, `anotherBranch`, a
   failed `txGet`, no caller) runs the cleanup.
3. Best effort: the re-placement and removal never change the answer or the error.
4. The log answering with the same path (its own earlier commit) keeps the file without a scan.
5. `created: true` as before (`placed.created || ctx.rerun`): the hook runs in the project's turn,
   so no other job is between its placement and its commit.
6. Also: `placeMatte` removes its temp file when the copy fails. Tests use other bytes for the
   orphan than for the record; a restart test with a record committed between the two engines;
   not covered (spec note): a job that ends outside its hook after placing, a pre-crash file whose
   job folder is gone.
7. No escalation.

**Decided (design review 2, 2026-11-20; supersedes 1–5 above, 6's temp removal stands):** the
independent review found that the hook's cleanup could unlink a file an asset still names
(stored path aliases; a project write between the scan and the unlink; a record undone on its
branch, as the scan reads heads only) and could turn a known answer into `JOB_TIMEOUT`. The hook
has neither the whole log, nor the project's write lock, nor time for it, so:
1. `forgetPreCrash` does not land; #363 lands only `placeMatte`'s temp removal on a failed copy.
2. Tests pin the safe behaviour: a part-way copy failure leaves no temp file; a replay answered by
   its own record, or refused for another branch, keeps the file of a record whose add was undone.
3. The orphan stays a known gap (spec notes); #363 stays open, rescoped to a conservative sweep
   (project open, under the commit lock, removing `assets/matte-*.mp4` that no `asset.add` in the
   log names on any branch; paths resolved; doubt keeps), which needs the owner's agreement
   before it is built (it deletes files in the project folder).
4. A new issue (#388) for the 6D failed-commit cleanup (`removeUnreferenced`: path string compare, no
   lock against project commits, heads-only scan with `|| ctx.rerun`).

## Task #360: re-derivation answers no items when a later step throws — tier: sonnet

**Why.** `reviews/rederive.ts` wraps the pass in `Effect.catch`/`catchDefect` answering `[]`; a
throw in the synchronous body after earlier branches opened items (`REVIEW_LIMIT` from
`store.open`, a defect there) reports none made.

**Options.** (a) Catch per branch, failures and defects (`Effect.catchCause` per branch body),
warn on stderr, and keep going; stop the loop on `REVIEW_LIMIT` (the next ones would fail too);
answer the ids made so far. (b) Keep the outer catch but answer `made` from a ref. **Recommend
(a).** Test: `REVIEW_LIMIT` reached mid-pass → the ids made before it are answered, a warning.

**Decided (design review, 2026-11-20):**
1. **(a) and (b) together.** Per branch: `store.open` wrapped as a typed failure (`Effect.try` + `toFinError`), the branch body piped through `Effect.catch` and `Effect.catchDefect` (not a blanket cause catch: interruption passes), each warning through `w.warn` with the branch id. `REVIEW_LIMIT` sets a flag that ends the loop.
2. `made` is hoisted out of the generator (`Effect.suspend`) and the outer catch/catchDefect answers `made`, not `[]`: the loop header's `read()` (synchronous sqlite) can throw outside any branch body.
3. The shared mark is released by `acquireUseRelease` on both paths; no change to marks.

Tests: `REVIEW_LIMIT` at the third branch -> two ids answered, one warning, no further plan calls; a defect in one branch's plan -> later branches still get items; `read()` throwing after one item -> that id answered; `marks.held` false after a failure; `opened` never rejects.
Plan changes: add the outer `made` backstop and the interruption rule. Escalation: none.

## Task #348: the family test's worker sees only stdio (flaky fd 3) — tier: sonnet

**Why.** `crates/fin-workers/tests/family_test.rs` `sleep_echo_and_flood` asserts that `test.echo`
reports only fds 0–2; loaded workspace runs saw `[0, 1, 2, 3]`. **Cause (reproduced):** those runs go
through a `flock` wrapper, and `flock(1)` gives its command the lock's descriptor as fd 3 without
close-on-exec (`flock <file> sh -c 'ls -l /proc/$$/fd'` shows `3 -> <lock file>`). cargo, the test
binary and the test's own raw `Command` spawn pass it on to the worker. It is not a product leak:
the job host marks every descriptor from 3 close-on-exec before exec (`fin-jobhost`
`unix/linux_spawn.rs`; `host_unix.rs` `only_stdio_is_inherited` holds 50 such fds). Runs "alone"
passed because they were not run under the wrapper.

**Steps.**
- [x] Test first: `only_stdio_reaches_the_worker_whatever_this_process_inherited` holds a
  descriptor without close-on-exec (`dup(0)`) and runs `test.echo`: fails before the fix.
- [x] The harness's `spawn` marks fds from 3 close-on-exec in `pre_exec` (`close_range`
  with the `CLOEXEC` flag, else `FD_CLOEXEC` up to `RLIMIT_NOFILE`), as the host does.
- [x] Run before and after under `flock` (the heavy-slot wrapper): the base harness fails with
  `[0, 1, 2, 3]`, the fixed one passes 15 of 15; clippy and fmt clean. Linux only here: on macOS
  the closure takes the `fcntl` loop (no `close_range`), on Windows it is a no-op (`cfg(unix)`).

**Open design points.**
1. *Where.* (a) The harness spawn, mirroring the host (the test asserts the worker's view, and the
   host already guarantees it). (b) The worker closes inherited fds at start (a product change the
   host already makes redundant). (c) The assertion ignores fds the test process itself holds
   (weaker: the check would then not show a real leak). **Recommend (a).**

**Decided (design review, 2026-11-20):**
1. (a), the harness: the host already guarantees only stdio on Linux (`cloexec_from_3`) and macOS
   (`POSIX_SPAWN_CLOEXEC_DEFAULT`), covered by `host_unix.rs`; (b) is redundant, (c) would hide a
   real leak. The `pre_exec` closure is async-signal-safe (syscalls only, `getrlimit` in the
   parent) and sets flags rather than closing.
2. The fallback loop stops at 4096 (what `test.echo` scans), not a raised `RLIMIT_NOFILE`.
3. The issue's suggested `readlink` report in `test.echo` is not needed: the cause is known.
4. No other test needs it (the other raw spawns assert nothing about fds). No escalation.

## Task #375: rejections over 4,096 origins in one store transaction — tier: opus

**Why.** `ReviewWorkflow.writeDrops` writes one fin-store `drop` record per 4,096 ids
(`MAX_DROP_IDS`, enforced at decode), each its own transaction; a refusal of a later one keeps the
earlier ones (since #355 recorded as the review's own, best effort). The owner asked to fix it.

**Options.** (a) fin-store `Store::drop_many(reqs: Vec<DropReq>)` (or `DropReq.more`): one
`write` closure appending several drop records (merge already appends several in one closure),
one dedupe key for the call (the first record's txId? a group id like merge's `mergeId`), each
record pinned to the same `source_generation`, all or nothing; fin-node `dropMany`; a `HistoryOp`
`dropMany`; the engine port; `writeDrops` sends one call. Dedupe/answer: a retried group answers
its stored records (as merge's group does); `argsHash` over the whole group. (b) A drop record
with more ids by a new record format (rejected in #355: older readers refuse). (c) Keep as is.
**Recommend (a)** modelled on the merge group (`merge_id_taken`, group answer). Rust in
fin-store `history_ops/drop.rs` (+ a new module if it grows), fin-node `history.rs`, TS
`history.ts`/`projects.ts` op tables, generated types if `DropReq` is generated (it is:
`packages/core-types` has `DropReq.sourceGeneration`).

**Decided (design review, 2026-11-20):**
1. **(a), store-chunked, no record format change.** `Store::drop_many(DropManyReq {tx_id (group id), author, from, into, drops, undrops, dry_run, args_hash, source_generation})` -> `DropManyReport {group_id, committed}`. Not `Vec<DropReq>`: the store sorts and dedupes both lists, refuses an id in both, and cuts drops-then-undrops into `MAX_DROP_IDS` chunks itself, so the group is a pure function of the request. Bound: `MAX_DROP_GROUP_IDS = 4 * MAX_DROP_IDS` (16,384 >= `REVIEW_PLAN_MAX` 10,000), `INVALID_OP {count, max}` above it.
2. **Group key as merge:** records `<groupId>-<n>`, dedupe on `<groupId>-1` through the one `write` closure; all records or none. No new link field or column (the group is found by txId, so older readers and followers read plain `drop` records; a follower with a prefix applies it, as a merge's).
3. **Namespace:** in the closure `merge_id_taken(groupId)` and, per record, `merge_id_taken(<g>-<n>)` plus "no record holds `<g>-<n>`" (`IDEM_KEY_REUSED`, merge's `taken`). A later merge with mergeId `g` dedupes on `<g>-1`, finds a drop and is refused; one with mergeId `<g>-<n>` hits `taken`.
4. **`source_generation`:** one `history::check(txn, from, g, u64::MAX)` before any append (one transaction, so one check pins every record). One `check_drop` over the whole lists before the first append (ids are disjoint across chunks, so it equals per-record checks and costs one pass).
5. **argsHash** on the first record's intent only, over the whole request (`dropPayload` shape with both full lists). **Retry answer:** `<g>-1` found -> `same_author`, must be `Link::Drop` (else `key_reused`), `same_scope`; then `<g>-2..` while each is a drop on the same branch at `rev = first.rev + n - 1`; a count other than the request's chunk count is `IDEM_KEY_REUSED {reason: partialGroup}` (only an import rewind can cut a group).
   *Amended (review, 2026-11-20):* `dropMany` requires an `argsHash` (`INVALID_OP` without one; finisherd always sends `dropPayload`'s) and every record of the group carries it; `DropManyReq.argsHash` is a required `String` (generated TS `argsHash: string`); a retry recomputes the request's chunks (the write's pure cut) and takes record `n` only when it is a `drop` on the same branch, by the same author, at the first's rev + n - 1, with the same `argsHash` and exactly chunk `n`'s drops and undrops (so an ordinary drop reusing `<g>-n` is never a member); a first record that does not match is plain `IDEM_KEY_REUSED`, a walk that breaks after a matching prefix `partialGroup`; it succeeds iff all the request's chunks match. `close {rejected}` records its records' `dropTxs` in the `closed` event.
6. **Plumbing:** `history_ops/drop_many.rs` (drop.rs stays; `lib.rs` gets one re-export line, the only edit near u2-s1); fin-node `Call::DropMany` + `drop_many`; generated `DropManyReq`/`DropManyReport`; TS `HistoryOp` `dropMany` in `history.ts` and the `ReviewEngine.write` union, published as a merge's `committed` list. Internal only: no RPC tag, no `fin` command; public `history.drop` and its 4,096 limit unchanged.
7. **`writeDrops`: one path, no chunked fallback.** Always `dropMany` (a small request is a group of one, `review-<ulid>-1`); fin-node is in-process, so no version skew to fall back for. `DROP_RECORD_MAX` and the chunk loop go (workflow.ts is at 597/600).
8. **Remove #355's `recordOwnDrops` (store.ts), `keepOwn` and the `onCommitted` parameter:** nothing is kept on a refusal. `decide` calls `auditCancelled` once after the write returns. `reviewDrops` keeps reading `dropTxs` from every `decided` event, so stored `partialDrops` events still count. Audit: one `history.drop {item, count: all ids, records: n}` per call. `#afterOwnDrops`'s contiguous-rev test already fits a group.

Tests (Rust): 2 and 4 chunks commit contiguous revs in one transaction; a bad id in the last chunk, a guard refusal, a stale generation, an archived target -> nothing written; retry answers the same records; other author / other argsHash / other `into` -> `IDEM_KEY_REUSED`; group id that is a merge id, `<g>-2` already taken, merge with mergeId `g` afterwards; partial group after a rewind; over the bound; id in both lists; dry run keeps nothing; drops reading (`dropped`) sees all chunks; segment export/import of a group. (TS): close-rejected and decide with >4,096 origins write one group and record every `dropTx`; a refusal leaves no drop, no decision, no audit row, no `partialDrops` event; cancellation audit rows after success; snapshot moves over a multi-record group; old `partialDrops` events still read as own.

Plan changes: request is one struct, not `Vec<DropReq>`/`DropReq.more`; add the bound, the partial-group answer, the single checks, "internal only", and the #355 removals. Sequence after #355 lands.
Escalation: none. To verify while building (not owner questions): `publishResult` and fin-node's `CommitRecord` take a record list for a non-merge op; `Effect.try` is this Effect version's name.

## Task #367: archive at the last writer's end also on a failed open, a crash, or a request that opened nothing — tier: opus

**Why.** #352 (merge e88fef1d7) archives a fully merged root at its last writer's end from
`ReviewLink.sessionEnded` (the runtime's `after` stage). Three paths skip it: (1) `openSession`'s
failure path ends a recorded co-writer with `store.apply` directly (no `after`); (2) a crash
between an end and its check; (3) a review request in flight at the end holds the root's mark, the
end refuses, and the request then opens nothing.

**Options.** (a) A sweep: `archiveAtLastEnd`'s rule (no live writer, no open branchReview item,
the newest merged item's target leaves nothing, credential-made, not archived) run (i) at project
load for every candidate root (bounded like rederive's `REDERIVE_MAX`), and (ii) after a request
that held a root's mark ends without opening an item, and (iii) from `openSession`'s failure path
for the root a recorded co-writer joined. txId for a sweep: `<projectId>.<root>.<newest merged
itemId>.sweep.archive` (one per merged item; a later merge makes a new key). (b) Only (ii)+(iii)
at the source, no load sweep (crash stays a residual). (c) Only the load sweep (cheap; paths 1–3
are fixed at the next load). **Recommend (a)**: the sweep closes all three, the direct calls make
1 and 3 immediate. runtime.ts must stay untouched if possible (credentials.ts owns the failure path).



**Decided (design review, 2026-11-20):**
1. **Option (a), with one addition the plan lacks: a memory of archives.** A memoryless load sweep re-archives a root a person restored (after a merge-time archive `<idemKey>.archive`, an end archive, or their own archive): the rule cannot tell "check missed" from "restored on purpose", and neither a per-item nor a per-session key covers the other paths' archives. So: control.db migration `reviews/0004`, internal column `reviews.sourceArchived` (not on the wire, not in `ReviewItem`); `observeArchived` (every archive this server makes or observes: merge, end, sweep, `branch.set`, runtime) sets it on the branch's `merged` `branchReview` items; the migration sets it on every existing merged item (the sweep covers merges from this version on). The sweep skips a root whose newest merged item has it set. If the migration is judged too much, drop the load sweep (crash stays a residual); never ship the load sweep without the memory.
2. **One core, two keys.** `archive.ts`: `archiveAtLastEnd` becomes a wrapper over `archiveWhenFinished(w, projectId, branch, {txId, session?})`; rule, author `system:finisherd`, guard (allow the root, deny protected), `expectHead`, `marks.exclusive` + `ready()` and the read-after-write unchanged. End and failed open: `<sessionId>.end.archive`, actor `{system, session}`. Sweep: `<newest merged itemId>.sweep.archive`, actor `{system}` (item ids are ULIDs; no project/root prefix needed; fin-store binds key to author and branch). A later merge is a new key.
3. **Failed open (path 1), runtime.ts untouched:** `SessionBranchOps.ended?: (s: Session) => void`, wired in `registryBranchOps` from the link (`reviews` pick gains `sessionEnded`). `openSession`'s catch calls it after `store.apply(ended)` + `drain`, only for a joiner (`req.root !== undefined`). It reuses #352's step and key unchanged (one end per session holds; `#readyAtEnd` returns early: no txs). The link's `#track`/`#quiet` keep it detached and never failing the open's error.
4. **Request that opened nothing (path 3):** in `ReviewWorkflow.request`, after the shared mark is released: if a synchronous prefilter passes (source has a merged item, none open, flag clear, writers bound), run `sweepRoot` detached (tracked, warned, never changes the request's answer or latency). Not added to re-derivation's hold: the load sweep runs after it.
5. **Load sweep (path 2 and every best-effort failure of the end step: a failed plan, `headMoved`, a busy mark):** `service.ts` `opened` runs `rederive` then `sweepArchives` (new `reviews/sweep.ts`). Candidates by cheap reads only (active, credential-made, newest merged item with flag clear, no open item, no live writer), newest merge first, at most `SWEEP_MAX = 64` plans per load. Never fails the load; a refusal (protected root) is one warning.
6. **Writers unbound = no sweep.** `liveWriters` answers `[]` while unbound, so a sweep before `bindWriters` (or in a server without the agent side) would archive under a live writer. Add `writersBound` to the workflow; both sweep triggers require it. Boot recovery leaves sessions `interrupted` (live), so they block the archive, correctly.
7. **Policy gate:** the guard read and the write run under the project's gate held shared (as #349's `archiveBranch`), inside the core: the workflow gets an `underPolicy` dep (default identity; `service.ts` passes `gate.shared`). Plan outside the gate; order gate (may wait) then exclusive mark (never waits), so no cycle. This also fixes the end path, which reads `policy().protected` ungated today.
8. Marks unchanged: the sweep takes the exclusive mark like the end; a request in flight means `false` and that request's own end triggers item 4.

Tests: failed joiner open after the real writer ended -> archived with `<failedId>.end.archive`; a failed open of a made root unchanged; request whose plan fails at the end -> archived by the sweep key, a request that opens an item or a never-merged source -> no plan made; load: ended session with no check -> archived; unbound writers, interrupted writer, open item, entries left, protected root -> not archived; restored by a person after a merge-time, end or sweep archive -> left alone on every later load; migration marks existing merged items; sweep replay after a restore -> `false`; policy write between plan and write -> refused; 65 candidates -> 64 plans, newest first; mark released on failure.

Plan changes: add the migration + `observeArchived` stamp; add `writersBound`; add `underPolicy` dep; (iii) is `ops.ended` calling the link, not a sweep call; txId loses the `<projectId>.<root>.` prefix; spec §8.2: replace the #367 gap and the "request in flight" residual, add residuals (a control.db reset loses the flag: a restored root may be archived once; roots stuck before this version stay).
Escalation: none.

## Task #358: what is left in the journal after `diagnostics.purge --all` (flaky e2e auth) — tier: sonnet

**Why.** `scripts/e2e/auth.mjs` step 7 counts the journal after `diagnostics.purge {selector:
"all"}` and expects 0; two full `pnpm e2e` runs found 1, then 2; alone it passes. The leftover
entries were never named, so the cause is not known yet.

**Candidates (read in the code, design review 2026-11-20).** (a) The open stats window: `purge_all`
(`crates/fin-journal/src/purge.rs`) keeps it and the drop count, and the export's own flush rolls
a due window. It does not fit: a roll writes one `rpc.stats` per RPC tag, and every e2e call is
timed under `server.hello` and its own tag, so 3 or more entries, never 1; and its rate (a
minute boundary inside the purge-to-export gap, ~1–2 % a run) does not depend on load. (b) An
entry recorded after the purge's control message: `fin`'s `cli.command` is sent fire-and-forget
at exit (`crates/fin/src/diag.rs` `finish`); a job's `job.done` / `worker.exit` finishing late
under load; `journal.dropped`. These give 1–2 entries and depend on load.

**Steps.**
- [x] The e2e names what is left (kind, source, time, what it is about) and the purge's time.
- [x] Reproduce under load: 1 failure in 36 runs (6 at once, load ~9), at step 1's `before`
  purge, not step 7: 11 entries, the size of a stats window rolled after the purge (one
  `rpc.stats` per RPC tag, written with later times, which `before` keeps by design). The e2e
  now checks that purge by entry time and names what it keeps; 36 more runs left nothing at
  step 7. On the fixed build, 2 of 36 failed at step 7, each naming one entry recorded 30-40 ms
  after the purge: the `media.capabilities` probe's `job.done` or its `media.capabilities` (a
  job in flight; decision 5 applies). The e2e waits for no job queued or running before the
  purge: 48/48.
- [x] Separately, `purge(All)` drops the open stats window and the drop count, and the server does
  not time `diagnostics.purge` (as `fin` does not record it): what §21.1 promises ("leaves
  nothing behind"), with fin-journal tests.

**Decided (design review, 2026-11-20):**
1. Identify before fixing: the e2e names the leftover entries first.
2. A purge of all drops the open stats window and zeroes the drop count (keep the process
   counter); `Before` stays as it is (it selects by entry time).
3. The server does not observe `diagnostics.purge` (its sample would open a window that the
   shutdown writes, leaving an entry and a new key).
4. In the e2e, only `rpc.stats` of `server.hello` and `diagnostics.export` (calls made after the
   purge) may remain; anything else fails and is printed.
5. If late `cli.command` is the cause: the e2e waits for the expected `cli.command` count
   before the purge; the purge does not cover later records (that would change the contract).
6. Escalate only if the confirmed cause needs a server-side purge that waits for or discards
   in-flight records.

## Task #338: a model file rewritten in the tick its identity was recorded is caught (flaky models test) — tier: sonnet

**Why.** `crates/fin-node/tests/models.rs` `failed_digest_marks_failed_unregisters_and_refetches` flips
one byte of a placed model file (same size, in place) and expects `reverify` to answer `Failed`;
`--release` runs sometimes get `Ready`. **Cause (measured):** `FileIdentity` is size, mtime, ctime,
device, inode (`crates/fin-node/src/models/store.rs`). Linux stamps mtime and ctime from the
kernel's coarse clock (one tick), so a same-size in-place rewrite (with its `chmod`s) in the tick
the identity was recorded leaves every field equal; `fs::write` keeps the inode. `verify_with`
then skips the hash. A probe here: a 30 kB rewrite between two `chmod`s kept all four fields in
1955 of 2000 tries. Not only a test problem: any change in that tick goes undetected for good
(git's "racily clean" index entries).

**Files.** `crates/fin-node/src/models/store.rs` (`verify_with`), `crates/fin-node/tests/models.rs`;
spec sub-project 8 (8C Decision 10, the model store's identity).

**Steps.**
- [x] Test first: `settle_with` over injected stamps (the same tick k times, then newer; a stamp
  that never passes; none), and as a smoke test a 50-run store-level loop recording an identity
  and rewriting the file at once (fails without the fix: `after_job` answered Ok); the flaky test
  passes 30 of 30 in a `--release` loop.
- [x] The fix (decision 1).
- [x] Spec note "Design (2026-11-20, #338)".

**Open design points.**
1. *How a racy identity is avoided.* (a) Before recording a file's identity, wait until the clock is
   past its ctime by a margin `W` (then take the identity again; a change in between is a
   mismatch or a rehash): any later change gets a newer ctime. Costs up to `W` once, right after a
   file was written (a fresh fetch). (b) Record the time the identity was taken beside it (a new
   `FileIdentity` field) and treat an identity whose ctime is not older than that by `W` as
   unproven at the next check (git's rule); widens the stored JSON shape. (c) At the skip
   decision, rehash when the file's ctime is within `W` of now; closes only checks made soon
   after the change (the test), not a later one. **Recommend (a)** with `W` = 2 s (FAT, exFAT
   and HFS+ timestamp granularity; ext4, APFS, NTFS are finer).
2. *`after_job`* compares identities only; a racy identity there is the same gap. With (a) the
   recorded identities are never racy, so it is covered too.

**Decided (design review, 2026-11-20):**
1. (a) with the wait before the hash, not before recording: a file whose identity does not
   match is settled, then hashed, then its identity must be unchanged. A change in its tick
   before the settle ends is read by the hash; one after it moves the ctime.
2. The wait ends on the filesystem's own clock: a probe file (`.tmp-settle-*`, swept at start)
   in the store's root is rewritten until its ctime passes the file's; capped at 3 s, then the
   check proceeds as before (a clock step, a filesystem without a change time). No fixed 2 s:
   the finisherd model tests run under a 5 s test timeout.
3. ctime only (mtime is settable). No stored-shape change; `after_job` is covered because no
   recorded identity is racy.
4. The settle lives in `models/settle.rs` (`store.rs` is near its line cap). Tests: a 50-run
   store-level loop (verify and `after_job`) with no sleep between record and rewrite; no probe
   left; a stale probe swept; the cap gives up. No escalation.
5. Review (2026-11-20, design review 2): an in-flight write or a handle held across the check by
   a writer with `finisherd`'s rights is Decision 10's residual, documented, not fixed. When the
   probe cannot be stamped or no newer stamp comes, the wall clock must pass `max(ctime, mtime)
   + 2 s` (no stored-shape change, no "untrusted" mode: `after_job` would fail every job).
6. One deadline per verification (3 s for all its files), not per file.
7. `settle_with` takes the stamp as a closure so the tests do not depend on the filesystem's
   granularity; the filesystem loop stays as a smoke test. The spec claim is qualified ("for a
   write completed before the check") with the residuals.
8. Review (2026-11-22, Codex): the fallback also waits 2 s of monotonic time (a wall clock ahead
   of the filesystem's ended it early), within the one deadline, which is checked before each
   probe; a probe that never passes uses the whole budget and the identity is recorded unsettled
   (the residual above). The store holds its settle as a field so a store-level test sees it run
   before the hash.

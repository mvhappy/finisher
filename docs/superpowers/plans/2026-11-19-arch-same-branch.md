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

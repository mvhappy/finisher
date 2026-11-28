# Arch D50: client contract additions (ClientContext delivery, pending ops, presence) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use
> checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests, run
> them and see them fail for the stated reason, then implement.**

*Written 2026-11-23 (CET) for the owner's architecture decision D50 of 2026-11-19: what is left
of Gitea #319 (the `ClientContext` contract landed in `7fe84c399`) and all of #321 (blocked by
#148). Read for it: arch spec `docs/specs/2026-11-01-finisher-architecture-design.md` rows D39,
D41, D50, §6.6, §17; control-plane spec §9; media spec §4.1, §12; agent-runtime spec §5 (the
prompt rows), §27.4a; `docs/specs/2026-11-08-mobile-offline-editing-decisions.md`; plans
`2026-11-19-arch-client-contract.md` (Task 4, #319), `2026-11-09-rebase-anchor-mapping.md`,
`2026-11-15-sub-project-6f-preview.md` (Tasks 4, 11, 16) and the sibling
`2026-11-23-arch-client-gates.md` (D49).*

## Scope

| Task | Issue | Arch row | Branch | Kind |
|---|---|---|---|---|
| 1 | #319 | D50 | `arch-319-delivery` | code: `ClientContext` reaches the provider and the node |
| 2 | #319 | D50, D41 | `arch-319-read-stamp` | code: `branch?` and `rev?` (owner decision 2026-11-20) |
| 3 | #321 | D50 | `arch-321-pending-core` | code (Rust): pending transactions in the WASM core |
| 4 | #321 | D50 | `arch-321-pending-rebase` | code (Rust): rebase over foreign commits, refusals, bounds |
| 5 | #321 | D50 | `arch-321-pending-client` | code (TS): the queue that sends, resends and resyncs |
| 6 | #321 | D50 | `arch-321-transient` | code (Rust, TS): the transient slot a drag lives in |
| 7 | #321 | D50 | `arch-321-presence` | code: the presence contract, hub and RPCs |
| 8 | #321 | D50 | `arch-321-presence-agents` | code: which agent is working where |
| 9 | #321 | D50 | `arch-321-presence-client` | code (TS): presence in the client; gate rows |

Not here: `project.list`, open and create by id (#318) and `patches.subscribe` (#320), built.
Whether plugin surfaces and the `UserPrompt` hook receive `ClientContext`: the sub-project 9
plan (client-contract plan C-6). The two gates of D49: the sibling plan.

## Global constraints

- `AGENTS.md`. Shell commands with `rtk`. Non-test sources ≤ 600 lines, tests ≤ 1,500. At or
  near the limit and touched here: `apps/finisherd/src/handlers.ts` **596**,
  `apps/finisherd/src/agent/runtime.ts` **585**, `agent/runtime-engine.ts` **575**,
  `packages/contracts/src/rpc.ts` **582**. Each task that touches one says how it stays inside.
- Parked files (client-contract plan): `handlers.ts`, `packages/contracts/src/{index,rpc}.ts`,
  `crates/fin/tests/rpc_contract.rs`, the captured RPC fixtures. Only the smallest additive
  edit, named in the task.
- TypeScript model types are generated (`packages/core-types`); nothing here hand-writes one.
- Every new stream item and state is an open union for readers (arch D39): unknown `type`,
  `kind` and fields are skipped, with a test per reader.
- Presence is never stored: not in the op log, the agent store, the audit log or the
  diagnostics journal (arch D34); tests assert it.
- No new dependency is expected (`blake3` and `serde_json` are already in `fin-wasm`). If one
  is needed: `rtk pnpm check:dep-age`.
- One `CARGO_TARGET_DIR` per worktree; `df -h` before the first `fin-wasm` build.

## Review batches

- **Batch 1 (Tasks 1–2), agent prompts.** Task 1 can start now (owner question 1). Task 2
  after seen-rev plan Tasks 4 and 7. Codex review at the end of each task (they land weeks
  apart).
- **Batch 2 (Tasks 3–5), pending ops.** Tasks 3–4 can start now (Rust only, on the landed 6F
  Task 4). Task 5 after 6F Task 16 and gates-plan Tasks 1–2. Codex review after Task 4 and after
  Task 5.
- **Batch 3 (Tasks 6–9), presence.** After Batch 2. Codex review after Task 7 and after Task 9.

Each task is its own branch from `sp4c-edit-breadth`, landed before the next of its batch starts.

---

### Task 1: `ClientContext` reaches the provider and the node (#319, arch D50)

**Problem.** The contract accepts and validates `context` on four payloads
(`packages/contracts/src/agent.ts:244`, `:269`, `:274`, `:287`) and drops it at the handler:
`apps/finisherd/src/agent/rpc.ts:130-137` destructures `{sessionId, text, attachments}`,
`{sessionId, text}` and `{sessionId, prompt, resendReturned}` only. The runtime has no parameter
for it: `prompt` (`runtime.ts:313`), `promptIn` (`:320`), `steer` (`:374`), `resume` (`:438`),
and `start` calls `promptIn(id, req.prompt, "prompt", req.attachments)` (`:280`). The provider
gets `text + suffix` (`:331`); the node is `{text, trigger, attachments?}`
(`runtime-nodes.ts:10-17`). Only the built-in loop's history already joins a stored
`payload.clientContext` back (`agent/builtin/loop-history.ts:165-169`), and
`clientContextBlock` exists (`agent/client-context.ts:17`). #319 calls this "blocked on 7G";
the 7G tasks that changed `runtime.ts` have landed (Spec corrections 1).

**Files.** `apps/finisherd/src/agent/{client-context.ts, runtime.ts, runtime-engine.ts,
runtime-live.ts, runtime-nodes.ts, live-limits.ts, rpc.ts}`; tests
`apps/finisherd/test/{agent-client-context.test.ts, agent-rpc.test.ts}`.

### Open design points (recommendation first)

1. **One place that builds what is stored and what is sent.** In `client-context.ts`:
   `interface Said {text: string; context?: ClientContext}`, `providerText(said)` (`text`, then
   `"\n\n" + clientContextBlock(context)` when the block is not empty) and
   `saidPayload(said)` (`{text}` plus `{clientContext}` only when the block is not empty, so a
   node without a context keeps today's bytes).
   - Decided (design review, 2026-11-23): as written. `loop-history.ts:168-169` is changed to
     call `providerText`, so the rebuilt text cannot drift from the delivered one.
2. **Order.** `providerText(said) + hookSuffix` (client-contract plan C-4; agent-runtime
   §27.4a). The `UserPrompt` hook's input stays the typed text (`Prompted`, `hook-context.ts`).
3. **The four steer paths.** (i) Into a live turn (`runtime.ts:387-388`): `steerNode` stores
   `saidPayload`, `live.provider.steer` gets `providerText`. (ii) Into a queued run
   (`runtime.ts:381`, `live-limits.ts:167-172`): `hold` is given the payload and the typed
   text; `q.steers` items gain `context?`, and the text handed to the provider when the run
   starts (`live-limits.ts:139`) is `providerText`. (iii) Held for the next run
   (`runtime.ts:384`, `runtime-live.ts:45` `held: string[]`, joined at
   `runtime-engine.ts:548`): `held` becomes `Said[]`; the next run's `Said` is the texts joined
   by `"\n\n"` and **the context of the last held steer that has one** (an editor state is a
   current state; older ones are stale). (iv) A steer on an idle session is a prompt
   (`runtime.ts:392`).
   - Decided (design review, 2026-11-23): as written.
4. **Returned steers.** A `steerReturned` notice (`live-limits.ts:151`) keeps the typed `text`
   and gains `clientContext` per steer; `resume {resendReturned: true}` re-sends the typed
   texts with the newest returned context unless the call carries its own `context`.
   - Decided (design review, 2026-11-23): as written; a block is never baked into stored text.
5. **`start` and `resume`.** `context` goes to the first prompt only (ignored without one,
   C-3). A child started by an agent may carry one as given: no check on the principal's kind
   (arch D53).
6. **Diagnostics.** `clientContext` holds ids only; in the journal it is classed with the
   prompt text (`agent/journal-content.ts`), never `meta`.
   - Decided (design review, 2026-11-23): as written; a test pins the class.
7. **File sizes.** `runtime.ts` passes one `Said` where it passed `text` (no new parameter
   lists); if it would pass 596 lines, the three delivery branches of `steer` move to
   `runtime-nodes.ts` (37 lines) as `deliverSteer`. `runtime-engine.ts` changes one line and
   the abstract `promptIn` signature.

### Steps

- [ ] **1.1 Failing tests** in `agent-client-context.test.ts` (fake provider, as its existing
  `a steer keeps its own context, in order`): `prompt_context_reaches_provider_and_node`
  (provider text is `text\n\n<client-context>…`, node payload has `clientContext`, the typed
  `text` is unchanged), `prompt_without_context_keeps_node_bytes`,
  `hook_suffix_follows_the_block`, `start_and_resume_pass_context_with_their_prompt`,
  `live_steer_carries_its_block`, `queued_run_steer_carries_its_block`,
  `held_steers_join_with_last_context`, `returned_steer_keeps_typed_text_and_context`,
  `user_prompt_hook_sees_typed_text_only`, `history_rebuild_equals_delivered_text` (built-in
  loop: the rebuilt message equals what the provider got). `agent-rpc.test.ts`:
  `rpc_passes_context_on_all_four`. Run
  `rtk pnpm vitest run apps/finisherd/test/agent-client-context.test.ts` → FAIL: the provider
  text has no block.
- [ ] **1.2 Implement** in the order of the design points; `rpc.ts` passes `context`.
- [ ] **1.3 Spec.** Agent-runtime §5 prompt row and §27.4a, control-plane §9 `ClientContext`
  bullet, arch §17: "Design (2026-11-23, #319): delivered. The node keeps the typed text and
  `clientContext`; the provider gets the text, the block, then hook context. Held steers join
  with the last context; a returned steer keeps its own." Remove "delivery waits for 7G" there
  and in `client-context.ts:6-7`.
- [ ] **1.4 Verify.** `rtk pnpm vitest run apps/finisherd/test/agent-client-context.test.ts
  apps/finisherd/test/agent-rpc.test.ts apps/finisherd/test/agent-runtime.test.ts`,
  `rtk pnpm test`, `rtk pnpm gates`, `rtk pnpm e2e -- agent`. **Commit**
  `feat(finisherd): ClientContext is delivered to the provider and stored on the node (#319, arch D50)`.

### Task 2: `branch?` and `rev?` (#319, arch D50, D41)

**Problem.** A session writes its own `agent.<role>-<n>` branch while the person may look at
`main`, so a selected id can be missing or stale where the agent reads it.
`ClientContext` (`packages/contracts/src/client-context.ts:25-30`) cannot say where its ids were
read. Owner decision (2026-11-20, #319): `branch?` and `rev?` are added **together with** arch
D41's seen-rev reads.

**Depends on:** Task 1; `2026-11-23-arch-seen-rev.md` Tasks 4 and 7 (read cursors; every read
returns its rev).

**Owner of the work (coordinator, 2026-11-23):** this task only; the seen-rev plan's Task 9
points here.

**Files.** `packages/contracts/src/client-context.ts` and its test;
`apps/finisherd/src/agent/{client-context.ts, runtime.ts}`;
`apps/finisherd/test/agent-client-context.test.ts`.

### Open design points (recommendation first)

1. **Shape.** `branch?: ClientId` (a branch id) and `rev?: number` (an integer in
   `0..=2^53−1`), each valid alone; `rev` without `branch` is read on the session's working
   branch (the context's project and branch are the session's,
   `packages/contracts/src/client-context.ts:3-4`).
   - Decided (design review, 2026-11-23): as written (the seen-rev plan's Task 9 point 1).
2. **What the server does with them.** (a) *Recommended:* renders `read at: branch <b>, rev
   <n>` and, when `rev` is below that branch's head at delivery, `the branch has moved since
   (head <h>)`. (b) Checks the ids at that rev, or feeds `rev` into the session's read cursor:
   the person's view is not something the agent read (D41's cursor is the author's own reads).
   - Decided (design review, 2026-11-23): (a). The head is read **once, at delivery**
     (`promptIn` already reads the session branch's head, `runtime.ts:325`) and stored on the
     node as `clientContextHead`, so the built-in loop's rebuilt text
     (`builtin/loop-history.ts:165-169`) equals what the provider got; a branch that cannot be
     read (outside the session's reach, unknown) gets no "moved" line and is rendered as given.
     The read-cursor table is untouched by a prompt.
3. **Additive (arch D39).** Older servers drop the unknown fields; older stored nodes have
   neither; no protocol or schema bump.

- **Review fixes (Codex, 2026-11-23).** The "moved since" line would have disclosed
  the head of any branch a client names: `#head` (`apps/finisherd/src/agent/runtime.ts:356-359`)
  reads the registry with no check of the caller. Rule: the head is read, and the line written,
  only when **both** hold: the calling principal passes the chain's checks for a read of
  `{projectId, branch}` (the resolution and authorisation `snapshot.get` gets,
  `apps/finisherd/src/chain/chain.ts:259-261`), and the branch is inside the session's reach
  (`apps/finisherd/src/agent/reach.ts`), since the provider is who learns it. The branch is
  resolved to its id by that same resolution. Otherwise the `read at` line is rendered as given
  and nothing else. The check runs where the head is read: at delivery for a prompt, a resume
  and a steer on an idle session; when the steer is taken for a live, queued or held steer, with
  the caller recorded beside the held steer. Tests added:
  `branch_outside_callers_reach_discloses_no_head`,
  `branch_outside_session_reach_discloses_no_head`, `held_steer_checks_its_own_caller`. The red
  phase runs the delivery tests too: `rtk pnpm vitest run
  packages/contracts/src/client-context.test.ts apps/finisherd/test/agent-client-context.test.ts`.
  Files gain `apps/finisherd/src/agent/rpc.ts` (hands the check in).

### Steps

- [ ] **2.1 Failing tests.** Contracts: `branch_and_rev_accepted_each_alone`, `rev_bounds`,
  `branch_too_long_refused`. Block and delivery: `read_at_line_after_visible`,
  `moved_line_when_rev_below_head`, `no_moved_line_for_unreadable_branch`,
  `rebuild_uses_stored_head`, `prompt_with_context_leaves_cursor_table`. Run
  `rtk pnpm vitest run packages/contracts/src/client-context.test.ts` → FAIL.
- [ ] **2.2 Implement.**
- [ ] **2.3 Spec.** Control-plane §9 (the 2026-11-20 owner bullet): "Design (2026-11-23, #319):
  built with arch D41's reads: `branch?`, `rev?`, rendered as a `read at` line and a "moved
  since" line from the head read at delivery (kept on the node); not validated, and never the
  session's read cursor." Agent-runtime §27.4a.
- [ ] **2.4 Verify.** The two test files, `rtk pnpm test`, `rtk pnpm gates`. **Commit**
  `feat(contracts,finisherd): ClientContext names the branch and rev its ids were read at (#319, arch D41)`.
  Close #319 citing the merge commit.

---

### Task 3: pending transactions in the WASM core (#321, arch D50)

**Problem.** The client's copy only replays what the server committed:
`crates/fin-wasm/src/lib.rs:9-10` ("It replays and evaluates, and never commits"),
`core/session.rs:4-6` ("Replay, never commit"), `Session::apply` (`core/session.rs:118-131`)
takes a `CommittedTx` at `rev + 1` and nothing else. An edit made in the client is invisible
until its record comes back on `ops.subscribe`: one round trip per frame of feedback, and on a
remote server every drag lags.

**Files.** New `crates/fin-wasm/src/core/pending.rs`, `crates/fin-wasm/tests/pending.rs`.
Modify `crates/fin-wasm/src/core/{mod.rs, session.rs}`, `src/bindings/session.rs`, `src/lib.rs`
(module docs).

### Open design points (recommendation first)

1. **Two states.** The session keeps `committed` (the server's state at `rev`, as today) and
   a queue of pending transactions; `speculative` is `committed` with the queue applied in
   order. Frames and audio (`frame`, `audio`, and the bindings' `frameJson`, `frameHash`,
   `audioJson`, `audioHash`) evaluate `speculative`; `stateHash()` stays the committed hash
   (the D49 run compares it with a snapshot) and `speculativeHash()` is new. With an empty
   queue the two are the same value and nothing is cloned.
   - Decided (design review, 2026-11-23): as written.
2. **What a pending transaction is.** A client `Tx` (`crates/fin-core/src/tx.rs:16`) with a
   client-made `txId`, `baseRev` the committed rev when it was proposed, placeholders for new
   ids, and `argsHash` = `blake3:<hex>` of the ops as proposed (so a resend is recognised and a
   reuse is `IDEM_KEY_REUSED`, `crates/fin-store/src/commit.rs:28-38`). Applied with
   `apply_tx_mode(…, ApplyMode::Client)` and `MemIds::after(speculative)`
   (`crates/fin-core/src/ids.rs:243`): the same policy the server applies.
   - Decided (design review, 2026-11-23): as written. Speculative ids are bare `MemIds` ids
     and never leave the client (`ids.rs:8-9`); the **stable name** of a pending entity is
     `(txId, $placeholder)`. `Session::pending_bindings(txId)` gives the current speculative
     ids; a later pending tx that names an entity of an earlier one names it as
     `{pending: txId, placeholder}` in the propose call, and the core writes the speculative id
     now and the real id once the earlier one resolved (through `Op::refs_mut`,
     `crates/fin-core/src/ops/dispatch.rs:38`). No reserved id tag is added to the id grammar.
3. **Own commits.** When `apply` meets a record whose `tx.txId` is a pending one, the record is
   replayed onto `committed` as any other (`apply_committed`), the pending entry is removed,
   and `resolved {txId, rev, bindings}` is reported with the record's real ids. The record wins
   over the prediction whatever it says.
4. **Reporting.** `apply` keeps its signature (`SessionHandle.apply(json): number`,
   `packages/preview/src/session/snapshot.ts:44`). `Session::take_events()` (bindings:
   `takeEvents(): string`, a JSON array) drains what happened since the last call:
   `resolved`, `rebased {txId}`, `dropped {txId, error}`; an open union.
5. **API.** `propose(txJson) → {txId, bindings}` (errors are the apply's own, e.g. `NOT_FOUND`;
   nothing is queued then), `withdraw(txId)` (a queued one the user undid before it was sent;
   later entries are recomputed), `pending() → [{txId, state: "queued"|"sent"}]`,
   `mark_sent(txId)`, `reject(txId, errorJson)` (Task 4).
6. **In memory only.** Pending transactions do not survive a reload. Offline editing is a
   branch that syncs and merges (mobile decisions §1.4), not a persisted queue.
   - Decided (design review, 2026-11-23): as written.

- **Review fixes (Codex, 2026-11-23).** (1) **The send form.** The API had no accessor
  for what the sender transmits. `send_form(txId) → {tx, generation}` returns the tx to send
  (rebased, real ids, `baseRev`, with the snapshot's `generation`); `mark_sent(txId)` **freezes**
  it, and every retry sends those bytes. (2) **States.** `queued`, `sent`, and
  `sentUnpredicted` (the sent tx's local prediction failed: it is no longer drawn, it is
  **not** dropped and its successors are **not** released, because the server may still commit
  it). A sent tx leaves the queue only by its own record arriving, a definitive refusal
  (`reject`) or a change of history (Task 5). (3) `propose` first calls `Session::writable()`
  (gates-plan Task 6): on a partial branch it is `NEWER_FORMAT {class: "additive"}`. Tests
  added: `send_form_frozen_after_mark_sent`, `failed_prediction_keeps_sent_and_holds_successors`,
  `own_record_after_failed_prediction_resolves`, `propose_on_partial_branch_refused`.

### Steps

- [ ] **3.1 Failing tests** in `tests/pending.rs` (native, with `fin-store` as the server, as
  `tests/session.rs:205-271` builds its history): `propose_shows_in_frames_not_in_state_hash`,
  `empty_queue_hashes_equal`, `own_commit_resolves_with_real_ids`,
  `own_commit_differing_from_prediction_wins`, `refused_propose_queues_nothing`,
  `later_pending_names_earlier_entity`, `withdraw_recomputes_the_rest`,
  `events_drain_once`, `args_hash_is_stable_across_recompute`. Run
  `rtk cargo test -p fin-wasm --test pending` → FAIL: no `propose`.
- [ ] **3.2 Implement** `core/pending.rs` and the bindings; `core/session.rs` stays the
  committed half and delegates.
- [ ] **3.3 Wasm check.** `rtk node scripts/build-wasm.mjs` passes its size budget
  (`scripts/build-wasm.mjs`, main ≤ 12 MiB) and `rtk pnpm gates` (`check-wasm-deps.mjs`).
- [ ] **3.4 Spec.** Media §4.1 and §12 pending-ops notes, arch §6.6: "Design (2026-11-23,
  #321): the core holds the committed state and a queue of client transactions; frames show
  both; a pending entity is named by `(txId, placeholder)`; an own record replaces its
  prediction." Update `lib.rs` and `core/session.rs` module docs.
- [ ] **3.5 Verify.** `rtk cargo test -p fin-wasm`, `rtk cargo clippy -p fin-wasm --all-targets`,
  the Node run under `rtk pnpm test` (`tests/node/t0.mjs`), `rtk pnpm gates`. **Commit**
  `feat(fin-wasm): pending transactions applied speculatively over the committed state (#321, arch D50)`.

### Task 4: rebase over foreign commits, refusals and bounds (#321, arch D50)

**Problem.** After Task 3 a record by another author invalidates every prediction: the queue
was applied to a state that is no longer the head. The server rebases a stale commit itself
(`crates/fin-store/src/commit.rs:218` `rebase_tx_env` from the state at `baseRev`), so a client
that just re-applies its ops draws something the server will not commit.

**Depends on:** Task 3.

**Files.** New `crates/fin-wasm/src/core/pending_rebase.rs`,
`crates/fin-wasm/tests/pending_rebase.rs`, `crates/fin-wasm/tests/pending_props.rs`. Modify
`core/pending.rs`; `crates/fin-core/src/lib.rs:51` (one re-export line, only if `Rebase`,
`rebase_apply` and `Step` are not reachable as `fin_core::rebase::…`, which
`crates/fin-core/src/rebase/mod.rs:22-31` suggests they are).

### Open design points (recommendation first)

1. **The sent transaction is predicted with the server's own function.** For the one sent
   transaction the core keeps the state at its `baseRev` and the records applied since, and
   recomputes `rebase_tx(base, committed, tx, since, MemIds)` (`crates/fin-core/src/rebase/engine.rs:370`)
   on every foreign record: exactly `commit.rs:218`'s inputs.
   - Decided (design review, 2026-11-23): as written; a property test holds the prediction
     equal to what `fin-store` then commits.
2. **Queued transactions.** They were written on top of earlier pending ones, which have now
   moved. (a) *Recommended:* rebase each with `rebase_apply` (`engine.rs:143`) over steps
   `[the earlier pendings as first applied, inverted; the foreign records; the earlier pendings
   as rebased now, each the mirror of its inverse]`: the mapping the engine builds for the ops
   inside one transaction (`rebase/mod.rs:4-6`), across transactions, with `Step.invert` and
   `Step.mirror_of` (`rebase/steps.rs:24-30`). (b) Re-apply the ops as proposed on the new
   state: positions are not mapped, so a ripple by someone else moves the edit to another
   place than the user made it. (c) No queue: a second edit waits for the first to commit.
   - Decided (design review, 2026-11-23): (a), behind step 4.0: a spike in `archive/` that
     runs the 4B rebase corpus (`crates/fin-core/tests/rebase_modes.rs`) with each case split
     into two transactions and compares with the unsplit result. If mirrors across
     transactions do not hold there, the result goes on #321 before more is built.
3. **One sent at a time.** A queued transaction is sent only after the one before it resolved,
   with `baseRev` the committed rev at that moment and every `{pending, placeholder}` replaced
   by its real id; what is sent is the rebased `Rebased.tx` ("positions mapped, placeholders
   kept", `engine.rs:122-124`).
   - Decided (design review, 2026-11-23): as written. Pipelining needs server-side placeholder
     chains across commits; not built.
4. **A refusal.** A conflict in the client's rebase, or the server's error for the sent one
   (`reject`), drops that transaction; the ones after it are rebased without it and each that
   no longer applies is dropped too. Each is reported `dropped {txId, error, because?: txId}`.
   The next frame shows the committed truth plus what survived. Nothing is retried by the core.
   - Decided (design review, 2026-11-23): as written. What the editor shows for a drop is
     sub-project 9's.
5. **Arch D41.** A sent transaction carries `Tx.seenRev` (seen-rev plan Task 1) = the
   committed rev **when it was proposed** (what its author had seen), not the rev it is sent
   at. The server's footprint refusal over `(seenRev, head]` (seen-rev plan Tasks 2–3:
   `CONFLICT` with `CHANGED_SINCE_SEEN`, `MOVED_SINCE_SEEN` or `SEEN_TOO_OLD`) is then the
   server-side twin of the client's rebase conflict, and arrives through `reject` like any
   other refusal: the transaction is dropped, never re-sent with a newer `seenRev` by the core
   (the user has not seen the change). Built (#599): once the embedder gives the author the
   server stamps, the core runs the store's seen-rev judgment on every foreign record, so a
   pending transaction the server would refuse is dropped before it is sent; nothing is judged
   while a sent transaction is in flight. Unstamped, `baseRev` alone is sent.
6. **Bounds.** `PENDING_MAX = 64` transactions and 1 MiB of op JSON; `propose` beyond either is
   `PENDING_FULL` (new code, details `{limit, have, what}`); the records kept for the sent
   transaction's prediction are capped at 4,096, past which it stops being predicted (state
   `sent`, drawn from its last prediction's ops re-applied) until its answer.
7. **The patch stream.** A client on `patches.subscribe` does not replay ops and cannot map
   positions: it holds no pending transactions. Pending ops need `ops.subscribe`.
   - Decided (design review, 2026-11-23): as written (media §12 asked how the two meet).

- **Review fixes (Codex, 2026-11-23).** (1) **What the prediction can promise.** The
  store allocates from persistent `Counters` and applies with its measurer
  (`crates/fin-store/src/commit.rs:192-193`, `:210`), while `rebase_tx` uses the default
  environment (`crates/fin-core/src/rebase/engine.rs:370-378`). The promise is therefore: the
  **mapped intent** (`Rebased.tx`) and the resulting state **modulo allocated ids** equal the
  store's, when the core rebases with `rebase_tx_env` under the session's measurer. A refusal
  only the server can make (caption overflow under its fonts, the template gate, policy) is
  legitimate and arrives as `reject`. `predicts` is restated so, and gains
  `server_only_refusal_drops` and `allocated_ids_differ_states_equal`. (2) **Queued
  transactions need the base-frame preparation.** `rebase_tx_env` canonicalises keyframe ops and
  derives `places` and `anchors` from the base frame before it builds the `Rebase`
  (`engine.rs:393-401`); a bare `Rebase::new` leaves both empty. That preparation is extracted
  in `fin-core` as one public function used by `rebase_tx_env` and by the queue (files gain
  `crates/fin-core/src/rebase/engine.rs`, 521 lines; no behaviour change, the rebase suites
  stay green). (3) **Mirrors are exact inverses and are not judged for conflicts**
  (`rebase/steps.rs:15-22`), so a predecessor whose rebased form differs from its first form is
  not a mirror of its inverse. Step 4.0 must therefore run **separate** edits, not only a split
  corpus: a changed prediction of the predecessor, id reconciliation after it resolves,
  insertion neighbours, keyframe anchors, and a rejected predecessor. If mirrors do not hold for
  a changed predecessor, queued edits are rebased as: inverse of the predecessor's first form
  (unmirrored, judged), the foreign records, the predecessor's current form (unmirrored); the
  spike decides and the result goes on #321 before 4.1. (4) **Arch D41, concretely.** The
  seen-rev judgment looks at `(min(seenRev, baseRev), head]` and skips records by the effective
  (stamped) author. Each pending tx keeps its **proposing rev** as `seenRev` for its whole life,
  also when an earlier own edit resolving advances the `baseRev` it is sent with; the core
  predicts with the author the server will stamp (given by the embedder from `auth.whoami`).
  Once D41's refusal is on, a position moved by **another** author is a refusal
  (`MOVED_SINCE_SEEN`), not a mapped edit: `foreign_ripple_moves_queued_trim` is kept for the
  unstamped case and for the user's own second device, and `foreign_ripple_drops_when_stamped`
  is added. When the window's records are no longer held (point 6's cap), the tx is sent as it
  is and the server decides. The follow-up is checked against the real store (`fin-store` as
  the server in `pending_rebase.rs`) before parity is claimed in a spec.

### Steps

- [ ] **4.0 Spike** (point 2), result on #321.
- [ ] **4.1 Failing tests.** `pending_rebase.rs`: `foreign_ripple_moves_queued_trim`,
  `sent_prediction_equals_store_commit`, `conflict_drops_and_names_the_step`,
  `drop_cascades_to_dependants_only`, `reject_drops_and_recomputes`,
  `queued_send_form_has_real_ids_and_new_base`, `pending_full`,
  `prediction_window_overflow_keeps_drawing`. `pending_props.rs` (proptest, as the 4B
  `props_*` suites): `converges` (random interleavings of own and foreign transactions: when
  everything is committed and applied the queue is empty and the committed hash equals the
  store head's) and `predicts` (for every sent transaction that the store commits, the
  prediction just before its record equals the record's result). Run
  `rtk cargo test -p fin-wasm --test pending_rebase` → FAIL.
- [ ] **4.2 Implement.**
- [ ] **4.3 Spec.** Media §12, control-plane §9 pending-ops bullet, arch §6.6: "Design
  (2026-11-23, #321): the sent transaction is predicted with the server's `rebase_tx`; queued
  ones are rebased through mirrored steps; one is sent at a time; a refusal drops it and what
  depended on it; `seenRev` is the proposing rev; ≤ 64 pending; none on the patch stream."
- [ ] **4.4 Verify.** `rtk cargo test -p fin-wasm`, `rtk cargo test -p fin-core rebase`,
  `rtk node scripts/build-wasm.mjs`, `rtk pnpm gates`. **Commit**
  `feat(fin-wasm): pending transactions are rebased over foreign commits; refusals drop them (#321)`.

### Task 5: the queue in the client (#321, arch D50)

**Problem.** `PreviewSession` (`packages/preview/src/session/snapshot.ts:122`) only reads:
`PreviewRpc` has no `tx.commit` (`session/rpc.ts:40-49`), and a re-snapshot replaces the handle
(`snapshot.ts:16-18`), which would silently lose a queue kept inside it.

**Depends on:** Task 4; gates-plan Tasks 1–2 (`ClientRpc.txCommit`, the client-path spec,
`gate-steps.json`); gates-plan Task 3 (stage 2, on 6F Task 16) for the drawn half of the
`pending` step.

**Files.** New `packages/preview/src/session/pending.ts`,
`packages/preview/test/pending.test.ts`. Modify `packages/preview/src/session/snapshot.ts`
(250 lines: `SessionHandle` gains the Task 3 methods as optional members, the loop calls
`takeEvents` after each `apply`, a hook on handle replacement), `src/index.ts`,
`test/support/fake-rpc.ts`, `packages/preview/harness/{client-path.ts, specs/client-path.spec.ts}`
(a `pending` step). The queue's wire shapes (`Event`, `Row`, `SendForm`, `Proposed`) reach TS as
generated types: `schemars` derives in `fin-wasm` (a new dependency, age-checked) exported
through `packages/core-types`' generator, never hand-written (#599 item 3).

- Decided (design review, 2026-11-23):
  1. `PendingQueue` owns sending: one `tx.commit` in flight per session; `propose(ops) →
     {txId, settled: Promise<{rev, bindings}>}`; `settled` resolves when the record **arrives on
     the stream** (one source of order) and rejects with the `FinErrorLike` of a drop. One
     sender per txId, in queue order: the core does not support an own record that resolves a tx
     behind the head (its dependants are dropped), so nothing else may send a queued tx (decided
     2026-11-25, #599).
  2. The RPC answer is used for errors (`reject`) and as an acknowledgement. A transport
     failure leaves the transaction `sent`; it is sent again with the same `txId` and
     `argsHash` after the reconnect (`commit.rs:28`: an already committed `txId` answers that
     commit).
  3. *(Replaced by the review fixes below, point 1.)* A new handle (any re-snapshot): an acknowledged transaction at or below the snapshot's
     rev is resolved from its answer; an unacknowledged sent one is re-sent and then treated the
     same; queued ones are proposed again on the new handle in order when the generation is the
     same (positions are not mapped across a re-snapshot; one that no longer applies is
     dropped), and dropped with `reason: "historyChanged"` when it is not.
  4. No pending transaction is ever applied to a handle of another epoch (the rule of
     `snapshot.ts:16-18`).

- **Review fixes (Codex, 2026-11-23).** (1) **Decision 3 is replaced.** Proposing a
  queued edit again on a new snapshot can succeed on another range (a skipped ripple), and a
  rev is only meaningful with its generation (`packages/contracts/src/rpc.ts:297-301`; revs are
  reused after a rewind). New rule: while anything is pending, a lost stream does **not**
  re-snapshot: the session subscribes again from its committed rev and generation and keeps the
  handle, so the records in between arrive and the queue is rebased by Task 4. Only when that
  is refused (`HISTORY_REWOUND`, `REV_UNAVAILABLE`, a replay failure) is a new snapshot taken,
  and then every **queued** edit is dropped (`reason: "resync"`, or `"historyChanged"` on
  another generation); none is re-proposed unmapped. (2) **A generation fence.** The sent tx
  is re-sent with its frozen payload, generation included, so a server on another history
  refuses it; an acknowledgement resolves a tx only when its generation equals the handle's and
  its rev is at or below the handle's committed rev. (3) **Settlement.** A local prediction
  failure never settles a sent tx (Task 3, review fix 2); `settled` resolves on the own record,
  rejects on a definitive refusal or a history change. (4) **Becoming partial.** When replay
  first meets something unknown (schema-9 plan Task 3), queued edits are dropped with
  `NEWER_FORMAT {class: "additive"}`, the sent one waits for its own settlement, and later
  known records keep applying. (5) **Tests.** Replaced:
  `resnapshot_reproposes_queued_same_generation` → `lost_stream_resubscribes_and_rebases_queue`,
  `forced_resnapshot_drops_queued`. Added: `record_before_answer` and `answer_before_record`
  (both orders settle once), `reply_lost_before_commit_resends_and_commits_once`,
  `reply_lost_after_commit_resend_answers_same_record`,
  `own_record_after_failed_prediction_settles`, `same_generation_ripple_is_mapped_not_retargeted`,
  `changed_generation_lost_ack_rejects`, `partial_mid_queue_drops_queued_keeps_applying`. (6)
  **The harness step.** The harness delays the **commit record on the stream** as well as the
  reply (a hold in the page's wire client for `ops.subscribe` chunks), so a changed frame can
  only be speculative. Hash half: `frameHash` changes before the record is released. Drawn half
  (needs gates-plan Task 3): the canvas readback changes before the record is released. (7) The
  step name `pending` is added to `gate-steps.json`, not to the checker.

- **Decided (Fable judge, 2026-11-27), the points the list above left open.**
  1. *The error of a queued edit a forced re-snapshot drops:* a new catalogue code
     `PENDING_DROPPED {reason: "resync" | "historyChanged", cause?}` (class conflict; `cause` the
     code that forced the read). It promises that the edit never reached the server, so
     proposing it again is safe, which the forcing codes (a stream's or a handle's) cannot say.
     Queued edits only: a sent one settles with the server's own answer. A reader takes an
     unknown `reason` as a drop. (Implementer: `withdrawn` is a third reason, for `withdraw`, the
     same promise.)
  2. *`HISTORY_REWOUND {reason: EVENTS_LAGGED}` while pending:* resubscribe on the kept handle.
     A lag may hide a rewind, but the resubscribe tests that itself: the first page is read at
     `fromRev`, and a generation mismatch ends it with `HISTORY_REWOUND {reason: GENERATION}`, a
     refusal (`apps/finisherd/src/op-stream.ts`). A resubscribe emits no `snapshot` event.
  3. *`REV_UNAVAILABLE`:* a re-snapshot reason (`revUnavailable`), pending or not, from the stream
     only (from `snapshot.get` it stays final, so it cannot loop); `BASE_REV_AHEAD` the same on a
     kept handle's resubscribe.
  4. *Resends:* no code, `SERVER_TIMEOUT` (the client's own timeout: the stream may be healthy, so
     never wait only for a reopen), `ENGINE_CLOSED`, `ENGINE_BUSY`, and an unknown code stamped
     `unavailable` are transport; every other coded answer is definitive. Backoff 250 ms doubling
     to 5 s, no cap; a reopen sends at once and resets it; once the record is in, a late answer
     is ignored.
  5. *The sent tx across a re-snapshot* is tracked by the TS queue, not adopted by the core (its
     form sits at the old handle's base, and the core would have no steps to rebase it through):
     not drawn, it keeps the in-flight slot (new edits queue behind it and its record rebases
     them as another author's), its row's state is `carried`. An answer of another generation
     drops it with `HISTORY_REWOUND {reason: "GENERATION"}` (implementer: the store's own refusal
     of a commit on a history that is gone; not `PENDING_DROPPED`, which is for unsent edits).
  6. *(Fable judge, 2026-11-27, on the review of the branch: point 5's drop was a false
     "dropped" when the commit survived the rewind.)* Point 5's drop is judged by `tx.get` on
     the new history, not by the old answer: committed resolves, set aside or unseen drops with
     `HISTORY_REWOUND {reason: GENERATION, status}` (`setAside {reason, origin}` when set aside;
     `status: "unknown", cause` when `tx.get` is refused; no `rev`, as a rev of the lost history
     means nothing). A carried tx of another generation is never resent: the store commits a
     retry whose `baseRev` is below the fork. Review fix (2)'s fence holds only at or above the
     fork. A definitive refusal still drops it with the server's error (the dedupe runs first); a
     lost `tx.get` asks again with the send backoff; a new handle while it is out asks afresh.
     Accepted residual: a send lost in transport that the server commits after `tx.get` said
     `unseen` is a false drop.

- [x] **5.1 Failing tests** (`pending.test.ts`, with `FakeRpc` and a fake handle):
  `one_in_flight`, `settles_on_stream_not_on_answer`, `refusal_rejects_and_sends_next`,
  `transport_error_resends_same_tx_id`, `resnapshot_resolves_acknowledged`,
  `resnapshot_reproposes_queued_same_generation`, `rewind_drops_queued`,
  `listener_error_does_not_stop_queue`. Harness: the `pending` step of `client-path.spec.ts`
  (an edit shows in `frameHash` before its record arrives, with the server's answer delayed by
  the harness; a foreign `fin` edit lands in between; after both the state equals a fresh
  snapshot) → FAIL.
- [x] **5.2 Implement.** **5.3 Spec:** media §12: "Design (2026-11-23, #321): the client
  settles a pending transaction when its record arrives; resends are idempotent by `txId`;
  queued ones survive a re-snapshot of the same generation." `harness/README.md`; the
  `pending` step is added to `packages/preview/harness/gate-steps.json`.
- [x] **5.4 Verify.** `rtk pnpm --filter @finisher/preview test`,
  `rtk pnpm --filter @finisher/preview harness client-path`, `rtk pnpm test`,
  `rtk pnpm gates`. **Commit**
  `feat(preview): a pending queue that sends, resends and survives a re-snapshot (#321, arch D50)`.

**As built** (Task 5):
- `PendingQueue` and `PendingHandle` live in `session/pending.ts` (its errors and generation
  checks in `session/pending-errors.ts`): the handle's pending surface is its own interface, not
  optional `SessionHandle` members. `PreviewSession` keeps the handle on a lost stream while
  anything is pending, asked before each read (an edit made while a snapshot is out holds it,
  and that snapshot is set aside), re-snapshots only on a refused resubscribe, and emits a
  `speculative` event that redraws the player; edits and drags redraw without sending. Its
  `close()` tells the queue (`closed` hook): every `settled` rejects `PREVIEW_SESSION_CLOSED`,
  the queued txs and drags leave the core, no backoff survives. A final refusal
  (`SERVER_TOO_OLD`: the core's `reject` returns) drops the queued txs at once and redraws.
- The 5.1 list was replaced by review fix 5, the Fable rulings and the branch review: tests in
  `pending.test.ts` (24), `pending-lifecycle.test.ts` (15: re-reads, close, final refusals
  including an old server's `SCHEMA_VERSION`, withdraw, the carried tx's other answers, a
  rebase-conflict drop, a `markSent` trap), `pending-crossed.test.ts` (12: ruling 6) and 3 in `snapshot.test.ts`
  (`rev_unavailable_resnapshots`, `rev_unavailable_from_snapshot_is_final`,
  `base_rev_ahead_resnapshots_only_a_kept_handle`); fin-store's `integration_rewind.rs` checks
  that a record below a rewind reads `committed` from `tx_status`.
- `PENDING_DROPPED {reason, cause?}` (class conflict; `reason` an open string: `resync`,
  `historyChanged`, `withdrawn`) is in `fin-errors`' core codes; `HISTORY_REWOUND` gains the
  optional `status`, `setAside` and `cause` of ruling 6. The wire shapes come from `schemars`
  derives behind `fin-wasm`'s `schema` feature, exported by `fin-store`'s `export_schema` example
  (a dev-dependency). `ClientRpc` gains `txGet` (`tx.get`, its tagged wire form).
- The harness `pending` step is `harness/client-pending.ts`. It runs after `frame` on the edit
  step's player mount: the session's `ops.subscribe` goes through `holdable`, and the queue's
  `txCommit` holds the reply. A second edit queued behind the first is rebased by the real core
  over the foreign `fin` commit that lands in between. The step passes in Chromium and both
  Electron shells (2026-11-27, SwiftShader/lavapipe, about 0.5 s each).
- Media §12 follows review fix 1, not 5.3's quoted text: a lost stream keeps the handle and
  resubscribes, and only a refused resubscribe re-snapshots, which drops the queued edits.

---

### Task 6: the transient slot (#321, arch D50)

**Problem.** A drag produces a new candidate edit on every pointer move. Proposing each would
flood the queue and the server; drawing none leaves the picture still until the drop.

**Depends on:** Task 4.

**Files.** `crates/fin-wasm/src/core/pending.rs` (or a new `core/transient.rs` if `pending.rs`
would pass 500 lines), `src/bindings/session.rs`, `crates/fin-wasm/tests/pending.rs`;
`packages/preview/src/session/pending.ts`.

- Decided (design review, 2026-11-23): the session has **transient overlays**: `set_transient(key,
  opsJson)` replaces the overlay `key` (ops applied after the queue, never sent, never
  queued, never an event), `clear_transient(key)` removes it. The local drag uses key `"self"`;
  on drop the editor clears it and proposes the final ops. Overlays that fail to apply are
  not drawn and report nothing (a foreign commit can make a drag momentarily invalid). At most
  8 overlays, each ≤ 16 ops and 16 KiB. Overlays of other senders (Task 9) use the same slot
  with the sender as key, so a drag preview is described once, as ops, for the dragger and for
  everyone watching. Rejected: a separate "ghost geometry" message (a second, lossy description
  of the same edit).

- [x] **6.1 Failing tests:** `transient_draws_and_leaves_no_trace` (frames change; `pending()`,
  `takeEvents()`, both hashes of state unchanged after `clear_transient`),
  `transient_replaced_not_stacked`, `invalid_transient_is_not_drawn`,
  `transient_bounds_refused` → FAIL. **6.2** implement. **6.3 Spec:** media §12: "Design
  (2026-11-23, #321): a drag is a transient overlay of ops in the core, drawn and never sent."
  **6.4 Verify:** `rtk cargo test -p fin-wasm`, `rtk pnpm --filter @finisher/preview test`,
  `rtk pnpm gates`. **Commit** `feat(fin-wasm): transient overlays for drags (#321)`.
  Done for the Rust half (`crates/fin-wasm/src/core/transient.rs`, `tests/transient.rs`; the
  bindings `setTransient`, `clearTransient`). Deferred to Task 5: the TypeScript half in
  `packages/preview/src/session/pending.ts`, which does not exist before it.

### Task 7: the presence contract, hub and RPCs (#321, arch D50)

**Problem.** Nothing carries state that is not history. Every stream RPC is a view of stored
things (`packages/contracts/src/rpc.ts:440-446`, `:478`, `:493`, `:551`), and the hubs keep a
sliding buffer with endings for gapless replay (`apps/finisherd/src/hubs.ts:64-141`): the
opposite of what a cursor needs (latest value only, loss is fine).

**Files.** New `packages/contracts/src/presence.ts` (+ test), `apps/finisherd/src/presence.ts`
(the hub), `apps/finisherd/src/presence-rpc.ts` (the two handlers),
`apps/finisherd/test/presence.test.ts`. Modify `packages/contracts/src/rpc.ts` (parked: one
import and one `...PRESENCE_RPCS` line beside `:579-581`), `packages/contracts/src/index.ts`
(parked: one export line), `packages/contracts/src/scopes.ts` (two rows near `:294`),
`crates/fin-core/src/events/names_rpc.rs` (two names near `:153`),
`apps/finisherd/src/handlers.ts` (parked, 596 lines: **one** spread line; if it does not fit in
600, the device or review spread next to it absorbs the line break), the captured hello
fixture `crates/fin/tests/fixtures/rpc/hello.response.ndjson` (parked: re-captured with
`apps/finisherd/scripts/capture-rpc-fixtures.ts`, the `capabilities` list grows by two names).

### Open design points (recommendation first)

1. **Transport.** (a) *Recommended:* the RPC connection: a stream `presence.subscribe
   {projectId}` and a unary `presence.update {projectId, branch, state}`. (b) A second
   WebSocket or WebRTC data channel: another auth path for a few hundred bytes a second.
   (c) Inside `project.events`: that stream is replayable history of events.
   - Decided (design review, 2026-11-23): (a). Per project, not per branch: an agent works on
     its own branch and "where" includes which branch.
2. **Items** (`presence.subscribe`, open union): `{type: "state", sender, connection, branch,
   at, state}`, `{type: "left", sender, connection}`. `sender` is `{kind, id, subject?}` from
   the principal (arch D53) plus `sessionId` for an agent; `connection` is an opaque
   per-connection id (one person, two windows); `at` is server time in ms. On subscribe the
   current states come first, then changes.
3. **State** (`presence.update`, open struct, ≤ 16 KiB encoded): `timeline?`, `drag?: {ops}`
   (≤ 16 ops, validated as JSON objects with an `op` name only: they are applied by readers in
   their own core, never by the server), `focus?: {items?: id[≤16], from?, to?}`. An empty
   state clears. Ids and times use `ClientContext`'s schemas
   (`packages/contracts/src/client-context.ts`).
   - Decided (design review, 2026-11-23): as written.
   - **Decided (owner, 2026-11-23; owner question 2): people's playhead and selection too.**
     The state gains `playhead?: {time, playing?, rate?}` (a timeline time, `ClientContext`'s
     time schema; `playing` and `rate` let a receiver extrapolate during playback, so a sender
     publishes on play, pause, seek and rate change, not per frame) and `selection?: {items?:
     id[≤64], from?, to?}` (selected items and an optional range). They are visible to every
     subscriber that may read the sender's branch (review fix 1), nothing more. Neither is drawn
     by the server or the engine: they are data for the editor (sub-project 9). Within the same
     16 KiB, 30-a-second and 10 s TTL bounds as drags.
4. **Scopes.** `presence.subscribe`: `project.read`. `presence.update`: `project.read` and
   `project.write` (a drag is a prospective write; `tx.commit` escalates the same way,
   `scopes.ts:261`).
5. **Rate and loss.** The hub keeps **one latest state per connection**. `presence.update` is
   accepted at most 30 times a second per connection (a token bucket; more are answered
   `{accepted: false}`, never an error and never queued). A subscriber is sent each sender's
   latest state at most 20 times a second; a slow subscriber skips states, it is never ended
   and nothing is buffered for it beyond one state per sender. At most 64 senders per project
   are tracked (a 65th update is `{accepted: false, reason: "full"}`).
6. **Lifetime.** A state expires 10 s after its last update (clients refresh every 4 s while
   it is not empty) and when its connection closes: `left`. Nothing is written anywhere: the
   hub is a map in memory, per `finisherd` (per cell, arch D38). Presence does not cross
   servers that share a project folder.
7. **Detection (arch D39).** `server.hello`'s `capabilities` names both RPCs; a client on an
   older server shows no presence.

- **Review fixes (Codex, 2026-11-23).** (1) **Authority.** A scope name does not
  resolve reach (`apps/finisherd/src/chain/chain.ts:259-261`). The rows are
  `"presence.subscribe": {scopes: ["project.read"], resolve: PROJECT}` (as `project.events`,
  `scopes.ts:294`) and `"presence.update": {scopes: ["project.read", "project.write"], resolve:
  BRANCH, writes: ["tx.branch"]}` (as `tx.commit`, `scopes.ts:261`), so the chain resolves the
  project, canonicalises the branch to its id and refuses a branch the caller may not write
  (protected, outside an agent's reach). A subscriber is sent only the states of branches it
  could read. (2) **A spatial frame.** `state` gains `at: {generation, rev}`: the sender's
  committed position. A sender publishes a drag only when its ops name committed entities
  (nothing of its own pending queue). A receiver draws a drag only on the same generation and
  once its own committed rev is at least `at.rev`; a state on another generation is ignored.
  (3) **Publisher key and cleanup.** The key is the server's connection (the `clientId` of
  `apps/finisherd/src/connections.ts`) with the project; `connection` in items is a random id
  the hub mints per key. The hub is told of a close by the same finaliser that closes
  `Connections` (`apps/finisherd/src/protocol.ts:234-239`), which also covers a revoked
  credential. (4) **Delivery.** Subscribing registers and reads the current states in one
  synchronous step, so no change falls between. Per subscriber the hub holds, per sender, the
  latest of *state or left*: a removal (clear, expiry, close) is never coalesced away and is
  delivered before the entry is forgotten. (5) **Tests** (over the real RPC, `ws-client.ts`
  support): `two_projects_do_not_see_each_other`, `update_on_unwritable_branch_refused`,
  `subscriber_without_branch_read_sees_nothing_of_it`, `two_windows_one_person_are_two_senders`,
  `socket_close_emits_left`, `revoked_credential_emits_left`,
  `slow_subscriber_still_gets_left`, `no_gap_between_initial_states_and_changes`,
  `stale_generation_state_is_tagged`. Files gain `apps/finisherd/src/protocol.ts` (one call in
  the finaliser).
- **Decided (owner, Q18, 2026-11-23/24, #321; built in Task 7).** Where it differs, this
  replaces points 3–4 and review fix (1). `presence.update` is `project.read`, escalated to
  `project.write` only with a drag; the drag's branch is a rule `targets` entry
  (`state.drag.branch`), not `writes`, and the RPC is not in `WRITE_RPCS`. So an update without
  a drag is allowed on a protected branch and takes no policy gate (#691). State: `at?`
  (required with a drag), `timeline?`, `playhead?: {time, rate?}` (needs `timeline`; `rate`
  finite, 0 < |rate| ≤ 16, absent while paused), `selection?` (≤ 64 committed `{kind, id}`,
  `selectionTotal` when truncated), `focus?` (server-authored, for agents) and `drag?: {branch,
  ops ≤ 16}`, whose `branch` equals the update's. An agent session's own update is answered
  `{accepted: false, reason: "serverAuthored"}` (Task 8 writes its state). Items carry `age`,
  how long the hub has held the state, so a receiver extrapolates a playhead without comparing
  clocks. The generation check covers the whole state; the rev gate holds back only a drag.
  Readers decode `PresenceStateView` (no writer bounds, unknown fields dropped).

### Steps

- [ ] **7.1 Failing tests.** Contracts (`presence.test.ts`): state bounds, unknown fields
  tolerated, `drag.ops` over 16 refused, `selection.items` over 64 refused, a `playhead` with a
  negative time or a non-finite rate refused; `scopes.test.ts` rows. Hub (`presence.test.ts`, fake
  clock): `latest_wins_per_connection`, `subscriber_gets_current_then_changes`,
  `update_rate_limited_not_queued`, `fanout_coalesced_per_sender`,
  `slow_subscriber_skips_never_ends`, `expires_after_ttl`, `close_emits_left`,
  `sender_cap`, `empty_state_clears`, `write_scope_needed_to_update`,
  `playhead_and_selection_reach_branch_readers_only`,
  `nothing_stored` (after a busy run the project folder, `control.db`, the audit log and the
  journal directory are byte-identical or hold only the RPC-name events the journal already
  writes for any call, with no state in them). Run
  `rtk pnpm vitest run apps/finisherd/test/presence.test.ts` → FAIL.
- [ ] **7.2 Implement**; re-capture the hello fixture; `rtk cargo test -p fin --test rpc_contract`.
- [ ] **7.3 Spec.** Control-plane §9 presence bullet, §4 scope table, §11 row; arch §6.6, §17:
  "Design (2026-11-23, #321): `presence.subscribe` and `presence.update` on the RPC connection,
  per project; drags, agents, and people's playhead and selection (owner, 2026-11-23); one
  latest state per connection, 30 updates and 20 sends a second, 10 s TTL, 64
  senders, 16 KiB; never stored; not across servers."
- [ ] **7.4 Verify.** The test files above, `rtk pnpm test`, `rtk cargo test -p fin-core --test events`,
  `rtk pnpm gates`. **Commit**
  `feat(contracts,finisherd): an ephemeral presence channel, never stored (#321, arch D50)`.

### Task 8: which agent is working where (#321, arch D50)

**Problem.** An agent has no editor to report from. What it does is visible only as committed
records (`apps/finisherd/src/engine-events.ts:25` publishes each to the hubs) and as run
status on `agent.watch` (`apps/finisherd/src/agent/watch-hub.ts`), which needs `agent.read` and
a session id.

**Depends on:** Task 7.

**Files.** New `apps/finisherd/src/agent/presence.ts`, `apps/finisherd/test/agent-presence.test.ts`.
Modify `apps/finisherd/src/agent/wiring.ts` (binds it), `apps/finisherd/src/engine-events.ts`
(one call beside `:25`).

- Decided (design review, 2026-11-23): the server authors an agent's presence; an agent does
  not call `presence.update` for it and `fin` gains no command. For each live session:
  `sender {kind: "agent", id, sessionId}`, `branch` its working branch, `state {focus}` where
  `focus.items` are the entity ids named by the `diff` of its latest committed record
  (`CommittedTx.diff`, `crates/fin-core/src/tx.rs:151-161`; at most 16) and `timeline` that
  record's. It is refreshed while a run is live (so it does not expire mid-turn) and cleared
  (`left`) when the run ends or the session ends. A session that has committed nothing in the
  run has a state with no `focus` ("working, nowhere yet"). The role and name of the session
  are not in the item: a client that may read them asks `agent.session.get`.

- **Review fixes (Codex, 2026-11-23).** (1) **Attribution and timing** come from the
  runtime, not from parsing `tx.author`: the committing principal's session as the chain stamps
  it (`apps/finisherd/src/chain/chain.ts`), and run start and end from the engine's own
  transitions (`apps/finisherd/src/agent/runtime-engine.ts:206-230`, `:544-546`); files gain
  `runtime-engine.ts` (two calls; 575 lines). (2) **Focus.** A `CommittedTx` names no timeline
  (`crates/fin-core/src/tx.rs:151-161`; `Change.timeline` exists only for track moves and
  removals, `:110-114`). `focus.items` are the items the record changed; `focus.timeline` is set
  only when every one of them resolves, through its track, to one timeline, read from that
  rev's `PatchRecord` (items carry their track, tracks their timeline;
  `crates/fin-core/src/patch.rs`), computed for the latest commit of a session at most twice a
  second. Several timelines: `timeline` omitted. No item change (assets, bins): a state without
  `focus`. (3) **Visibility, decided.** A principal with `project.read` sees a session id and
  its focus without `agent.read`: it can already read that session's committed records and
  their author on `ops.subscribe`. Recorded in control-plane §9 with the design. (4) **The
  browser fixture.** The `fake` harness exists only with the test-hooks addon and
  `FIN_TEST_HOOKS=1` (`apps/finisherd/src/agent/wiring.ts:138-154`): Task 9's harness starts the
  server with both and a `FIN_TEST_FAKE_SCRIPTS` script whose turn commits one edit (as the e2e
  `hooks` scenario's turns run `fin item trim`) and then waits on a file the spec removes. Tests
  added: `interrupted_run_emits_left`, `person_commit_on_agent_branch_sets_nothing`,
  `focus_timeline_omitted_across_timelines`, `asset_only_commit_has_no_focus`.

- [ ] **8.1 Failing tests:** `agent_commit_sets_focus`, `focus_capped_at_16`,
  `refreshed_while_run_is_live`, `run_end_emits_left`, `no_focus_before_first_commit`,
  `person_commit_sets_nothing` → FAIL. **8.2** implement. **8.3 Spec:** agent-runtime §5 (a
  presence paragraph), control-plane §9: "Design (2026-11-23, #321): the server authors agent
  presence from each session's latest committed record and its run state." **8.4 Verify:**
  `rtk pnpm vitest run apps/finisherd/test/agent-presence.test.ts`, `rtk pnpm test`,
  `rtk pnpm e2e -- agent`, `rtk pnpm gates`. **Commit**
  `feat(finisherd): agent sessions show where they work on the presence channel (#321)`.

### Task 9: presence in the client; gate rows (#321, arch D50)

**Depends on:** Tasks 5–8; gates-plan Task 2 (`gate-steps.json`) and Task 3 (stage 2) for the
drawn half of the `presence` step.

**Files.** New `packages/preview/src/session/presence.ts`,
`packages/preview/test/presence.test.ts`. Modify `packages/preview/src/session/rpc.ts`
(`ClientRpc` gains `presenceSubscribe`, `presenceUpdate`), `src/rpc/ws-client.ts`,
`src/index.ts`, `packages/preview/harness/{client-path.ts, specs/client-path.spec.ts}`
(a `presence` step), `scripts/check-client-gates.mjs` (the step's name).

- Decided (design review, 2026-11-23): `Presence.start({rpc, projectId, session})` publishes
  the local `"self"` transient as `state.drag` (throttled to 20 a second, cleared on drop,
  refreshed every 4 s while set), and applies every other sender's `drag.ops` on the same
  branch as a transient overlay (Task 6; keyed by rank, ruling below), removing it on `left`, on an
  empty state and on expiry. Senders on other branches and `focus` states are exposed as a
  list (`presence.others()`), not drawn by the engine. A sender's ops are data: they are
  applied only inside the core's client-mode apply, bounded by Task 6, and a failure draws
  nothing.
- Decided (owner, 2026-11-23): people's playhead and selection. `Presence.setPlayhead({time,
  playing?, rate?})` and `Presence.setSelection({items?, from?, to?} | null)` publish them
  through the same throttle (a play, pause, seek or rate change is sent; a playing playhead is
  not re-sent per frame). `presence.others()` lists each sender's `selection` and its playhead
  as `{time, playing, rate, at}` with `timeAt(now)` extrapolating a playing one; the engine
  draws neither (the editor's UI, sub-project 9). Selected ids that the receiver's core does not
  know are kept, not dropped: the receiver may be behind (Task 7's frame rule).

- **Review fixes (Codex, 2026-11-23).** (1) **Reconnect.** The wire client resumes no
  stream (gates-plan Task 1 point 3), so `Presence` does: when `presence.subscribe` ends it
  removes every foreign overlay, subscribes again with the session's backoff, and republishes
  the local state. (2) **The last clear always goes out**: the throttle is trailing-edge, and a
  clear bypasses it. (3) **Stale and overlapping drags.** A foreign drag is drawn only under
  Task 7's frame rule (same generation, `at.rev` reached). Overlays are applied in ascending
  `(at, connection)` order, each on the result of the one before, `"self"` last; one that does
  not apply on that state is skipped; when more than 8 are live the 8 newest are drawn. The
  order is deterministic for one receiver; two receivers may resolve two drags of one item
  differently, which is acceptable for a preview and stated in the spec. (4) **Tests added:**
  `stream_end_drops_overlays_and_resubscribes`, `republishes_after_reconnect`,
  `final_clear_bypasses_throttle`, `stale_generation_drag_not_drawn`,
  `drag_ahead_of_receiver_waits_for_rev`, `two_drags_one_item_deterministic_order`,
  `ninth_overlay_not_drawn`. (5) **The step.** Hash half: page B's `frameHash` changes and
  reverts. Drawn half (needs gates-plan Task 3): page B's canvas readback shows the drag and
  reverts. The step name goes into `gate-steps.json`; the Files line's
  `scripts/check-client-gates.mjs` edit is dropped. The agent row uses Task 8's fixture.

- **Decided (Fable judge, 2026-11-27): the overlay order after Q18.** Items carry `age`, not a
  server time, so review fix (3)'s `at` is when the sender's current drag **began**: anchored once
  on the receiver's monotonic clock (`performance.now() - age`) by the first item carrying it,
  held while it moves, ended by a state without a drag or `left`; ties by `connection`. Stacking
  changes only when a drag starts or ends. One of the core's 8 overlays is always kept for the
  local drag, so **at most 7** others are drawn, the newest-started, whether or not the user drags
  (no `PENDING_FULL` race at pointer-down); a drag waiting on the rev gate keeps its start, and
  only drawable ones compete for the 7. Overlays are keyed by rank with a prefix `Presence` owns
  (`p0`…`p6`), so no clock value or connection id becomes a core key; only the keys whose ops
  changed are set again, synchronously. After a resubscribe the start times re-anchor (the hub's
  `age` is the latest state's), so drags may restack once: within "deterministic for one
  receiver". `ninth_overlay_not_drawn` counts the local drag as the ninth overlay.
- [x] **9.1 Failing tests:** `publishes_self_transient_throttled`, `clears_on_drop`,
  `foreign_drag_becomes_overlay`, `left_removes_overlay`, `other_branch_listed_not_drawn`,
  `unknown_item_type_skipped`, `playhead_sent_on_seek_not_per_frame`,
  `playing_playhead_extrapolated`, `selection_listed_not_drawn`; harness `presence` step (two pages on one project: a transient
  set in page A changes page B's `frameHash` and reverts after A clears it; an agent session of
  the `fake` harness shows as a sender with a `focus`; page A's playhead and selection appear in
  page B's `presence.others()`; the server's data folder holds no
  presence state afterwards) → FAIL. **9.2** implement. **9.3 Spec:** media §12, arch §6.6
  and §17: "Built (2026-11-23, #321)"; `harness/README.md`. **9.4 Verify:**
  `rtk pnpm --filter @finisher/preview test`,
  `rtk pnpm --filter @finisher/preview harness client-path`, `rtk pnpm test`,
  `rtk pnpm gates`. **Commit**
  `feat(preview): presence in the client: drags of others as overlays; agents, playheads and selections listed (#321)`.
  Close #321 citing the merge commit.
  Done (2026-11-27, branch `arch-321-presence-client`): `session/presence.ts` and
  `presence-read.ts`, the `presence` step (`harness/client-presence.ts`, `presence-agent.ts`;
  the server runs the test-hooks fin-node, which the CI preview job now builds). The step's drawn
  half asserts the drag on the canvas when the player's provider is the compositor; with the
  server-frames provider (all this tree has until 6F Task 9 lands) it asserts the canvas keeps the
  committed picture and records an annotation, so #321 stays open until the compositor lands and
  the half runs.

---

## File ownership

| Task | Creates | Edits |
|---|---|---|
| 1 | — | `apps/finisherd/src/agent/{client-context, runtime, runtime-engine, runtime-live, runtime-nodes, live-limits, rpc}.ts`, `agent/builtin/loop-history.ts`, two test files |
| 2 | — | `packages/contracts/src/client-context.ts` (+ test), `apps/finisherd/src/agent/{client-context, runtime, runtime-nodes}.ts`, `agent/builtin/loop-history.ts` |
| 3 | `crates/fin-wasm/src/core/pending.rs`, `tests/pending.rs` | `crates/fin-wasm/src/{lib.rs, core/mod.rs, core/session.rs, bindings/session.rs}` |
| 4 | `crates/fin-wasm/src/core/pending_rebase.rs`, `tests/{pending_rebase,pending_props}.rs` | `core/pending.rs`, maybe `crates/fin-core/src/lib.rs` (one line) |
| 5 | `packages/preview/src/session/pending.ts`, `test/pending.test.ts` | `src/session/snapshot.ts`, `src/index.ts`, `test/support/fake-rpc.ts`, `harness/{client-path.ts, specs/client-path.spec.ts}` |
| 6 | maybe `core/transient.rs` | `core/pending.rs`, `bindings/session.rs`, `tests/pending.rs`, `packages/preview/src/session/pending.ts` |
| 7 | `packages/contracts/src/presence.ts`, `apps/finisherd/src/{presence,presence-rpc}.ts`, tests | `contracts/src/{rpc,index,scopes}.ts`, `fin-core/src/events/names_rpc.rs`, `finisherd/src/handlers.ts`, the hello fixture |
| 8 | `apps/finisherd/src/agent/presence.ts`, test | `agent/wiring.ts`, `engine-events.ts` |
| 9 | `packages/preview/src/session/presence.ts`, test | `session/rpc.ts`, `rpc/ws-client.ts`, `index.ts`, harness files, `harness/gate-steps.json` |

## Collisions

- **7G (`sp7g-*`), 7E-2 (`sp7e2-*`), 7H (`sp7h-*`), AG1 agent safety.** Task 1 edits
  `agent/runtime.ts`, `runtime-engine.ts`, `live-limits.ts`. No open branch of these streams
  touches them today (`git diff --name-only` against the integration branch: empty for
  `sp7g-f21-plan-reach`, `sp7e2-t10`, `sp7h-c`, `sp7h-t9-claude`, `sp7h-t13-e2e`). AG1's branch
  is unknown: it is the likeliest to edit `runtime.ts` (approvals, limits). Land Task 1 in one
  sitting and tell that stream before starting; whoever is second rebases.
- **`2026-11-23-arch-seen-rev.md` (D41).** Its Task 9 points to this plan's Task 2
  (coordinator, 2026-11-23). Its Tasks 1–2 edit `crates/fin-core/src/rebase/{engine,mod}.rs`,
  as Task 4's extraction does: seen-rev first, Task 4 rebases. Task 4 point 5 sends its `Tx.seenRev` (its Task 1 changes every `Tx` literal in `crates/`,
  `crates/fin-wasm/tests` included) and reuses its judgment (`fin-core` `rebase/seen.rs`).
  Its Task 4 adds a row to `handlers.ts` (596 lines) as this plan's Task 7 does: seen-rev
  first, and Task 7 re-measures.
- **`2026-11-23-arch-subject.md` (D53/D44).** Presence `sender.subject` uses its field once
  it exists; until then `sender` is `{kind, id}`. Undo per person does not touch pending
  transactions (a pending one is withdrawn, not undone).
- **`2026-11-23-arch-registries.md` (#230).** Task 7 adds two RPC names in four hand-kept
  lists (`rpc.ts`, `scopes.ts`, `names_rpc.rs`, `handlers.ts`); if per-feature registration
  lands first, it becomes one `presence` module.
- **`2026-11-23-arch-errors.md` (D51).** `PENDING_FULL` and the `dropped`
  reasons go into the generated catalogue if it exists by then.
- **`2026-11-23-arch-client-gates.md`.** Tasks 5 and 9 edit its `client-path` files and
  `scripts/check-client-gates.mjs`: after its Tasks 1–2 (and 7 for the gate list).
- **6F remaining tasks (#148).** Task 16 (player) reads `PreviewSession`; Task 5 changes
  `snapshot.ts` additively (optional handle members). 6F Task 16 first if both are ready.
- **`svg-fonts`** edits `crates/fin-wasm/src/core/rasters.rs` only; **A1 schema 9**
  (`arch-d40-schema9`) edits `crates/fin-wasm` for the tolerant read (its Task 3 "same path"):
  `core/session.rs` `apply`. Tasks 3–4 keep `apply`'s committed half in `session.rs` unchanged
  in shape; the second to land rebases. A pending queue on a **partial** branch (schema-9 plan
  Task 3 point 3) refuses `propose` with that plan's `NEWER_FORMAT {class: "additive"}`.
- No overlap with P4 plugins, P3b sandbox rows, 6B-2, W1, M1.

## Dependencies

- **Can start now:** Task 1 (subject to owner question 1), Task 3 (its `writable()` call lands
  with gates-plan Task 6, a stub that always allows until then), Task 4 (step 4.0 first).
- **After seen-rev plan Tasks 4 and 7:** Task 2. **After its Tasks 1–3:** the `seenRev` half of
  Task 4 (a follow-up commit on the pending code if Task 4 landed first), checked against the
  real store.
- **After gates-plan Tasks 1–2:** Task 5's queue and the hash halves of the `pending` and
  `presence` steps. **After gates-plan Task 3 (6F Tasks 9, 13, 16):** their drawn halves; #321
  does not close without them.
- **Task 7** needs nothing unbuilt; it is ordered after Batch 2 only to keep the parked
  contract files quiet. **Task 8** after 7. **Task 9** after 5–8.
- Gates-plan Task 7's checker reads `gate-steps.json`, so Tasks 5 and 9 never edit it and may
  land before or after it.

## Spec corrections

1. **"Delivery waits for 7G"** (agent-runtime §5 prompt row and §27.4a; control-plane §9
   `ClientContext` design bullet; arch §17 D50 note; `apps/finisherd/src/agent/client-context.ts:6-7`;
   #319's last comment). The 7G work that changed `runtime.ts` has landed (the file is 585
   lines; 7G Tasks 11–17 name no edit of it; no open `sp7g-*` branch touches it). Proposed:
   "delivery is built by `2026-11-23-arch-client-additions.md` Task 1", then "delivered".
2. **Media §12 pending-ops note** asks "how they meet the patch-stream subscribe mode": they
   do not. Proposed: "a client on `patches.subscribe` holds no pending ops (Task 4 point 7)."
3. **`crates/fin-wasm/src/lib.rs:9-10` and `core/session.rs:4-6`** ("never commits", "the
   preview is read-only") contradict D50 as media §4.1 already records it; reworded by Task 3.
4. **Control-plane §9, last paragraph** ("the design of each … is in the arch D50 plan") and
   **arch §6.6** ("in the sub-project 9 plan or before it"): name this file.
5. **Arch D50 row and §6.6** say presence carries "which agent is working where" without
   saying who authors it. Proposed addition: "authored by the server from the session's
   commits and run state". Both also gain "and people's playhead and selection (owner,
   2026-11-23)", done in step 7.3.

## Owner questions

1. **#319's block on 7G.** The repository shows nothing of 7G left that edits
   `agent/runtime.ts`. Is there parked local 7G (or agent-safety) work on that file?
   1. No: Task 1 starts now.
   2. Yes: Task 1 waits for the branch you name.
   *Recommended: 1.* The delivery is about fifteen changed lines in `runtime.ts`; waiting keeps a
   validated field silently ignored.
   - Decided (coordinator, 2026-11-23): 1, not put to the owner (no branch edits the file);
     Task 1 starts now and rebases on any agent-safety work that lands first.
2. **What presence shows of people.**
   1. Drags only (plus agents): D50's list.
   2. Also each person's playhead and selection, visible to everyone on the project.
   *Recommended: 1 now.* The state is an open struct, so 2 is additive when the editor wants it,
   and it is a visibility choice better made with the UI in front of you.
   - **Decided (owner, 2026-11-23): 2.** Built in Tasks 7 and 9 (`playhead`, `selection`).
3. **A dropped pending edit.** When the server refuses an edit the user already saw applied
   (a conflict with someone else's commit), the picture reverts. Is a silent revert with a
   notice enough for v1, or must the editor offer to re-apply it on the new state?
   1. Revert with a notice (what Task 4 gives sub-project 9).
   2. Keep refused edits in a "needs attention" list that can be re-applied.
   *Recommended: 1.* Option 2 is editor design (sub-project 9) and needs nothing more from the
   core than the `dropped` event already carries.
   - **Decided (owner, 2026-11-23): 1**, revert with a notice.

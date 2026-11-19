# Architecture stream B: same-branch agents — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use
> checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer.

*Written 2026-11-19 (CET) for the owner's architecture decisions arch D41–D43 and the
sub-project 4 owner decision D3 defect found by the same audit. One task per Gitea issue, worked
in order, each on its own branch from `sp4c-edit-breadth` and landed before the next starts.*

**Spec:** `docs/specs/2026-11-01-finisher-architecture-design.md` §2 (rows D41, D42, D43);
sub-project 4 §3.10–§3.11, §4.1, §4.5, §4.9.3; sub-project 5 §3.8, §8.1–§8.2; sub-project 7
§4.6, §5.1, §6.3, §6.5, §7.3, §8.1, §8.6.

## Contents

- Task #305: the txId dedupe scope includes the principal
- Task #304: approval grants without the base rev (arch D41)
- Task #306: branch writer membership (arch D42)
- Task #307: review, rollback, budgets and gates per author (arch D42)
- Task #308: provider-native subagents under the parent session (arch D43)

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

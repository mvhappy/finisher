# Arch D41: the seen-rev write contract — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use
> checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests,
> run them and see them fail for the stated reason, then implement.**

*Written 2026-11-23 (CET) for arch §2 row D41 (owner, 2026-11-19). Issues: #303 (the contract),
#350 (an approval's ops remapped from an older base). Builds on stream B of
`2026-11-19-arch-same-branch.md`, all landed on the integration branch: #304 (`65ea50f5e`,
grants no longer hash `baseRev`), #305 (`7a325e05f`, a key is bound to its author), #339
(`44c48fd7a`, `fin` learns its stamped author), #340 (`c16df95f9`, kind and branch in replays).
Read for it: arch §6.3, §6.5, §9; sub-project 4 §3.2, §4.3; sub-project 7 §5.5, §7.3, §11.2;
plugins-first-class §3.2; control-plane §9 (`ClientContext`).*

**Scope.** One issue per task, each on its own branch from `sp4c-edit-breadth`, landed before
the next of its batch starts.

| Task | Issue | Arch row | Branch | Kind |
|---|---|---|---|---|
| 1 | #303 | D41, D39 | `arch-303-seen-rev-field` | code (record field, inert) |
| 2 | #303 | D41 | `arch-303-seen-judge` | code (`fin-core`, pure) |
| 3 | #303 | D41 | `arch-303-store-seen` | code (`fin-store` commit) |
| 4 | #303 | D41 | `arch-303-read-cursor` | code (`finisherd`, contracts) |
| 5 | #303 | D41 | `arch-303-plugin-seen` | code (plugin host) |
| 6 | #350 | D41 | `arch-350-approval-seen` | code (tests, docs, one guard) |
| 7 | #303 | D41 | `arch-303-fin-reads` | code (`fin` reads) |
| 8 | #303 | D41 | `arch-303-fin-writes` | code (`fin` writes, refusal) |
| 9 | #319 | D50, D41 | (moved: `2026-11-23-arch-client-additions.md` Task 2) | — |
| 10 | #303, #350 | D41 | `arch-303-specs` | specs, issues |

Not in this plan: the error catalogue mechanics (D51, `2026-11-23-arch-errors.md` and `2026-11-23-arch-fin-commands.md`;
this plan names the code, reasons and typed details it must register); the client's pending ops
and how the app sends `seenRev` (D50, `2026-11-23-arch-client-gates.md` and `2026-11-23-arch-client-additions.md`); per-author review and
rollback (D42, #307).

**Global constraints.** `AGENTS.md`. Files at the 600-line cap get a new module, never more
lines: `apps/finisherd/src/handlers.ts` (596), `crates/fin/src/commands/mod.rs` (596),
`crates/fin/src/backend.rs` (586), `packages/contracts/src/rpc.ts` (582),
`crates/fin/src/commands/plugin_cmd.rs` (577), `crates/fin-core/src/rebase/footprint.rs` (575),
`crates/fin/src/commands/builder.rs` (566), `crates/fin/src/registry.rs` (554), and `crates/fin-store/src/lib.rs` (600: no new `mod` line
there). TypeScript model
types are regenerated (`pnpm --filter @finisher/core-types generate`), never hand-written. One
`CARGO_TARGET_DIR` per worktree. Agent migrations are frozen once merged: the next free number
is taken at landing time (0014 today).

**The contract in one place** (each task builds a part; the reasons are in the tasks).

Superseded: see sub-project 4 §4.3 and sub-project 7 §5.5 (the window, own records compared under #746 and #760, `seenThrough`).

- `Tx.seenRev?: u64`: the rev the write's author last read on that branch. Stored as stamped;
  `baseRev` stays the head the tx was applied to.
- A write with `seenRev` is judged over the **window** `(w, head]`, `w = min(seenRev, baseRev)`,
  against the records there **by other authors**. A record of the same author is never judged.
- The **footprint** is the existing one (`rebase::Footprint`, from each op and its own diff)
  plus the timeline positions the op names. A write is refused when another author's record in
  the window (a) changed, created or removed an entity ours changes, removes or puts back,
  (b) removed an entity ours uses, or (c) changed what an address ours names stands on (a
  position, the item edge it is anchored to, a list slot), read in each op's own frame.
- The refusal is `CONFLICT` (exit 4) with `details.seen` and, per conflict, `details.since`
  (the other record's rev, author and the changes of it that met ours).
- A write with `seenRev` is **never remapped**: when its base is behind the head, the engine
  rebases it and the store commits only if the rebased ops equal the ops sent; otherwise it is
  refused `MOVED_SINCE_SEEN`, whoever wrote the records between (review fix, Task 3).
- `seenRev` travels with the history generation it was read at; the store checks both under
  the write lock.
- A write without `seenRev` is rebased as today (a person's editor, pending ops, server-made
  records). The server stamps `seenRev` on every `agent` and `mcp` write, from a cursor it
  keeps; every `fin` write carries one (its cursor, else its base: a blind first write).
- A cursor moves only by acknowledging a server-issued receipt for a complete, delivered
  interval of other authors' records (review fix, Task 4).

---

# Review batch 1: the record field and the judgment (Rust)

## Task 1: `Tx.seenRev`, an optional record field (#303, arch D41, D39)

**Problem.** `Tx` (`crates/fin-core/src/tx.rs:14-39`) has `baseRev` and no `seenRev`; sub-project
4 §3.2 (line 122) decides an optional field "omitted when absent so records without it keep
their bytes". `fin` sets `base_rev` from the snapshot it plans on
(`crates/fin/src/commands/builder.rs:112`, `:404-415`).

**Files.** `crates/fin-core/src/tx.rs`; every `Tx { .. }` literal (95 files hold `via: None`
today: `rg -l 'via: None' crates`); `crates/fin-core/src/rebase/engine.rs` (the rebased tx keeps
it, as `via`); `crates/fin-core/src/history/undo.rs:280` and the other history planners
(`history/pick.rs`, `merge.rs`: a planned record has none); `crates/fin-core/src/strict.rs`
(no change expected: a declared field is a known key; test it);
`schema/fin-core.schema.json` and `packages/contracts/src/generated/` (regenerated);
`crates/fin-core/tests/tx_fields.rs` (new).

**Open design points.**
1. *Which schema step.* (a) **Recommended: ride schema 9.** The field lands with no step of
   its own, after `arch-d40-schema9` Task 8 (the 8 → 9 breaking step) and before any build at 9
   leaves the development machines: every reader at 9 then knows it. (b) Its own additive step
   9 → 10: by schema-9 plan Task 3 a reader at 9 that ignores a key marks the branch *partial*
   and read-only for writes, a lock-out for a field apply never reads. (c) Land it at 8 now, as
   `via` (`526181377`) and `argsHash` (`e501dc272`) were: an older 8 reader drops it silently
   on a re-encode. Owner question 1 (it is a sequencing commitment).
2. *Where the field lives.* (a) On `Tx`, beside `argsHash` and `via`: it travels with
   `tx.commit` and is stored with the intent. (b) On `CommittedTx`: the wire would need a second
   place. **Decided (design review, 2026-11-23): (a).**
3. *Who keeps it.* **Decided (design review, 2026-11-23):** a rebase keeps it (the same write);
   a record a history planner makes (undo, redo, rollback, merge, pick, revert) has none: it is
   planned by the server at the head under the write lock and judged by the planners' own rules
   over the whole span (sub-project 4 §4.3), which this plan does not change.

**Review fixes (Codex, 2026-11-23).** They replace the points above where they differ.
- *Finding 7, holds* (schema-9 plan Task 3's tolerant path runs only for a record above the
  reader's version, so a 9 reader built before the field would drop it silently). Point 1(a)
  becomes: Task 1 is a branch **on the schema-9 stack** (`arch-303-seen-rev-field` from
  `arch-d40-schema9`), merged to the integration branch in the same merge as the step to 9,
  never after it; the schema-9 Task 8 compatibility fixtures gain a record with `seenRev` and
  one without. If that single publication boundary cannot be kept, Task 1 takes its own
  additive step, numbered together with `2026-11-23-arch-subject.md` and
  `2026-11-23-arch-vocabularies.md` (one step for all three if they land together).
- [x] 1.0 Before starting: confirm with the schema-9 stream that its branch has not merged;
  if it has, stop and take the additive-step route.

**Steps.**
- [x] 1.1 Test first, `crates/fin-core/tests/tx_fields.rs`: `seen_rev_absent_keeps_bytes` (a
  `Tx` without it encodes to the bytes of today's fixture), `seen_rev_round_trips`,
  `seen_rev_is_a_known_field` (`check_tx_fields` accepts `seenRev`, still refuses `note`),
  `rebase_keeps_seen_rev` (`rebase_tx`'s `Rebased.tx.seen_rev` equals the input's),
  `undo_plan_has_no_seen_rev`. Run: they fail to compile (no field).
- [x] 1.2 Add `#[serde(default, skip_serializing_if = "Option::is_none")] pub seen_rev:
  Option<u64>` with the doc comment of the contract; fix every literal (`seen_rev: None`).
- [x] 1.3 Regenerate the types; `apps/finisherd/test/agent-approvals.test.ts`'s unknown-field
  case already sends `seenRev` (#304 decision 3): it must still pass (`TX_FIELDS` is a
  whitelist, `apps/finisherd/src/agent/approvals.ts:114`).
- [x] 1.4 Spec: sub-project 4 §3.2 "Design (2026-11-23, #303): built as `Tx.seenRev`, first
  written at schema 9, no step of its own; a rebase keeps it, a planned history record has
  none."
- [x] 1.5 Verify: `cargo test -p fin-core --test tx_fields`, `cargo test --workspace`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `pnpm gates`,
  `pnpm --filter finisherd test agent-approvals`.
- [x] 1.6 Commit `feat(core): Tx.seenRev, the rev a write's author last read (D41, #303)`.

## Task 2: the seen-rev judgment in `fin-core` (#303, arch D41)

**Problem.** The only judgment is the rebase's, over `(baseRev, head]`
(`crates/fin-core/src/rebase/engine.rs:382-410`, `rebase_tx_env` filters `c.rev > tx.base_rev`).
`fin` plans at the head, so that window is milliseconds and a write planned after another
author's edit is never judged (sub-project 4 §4.3, line 1169). The rebase's rules are also
narrower than D41's "anything in its footprint changed": `entity_conflict_in`
(`rebase/footprint.rs:283-319`) refuses only a removal, the same edge or the same parameter,
and positions are *mapped*, not refused (`engine.rs:206-241`;
`crates/fin-core/tests/rebase_modes.rs:147` `stale_overwrite_maps_over_ripple_insert`).

**Files.** `crates/fin-core/src/rebase/seen.rs` (new), `rebase/mod.rs` (the export),
`crates/fin-core/tests/seen_rev.rs` (new), `rebase/engine.rs` (review fix below). No change to
`footprint.rs`.

**Open design points.**
1. *Entity rule.* (a) **Recommended: entity level.** Ours conflicts when another author's
   record in the window touched (any `Touch`), created or removed an entity, or one nested in
   it (`X/…`), that ours touches, removes or puts back. An entity ours only `uses` (an asset, a
   track as a container, an ordered list) conflicts only when it was removed. Entities our own
   earlier ops created and the ones ours `follows` are never judged, as in the rebase. (b) The
   rebase's rules over the longer window (same edge or parameter only): a trim planned on a
   clip another agent re-timed since passes unseen. Owner question 2 (how often agents are
   refused is product behaviour).
2. *Position rule.* (a) **Decided (design review, 2026-11-23):** every position an op names
   (`Op::positions_mut`, `crates/fin-core/src/ops/dispatch.rs:62`) is walked through the
   window's records with their `StepMap`s (`rebase/map.rs`): backwards from the base frame
   through `(w, baseRev]` (`StepMap::invert` then `map`), forwards through `(baseRev, head]`.
   A record of another author that moves the position, or deletes it, is a conflict; one of the
   same author only moves the frame. This is what makes "refused, not remapped" hold and what
   closes #350. (b) A track-level rule (any change on a track ours places on): two agents
   appending to one track would refuse each other for nothing.
3. *Relative addresses.* `fin` resolves `--at end` or `--after c3` at the head (D41: "right
   for relative addresses"), and the op holds an absolute time. A ripple earlier on the track by
   another author then refuses an append that did not care. (a) **Decided (design review,
   2026-11-23): accept.** The server cannot tell the address kinds apart, a client's word on it
   would be the hole #350 is, and the cost is one read and a retry. An append after another
   append is not refused (no shift, no shared entity).
4. *Reasons.* **Decided (design review, 2026-11-23):** `REMOVED`, `SAME_EDGE`, `SAME_PARAM`
   where they describe it (existing, `rebase/conflict.rs:13-18`), else new
   `CHANGED_SINCE_SEEN` (an entity) and `MOVED_SINCE_SEEN` (a position). `REMOVED` wins, then
   the same edge or parameter, then the others; within one reason the earliest record is named.
5. *Typed details.* **Decided (design review, 2026-11-23):** two `JsonSchema` structs in
   `seen.rs`, generated to TypeScript and registered by the D51 plan:
   `Since {rev: u64, author: String, changes: Vec<Change>, shifts: Vec<Shift>}` (the other
   record's diff entries that met ours; `Change` and `Shift` are `tx.rs`'s) as
   `Conflict.details.since`, and `SeenWindow {seenRev, baseRev, head, branch}` as the error's
   `details.seen`. `Conflict.against_tx` stays the record's `txId`.

**Interface (new).**
```rust
/// Records of the window in rev order, split at the tx's base.
pub struct Window<'a> { pub before: &'a [CommittedTx], pub after: &'a [CommittedTx] }
/// `own`: the tx's diff where it was applied (its base). `None`: nothing of another author
/// in the window met the footprint.
pub fn seen_conflicts(tx: &Tx, own: &Diff, window: &Window<'_>)
    -> Result<Option<Conflicts>, CoreError>;
```
It uses `split_diff`, `footprint`, `committed_footprints` and `StepMap::from_diff` as they are.

**Review fixes (Codex, 2026-11-23).** They replace the points above where they differ.
- *Finding 1, holds* (`crates/fin-core/tests/rebase_anchors.rs:215-222`
  `end_anchor_follows_a_shiftless_slide`: a stale append moves from 30 s to 28 s with no shift
  and no shared entity; the engine also resolves list slots and content offsets and reads each
  op in the frame of the tx's earlier ops, `rebase/engine.rs:173-179`, `:207-270`). Point 2 is
  replaced by two rules:
  - **After the base, `(baseRev, head]`: identity.** No position walk. The engine rebases as
    today and the store compares (Task 3); anchors, slots, offsets and intra-tx frames are
    covered because the engine itself is the oracle.
  - **Before the base, `(w, baseRev]`:** the ops are not remapped there (they are the ones
    sent), so the rule is about what the author could not have seen. `seen.rs` reads each
    op's addresses with the engine's own readers, in the op's own frame: the inverse-own
    mapping of `rebase_prepared` (extracted from `engine.rs:173-179` into a `pub(crate)`
    helper both use), `anchors::anchors`, `places::places`, `Op::offsets_mut`. Another author's
    record in the window is a conflict when it (i) shifts the position (`MOVED_SINCE_SEEN`),
    (ii) moved the edge a position is anchored to, or created or removed the anchor item
    (`CHANGED_SINCE_SEEN`), (iii) used the list a slot is in or re-indexed a neighbour
    (`SAME_PARAM`, as the engine's slot rule), (iv) changed the content offset of an item ours
    names an offset in (the entity rule already refuses it; tested).
- *Finding 5, holds* (`rebase/footprint.rs:283-333` keeps a matching touch on a followed entity
  that survives; `:345-395` judges what lies on a put-back track or timeline through `tracks`
  and `uses`). The entity rule is a **superset**: `seen.rs` calls `entity_conflict_in` and
  `overwrite_conflict` unchanged and then adds point 1(a)'s wider rule; `follows` keeps its
  exact meaning (a removal of a followed entity is no conflict, a matching touch is).
- `engine.rs` and `Rebased` are therefore edited: `Rebased` gains `own: Diff` (the tx's diff
  at its base, from the apply the engine already makes with the caller's `ApplyEnv` and
  allocation), so the store judges the canonical intent the engine applied, with no second
  apply. Files: add `crates/fin-core/src/rebase/engine.rs`.
- [x] 2.0 Added cases in `seen_rev.rs`: `shiftless_slide_before_base_changes_the_anchor`,
  `second_op_position_is_read_in_its_own_frame` (op 1 ripple-inserts, op 2 names a position
  after it), `slot_in_a_list_another_author_reordered`, `split_offset_after_a_start_trim`,
  `followed_entity_removed_is_no_conflict`, `followed_entity_same_param_is_a_conflict`,
  `put_back_track_another_author_placed_on`.

**Steps.**
- [x] 2.1 Test first, `crates/fin-core/tests/seen_rev.rs` (helpers as `rebase_modes.rs`'s
  `commit`, with an author per record): `other_authors_param_change_of_a_trimmed_item`
  (`CHANGED_SINCE_SEEN`, `since.author`, `since.changes` names the item and the path),
  `same_edge_since_seen` (`SAME_EDGE`), `own_records_are_never_judged`,
  `append_after_another_append_passes`, `overwrite_at_5s_after_a_ripple_insert_is_moved`
  (the #350 case: `MOVED_SINCE_SEEN`, `since.shifts` holds the 3 s shift),
  `shift_after_base_is_moved_too` (a record in `after`), `shift_behind_the_position_passes`,
  `carved_neighbour_another_author_created` (ours' own diff names it), `used_asset_changed_passes`,
  `created_by_our_earlier_op_is_ours`, `removed_wins_and_earliest_is_named`. Run: fail to compile.
- [x] 2.2 Implement `seen.rs` (one file, under 350 lines; the position walk and the entity
  rule as two private functions). No store, no I/O.
- [x] 2.3 A property test in the same file: for random single-author histories the judgment is
  always `None`; for a window with no other-author record it is `None`.
- [x] 2.4 Verify: `cargo test -p fin-core --test seen_rev`, `cargo test -p fin-core`,
  `cargo clippy -p fin-core --all-targets -- -D warnings`.
- [x] 2.5 Commit `feat(core): the seen-rev judgment over a write's footprint (D41, #303)`.

**As built (2026-11-24, `arch-303-seen-fixes`).** Four review rounds found silent overwrites
in the diff-based `seen_conflicts`; it is replaced by a state judgment. `rebase::Judge`
(`seen_judge.rs`, `seen_reads.rs`): `Judge::new(tx, own, &window)`, then
`step(rec, before, after)` for each record of the window from the head down, then `finish()`
(`INVALID_FORMAT` unless every record was stepped; `step` checks the rewound state at the base
against `window.base`). `rebase::rewind(tx_id, head, inverses, f)` rebuilds the states with each
record's inverse (Replay mode, `SEEN_TOO_OLD` when one fails); `judge_rewinding` combines them.
`Judge::failed_op(tx, k, &window)` replaces `seen_entity_conflicts`. Per op, `seen_reads::kinds`
(an exhaustive `match` on `Op`) says what it reads: the entities of its footprint (written:
value, containers, ancestors' own fields; used: existence; copied: value), positions (items
at and around them, the track end, an overwrite's span, where its own shifts start), its list
slot, its items' neighbours. Item-relative values (keys, split offsets) need no read of their
own: the written item's value holds what moves them. Before the base everything is compared;
after it the entities only (positions are the engine's and `remap_conflict`'s: a raced append
is refused there, decided). Same-author records are never compared; positions follow their
shifts, and an append before the base exempts a position at or past its end. `seen_end.rs`
and the walk, anchor and offset rules are deleted. A followed entity is hit unless it was
removed (one made since is a conflict); a put-back reads the link groups its items come back
into; a linked move reads every member's leg (its landing and, overwriting, its span, in the
op's frame). Properties `a_passed_write_commutes_with_the_window` and
`a_put_back_hides_no_earlier_record` check that a passed write commutes with the window's
other-author records before the base (alice's runs that left the state as they found it are
transparent); each escape (an append on the appended track only, a ripple of ours, a list
reindexed by an absolute index, default names, a record of bob's that depended on what ours
removes) is counted, and `the_oracle_catches_dropped_entity_hits` checks the oracle fails with
the judge's entity hits dropped (`rebase::canary_drop_entity_hits`). Masks are not generated.

## Task 3: `Store::commit` refuses a write whose footprint changed since `seenRev` (#303)

**Problem.** `plan` (`crates/fin-store/src/commit.rs:176-238`) rebases a stale tx over
`lineage::records_since(txn, branch, tx.base_rev)` (`:216`) and applies a fresh one unjudged
(`:222-226`). A `CONFLICT` names a txId (`rebase/conflict.rs:166-185`), never the author.

**Files.** `crates/fin-store/src/commit.rs` (446 lines), `crates/fin-store/src/branch/seen.rs`
(new, declared in `branch/mod.rs` beside `lineage`, whose `records_since` it calls: the window
read, the cap, the author decoration), `crates/fin-store/tests/seen_rev.rs` (new);
`crates/fin-node` only if the napi error path needs the new detail keys passed through (it
serialises `CoreError.details` whole: check, no change expected).

**Open design points.**
1. *Records in `(seenRev, baseRev]`* (sub-project 4 §4.3 asks). **Decided (design review,
   2026-11-23):** judged like the rest of the window: the plan saw them, the author did not.
2. *`seenRev` above `baseRev`* (a read landed between a slow plan and its commit). **Decided:**
   the window starts at `min(seenRev, baseRev)`; the stored `seenRev` is the one sent.
   `seenRev` above the head is `BASE_REV_AHEAD` with `details.field: "seenRev"`.
3. *A write without `seenRev`.* **Decided:** rebased as today; who must send one is the
   server's rule (Task 4), not the store's.
4. *Order.* **Decided:** after the dedupe, the read-only state, the fence, the generation and
   `expectRev` (all as today), the tx is applied at its base (the real apply when it is the
   head; the base state the rebase already loads, `lineage::state_near_head`, when stale), the
   judgment runs on that diff, and only then the rebase. A tx that does not apply at its base
   keeps today's path (`failed_at_base`). A dry run (`plan_commit_expecting`) judges too.
5. *Window size.* A resumed session may hold a cursor thousands of records old, read under the
   write lock. **Decided:** more than `SEEN_WINDOW_MAX = 1024` records in the window refuses
   with `CONFLICT {reason: SEEN_TOO_OLD}` (no `againstTx`), fix "read the branch again".
   *Owner decision (2026-11-24, #609):* 1024, not 4096. `fin_core::rebase::SEEN_WINDOW_MAX`
   is the constant; `judge_rewinding` refuses a longer window itself, before judging or
   rewinding (the store's check on the rev distance, below, still comes first). The rewind
   copies the head twice, not once per record, and counts ids only when an inverse takes one:
   ~15 ms for 1024 records on 2000 items over 20 tracks (release; was ~0.45 s).
6. *Every conflict names its author.* **Decided:** the store adds `details.since {rev, author}`
   to any `Conflict` that has an `against_tx` (the rebase's too), from the record it already
   holds; D41's "names the other author" then holds whichever rule refused.
7. *Below a fork.* **Decided:** the window follows the lineage, as `records_since` does; a
   cursor is per branch id (Task 4), so a new branch starts with none.

**Review fixes (Codex, 2026-11-23).** They replace the points above where they differ.
- *Finding 1, holds.* **Identity rule.** For a tx with `seenRev` and `baseRev < head`: after
  `rebase_tx_env` succeeds, the store compares `rebased.tx.ops` with the sent ops canonicalised
  at the base (`fin_core::canonicalize`). Any difference is `CONFLICT {reason:
  MOVED_SINCE_SEEN}` naming the first record of `(baseRev, head]`, **whoever its author is**.
  A same-author remap is refused too: `fin` re-plans at the head, and re-planned ops that
  differ are other arguments to an approval (#304 decision 2), which is what makes Task 6's
  promise exact. The entity rule over other authors still runs on the whole window.
- *Finding 5, holds.* The judged diff is the engine's own (`Rebased.own`, Task 2) when stale
  and the real `apply_tx_env` diff when fresh: one canonical intent, the existing `ApplyEnv`
  and id allocation, nothing applied twice. **A fresh write that fails to apply** (today's
  error names no author, `commit.rs:221-225`): for a tx with `seenRev` the store judges the
  failed op's named entities (`footprint(op, &Diff::default())`) against the window; when
  another author's record removed or changed one, the answer is the `CONFLICT` with `since`,
  else the apply error unchanged.
- *Finding 6, holds* (`branch/lineage.rs:322-340` fills pending diffs and loads the whole
  suffix). Point 5 becomes: the cap is checked **before any record is read**, on the rev
  distance `head.rev - w > SEEN_WINDOW_MAX`; only then `records_since`.
- *Finding 3, holds* (`commit.rs:195-197`: the generation check is optional and tied to the
  base). `CommitOpts` gains `seen_generation: Option<Generation>` (sent in the commit's meta
  beside `expectRev`, parsed in `crates/fin-node/src/journal/ctx.rs`). Under the write lock
  the store runs `history::check(txn, branch, seen_generation, seen_rev)`: a cursor from a
  line that was rewound is `HISTORY_REWOUND` with `details.seenRev`, even when the rev number
  exists again. `seenRev` without `seen_generation` is `INVALID_OP {field: seenGeneration}`.
  Files: add `crates/fin-node/src/journal/ctx.rs`.
- [x] 3.0 Added cases in `tests/seen_rev.rs`: `shiftless_slide_after_base_is_refused`,
  `same_author_remap_is_refused_too`, `list_slot_resolved_elsewhere_is_refused`,
  `unchanged_rebase_commits`, `fresh_write_on_a_removed_target_names_the_author`,
  `over_cap_window_reads_no_record` (a store hook counts decoded records: zero),
  `cursor_of_a_rewound_line_is_history_rewound` (same rev number, other generation),
  `seen_rev_without_generation_is_invalid`, `rewind_between_stamp_and_commit_is_refused`.

**Steps.**
- [x] 3.1 Test first, `crates/fin-store/tests/seen_rev.rs` (two authors on one branch, a real
  store as `tests/idem_principal.rs`): `fresh_write_over_unseen_change_is_refused`
  (`CONFLICT`, `details.seen {seenRev, baseRev, head, branch}`, `conflicts[0].details.since`
  with the other author), `nothing_is_committed_or_allocated_on_refusal` (head and id
  counters unchanged), `own_commits_between_do_not_refuse`, `no_seen_rev_rebases_as_before`,
  `stale_tx_is_refused_not_remapped` (#350's case through the store: base before the ripple,
  `seenRev` = base), `seen_rev_above_base_uses_the_base`, `seen_rev_above_head_is_base_rev_ahead`,
  `window_past_the_cap_is_seen_too_old`, `dry_run_reports_the_same_conflict`,
  `keyed_retry_of_a_committed_tx_answers_it_whatever_its_seen_rev`,
  `rebase_conflict_names_the_author`, `stored_record_holds_seen_rev`. Run: fail (no judgment).
- [x] 3.2 `branch/seen.rs`: the window split at the base, the cap, the call to
  `fin_core::rebase::seen_conflicts`, the decoration. `commit.rs::plan` calls it in the order
  of point 4.
- [x] 3.3 Update `Store::commit`'s doc comment (the bullet list at `commit.rs:17-58`).
- [x] 3.4 Spec: sub-project 4 §4.3 "Design (2026-11-23, #303)": the window, both rules, the
  reasons, the details, the cap, the order.
- [x] 3.5 Verify: `cargo test -p fin-store --test seen_rev`, `cargo test -p fin-store`,
  `cargo test -p fin-node`, clippy as above.
- [x] 3.6 Commit `feat(store): a write is refused when its footprint changed since seenRev
  (D41, #303)`.

- [ ] **Batch 1 review:** Codex review of Tasks 1–3 against this plan and sub-project 4 §4.3;
  fix findings on the task's branch before Batch 2 starts.

---

# Review batch 2: the server (TypeScript)

## Task 4: read cursors and the stamp (#303, arch D41)

**Problem.** Nothing records what an author has read. `fin` is one process per command;
under an agent credential it keeps no file (`crates/fin/src/agent_session.rs:1-12`) and the
server holds the session's branch state (`session_state`,
`apps/finisherd/src/agent/store-tables.ts:133-145`). The chain already stamps what an agent
must not choose: the author (`apps/finisherd/src/chain/chain.ts:87-95`, `:302-303`). `tx.commit`
(`apps/finisherd/src/handlers.ts:413-418`) passes the tx on as sent.

**Files.** `apps/finisherd/src/agent/read-cursors.ts` (new: the table's statements, `mark`,
`cursorOf`, the summary), `apps/finisherd/src/control/migrations/agent/0014.ts` (new; the number
free at landing) and its `index.ts`; `apps/finisherd/src/chain/seen.ts` (new: `stampSeen`),
`chain/chain.ts` (one call beside `stampAuthor`); `apps/finisherd/src/branch-reads.ts` (the
`branch.seen` handler, if it fits its role; else `apps/finisherd/src/branch-seen.ts`, new),
`handlers.ts` (one row; it is at 596 lines, so the row replaces lines the same change moves
out); `packages/contracts/src/branch-seen.ts` (new: payload and success), `rpc.ts` (one
`Rpc.make`), `scopes.ts` (the rule); tests `apps/finisherd/test/read-cursors.test.ts`,
`chain-seen.test.ts` (new), `packages/contracts/src/index.test.ts` (the tag list).

**Open design points.**
1. *Where an agent's cursor lives.* (a) **Recommended: in the server, per author, project and
   branch.** `read_cursors (author, projectId, branch, rev, generation, PRIMARY KEY (author,
   projectId, branch))`, `author` the stamped one (`stampedAuthor`,
   `chain/policy.ts:76`), `branch` the id. It follows `session_state`, survives `fin`'s
   one-process-per-command and a restart, is not in the sandbox, and gives the plugin host the
   value with no new wire field (Task 5). (b) A file `fin` keeps per session: an agent's shell
   can write it, and 7A decided `fin` keeps no file under an agent credential. (c) Per `fin`
   process: a process reads or writes, never both, so the cursor would always be the head.
   (d) Per session only (no branch): a read of one branch would cover a write to another.
   **Decided (design review, 2026-11-23): (a).**
2. *Whose cursor the server keeps.* **Decided:** the principals whose writes are made for a
   credential, `agent` and `mcp` (`credentialOf`, `chain/chain.ts:79-81`): both reach the
   project only through `fin`. A person's `fin`, the console, a device and the app keep their
   own and send `tx.seenRev` (Task 8; D50 for the app).
3. *How a read moves it.* (a) **Recommended: one RPC `branch.seen`**, called by `fin` for each
   answer it shows (Task 7): payload `{projectId, branch, rev, generation?, from?}`, success
   `{kept: boolean, previous?: number, others: [{rev, author, txId, ids: string[]}],
   more: number}`. For a kept principal the cursor becomes `max(cursor, rev)` and `previous`
   is the old one; for any other the server stores nothing and uses the caller's `from`.
   `others` lists the records of other authors in `(previous, rev]` (at most 20, newest first,
   each with at most 16 entity ids from its diff; `more` counts the rest). (b) A flag on
   `snapshot.get`: `fin`'s planning snapshot is the same RPC and must not count, and reads
   that go through `history.log` or `media.look` would each need the flag. (c) The server
   infers reads from RPCs: it cannot tell what `fin` showed. **Decided: (a).**
4. *Why a read answers what others changed.* A single cursor is honest only if moving it
   tells the author what it skipped: a marker listing at rev 7 would otherwise "see" another
   agent's trim at rev 6. `others` is that, bounded. **Decided:** built here, shown by Task 7.
5. *The stamp.* **Decided:** for an `agent` or `mcp` principal the chain replaces
   `tx.seenRev` on `tx.commit` (dry runs too) with the cursor of `(author, projectId, branch
   id)`; a value the client sent is dropped, as its `author` and `via` are.
6. *No cursor yet* (an author's first write on a branch). **Decided:** the stamp is the tx's
   `baseRev` and the row is written with it. An author that has read nothing knows nothing
   stale; the record still carries a `seenRev`, and the window still starts at its base, so
   even a first write is never remapped over another author's change.
7. *Rewinds.* **Decided:** the row holds the generation of its read, and the store checks it
   as a base's (`history::check`): a cursor of an older generation is accepted when every
   rewind since it started above its rev (that history still holds), else the write is refused
   `HISTORY_REWOUND` with `details.seenRev` and the fix "read the branch again"; a
   `branch.seen` at the new generation replaces the row. (Corrected by the #634 re-check:
   point 8's cap keeps the own-records advance below such a rewind.)
8. *What moves a cursor besides an ack: the author's own committed write, over its own
   records only.* **Decided (design judge, 2026-11-24, #634 review B1; replaces "a write's
   answer moves nothing").** Under the write lock the store computes, for a committed tx with
   `seenRev`, `seenThrough`: the largest rev `t` in `[seenRev, rev]` such that no record in
   `(seenRev, t]` is by another author (`rev` itself when the window held none; the rev before
   the first other-author record otherwise). It comes from the window already read, with no
   extra read, and is answered beside the record. The server moves a kept cursor to
   `seenThrough` by the ack rule: the row's generation is the stamp's, and `stamp.seenRev <=
   cursor < seenThrough`. The first-write seed is the same step from the stamp. Nothing moves
   for a dry run, a refusal, a failure or a deduped answer. The host's pinned commit follows the
   same rule against the row. An unkept principal gets `seenThrough` in the answer and applies
   it to its file cursor (Task 8).
   *Why it is safe.* The interval is fixed history when it is computed, so another author's
   commit can only land above `rev` and falls in the next window. A concurrent ack that moved
   the cursor further makes the range test fail and nothing moves. A rewind after the commit
   leaves a row of the old generation, which the store refuses `HISTORY_REWOUND` as it would
   have anyway. *Correction (#634 re-check, 2026-11-24):* a rewind since the cursor's
   generation that started above its rev (from rev `p`, the cursor `c < p`) leaves the cursor
   valid (`history::check` accepts it) while a `seenThrough` at or above `p` would not be: the
   next write would be refused `HISTORY_REWOUND`. So the store caps `seenThrough` at
   `p - 1`, the least `from_rev` of the rewinds since `seenGeneration`, minus one
   (`history::rewound_from`); it stays `>= seenRev` because the check passed. Test
   `rewind_above_the_cursor_caps_seen_through`.
   *Consequence.* In normal operation `SEEN_TOO_OLD` then means an unseen record of another
   author lies more than 1024 revs back, not the author's own output. The cap counts from
   `min(seenRev, baseRev)`, so an old `baseRev` still counts, as does a cursor that did not
   move (a crash between the commit and the advance, a deduped retry) or one the cap holds:
   after a rewind above it, an author that never reads again stays at `<= p - 1` on the old
   generation and reaches `SEEN_TOO_OLD` 1024 revs later.
   Cases: `own_commits_advance_the_cursor`, `advance_stops_before_another_authors_record`,
   `raced_other_commit_is_not_skipped`, `concurrent_ack_wins`,
   `two_own_commits_in_flight_both_advance`, `deduped_answer_moves_nothing`,
   `lone_writer_past_1024_records_commits`, `rewind_above_the_cursor_caps_seen_through`,
   `a_retry_answered_before_the_write_clears_seen_through`. Built on `arch-634-seen-on` (fin-store
   `branch/seen_window.rs` and `commit.rs`, fin-node's `CommitAnswer.seenThrough`, finisherd
   `ReadCursors.advance`).
9. *Scope and reach.* **Decided:** `branch.seen` needs `project.read` and resolves `branch`
   like `snapshot.get`; `rev` above the head is `INVALID_REQUEST {field: rev}`.
10. *Row lifetime.* **Decided:** rows of an ended session's author are deleted where the
    session's other state is purged; no TTL.

**Review fixes (Codex, 2026-11-23).** They replace points 3, 4, 6 and 7 where they differ.
Superseded: see sub-project 7 §5.5 (the keys are `fromRev` and `moreTotal`; a kept reader's list also holds its own merges and cherry-picks, #746, #760).
- *Finding 2, holds* (a mark at any rev, a summary cut at 20 records, or a lost reply could
  move the cursor past records never delivered). `branch.seen` becomes two calls:
  - **`branch.seen {projectId, branch, upTo, from?}`** moves nothing. It answers `{kept,
    from, through, generation, others, more, receipt}`: `others` are the records of other
    authors in `(from, through]`, **oldest first**, at most 20, read with the bounded lineage
    query (`lineage::records_between`, with a limit); `through` is `upTo` when the list is
    complete, else the rev of the last record listed; `more` counts the rest. `receipt` is an
    opaque server value binding author, project, branch id, generation, `from` and `through`.
    `from` is the kept cursor, or the caller's for an unkept principal.
  - **`branch.seen.ack {receipt}`**, sent by `fin` after the answer is written out. A kept
    cursor moves to `through` only when the receipt's generation is the branch's now and
    `receipt.from <= cursor < receipt.through`: every record in `(cursor, through]` was in a
    delivered list. Otherwise nothing moves (answer `{moved: false}`), which only refuses more.
  - A partial read (a page, a marker listing) therefore advances only through a complete
    delivered interval; with `more > 0` the next read continues from `through`.
  - Concurrent commands of one author: each holds its own receipt; the ack rule orders them.
    An in-flight write uses the cursor as it is when the chain stamps it, and the window's
    `min(seenRev, baseRev)` covers a read that ran ahead of its plan.
- *Review (Codex, 2026-11-23): partly rejected:* the cap of 16 entity ids per record stays.
  The delivered unit is the record's notice (rev, author, txId, `idsTotal`); the ids are a
  courtesy and `fin log <txId>` shows the rest. A notice without every id still tells the
  author that the record exists, which is what the cursor claims.
- *Finding 3, holds.* The generation is **required** on a receipt and stored in the row; a
  row is replaced only by the ack of a receipt issued at the new generation. The chain sends
  the row's generation with the stamp as `seenGeneration`; the store compares under the write
  lock (Task 3), so a rewind between the stamp and the commit is refused there, not in the
  chain. Point 7's chain-side comparison is dropped.
- *Finding 4, holds.* **A first write is explicitly blind:** with no row the stamp is the
  tx's `baseRev` and its generation, and nothing is written by the stamp. The row is seeded
  only after the commit succeeded (the handler's success path); a dry run and a refused or
  failed commit seed nothing and move nothing (point 8 now holds for them).
- *Finding 8, holds* (`plugins/host/command-rpc.ts:51-56`: a plugin's write re-enters the full
  `tx.commit` chain). `stampSeen` uses a cursor the host pinned when it is in the trusted
  host options (`withHostCommit`), and reads the table only otherwise (Task 5).
- Contract files: `branch-seen.ts` holds both payloads; `rpc.ts` gets two rows.
- [x] 4.0 Added cases: `mark_without_a_receipt_is_impossible` (no RPC takes a bare rev),
  `ack_of_a_truncated_summary_moves_to_its_last_record`, `lost_ack_leaves_the_cursor`,
  `two_receipts_ack_in_either_order`, `ack_with_a_gap_moves_nothing` (`from` above the
  cursor), `receipt_of_another_author_or_branch_is_refused`, `receipt_of_an_old_generation_
  moves_nothing`, `dry_run_and_refused_first_write_seed_nothing`,
  `summary_query_is_bounded` (a 10 000-record window decodes at most 21).

**Steps.**
- [x] 4.1 Test first, `read-cursors.test.ts`: `mark_is_monotonic`, `mark_answers_previous_and_
  others` (two authors, the cap of 20 and `more`), `another_generation_replaces_the_row`,
  `unkept_principal_stores_nothing_and_uses_from`, `rev_above_head_is_refused`. `chain-seen.test.ts`:
  `agent_commit_is_stamped_from_the_cursor`, `client_sent_seen_rev_is_replaced`,
  `first_write_is_stamped_with_its_base_and_seeds_the_row`, `person_commit_keeps_what_it_sent`,
  `dry_run_is_stamped_too`, `stale_generation_is_history_rewound`. End to end in
  `apps/finisherd/test/agent-session.test.ts`: two co-writer sessions, A reads, B trims the
  clip, A's trim is `CONFLICT` naming B; A reads (`branch.seen`, then its ack) and its retry,
  re-planned at the head, commits. Run: fail
  (no table, no RPC, no stamp).
- [x] 4.2 Migration, `read-cursors.ts`, the contract and the handler, `stampSeen` in the chain.
- [x] 4.3 `server.hello` announces the feature `tx.seenRev` beside `tx.commit.dryRun`
  (`handlers.ts:85`), so a `fin` talking to an older server knows nothing is judged.
- [x] 4.4 Spec: sub-project 7 §5.5 and §5.1 "Design (2026-11-23, #303)": the cursor table, the
  stamp, the first write, rewinds, `branch.seen`; sub-project 5 (the RPC and its scope row).
- [x] 4.5 Verify: `pnpm --filter finisherd test read-cursors chain-seen agent-session`,
  `pnpm --filter @finisher/contracts test`, `pnpm --filter finisherd typecheck`, `pnpm gates`
  (it runs the typecheck and generated-type checks).
- [x] 4.6 Commit `feat(agent): the server keeps each agent's read cursor and stamps seenRev
  (D41, #303)`.

## Task 5: plugin commands carry the invoker's `seenRev` (#303, arch D41)

**Problem.** `plugin.command.run` pins the snapshot when the command starts
(`apps/finisherd/src/plugins/host/command-run.ts:177`) and builds the tx with `baseRev:
pin.rev` and the invoker as author (`:187`). The agent chose the command's arguments from what
it read earlier; nothing judges that span (plugins-first-class §3.2, line 196). The payload
(`packages/contracts/src/plugin-commands.ts:23-29`) has no rev.

**Files.** `apps/finisherd/src/plugins/host/command-run.ts`, `command-rpc.ts` (the `seenOf`
port beside `authorOf`, `:65`), `packages/contracts/src/plugin-commands.ts` (optional
`seenRev`), `crates/fin-plugin-api` only if `PluginCommandRunRequest` is the generated twin of
the payload (the file's `Same<>` check says so: add the field there and regenerate);
`apps/finisherd/test/plugins-commands-server.test.ts`.

**Open design points.**
1. *How it reaches the host.* (a) **Decided (design review, 2026-11-23):** the host asks the
   same cursor store as the chain (`seenOf(principal, projectId, branchId)`): an `agent` or
   `mcp` invoker's is the server's, with Task 4's first-write rule against `pin.rev`; any other
   invoker's is the payload's optional `seenRev` (a person's `fin` sends its own, Task 8), and
   an agent's payload value is ignored. No new field for agents, nothing a plugin can set.
   (b) A required payload field: an agent could choose it.
2. *What the plugin sees.* **Decided:** nothing new. `CommandRun.rev` stays the pinned rev; the
   plugin does not learn or set `seenRev`.
3. *The outcome.* **Decided:** a seen-rev refusal is the existing `outcome: "conflict"`
   (`command-run.ts:207`) with the `CONFLICT`'s details passed through, so `fin plugin run`
   prints the same refusal as an edit (Task 8).

**Review fixes (Codex, 2026-11-23).**
- *Finding 8, holds.* The host reads the invoker's cursor and its generation **once, when the
  command is invoked**, beside the snapshot pin, and passes them through the trusted host
  options of the nested commit (`withHostCommit(options, opts)`, `command-rpc.ts:55`); the
  chain's stamp takes them from there and never re-reads the table for a host commit. A read
  the agent makes while the plugin runs does not widen what the command was invoked under.
  Only the host can set those options (as `via`).
- [x] 5.0 Added cases: `a_read_during_the_run_does_not_move_the_commands_cursor`,
  `client_options_cannot_carry_a_pinned_cursor`.

**Steps.**
- [x] 5.1 Test first, `plugins-commands-server.test.ts`: `agent_invoked_command_is_judged_from_
  its_cursor` (another author changed the item the command edits after the agent's read:
  `conflict`, `since.author`), `own_cursor_at_head_commits`, `person_payload_seen_rev_is_used`,
  `agent_payload_seen_rev_is_ignored`, `dry_run_reports_the_conflict`. Run: fail.
- [x] 5.2 The port, the field, the tx's `seenRev`.
- [x] 5.3 Spec: plugins-first-class §3.2 "Design (2026-11-23, #303)"; arch §6.3 line 219 loses
  "Not built" for the `seenRev` half (the upcast half is D45's).
- [x] 5.4 Verify: `pnpm --filter finisherd test plugins-commands`, `cargo test -p
  fin-plugin-api` if touched, `pnpm --filter finisherd typecheck`, `pnpm gates`.
- [x] 5.5 Commit `feat(plugins): a command's write carries its invoker's seenRev (D41, #303)`.

## Task 6: an approval never covers a remapped write (#350, arch D41)

**Problem.** Since #304 the approval hash holds `branch`, `schemaVersion` and `ops`
(`apps/finisherd/src/agent/approvals.ts:114`), not `baseRev`. The base is the client's: the
card's ops sent again with an older `baseRev` are rebased from there by the store
(`crates/fin-store/src/commit.rs:213-219`) and land elsewhere than the card showed
(`rebase_modes.rs:147`: an overwrite at 5 s lands at 8 s). Sub-project 7 §7.3 (line 481) records
it as residual.

**Why Tasks 3 and 4 close it.** Only an `agent` session opens a card (`approvals.ts:4-12`), and
every agent write is stamped (Task 4). A stamped write whose base is behind the head commits
only when the engine's rebase leaves its ops unchanged (Task 3's identity rule), whoever wrote
the records between, so the ops that commit are the ops the card showed. The grant consumed
for the refused call is given back (`chain/chain.ts:334-335`, `restoreGrant`).

**Files.** `apps/finisherd/test/agent-grants.test.ts`, `agent-approvals.test.ts`;
`apps/finisherd/src/agent/approvals.ts` (module docs, lines 17-21, only); a guard only if step
6.2 finds a path that is not stamped.

**Open design points.**
1. *What an approval covers.* (a) **Recommended: the ops as the card showed them, committed
   unmapped.** The card shows ops, not state (#304 decision 1); after this task the store
   commits those ops at those positions or refuses. (b) A specific timeline effect: record the
   card's base and refuse a grant once anything on the tracks the ops touch changed since the
   card, even when the agent has read it. Owner question 4.
2. *Recording the card's base.* **Decided (design review, 2026-11-23): not recorded** under
   1(a): no rule would read it. Under 1(b) it becomes a column of `approvals`, outside the hash.
3. *Residual, stated.* An agent that reads after another author's ripple and sends the same
   absolute ops again reuses its grant; they land where the card said, on content that moved.
   The person approved those ops; §7.3 says so.

**Review fixes (Codex, 2026-11-23).** They replace step 6.1's cases.
- *Finding 1, holds.* A same-author remap does **not** use the grant: the identity rule
  refuses it, `fin` re-plans, and ops that come out different ask again (#304 decision 2).
- *Finding 8, holds.* The cases below are #350's exact sequence and the shiftless one; a mark
  cannot make a stale-base retry pass (the window starts at `min(seenRev, baseRev)`), so reuse
  is proven with a fresh base. They are written and **run on the integration branch before
  Task 3** to see them fail (both commit remapped today), then kept as the regression.
  - `card_at_the_new_head_retry_at_the_old_base_is_refused`: another author's ripple at N+1;
    the ask is made at base N+1 (the card shows the overwrite at 5 s); allow; the retry is
    sent with `baseRev: N`. Today it commits at 8 s; after: `MOVED_SINCE_SEEN`, no commit.
  - `shiftless_slide_does_not_remap_granted_ops`: the fixture of
    `rebase_anchors.rs:215-222` through a grant (an append shown at 30 s must not land at 28 s).
  - `the_refused_retry_keeps_its_grant_and_a_fresh_base_uses_it`: the same ops (same hash)
    sent at `baseRev = head` commit under the grant, with no new card.
  - `own_ripple_between_refuses_too`, `second_identical_retry_asks_again`.

**Steps.**
- [x] 6.1 Test first, `agent-grants.test.ts` beside `grant_is_once_and_exact` (superseded by the
  review fixes above; the original cases follow for the record):
  `granted_ops_at_an_older_base_are_refused_not_remapped` (ask at base N; another author's
  ripple at N+1; allow; retry sent with `baseRev: N`: `CONFLICT`, `MOVED_SINCE_SEEN`, nothing
  committed), `the_refused_retry_keeps_its_grant` (the same ops re-sent after a `branch.seen`
  commit with no new card), `own_ripple_between_still_commits`. Run: the first fails today (it
  commits at 8 s).
- [x] 6.2 Audit, recorded in the commit message: every RPC a rule asks on that carries a tx or
  a rev (`tx.commit`, `plugin.command.run`) is stamped for `agent`/`mcp`; history writes carry
  no client base (planned at the head under the lock).
- [x] 6.3 Module docs of `approvals.ts`: the residual sentence becomes the rule.
- [x] 6.4 Spec: sub-project 7 §7.3 "Design (2026-11-23, #350)": closed by the seen-rev
  contract; what an approval covers; the residual of point 3.
- [x] 6.5 Verify: `pnpm --filter finisherd test agent-grants agent-approvals`,
  `pnpm --filter finisherd typecheck`, `pnpm gates`.
- [x] 6.6 Commit `fix(agent): an approved write is committed as shown or refused (D41, #350)`.

- [ ] **Batch 2 review:** Codex review of Tasks 4–6, with the question "can any agent-reachable
  write be remapped over another author's change, or commit unstamped?".

---

# Review batch 3: `fin`

## Task 7: every read returns its rev and moves the cursor (#303, arch D41)

*Status: 7a done (`2a699126f`); 7b (`look`, `listen`, `log`, `fonts ls`, #688) done (`f88d83316`).*

**Problem.** Most reads print `rev` already (`crates/fin/src/commands/view.rs:117`, `:148`,
`:287`; `inspect.rs:139-142`), some do not: `look` and `listen` read a snapshot and drop its rev
(`look.rs:141`, `listen.rs:151`), and no read tells anyone it was shown. `fin log` pages by
`--before` and `--limit` (`log.rs:25-41`).

**Files.** `crates/fin/src/seen.rs` (new: `SEES`, `saw`, the file cursor),
`crates/fin/src/config.rs` (a `seen` section beside `defaultBranch`; 410 lines),
`crates/fin/src/commands/view.rs`, `inspect.rs`, `look.rs`, `listen.rs`, `style.rs`, `fonts.rs`,
`eval.rs`, `log.rs`, `history.rs` (one call each at the snapshot or answer site); tests
`crates/fin/tests/cli_seen.rs` (new), `crates/fin/src/commands/tests.rs` only through its fake
backend. `backend.rs` is not edited: `saw` calls `Backend::project_call("branch.seen", …)`.

**Open design points.**
1. *What a read is.* **Decided (design review, 2026-11-23):** a command whose answer reports
   the branch's project state at a rev: model entities (`view`, `status`, the `ls` commands of
   `inspect.rs`, `style ls`, `fonts`), its records (`log`, the `history` listings), or media
   rendered from it (`look`, `listen`, `eval`). Not a read: a write's answer, `--dry-run` and
   `apply`'s plan (they return the rev they were planned at as `baseRev` and show the author's
   own change), `context` (where the caller is, with the head's rev but no state), library and
   job commands, `render` (an export, not shown).
2. *How the list is kept.* (a) **Decided:** `seen::SEES: &[&str]`, command names, with a drift
   test against the registry, as `agent_paths::PATH_ARGS` and `flag_guard::NO_IDEM_KEY` are.
   (b) A `sees` field on `registry::Command`: every row literal changes while the registries
   plan (`2026-11-23-arch-registries.md`) and D54 reshape the row; that plan may fold `SEES`
   into the row later.
3. *Where the cursor is kept.* **Decided:** `saw` calls `branch.seen` with the branch id, the
   rev, the snapshot's generation and the file cursor as `from`. `kept: true` (agent, MCP):
   nothing is written. `kept: false`: `fin-config.json` gets `seen[projectId][branchId] = rev`
   (max). Offline (`Backend::dry_run_only`): nothing.
4. *What the read shows.* **Decided:** the answer gains `since: {rev, others, more}` when
   `others` is not empty (records of other authors since the last read: rev, author, txId,
   entity ids); absent otherwise. Lines output prints one line per record.
5. *A failed mark.* **Decided:** the read still succeeds without `since`; the cursor stays
   older, which refuses more, never less. A server without the `tx.seenRev` feature is not
   called.
6. *Paged reads.* **Decided:** a page marks the rev it was read at; `since` covers what the
   page did not show.

**Review fixes (Codex, 2026-11-23).** They replace points 3 to 6 where they differ.
- *Finding 2, holds.* `saw` calls `branch.seen` (no cursor moves), puts `since {from,
  through, others, more}` into the answer, lets the command write its output, and only then
  acknowledges: `branch.seen.ack` for a kept principal, the file for any other. A crash or a
  lost reply before the ack leaves the cursor where it was. With `more > 0` the cursor stops
  at `through`, and the answer says so (`since.more`, lines output: "N more records by
  others: read again or `fin log`").
- *Finding 3, holds.* The file cursor is `seen[projectId][branchId] = {rev, generation}`, not
  a bare rev and not a max: it is replaced when the receipt's generation differs, advanced by
  the ack rule otherwise. A snapshot without a generation (an older server) writes no cursor.
- [x] 7.0 Added cases in `cli_seen.rs`: `output_failure_sends_no_ack`,
  `truncated_since_stops_the_cursor_at_through`, `file_cursor_holds_its_generation`,
  `a_rewind_replaces_the_file_cursor`, `two_reads_in_parallel_leave_a_valid_cursor`.

*Decided (design judge, 2026-11-25, #690):* the file cursor stays keyed by project and branch, not by `$FIN_AUTHOR`. In the open core every person-authored record is the owner's (arch D44, D53: `$FIN_AUTHOR` is only a label), and only a person's `fin` writes this file, so two labels on one server-data folder are one reader: a record under one label is not judged for the other. No third author is skipped: the own-records advance stops at the first record that is not the committing author's. A script that must be judged as its own reader uses an `mcp` credential (the server keeps its cursor per author) or `--seen-rev`. When a second subject can exist, the key follows the subject.

**Steps.**
- [x] 7.1 *(7a; 7b, #688: `look_and_listen_answer_rev` and the 7b cases)* Test first, `cli_seen.rs` (the online harness of `cli_edit_online.rs`):
  `every_read_in_sees_answers_rev` (table-driven over `SEES`), `sees_matches_the_registry`
  (every name exists, no `write` command is listed), `look_and_listen_answer_rev`,
  `a_read_marks_the_cursor` (the fake server records `branch.seen`), `since_lists_another_
  authors_record`, `dry_run_does_not_mark`, `person_cursor_is_written_to_fin_config`,
  `agent_credential_writes_no_file`, `mark_failure_keeps_the_read`. Run: fail.
- [x] 7.2 *(7a; 7b, #688: `media.look` answers `rev`, the rev its job drew (queued, the head read at submit), `media.listen` with `wait: false` too; their jobs keyed by the branch's generation; `history.log` its generation)* `seen.rs`, the config section, the call sites; `media.look` and `media.listen`
  already read the head in the handler (`apps/finisherd/src/media/look.ts:4`): return that rev
  in their success types if they do not (check; a contract addition, additive).
- [x] 7.3 `fin schema` output schemas and the view goldens (`crates/fin/tests/view_golden/`)
  re-blessed for `since` being absent by default; the guide topic on concurrency (find it with
  `rg headMoved crates/fin/src`) gains the read-then-write rule.
- [x] 7.4 Spec: sub-project 7 §11.2 "Design (2026-11-23, #303)": what a read is, `SEES`,
  `since`, where the cursor lives.
- [x] 7.5 Verify: `cargo test -p fin --test cli_seen`, `cargo test -p fin`, clippy, `pnpm gates`
  (the exported registry and schemas).
- [x] 7.6 Commit `feat(fin): reads answer their rev and move the read cursor (D41, #303)`.

## Task 8: writes send `seenRev`; the refusal says who changed what (#303, arch D41)

**Problem.** `Builder::tx` (`crates/fin/src/commands/builder.rs:404-415`) sends `base_rev` only;
`fin plugin run` (`commands/plugin_cmd.rs`) sends no rev; `CONFLICT`'s fix texts
(`crates/fin-core/src/rebase/conflict.rs:108-131`) do not know the new reasons.

**Files.** `crates/fin/src/seen.rs` (`for_write`), `commands/builder.rs` (three lines in
`finish_with`), `commands/mod.rs` is at the cap: the global flag goes into
`crates/fin/src/commands/seen_flag.rs` (new, flattened into `Globals` only if `mod.rs` loses as
many lines; else read from the environment variable `FIN_SEEN_REV`); `commands/plugin_cmd.rs`
(one payload key, through a helper in `seen.rs`); `commands/fixes.rs`, `refusal.rs`;
`crates/fin-core/src/rebase/conflict.rs` (`fix_for` arms, `reasons` constants);
`crates/fin/src/output_codes.rs` (no new code: `CONFLICT` is listed at `:301`); tests
`crates/fin/tests/cli_seen.rs`, `crates/fin/tests/plugin_command.rs`.

**Open design points.**
1. *Who sends it.* **Decided (design review, 2026-11-23):** under a kept principal `fin` sends
   none (the server stamps); otherwise `fin` sends its file cursor when it has one. No cursor,
   no `seenRev`: a script that never reads is rebased as today.
2. *A person's `fin`.* (a) **Recommended: checked like an agent**, through the file cursor: a
   person's script then cannot write over an agent's change it never read. (b) Agents only.
   Owner question 3.
3. *An explicit rev.* **Decided:** `--seen-rev <rev>` (or the variable, per the file-cap note)
   overrides the file cursor for one command, for stateless scripts. Ignored under a kept
   principal.
4. *The refusal.* **Decided:** `fix_for(CHANGED_SINCE_SEEN | MOVED_SINCE_SEEN)`: "`<author>`
   changed it since you last read (details.since); read the branch (fin view) and send the
   edit again"; `SEEN_TOO_OLD`: "read the branch again (fin view)". Lines output prints the
   author, the rev and each change. No automatic retry: the author has to look.
5. *`fin apply` and `fin batch`.* **Decided:** one `seenRev` for the whole tx, as for any
   write; `expect.rev` keeps its own meaning (`headMoved`).

**Review fixes (Codex, 2026-11-23).** They replace point 1 where they differ.
- *Finding 4, holds* (D41 and #303 say every write). **Every `fin` write carries `seenRev`**
  when the server announces `tx.seenRev`: its file cursor with that cursor's generation, else
  (no cursor yet) its own base and the snapshot's generation, an explicitly blind first write
  that is still never remapped. After a commit succeeded the file cursor takes the answer's
  `seenThrough` by the ack rule (the own-records rule, Task 4 point 8; a first write seeds it
  there); a dry run, a refusal and an answer without `seenThrough` write nothing. Under a
  kept principal `fin` sends none (the server stamps). `--seen-rev` needs no generation flag:
  it is checked against the snapshot's.
- **Older servers.** A server without the feature gets no `seenRev`, no `seenGeneration` and
  no `plugin.command.run` `seenRev` (its strict tx check would refuse the unknown field,
  `crates/fin-core/src/strict.rs:24`).
- *Finding 1.* On `MOVED_SINCE_SEEN` whose `since` names only the caller's own author, `fin`
  re-plans at the head once without a read (nothing unseen); any other refusal is shown.
- [x] 8.0 Added cases: `first_write_sends_its_base_and_seeds_after_success`,
  `dry_run_and_refusal_seed_nothing`, `older_server_gets_no_seen_fields` (CLI and
  `fin plugin run`), `own_author_remap_is_replanned_once`, `write_carries_seen_generation`.

*Decided (design judge, 2026-11-25, #690):* `plugin.command.run` gains an optional `seenGeneration`, the generation the payload's `seenRev` was read at; the host passes it to the store in place of the pin's. A person's `fin @<id>` sends its file cursor at the cursor's own generation (no cursor: the snapshot's rev and generation), so the store checks it as a base's: a cursor below every rewind since is judged, one at or above a rewind is `HISTORY_REWOUND {seenRev}`. This replaces the blind run of a stale cursor and closes the rewind race between `fin`'s snapshot and the host's pin. Announced as `plugin.command.seenGeneration`; without it `fin` sends the cursor only at the snapshot's generation, as before. An `agent` or `mcp` invoker's value is ignored.

**Steps.**
- [x] 8.1 Test first, `cli_seen.rs`: `person_write_sends_the_file_cursor`,
  `agent_write_sends_none`, `seen_rev_flag_overrides`, `refusal_names_author_and_change`
  (exit 4, JSON and lines), `after_a_read_the_retry_commits`, `apply_sends_one_seen_rev`;
  `plugin_command.rs`: `person_plugin_run_sends_seen_rev`. Run: fail.
- [x] 8.2 Implement; `fin-core`'s `reasons` gains the three constants if Task 2 kept them
  private.
- [x] 8.3 The guide topic and `fin schema` error examples.
- [x] 8.4 Verify: `cargo test -p fin`, `cargo test -p fin-core`, clippy, `pnpm gates`.
- [x] 8.5 Commit `feat(fin): writes carry seenRev; a refusal names the author and the change
  (D41, #303)`.

- [ ] **Batch 3 review:** Codex review of Tasks 7–8; then a live check with two co-writer
  sessions on one branch (the 7H harness if landed, else by hand): an unseen change refuses,
  a read shows `since`, the retry commits.

---

# Review batch 4: the specs

## Task 9: moved to the D50 plan

**Decided (coordinator, 2026-11-23):** `ClientContext` `branch?`/`rev?` (#319) is Task 2 of
`2026-11-23-arch-client-additions.md`, which lands it after this plan's Tasks 4 and 7 and after
the context's delivery to the provider. The shape agreed there is this plan's: `branch?` a branch
id, `rev?` a non-negative integer, both optional; they state where the client read the ids and
never move the session's read cursor.

## Task 10: specs and issues (#303, #350)

- [x] 10.1 Arch §2 row D15's and D41's "not built" notes, §6.3 (line 211), §6.5 (line 241), §9
  (line 430): "Design (2026-11-23, #303): built", each with one sentence and the pointer to
  sub-project 4 §4.3.
- [x] 10.2 Sub-project 7 §19 table row "arch D41" (line 1197): built, with the task commits.
- [x] 10.3 The corrections of "Spec corrections" below (1–3 and 5 applied; 4 and 6 decided by the owner 2026-11-25, #703, and applied).
- [x] 10.4 #303 and #350 are closed.
- [x] 10.5 The spec changes landed in `6ccd82a69`; the Batch 4 fixes are `docs(specs): D41 as built (#303, #350)` and, after the second review round, `docs(specs): D41 as built, review fixes (#303, #350)`, checked with `node scripts/gates.mjs --fast`.

- [x] **Batch 4 review:** Codex review of the spec text against the code, run 2026-12-01 in two rounds; its findings are applied.

---

## File ownership

| Task | Creates | Edits |
|---|---|---|
| 1 | `crates/fin-core/tests/tx_fields.rs` | `crates/fin-core/src/tx.rs`, `rebase/engine.rs`, `history/*.rs` (literals), every `Tx` literal in `crates/`, generated schema and types |
| 2 | `crates/fin-core/src/rebase/seen.rs`, `crates/fin-core/tests/seen_rev.rs` | `crates/fin-core/src/rebase/mod.rs`, `rebase/engine.rs` (the shared frame helper, `Rebased.own`) |
| 3 | `crates/fin-store/src/branch/seen.rs`, `crates/fin-store/tests/seen_rev.rs` | `crates/fin-store/src/commit.rs`, `branch/mod.rs` (the `mod`), `crates/fin-node/src/journal/ctx.rs` (`seenGeneration`) |
| 4 | `apps/finisherd/src/agent/read-cursors.ts`, `chain/seen.ts`, `control/migrations/agent/0014.ts`, `packages/contracts/src/branch-seen.ts`, two test files | `chain/chain.ts`, `handlers.ts`, `branch-reads.ts`, `control/migrations/agent/index.ts`, `packages/contracts/src/rpc.ts`, `scopes.ts`, `index.test.ts` |
| 5 | — | `plugins/host/command-run.ts`, `command-rpc.ts`, `packages/contracts/src/plugin-commands.ts`, `plugins-commands-server.test.ts` |
| 6 | — | `agent/approvals.ts` (docs), `agent-grants.test.ts`, `agent-approvals.test.ts` |
| 7 | `crates/fin/src/seen.rs`, `crates/fin/tests/cli_seen.rs` | `crates/fin/src/config.rs`, the read commands listed, `main.rs` (the `mod`) |
| 8 | `crates/fin/src/commands/seen_flag.rs` | `crates/fin/src/seen.rs`, `commands/builder.rs`, `plugin_cmd.rs`, `fixes.rs`, `refusal.rs`, `crates/fin-core/src/rebase/conflict.rs`, `cli_seen.rs`, `plugin_command.rs` |
| 9 | — | the four `client-context` files |
| 10 | — | the specs |

## Dependencies

- **Task 1 is part of the schema-9 publication** (review fix): a branch on the
  `arch-d40-schema9` stack, merged with the step to 9 in one merge, under owner question 1(a).
  Tasks 2 and 3 can be written against a local `seen_rev` field on the same stack, but land
  after Task 1.
- **Task 2 can start now** against the integration branch if it takes `seen_rev` as an
  argument rather than a field until Task 1 lands (the interface above reads only `tx.ops` and
  `tx.author`).
- **Tasks 4 and 5 wait for** 7G's `sp7g-f21-plan-reach` (it edits `handlers.ts`,
  `command-rpc.ts`, `command-run.ts`) and for `arch-186-plugin-command-identity`'s follow-ups
  if any reopen `command-run.ts`.
- **Task 7 lands before the switch-on (#634); Task 6 lands after it.** `sp7g-b4-apply` and
  `sp7g-f21-plan-reach` are merged; Task 7 waits for nothing but takes `style.rs` after or before
  `arch-316-presets-copied` by handoff. `fin` calls `branch.seen` only when the server announces
  `tx.seenRev`, so Task 7 is inert until #634 announces it. #634 must not merge while no `fin`
  read can move a cursor. Order: 7, #634 (with the own-records rule, Task 4 point 8), 6, 8.
- Task 9 moved to the D50 plan (additions Task 2).
- 6F/#148, U2 stages 2–3 and D42's #307 are not prerequisites. #307 (per-author rollback)
  reads `seenRev` nowhere.

## Collisions

- **`Tx` literals (Task 1)** touch 95 files across `fin-core`, `fin-store`, `fin-workers`,
  `fin-eval`, `fin-node`, `fin-wasm`, `fin-probe` tests. Every running stream that adds a
  `Tx { .. }` literal breaks at its next merge with a one-line fix (`seen_rev: None`). Land
  Task 1 in one commit, announce it in the handoff, and merge it right after `arch-d40-schema9`
  (which re-blesses the same fixtures). Streams most exposed: 7H (`sp7h-*`, eval replays), L3
  media (`sp6b2-*`, `svg-fonts`, `audio-master`: `fin-workers` tests), S1 store and sync
  (`crates/fin-store/tests/`), MD1.
- **`arch-d40-schema9`**: `crates/fin-core/src/upgrade/`, `strict.rs`, fixtures. Task 1 edits
  `strict.rs` only if its test fails; sequence after it.
- **7G** (`sp7g-f21-plan-reach`, `sp7g-b4-apply`): `apps/finisherd/src/handlers.ts`,
  `plugins/host/command-run.ts`, `command-rpc.ts`; `crates/fin/src/commands/apply.rs`,
  `builder.rs`. Tasks 4, 5, 7, 8 after them.
- **P4 plugins** (`plug-451-artifact-schema`, `arch-313-artifact-kinds`): `crates/fin-plugin-api`
  (features, manifest). Task 5 touches it only for the generated request type; no shared file
  today.
- **AG1 agent safety** (branch unknown): likely `chain/chain.ts`, `agent/approvals.ts`,
  `agent/rpc.ts`. Task 4 adds one call in `chain.ts`, Task 6 edits docs in `approvals.ts`:
  rebase onto AG1 if it lands first.
- **S1 store and sync** (branch unknown): likely `crates/fin-store/src/commit.rs`, `write.rs`,
  `branch/lineage.rs`. Task 3 adds one call in `commit.rs::plan`; coordinate order by handoff.
- **Agent migration number**: 0014 is free today; D42's #307, AG1 or 7E-2 may take it first.
- **Parallel plans** (named as their brief named them; some are on disk under other names at
  the time of writing, such as `2026-11-23-arch-errors.md` and `-arch-client-gates.md`: fix
  the references when they settle). `-arch-errors.md` and `-arch-fin-commands.md` (D51, D54): owns the catalogue and the
  command registry row; this plan supplies `CONFLICT`'s new reasons (`CHANGED_SINCE_SEEN`,
  `MOVED_SINCE_SEEN`, `SEEN_TOO_OLD`), `details.seen: SeenWindow`, `Conflict.details.since:
  Since`, and `BASE_REV_AHEAD {field: "seenRev"}`; both touch `crates/fin/src/output_codes.rs`
  and `registry.rs` (this plan reads them only). `-arch-registries.md` (XCUT-8): the RPC list,
  scope rows and handler table Task 4 adds one row to; if it lands first, `branch.seen` is
  registered in its per-feature module. `-arch-client-gates.md` and `-arch-client-additions.md` (D49, D50): pending ops must define
  what the WASM core sends as `seenRev` and how it rebases on this refusal; it sends the
  `ClientContext` fields of Task 9. `-arch-subject.md` (D53, D44): the cursor is keyed by the
  stamped author; if a `subject` changes what an author string is, the key follows
  `stampedAuthor`, and a person's undo of an agent's work is another author's record to that
  agent (judged). `-arch-job-inputs.md` and `-arch-store-seam.md`, `-arch-vocabularies.md`: no shared file.
- W1, M1, P3b: no shared file found (`git diff --name-only` against the integration branch).

## Spec corrections

1. Sub-project 7 §11.2 (line 923): "7G builds this side … Design: where `fin` keeps a
   session's `seenRev` between processes, and the conflict's details, in the 7G plan." The 7G
   plan (`2026-11-17-sub-project-7g-workspace-and-full-fin.md`) has no such task. Proposed:
   "Built by the arch D41 plan (`2026-11-23-arch-seen-rev.md`, Tasks 7–8); the cursor of an
   agent session is kept by the server (§5.5)."
2. Plugins-first-class §3.2 (line 196): "Design: how `seenRev` reaches `plugin.command.run`, in
   the 7G plan." Proposed: "… in the arch D41 plan (Task 5): the host reads the invoker's
   cursor; no payload field for agents."
3. Sub-project 7 §5.5 (line 367): "a write carries only `baseRev` … (`crates/fin/src/backend.rs`)".
   The base is set in `crates/fin/src/commands/builder.rs` (`Builder::tx`); `backend.rs` only
   sends the tx. Proposed: cite both.
4. Arch §2 row D41 and sub-project 4 §4.3: "the rev its author last read" does not say per
   what. Proposed addition: "per branch". *Decided (owner, 2026-11-25, #703):* a watermark per
   author and branch, "the rev through which its author has seen every other author's record";
   #688 decides which reads move it (sub-project 7 §11.2, part 7b). Applied.
5. Sub-project 7 §11.2 lists `fin context` among the reads that return a rev. Under Task 7
   point 1 it answers the head's rev but is not a read that moves the cursor. Proposed: "every
   read returns its rev; the reads that show project state move the cursor".
6. Arch D41 and sub-project 4 §4.3 say "every write carries `seenRev`". As built: against a server
   that announces `tx.seenRev`, every write **an author plans from a read** (`tx.commit`, a plugin
   command's commit). A record the server plans carries none: a system author's (hash fill,
   relink), a job's result (reprobe, the matte, authored as the caller), and a history record
   (undo, redo, merge, cherry-pick, revert), which sub-project 4 §4.4's and §4.5's planners rebase
   over every record since their frame, whoever wrote it (§4.3's rules). **Stated residual:** an
   undo, redo, cherry-pick, merge or revert, and a reprobe or matte result, meets another author's
   unseen change under the rebase's rules (same edge, same parameter, removal), not the entity
   rule. *Decided (owner, 2026-11-25, #703):* accepted as a rule, not a gap: the server-planned
   kinds are a closed, kernel-only list, and a plugin command's commit always carries the
   invoking agent's `seenRev`. Applied; #746 fixed the own-record gap (P1–P3), and #760 refined own-copy handling.

## Owner questions

**Decided (owner, 2026-11-23; D1 questions 1, 6–8):** 1. Option 1: `Tx.seenRev` rides the breaking 8 → 9 step (Task 1 on one rider branch with the subject plan's Task 6, stacked on `arch-d40-schema9` before its Task 8). 2. Option 1, the entity rule. 3. Option 1: a person's `fin` is checked too, through the cursor in `fin-config.json` and `--seen-rev`. 4. Option 1: an approval covers the ops as the card showed them; a retry is refused, not remapped.

1. **Which schema step carries `seenRev`?**
   1. Ride schema 9: land Task 1 on the schema-9 stack, merged with the 8 → 9 step as one
      publication (review fix: "right after" leaves 9 readers that drop the field silently).
   2. Its own additive step, numbered together with the subject and vocabularies plans.
   3. Land at 8 now, as `via` did.
   *Recommend 1:* no step of its own and no reader that has to ignore it; under 2 a reader at 9
   turns the branch partial and read-only for a field apply never reads.
2. **How strict is the entity rule?**
   1. Entity level: refused when another author changed the entity ours changes, in any way.
   2. The rebase's rules over the longer window: only the same edge or parameter, or a removal.
   *Recommend 1:* it is D41's "anything in its footprint changed"; the cost of a false refusal
   is one read, the cost of a miss is a silent overwrite.
3. **Is a person's `fin` checked too?**
   1. Yes, through a cursor in `fin-config.json` and `--seen-rev`.
   2. No, agents and MCP clients only.
   *Recommend 1:* a script overwriting an agent's unseen change is the same loss; a script that
   never reads has no cursor and is unaffected.
4. **What does an approval cover?**
   1. The ops as the card showed them, committed unmapped or refused; no base on the card.
   2. A timeline effect: record the card's base and void the grant once anything on the touched
      tracks changed since, even after the agent read it.
   *Recommend 1:* the card shows ops, not state (#304); 2 brings back the re-asking under
   co-writers that #304 removed.

## Not verified while planning

- Whether `media.look` and `media.listen` already return the rev they read (Task 7.2 checks).
- Whether an MCP credential's `fin` reads `fin-config.json` today (`agent_session::session_id`
  is `None` for it); under Task 4 point 2 the server keeps its cursor either way.
- That no build at schema 8 or 9 has been released (owner question 1 depends on it).
- The contents of the plans drafted in parallel (named above by file only) and the branch
  names of AG1, MD1 and S1.
- `crates/fin-node`'s error pass-through of new `details` keys (Task 3 checks).

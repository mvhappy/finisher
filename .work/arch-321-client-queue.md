# arch-321-client-queue — handoff

## Goal
Arch D50 plan Task 5 (#840, #321): `PendingQueue` (packages/preview/src/session/pending.ts) over the
wasm core's pending txs; `PreviewSession` hooks (kept handle on a lost stream); generated wire types;
harness `pending` step (hash + drawn halves).

## Status
- Queue, session hooks, fakes, catalogue code `PENDING_DROPPED`, generated `Pending*` types: committed.
- Unit tests, all green: pending.test.ts (25: one_in_flight, settles_on_stream_not_on_answer,
  refusal_rejects_and_sends_next, transport_error_resends_same_tx_id, resnapshot_resolves_acknowledged,
  lost_stream_resubscribes_and_rebases_queue, forced_resnapshot_drops_queued, rewind_drops_queued,
  listener_error_does_not_stop_queue, record_before_answer, answer_before_record,
  reply_lost_before_commit_resends_and_commits_once, reply_lost_after_commit_resend_answers_same_record,
  own_record_after_failed_prediction_settles, same_generation_ripple_is_mapped_not_retargeted,
  changed_generation_lost_ack_rejects, partial_mid_queue_drops_queued_keeps_applying,
  transport_codes_resend_others_refuse, reopen_resends_at_once, carried_holds_new_edits_behind_it,
  unknown_event_type_is_skipped, refused_propose_queues_nothing, edits_and_drags_redraw_not_send,
  catalogue codes); snapshot.test.ts +3 (rev_unavailable_resnapshots,
  rev_unavailable_from_snapshot_is_final, base_rev_ahead_resnapshots_only_a_kept_handle).
- Full `pnpm --filter @finisher/preview test` green (231 passed, 1 skipped); 3 tsc configs clean;
  `pnpm regen` fixpoint; `cargo test -p fin-errors` green; `cargo test -p fin-wasm` green (stopped
  before clippy); wasm main 12556356 B (budget 12582912).
- Harness `pending` step written and committed, NEVER RUN: the old machine had no GPU adapter
  (`GPU_UNAVAILABLE noAdapter` at the edit step's `fin media proxy`, before `pending`).

## Next step
- Run `pnpm --filter @finisher/preview harness client-path` on a machine with Vulkan/lavapipe
  (README's prerequisites: wasm, preview build, release fin, fin-node, make_fixture); fix the step.
- Then `cargo clippy -p fin-wasm --all-targets -D warnings`, also `--no-default-features --features
  schema`, `-p fin-store --examples`, wasm32; `pnpm check:crate-age`; `node scripts/gates.mjs`.
- Then tick plan Task 5 steps 5.1–5.4 and add an "As built" note.

## Decisions (recorded in plan Task 5, "Decided (Fable judge, 2026-11-27)")
- PENDING_DROPPED {reason: resync|historyChanged|withdrawn, cause?} (class conflict) for queued only;
  carried tx answered on another generation → HISTORY_REWOUND {reason: GENERATION}.
- Lag resubscribes on kept handle; REV_UNAVAILABLE re-snapshots from stream only (`revUnavailable`),
  BASE_REV_AHEAD on a kept handle's resubscribe.
- Transport: no code, SERVER_TIMEOUT, ENGINE_CLOSED, ENGINE_BUSY, unknown+unavailable; backoff 250 ms→5 s,
  reopen resends at once. Carried tx tracked in TS (state `carried`), keeps the in-flight slot.
- Mine: `withdrawn` reason; `speculative` SessionEvent (player redraws); PendingHandle in pending.ts
  instead of optional SessionHandle members; `schemars` behind fin-wasm feature `schema`, exported via
  fin-store's export_schema (dev-dep); harness step after `frame`, reuses the edit step's mount.

## Blockers/questions
- None.

## Last verification
- 2026-11-27: preview unit suite, tsc x3, regen fixpoint, fin-errors, fin-wasm tests green; harness not run.

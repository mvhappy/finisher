# arch-321-client-queue — handoff

## Goal
Arch D50 plan Task 5 (#840, #321): `PendingQueue` over the wasm core's pending txs, `PreviewSession`
hooks, generated wire types, harness `pending` step. Decisions: plan Task 5 "Decided (Fable judge,
2026-11-27)" and its "As built" note.

## Status
- Implementation, unit tests and spec text committed; merged sp4c-edit-breadth.
- Review (3 blockers, 9 optional) fixed in the branch; item 1 by Fable ruling 6 (tx.get judges a
  carried tx across a rewind; recorded in plan Task 5 and media §12).
- Harness `client-path` passes in chromium, electron, electron-open-codecs (pending step rebases a
  queued edit over a foreign commit).

## Next step
- Re-review, then merge into sp4c-edit-breadth (push to home first: Gitea unreachable so far).

## Blockers/questions
- Gitea (git.home.olhapi.com) does not resolve from this machine.

## Last verification
- 2026-11-27 after the review fixes: preview suite 269/269, tsc x3, clippy x6, cargo test fin-wasm,
  fin-errors, fin-store integration_rewind, regen fixpoint, harness client-path 3/3; gates below.

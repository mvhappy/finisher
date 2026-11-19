# sp6d-batchf: 6D Batch F (Tasks 22–24) assembly

## Goal
Land Tasks 22–24 and Task 24c on the 6D integration line, with the landing review's fixes,
the template-at-look BLAKE3 binding (Task 24c review S1) and a green full set.

## Status
- Merges done in b8cbee63 (t23b-r, t24c-r, sp4c-edit-breadth).
- Fixed: B1 (library declarations moved to library.d.ts), S1 (one deadline from the budget
  table; fin holds a tx.commit adding a template), S2 (lstat + O_NONBLOCK regular-file hash),
  template bytes bound to their verdict at look (in/template-checks.json, caches by BLAKE3),
  the check result's blake3 compared with the key, rpc.ts doc; template gate fix-string.
- Plan Batch F ticked; Decision 29 and spec §11.1–11.2 amended.
- Re-check review: ensure backs off on every no-pass exit; otherBytes not retryable
  (caveat in Decision 29); the gate stops at a spent deadline.

## Next step
- Coordinator lands the branch (merge commit deletes this file).

## Blockers/questions
- None.

## Last verification
- Full set green: fmt, clippy, cargo test --workspace (5244 passed) and gates (40) on
  dedc2312; pnpm test (5193 passed), e2e (13 PASS), sandbox:suite (61 passed) on 27faf0f3
  (that diff is one TS fix-string); gates again on f8abfee7. GPU via the local lavapipe ICD.

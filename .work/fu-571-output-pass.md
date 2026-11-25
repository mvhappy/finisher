# fu-571-output-pass

## Goal
#571 owner decision (2026-11-24): one pre-release breaking pass over fin's and the RPCs' output
shapes (items 1, 3, 4, 5, 7, 18–31) with the output conventions as a check; the allow-list ends
with only the rpc-scoped sessionId/child of stored agent records.

## Status
- Checker: allow-list entries need a scope; a stale entry fails (OUTPUT_EXCEPTION_STALE).
- RPC side done (contracts encodeKeys/transforms, fin-store and fin-plugin-api serde renames):
  rpc findings are only sessionId/child.
- fin crate side of the last renames (scalar-or-list lists, *Id refs, review/installed/
  sessionInfo/branchInfo/folder/budgets/steps) in progress; then fin-outputs regen and the
  fin-scoped allow-list entries go.
- Arch spec D39 as-built note (§9 rule 12) and agent spec §11.2 written.

## Next step
- Finish the fin side; `pnpm regen`; empty the fin entries; run the verification set.

## Blockers/questions
- none

## Last verification
- tsc clean: apps/finisherd, packages/contracts, packages/preview.
- rpc conventions: only the two kept sessionId/child findings.

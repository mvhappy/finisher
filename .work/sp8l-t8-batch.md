# sp8l-t8-batch (#941 8L T8 + the 8L receipt-url audit fix)

## Goal
One land entry: 8L Task 8 (file commands for agents, modes, diagnostics) and the audit fix (publish receipt url https only, array/plain-object receipts, unchecked plugin answers kept out of job views). Stacked on sp8l-t7-file-rpc (#940).

## Status
- T8 implemented (Neon), not yet independently reviewed.
- Receipt fix and its review round 1 done; round 2 re-check pending.

## Next step
- Combined verification: cargo test fin-core, fin-plugin-api; vitest targeted files; full gates; on the branch merged with integration after #940 lands.
- Independent review of the combined diff (T8 included), fix findings, then `land submit --lane d --task 941`.

## Blockers/questions
- #940 must land first.

## Last verification
- fin-plugin-api 439/439, clippy clean; plugin-sdk file-command 10/10, tsc clean; finisherd tsc clean; plugin-file-kind on_output_checks passes.

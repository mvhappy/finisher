# p3-497-plugin-tmp

## Goal
#497: a retired plugin key's temp that Windows still holds is retried, then left for the next sweep, never throwing.

## Status
- keys.ts removeKeyTmp (rmSync with maxRetries) used by both drain paths; the start sweep retries too.

## Next step
- Windows vitest; review; land; close #497.

## Blockers/questions
- None.

## Last verification
- None yet.

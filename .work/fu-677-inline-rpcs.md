# fu-677-inline-rpcs

## Goal
#677: drop the empty `INLINE_RPCS` from contracts now that d51 has landed.

## Status
- Removed from `rpc.ts` and from `index.test.ts`; "every RPC tag is defined once" uses `FEATURE_RPCS` alone.
- No other user (scripts, generators). The arch-registries plan's 4e note still names it: left, because home/md1-226-land adds that file whole (add/add conflict); update it after md1-226 lands.

## Next step
Review and merge into sp4c-edit-breadth; close #677 citing the merge.

## Blockers/questions
None.

## Last verification
contracts vitest 203 passed; tsc -p packages/contracts clean; pnpm gates all 57 passed.

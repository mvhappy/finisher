# l4-542-543-chain-paths

## Goal
- #542: library.add adds exactly the root the chain checked (fin-node mismatch refused).
- #543: every chain resolver canonicalises in UTF-8 form; no UTF-8 spelling is INVALID_REQUEST notUtf8.

## Status
- Both fixes and tests committed; coordinator reviews and lands into sp4c-edit-breadth.

## Next step
- Run the affected vitest files once the fin-node test build is done; fix fallout.

## Blockers/questions
- None.

## Last verification
- `pnpm exec tsc -p apps/finisherd/tsconfig.json --noEmit`: clean (src + test).

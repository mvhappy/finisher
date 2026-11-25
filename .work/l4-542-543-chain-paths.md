# l4-542-543-chain-paths

## Goal
- #542: library.add adds exactly the root the chain checked (fin-node mismatch refused, by default).
- #543: every chain path is read as bytes; no UTF-8 spelling is inside no root, notUtf8 only after reach.

## Status
- Fixes, review rounds 1 and 2 and tests done; awaiting coordinator review/landing.

## Next step
- Coordinator review; then merge into sp4c-edit-breadth (this file goes with the merge commit).

## Blockers/questions
- Windows/macOS unverified: Node realpath vs fin-node canonicalize assumed equal there (8.3 names, UNC); tests use realpathSync.native.

## Last verification
- tsc -p apps/finisherd/tsconfig.json --noEmit: clean.
- vitest chain-not-utf8, chain, test/library/, asset-place, agent-reach, device-roots: 29 files, 311 passed.
- Round-2 tests (workspace link, open by id) fail on the previous resolve.ts, pass with the fix.

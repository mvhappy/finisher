# l4-542-543-chain-paths

## Goal
- #542: library.add adds exactly the root the chain checked (fin-node mismatch refused, by default).
- #543: every chain path is read as bytes; no UTF-8 spelling is inside no root, notUtf8 only after reach.

## Status
- Fixes, review round 1 (2 blockers, 3 optional) and tests done; awaiting coordinator review/landing.

## Next step
- Coordinator review; then merge into sp4c-edit-breadth (this file goes with the merge commit).

## Blockers/questions
- Windows/macOS unverified: Node realpath vs fin-node canonicalize assumed equal there (8.3 names, UNC); tests use realpathSync.native.

## Last verification
- tsc -p apps/finisherd/tsconfig.json --noEmit: clean.
- vitest chain*, chain-not-utf8, media-folder-map, media-roots, device-roots, test/library/: 31 files, 323 passed.
- vitest asset-place, media-render-rpc/-preflight, agent-reach, agent-path-probe, asset-probe, project-list, open-share: 8 files, 118 passed.
- Reopen-by-id test fails on the old lossy check, passes with the fix.

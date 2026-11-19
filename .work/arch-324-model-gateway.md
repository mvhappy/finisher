# arch-324-model-gateway (#324, arch D52)

## Goal
`ModelGateway` as an interface with the local implementation behind it; image tool results
(frames from `fin look`) for the built-in loop. Plan: docs/superpowers/plans/2026-11-19-arch-identity-gateway.md, Task D52.

## Status
- Design decided (Fable), no owner question. Steps 1-6 implemented; specs updated; follow-ups #329-#333 filed.
- Parked files touched (smallest additive edits): apps/finisherd/test/agent-rollback.test.ts (u2-s1: one import, `client:` -> `gateway:`); crates/fin-node/src/lib.rs (one `mod read_beneath;`); packages/fin-node/index.js and index.d.ts (one `export * from "./beneath.js"` each, at the end).
- Codex review rounds 1-4 fixed; round 5: no blockers. #335 resolved by readBeneath: close it with #324.

## Next step
Land.

## Blockers/questions
None.

## Last verification
- Full set at the reviewed head: cargo test --workspace (599 suites ok), pnpm test (5456 passed), node scripts/gates.mjs (41/41), pnpm e2e (exit 0).
- After merging sp4c-edit-breadth (2e20a1687): tsc, fin-node builds, cargo test -p fin-probe -p fin-node, vitest agent-/secrets/fin-node (3016 passed), gates (42/42).

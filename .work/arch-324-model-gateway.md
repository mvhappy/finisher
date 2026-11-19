# arch-324-model-gateway (#324, arch D52)

## Goal
`ModelGateway` as an interface with the local implementation behind it; image tool results
(frames from `fin look`) for the built-in loop. Plan: docs/superpowers/plans/2026-11-19-arch-identity-gateway.md, Task D52.

## Status
- Design decided (Fable), no owner question. Steps 1-6 implemented; specs updated; follow-ups #329-#333 filed.
- Parked files touched (smallest additive edits): apps/finisherd/test/agent-rollback.test.ts (u2-s1: one import, `client:` -> `gateway:`); crates/fin-node/src/lib.rs (one `mod read_beneath;`); packages/fin-node/index.js and index.d.ts (one `export * from "./beneath.js"` each, at the end).
- Codex review rounds 1-4 fixed; round 5: no blockers. #335 resolved by readBeneath: close it with #324.

## Next step
Full verification set (running); land.

## Blockers/questions
None.

## Last verification
- tsc -p apps/finisherd: clean.
- vitest apps/finisherd/test/agent- + secrets: 2616 passed, 1 failed (agent-codex-probe: needs the fake-codex debug binary built first; unrelated).

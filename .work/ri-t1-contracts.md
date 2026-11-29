# ri-t1-contracts: remote ingest Task 1, contracts, codes, scope, settings (#952, lane l3)

## Goal
Plan `docs/superpowers/plans/2026-11-28-remote-ingest.md` Task 1 (Batch A): `ingest.*` RPC
schemas and RULES, protocol constants, fin-errors `ingest` codes, scope `project.ingest`,
`server.ingest` setting, tests.

## Plan tasks
- [ ] T1 contracts, codes, scope, settings (#952, l3, this branch)
- [ ] T2 staging file and resumable hash (#953)
- [ ] T3 placement beneath the project root (#954)
- [ ] T4 session store (#955)
- [ ] T5-T8 Batch B (#956-#959); T9-T11 Batch C (#960-#962); T12 Batch D (#963)

## Status
- Review fixes in: `only: "pairedDevices"` on all five rules; `UNBUILT_RPCS` kept out of `server.hello` capabilities (Task 5 deletes it); placed result checked (project `sources/`, absolute path, `fp2:`); tmp fixture path; plan names the tagged begin answer.

## Next step
- Re-review, then `land submit --lane l3 --task 952`.

## Blockers/questions
- None.

## Last verification
- `pnpm regen` twice: no change. vitest contracts ingest/principal-is/scopes/output-conventions 48 pass; finisherd test/ingest (rules, settings), handlers-assembly pass; chain 44/45: `mayCall_agrees_with_the_chain` hits its 5 s timeout with other files in parallel on this loaded host, passes alone (3.8-4.1 s; base 3.6-3.9 s).
- tsc finisherd and contracts clean. `node scripts/gates.mjs --fast` 58/60: `check-native-deps` and the fin-node/fin-media clippy step need the codec submodules, not in this worktree (no Rust or native change).

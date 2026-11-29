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
- Task 1 implemented and committed; targeted checks green (see below). Awaiting review and `--task 952` land.

## Next step
- Coordinator: review; decide the open points in the report (device-only rule, stub handlers vs capabilities); land with `--task 952`.

## Blockers/questions
- None.

## Last verification
- cargo test -p fin-errors 24 pass, clippy -D warnings clean; vitest contracts + finisherd ingest/device-roots/remote-listener green; finisherd tsc clean; lite node gates (see report).

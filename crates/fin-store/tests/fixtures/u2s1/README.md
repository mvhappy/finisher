# u2s1 fixture

A project written by the store before U2 stage 2 (#215, plan
`docs/superpowers/plans/2026-11-25-u2-stage2-branch-logs.md` Task 0): `branch` and `branchSet`
records on the parent's log, segment formats 2 and 3, project file 2, database version 12. Stage
2 moves those records to the branch's own log; this folder keeps the old layout's bytes so the
stage can prove that such a folder still imports and verifies, and (Task 10) opens read-only
`OLD_LAYOUT` with its state intact.

Contents: `folder/` (`finisher.project.json`, `.finisher/segments/` for `main`, `br1`, `br2`,
`br3`, `.finisher/devices/` with the two writers' claims), `project.fdb` (database version 12,
WAL checkpointed, single file), `expected.json` (`{branches: {<id>: {rev, project}},
branchIndex, quarantine, dropped, verify}`: `Store::snapshot` per branch,
`Store::branches(true)`, the current quarantine rows, `Store::dropped("main")` and
`Store::verify()`).

## How it was made

`write_u2s1_fixture` in `tests/fixtures_u2s1.rs` (ignored; run with `FIN_U2S1_WRITE=1 cargo
test -p fin-store --test all -- --ignored fixtures_u2s1::write`) on the checkout that added it,
before any stage 2 change. Never rerun it on a later checkout: it would write the new layout.

1. Server A (epoch 1) creates the project: an asset, an insert on `main`; `feature` (`br1`) with
   two inserts and a grandchild `sub` (`br2`) with one; `feature` renamed `feature-renamed`;
   `old` (`br3`) with one insert, then archived; a `drop` on `main` of `br1`'s first insert.
   All authored by `fixture` with deterministic tx ids (`01JCU2S1…`).
2. A pauses, B takes over (epoch 2). A, stale, writes one more insert on `main`; the follower F
   applies it, then B's own insert at the same seq arrives and F sets A's aside (`SUPERSEDED`,
   an import-made quarantine row). F's database is the fixture's.
3. Scrub: only the project file, `segments/` and `devices/` were copied. On the database:
   `DELETE FROM meta WHERE key IN ('projectDir','serverIds','createKey'); DELETE FROM
   lease_state; VACUUM;` then a TRUNCATE checkpoint.
4. Leak check: no host name, user name or local path in any file (including `strings
   project.fdb`). Segment headers hold only random `writerId` ULIDs; claims hold device hashes.

Open it with `OpenOptions { relocate: true, .. }` (`fixture_u2s1` in the test).

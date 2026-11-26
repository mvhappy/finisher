# u2s2 fixture

A project written by the store before U2 stage 3 (#216, plan
`docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md` Task 0): per-branch logs
(`segments/<branch>/`), project file 3, database version 13, and the project lease directly in
`.finisher/` (`lease.json`, `lease.claim-*`, `lease.probe-*`). Stage 3 moves the lease to
`.finisher/leases/` per branch (project file 4, database 14); this folder keeps the stage-2
layout's bytes so the stage can prove that such a folder opens (Task 13: read-only
`OLD_LAYOUT`) with its state intact. Until Task 13 it opens writable.

Contents: `folder/` (`finisher.project.json`, `.finisher/segments/` for `main` and five
branches, `.finisher/devices/` with the two writers' claims, a **released** `lease.json` at
epoch 2, its `lease.claim-00000002` and the servers' probe files), `project.fdb` (database
version 13, WAL checkpointed, single file), `expected.json` (`{branches: {<id>: {rev,
project}}, branchIndex, quarantine, dropped, verify}`: `Store::snapshot` per branch,
`Store::branches(true)`, the current quarantine rows, `Store::dropped("main")` and
`Store::verify()`). Read-only reasons depend on who holds the lease, so the test checks them
itself: only `handed` has one (`REMOTE_OWNER`).

## How it was made

`write_u2s2_fixture` in `tests/fixtures_u2s2.rs` (ignored; run with `FIN_U2S2_WRITE=1 cargo
test -p fin-store --features test-hooks --test fixtures_u2s2 -- --ignored write`) on the
checkout that added it, before any stage 3 change. Never rerun it on a later checkout: it would
write the new layout.

1. Server A (epoch 1) creates the project: an asset, an insert on `main`; `feature` (`br1`) with
   two inserts and a grandchild `sub` (`br2`) with one; `feature` renamed `feature-renamed`;
   `old` (`br3`) with one insert, then archived; a `drop` on `main` of `br1`'s first insert;
   `handed` (`br4`) with one insert, then transferred to a device no server has
   (`append_link_for_test`: a foreign appender). All authored by `fixture` with deterministic
   tx ids (`01JCU2S2…`).
2. A pauses, B takes over (epoch 2). A, stale, writes one more insert on `main` and forks
   `lost` (`br5`) from it with one insert; the follower F applies them, then B's own insert at
   the same seq arrives and F sets A's aside (`SUPERSEDED`) and orphans `lost` (`ORPHANED`, two
   rows: its `branch` record and its insert). After F's last poll B closes cleanly, releasing
   `lease.json`. F's database is the fixture's.
3. Scrub: the project file and the whole `.finisher/` were copied; `lease.json`'s `holder`
   (machine name) is rewritten to `fixture (finisher 0.0.0)` through the record codec (CRC
   kept). On the database: `DELETE FROM meta WHERE key IN ('projectDir','serverIds',
   'createKey'); DELETE FROM lease_state; VACUUM;` then a TRUNCATE checkpoint.
4. Leak check: no host name, user name or local path in any file (including `strings
   project.fdb`). Segment headers hold only random `writerId` ULIDs; claims hold device hashes;
   the lease record, claim and probe names hold random server-id ULIDs.

Open it with `OpenOptions { relocate: true, .. }` (`fixture_u2s2` in the test).

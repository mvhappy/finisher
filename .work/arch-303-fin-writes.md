# arch-303-fin-writes

**Goal:** plan `2026-11-23-arch-seen-rev.md` Task 8 (#303, arch D41): every person-`fin` write
sends `seenRev` + `seenGeneration`; a refusal names who changed what.

**Status:** implemented (fin: `seen_write.rs`, `commands/seen_flag.rs`, builder, backend payload,
plugin run, fixes; finisherd: `tx.commit` takes `seenGeneration`; guide topic v3). Fake-server
tests `cli_seen_write.rs` pass; live tests and full verification pending.

**Next step:**
- Run `FIN_REQUIRE_SERVER=1 cargo test -p fin`, fin-core, clippy, finisherd `tx-seen-person`,
  `node scripts/gates.mjs`.

**Blockers/questions:**
- `fin schema` has no error examples to update (the plan's 8.3 names them).
- `fin @<id>` runs take no `--seen-rev` (only the file cursor or a blind head).

**Last verification:** `cargo test -p fin --bins` 332 ok; `--test cli_seen_write` 11 ok.

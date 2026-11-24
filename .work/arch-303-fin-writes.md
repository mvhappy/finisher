# arch-303-fin-writes

**Goal:** plan `2026-11-23-arch-seen-rev.md` Task 8 (#303, arch D41): every person-`fin` write
sends `seenRev` + `seenGeneration`; a refusal names who changed what.

**Status:** implemented and verified; awaiting the Batch 3 review (Codex) and merge into
`sp4c-edit-breadth`.

**Next step:**
- Review; then merge (the merge commit deletes this file).

**Blockers/questions (decided by the plan's principles, for the reviewer):**
- A file cursor read before `fin project rebuild` is sent at its own generation, so the next
  write is `HISTORY_REWOUND` (REBUILT) until the person reads again (refuses more, never less).
- `fin @<id>` runs take no `--seen-rev`; they send the file cursor when read at the branch's
  generation now, else the head fin sees (blind). Costs one `snapshot.get` per person run.
- A `--seen-rev` write leaves the file cursor alone (no `seenThrough` advance).
- `fin schema` has no error examples to update (plan 8.3 names them); the guide topic is done.
- Live plugin judgment of a person's `seenRev` is covered by the fake test and finisherd's
  `plugins-commands-seen`, not a new `plugin_command.rs` case.

**Last verification:** `FIN_REQUIRE_SERVER=1 cargo test -p fin` ok (1 failure fixed and
re-run); fin-core 1441 ok; clippy fin+fin-core clean; `node scripts/gates.mjs` 55 passed.

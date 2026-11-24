# arch-303-fin-writes

**Goal:** plan `2026-11-23-arch-seen-rev.md` Task 8 (#303, arch D41): every person-`fin` write
sends `seenRev` + `seenGeneration`; a refusal names who changed what.

**Status:** implemented; reviews (Opus, Fable) addressed, integration merged; awaiting merge
into `sp4c-edit-breadth`.

**Next step:**
- Merge (the merge commit deletes this file; the open items below go to #690).

**Blockers/questions (decided by the plan's principles, for the reviewer):**
- A file cursor read before `fin project rebuild` (or a rewind below it) is kept and sent at its
  own generation: the write is `HISTORY_REWOUND` with a fix naming `fin view`/`fin status` until
  the person reads; never dropped for a blind write (refuses more, never less).
- `fin @<id>` runs take no `--seen-rev`; they send the file cursor when read at the branch's
  generation now, else the head fin sees (blind). Costs one `snapshot.get` per person run.
- A `--seen-rev` write leaves the file cursor alone (no `seenThrough` advance).
- `fin schema` has no error examples to update (plan 8.3 names them); the guide topic is done.

**Open items (to #690 at merge):**
- The file cursor is not keyed by `$FIN_AUTHOR`: on one config, author B's own records are not
  judged for author A (B's write moves the shared cursor); no third author can be skipped.
- Untested: the host judging a blind `snap.rev`; the rewind race between fin's snapshot and the
  host's pin (needs `seenGeneration` in `plugin.command.run`).

**Last verification:** `FIN_REQUIRE_SERVER=1 cargo test -p fin --test cli_seen_write --test
cli_seen_live --test plugin_command --test cli_output_schema` 38 ok; clippy fin clean;
`node scripts/gates.mjs` 54 of 55 (check-typecheck: #696, base).

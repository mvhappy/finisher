# arch-303-fin-reads

## Goal
Plan `2026-11-23-arch-seen-rev.md` Task 7 part 7a (#303, arch D41): the reads of `view`,
`status`, `track|asset|bin|effect ls`, `style ls` and `eval frame|audio` answer their rev,
ask `branch.seen` and acknowledge after the answer is written (kept principal: RPC ack; a
person: the `fin-config.json` cursor `{rev, generation}`). Only when the server announces
`tx.seenRev` (#634 adds it; lands after 7a).

## Status
- 7a built: `seen.rs`, config cursor, call sites, `since` declared (`read_output_of`),
  `fin-outputs.json` regenerated, guide topic `reading-a-timeline` v2, spec sp7 §11.2.

## Next step
- Verify (cli_seen, `cargo test -p fin` with server, clippy, gates); merge
  `home/sp4c-edit-breadth` again before the final run (re-apply the style.rs line if
  `arch-316-presets-copied` landed).
- 7b (own branch, after `fu-571-output-pass` lands): `look`, `listen` (both answer `rev`),
  `log`, `fonts ls`; move them from `LATER` (`seen_tests.rs`) into `SEES`, add them to
  `READS` in `cli_seen.rs`, and to `read_output_of` rows.

## Blockers/questions
- Design calls (plan silent): `since` keys renamed `fromRev`/`throughRev`/`othersTotal`
  (`from`/`more` already have other types in fin's outputs, #571 one-type-per-key); a
  person's own records are filtered from `since` (`auth.whoami`); `backend.rs` gained
  `has_feature` (plan said not edited); ack goes from `output::ok` after a successful write.

## Last verification
- `cargo test -p fin --test cli_seen`: 16 passed (before the rewind case: 15).

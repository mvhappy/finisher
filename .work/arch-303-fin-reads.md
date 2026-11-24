# arch-303-fin-reads

## Goal
Plan `2026-11-23-arch-seen-rev.md` Task 7 part 7a (#303, arch D41): the reads of `view`,
`status`, `track|asset|bin|effect ls`, `style ls` and `eval frame|audio` answer their rev,
ask `branch.seen` and acknowledge after the answer is written (kept principal: RPC ack; a
person: the `fin-config.json` cursor `{rev, generation}`). Only when the server announces
`tx.seenRev` (#634 adds it; lands after 7a).

## Status
- In progress: tests first (`crates/fin/tests/cli_seen.rs`).

## Next step
- 7a: implement `seen.rs`, config cursor, call sites, declared outputs; regen; verify.
- 7b (own branch, after `fu-571-output-pass` lands): `look`, `listen` (both answer `rev`),
  `log`, `fonts ls`; add them to `SEES` and drop the 7b list in `seen.rs`'s drift test.

## Blockers/questions

## Last verification

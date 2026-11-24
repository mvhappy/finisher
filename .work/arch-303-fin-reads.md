# arch-303-fin-reads

## Goal
Plan `2026-11-23-arch-seen-rev.md` Task 7 part 7a (#303, arch D41): the reads of `view`,
`status`, `track|asset|bin|effect ls`, `style ls` and `eval frame|audio` answer their rev,
ask `branch.seen` and acknowledge after the answer is written (kept principal: RPC ack; a
person: the `fin-config.json` cursor `{rev, generation}`). Only when the server announces
`tx.seenRev` (#634 adds it; lands after 7a).

## Status
- 7a built and verified: `seen.rs`, config cursor, call sites, `since` declared (`read_output_of`),
  `fin-outputs.json` regenerated, guide topic `reading-a-timeline` v2, spec sp7 §11.2.

## Next step
- Re-review of 7a's review fixes (B1, B2, should-fix 1-4); then #634 may land.
- 7b (own branch, after `fu-571-output-pass` lands): `look`, `listen` (both answer `rev`),
  `log`, `fonts ls`; move them from `LATER` (`seen_tests.rs`) into `SEES`, add them to
  `READS` in `cli_seen.rs`, and to `read_output_of` rows.

## Blockers/questions
- Open (review optional): a person's read costs one extra `branch.list` (branch id for the
  file cursor, `seen.rs` `ask`); `status` already fetches it, the others do not.
- 7b: `with_read_keys`' `anyOf`/`oneOf` branch is exercised by no 7a read (all are plain
  objects); `look`/`listen` are unions, so 7b's tests cover it.
- Design calls (plan silent): `since` keys renamed `fromRev`/`throughRev`/`othersTotal`
  (`from`/`more` already have other types in fin's outputs, #571 one-type-per-key); a
  person's own records are filtered from `since` (`auth.whoami`); `backend.rs` gained
  `has_feature` (plan said not edited); ack goes from `output::ok` after a successful write.

## Last verification (2026-11-24, review fixes, integration merged: up to date)
- `cargo test -p fin` (server): 56 binaries, 780 passed, 0 failed; `cli_seen` 18.
- `cargo clippy -p fin --no-deps --all-targets -- -D warnings`: clean.
- `node scripts/gates.mjs`: all 55 passed.

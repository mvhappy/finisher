# fu-688-seen-reads-7b

## Goal
Seen-rev Task 7b (arch D41, #688): `fin look`, `fin listen`, `fin log` and `fin fonts ls`
answer their rev and move the read cursor, as 7a did for the other reads.

## Status
- Tests first: `cli_seen.rs` READS gains the four; unit tests for the union branch of
  `with_read_keys` and the reads' non-read branches.
- Server: `media.look` answers `rev` (drawn and queued), `media.listen` queued answers `rev`;
  `history.log` answers the branch `generation` read with its head.
- fin: `seen::saw_at`; look/listen mark the rev drawn (queued: rev, no mark); log page answers
  `rev` beside `head`; `fonts ls --pinned` marks, the catalog does not.

## Next step
Implement, regen, verify, spec lines (arch §2 D15, D41 rows, §9; sp7 §11.2, §19), plan status.

## Blockers/questions
None.

## Last verification
Not run yet.

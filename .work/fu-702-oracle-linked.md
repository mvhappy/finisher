# fu-702-oracle-linked

**Goal:** #702: the seen-rev oracle checks linked moves no shift of bob's meets (split check,
no linked excuse), Met narrowed to edge moves of the ids met; random runs catch the
linked-legs judge mutation. Test-only (`tests/seen_oracle/`, `tests/seen_rev_props.rs`).
Stacked on fu-714-seen-follow (#714's judge fix); merge that first.

**Status:** done: shifted_linked, Met on ch.edge, put-back keeps p's track, split-check
rationale, CHECKED_MIN margin, Depends gap closed, run_linked runner (4096 cases, alice's
records included), hoisting gated on her records passing the judge at seen (Tally.gated,
ceiling EXCUSED_MAX); the seed 1049/1117 repros pass unhoisted.

**Next step:** review, then merge after fu-714-seen-follow.

**Blockers/questions:**
- Linked moves a shift of bob's meets stay unread and excused: one op moves every member by
  one delta, so its places cannot each be read back below his ripples.

**Last verification:** release, unmutated judge (src diff empty before each run): 5 random
seeds + seeds 1-20 x 4096, placement and run_linked 1001-1130 x 4096: no failure; gate
fired at most 27 of 4096. Linked-legs mutation: general runners 0/16 (this branch and the
fu-714 oracle); run_linked 16/16 at 4096 (11 at 2048, 5 at 512); fixed case caught.
cargo test -p fin-core 1474 passed, 0 failed, 1 ignored; fin-store seen_rev 32 passed;
test-hooks seen_rev_props passes; clippy -D warnings clean; gates 55/55.

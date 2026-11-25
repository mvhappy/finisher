# fu-702-oracle-linked

**Goal:** #702: the seen-rev oracle checks linked moves no shift of bob's meets (split check,
no linked excuse), Met narrowed to edge moves of the ids met; random runs catch the
linked-legs judge mutation. Test-only (`tests/seen_oracle/`, `tests/seen_rev_props.rs`).
Stacked on fu-714-seen-follow (#714's judge fix); merge that first.

**Status:** done, with the Fable review's B1 and optionals: the hoisting gate judges only
records the real system judges (undos and internal applies exempt, #703); hoisted/gated/linked
counted with floors (mean less 3 sigma, hold at 512 cases) and GATED_SHARE_MAX; linked
exemption only for a shift at or before a place (shift_under); repros pin Case::Checked.

**Next step:** review, then merge after fu-714-seen-follow.

**Blockers/questions:**
- General runners still miss the linked-legs mutation (0/16): they seldom pass a linked move
  whose member lands on bob's change; run_linked catches it (16/16 at 4096).
- Linked moves a shift of bob's is under stay unread and excused: one op moves every member
  by one delta, so its places cannot each be read back below his ripples.

**Last verification:** release, unmutated judge (src clean before each run): 5 random seeds +
seeds 1-20 x 4096, placement and run_linked 1001-1130 x 4096: no failure; 100 seeds at 512
cases pass. Mutation: general 0/16, run_linked 16/16 at 4096 (11 at 2048, 5 at 512).
cargo test -p fin-core 1475 passed, 0 failed, 1 ignored; fin-store seen_rev 32 passed;
test-hooks seen_rev_props passes; clippy -D warnings clean; gates 55/55.

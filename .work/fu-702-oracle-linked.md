# fu-702-oracle-linked

**Goal:** #702: the seen-rev oracle checks linked moves no shift of bob's meets (split check,
no linked excuse), Met narrowed to edge moves of the ids met; random runs catch the
linked-legs judge mutation. Test-only (`tests/seen_oracle/`, `tests/seen_rev_props.rs`).

**Status:** done: shifted_linked, Met on ch.edge, put-back keeps p's track, split-check
rationale, CHECKED_MIN margin, Depends gap closed, run_linked runner (4096 cases).

**Next step:** owner call on the hoisting residual, then review and merge.

**Blockers/questions:**
- Hoisting residual (seen_oracle/cases.rs, two #[ignore] cases): with alice's own records
  after seen, the oracle applies ours on "seen + her records" (hoisted), the judge reads at
  seen following her shifts only. Seeds 1049 and 1117 (linked runner with alice's records,
  4096) failed on the unmutated judge; run_linked now holds bob's records only. Judge gap
  or oracle model: owner to decide.
- Linked moves a shift of bob's meets stay unread and excused: one op moves every member by
  one delta, so its places cannot each be read back below his ripples.

**Last verification:** release, unmutated judge (src diff empty before each run): 5 random
seeds + seeds 1-20 x 4096 (all properties), placement 1001-1130 x 4096, linked runner 1-20
and 1001-1130 x 4096: no failure. Linked-legs mutation: general runners 0/16 before and
after; run_linked 16/16 (base oracle 12/16). cargo test -p fin-core 1456 passed, 0 failed,
3 ignored; test-hooks seen_rev_props passes; clippy -D warnings clean; gates 54/55
(the known #696 exports-pin typecheck).

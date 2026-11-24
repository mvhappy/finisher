# fu-635-seen-oracle

**Goal:** #635: the seen-rev commutation oracle (tests/seen_rev_props.rs, tests/seen_oracle/)
catches every judge mutation the issue lists, with no false failure. Test-only.

**Status**
- Done: oracle split into tests/seen_oracle; exact ripple check (unshifted) replaces
  shifted_under; put-back strip narrowed (bob's as-was restore takes the item as it stands).
- In progress: hoisting alice's own records below bob's (follows), placement runner
  (run_places), fixed read cases (seen_oracle/reads.rs).

**Next step:** build, soundness at 20 seeds x 4096, then the mutation table per mutation.

**Blockers/questions:** none.

**Last verification:** seen_rev_props release, 20 seeds x 4096: no failure (before hoisting).

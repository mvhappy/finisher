# fu-635-seen-oracle

**Goal:** #635: the seen-rev commutation oracle (tests/seen_rev_props.rs, tests/seen_oracle/)
catches every judge mutation the issue lists, with no false failure. Test-only.

**Status:** all #635 items done. Every listed mutation is caught at 16/16 seeds x 4096;
own-shift starts only by a judge unit pin (seen_rev_pos.rs), the oracle cannot see it.

**Next step:** review, then merge into sp4c-edit-breadth.

**Blockers/questions:** none.

**Last verification:** release seen_rev_props, 0 failures over 5 random + 20 fixed seeds x
4096 and the placement property over seeds 1001-1130 x 4096; debug seen_rev, seen_rev_pos,
seen_rev_props and --features test-hooks pass; clippy -D warnings clean; gates 50/55
(the 5 need node_modules this worktree lacks).

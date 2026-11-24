# fu-635-seen-oracle

**Goal:** #635: the seen-rev commutation oracle (tests/seen_rev_props.rs, tests/seen_oracle/)
catches every judge mutation the issue lists, with no false failure. Test-only.

**Status:** all #635 items done; every listed mutation caught at 16/16 seeds x 4096 cases,
own-shift starts by a judge unit pin only (seen_rev_pos.rs; commit message says why).

**Next step:** review, then merge into sp4c-edit-breadth.

**Blockers/questions:** none.

**Last verification:** see the last commit message (soundness runs, mutation table, clippy,
seen_rev, gates).

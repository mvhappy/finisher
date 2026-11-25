# fu-726b-ripple-exact (#726 part 2)

Goal: the seen-rev oracle checks a rippling write of ours exactly: bob's later records are
replayed with their places carried through ours' ripples (seen_oracle/ripple.rs), no
blanket Rippled excuse. Test-only; judge unmodified.

Status: oracle change, fixed tests and re-measured floors committed.

Next step: review, then merge into sp4c-edit-breadth.

Blockers/questions: none.

Last verification: see the commit message (sweep: seeds 1-200 at 4096, four runners).

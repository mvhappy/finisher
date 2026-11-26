# l4-flake-287

Goal: #287, SIGSEGV in GPU test binaries (media_look, media_proxy, media_render, fin-compositor group) under load.
Status: done, review round 1 applied (parallel_opens_land_on_one_adapter opens from 8 processes; evidence posted on #287). Ready for merge into sp4c-edit-breadth.
Next step: merge, close #287 citing the merge commit.
Blockers/questions: none.
Last verification: fin-compositor --test gpu 5/5; stress (6 threads x 40 opens) 0/15 more (0/95 in all, 3/34 before); clippy -D warnings on fin-compositor --all-targets.

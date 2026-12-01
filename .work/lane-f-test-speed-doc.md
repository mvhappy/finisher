# lane-f-test-speed-doc

Goal: land docs/engineering/test-speed.md (the article log) and plan round 2 (Tasks 10-15).
Status: merged home/lane-f-test-speed (plan conflict resolved, both kept); log updated with the
  12-01 land-check anatomy, nextest in the land check, option A on real work, the waits ratchet.
Next step: once lane-f-test-speed lands, merge sp4c-edit-breadth (drop .work/lane-f-test-speed.md
  if it comes back), then land submit (docs-only).
Persistent presubmit tree: dotfiles part merged (main 1a3a6de, live on pc-worker with
  LAND_PRESUBMIT_PERSISTENT=1); finisher f-presubmit-tree-stamp in the queue (L4 submitted).
Next: once both live, before/after presubmit times (TS-only and fin-core change; step lines in
  ~/.local/state/land/presubmit-<branch>.log) -> L4 (c17156) and this log. Before: TS-only
  f-harness-waits rust build 19m07s (40 crates), check 56m23s.
Blockers/questions: none.
Last verification: gates --fast all 32 passed (after pnpm install).

# lane-f-test-speed-doc

Goal: land docs/engineering/test-speed.md (the article log) and plan round 2 (Tasks 10-15).
Status: merged home/lane-f-test-speed (plan conflict resolved, both kept); log updated with the
  12-01 land-check anatomy, nextest in the land check, option A on real work, the waits ratchet.
Next step: once lane-f-test-speed lands, merge sp4c-edit-breadth (drop .work/lane-f-test-speed.md
  if it comes back), then land submit (docs-only).
Related, in review by L4 + Codex (c17078): dotfiles f-persistent-tree 1db82ee (land, opt-in kept
  presubmit tree; 719/719) and finisher f-presubmit-tree-stamp 099c546a7 (stamp, warm dir per slot;
  19/19). Land (2) after (1); then LAND_PRESUBMIT_PERSISTENT=1 on pc-worker and measure the build step.
Blockers/questions: none.
Last verification: gates --fast all 32 passed (after pnpm install).

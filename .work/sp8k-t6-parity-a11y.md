# sp8k-t6-parity-a11y (plan 8K Task 6, Gitea #916)

## Goal
U7 `UI_AGENT_PARITY`, accessibility lint `UI_LABEL_MISSING` (+ `overlayUnlabelled` warning),
typed `ui.editors`, `ui.surfaces.cards`, `ui.panels` (panels unconsumed).

## Status
- STACKED on unlanded T4 (`gem-914-8k-t4`) and T5 (`gem-915-8k-t5`), merged locally.
  Must be rebased/re-merged onto integration once T4/T5 land; do not `land submit` before.
- Implementation done; review pending.

## Next step
- Fresh-agent review of T6 diff (`git diff 864d70db7..HEAD`); fix or reject findings.

## Blockers/questions
- none

## Last verification
- cargo test -p fin-plugin-api -p fin-plugin-cli -p fin-errors -p fin-registry: green
- fin catalogue_details, fin-jobs envelope, clippy -D warnings, fmt, gates --fast: green

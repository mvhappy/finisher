# sp8k-t6-restack (plan 8K Task 6, Gitea #916)

## Goal
T6 (U7 `UI_AGENT_PARITY`, `UI_LABEL_MISSING` + `overlayUnlabelled`, typed `ui.editors`,
`ui.surfaces.cards`, `ui.panels`) restacked on the fixed T4 (`gem-914-8k-t4-fix` @ 44d5641c1)
and T5 (`gem-915-8k-t5` @ 1a73f34ae), merged into `sp4c-edit-breadth`.

## Status
- Restack done; targeted tests, clippy, fmt and regen green.
- Full `node scripts/gates.mjs` not run yet: host disk under 25 GB free.

## Next step
- Free disk to >25 GB, run full gates (CARGO_INCREMENTAL=0), `git fetch home` to confirm
  neither base moved, then `land submit --skip-check --lane p3b --task 916`.

## Blockers/questions
- Host disk space.

## Last verification
- cargo test -p fin-plugin-api -p fin-errors -p fin-plugin-cli; -p fin-registry --test plan;
  -p fin --test catalogue_details; -p fin-jobs --test envelope: green
- clippy (those crates, --all-targets -D warnings), cargo fmt --all --check, pnpm regen: clean

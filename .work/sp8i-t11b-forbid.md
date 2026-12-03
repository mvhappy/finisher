# sp8i-t11b-forbid

## Goal
8I Tasks 11b and 11c, plus both Codex reviews' fixes.

## Status
- 11b, 11c, reviews 1–4 and the sp4c merge: committed and pushed; awaiting the Linux run.

## Next step
- Linux (controller): `pnpm regen` (errors.json/errors.ts, committed by the controller); cargo test -p fin-errors; the native tests below; pnpm gates.

## Blockers/questions
- none

## Last verification
- pure vitest (archive config): 178 pass; local_pack_styles_served_by_content_get and customise-forbid-kinds load need native (the latter passes under the stub config).
- archive/vitest.t11b.config.ts (fin-node stub): plugins-project-hooks, plugins-forbid-analyzers, customise-forbid-kinds, plugins-content-fonts-sync, jobs/policy-latch-close: 46/46.
- tsc finisherd; biome; file-size, commit-messages, test-waits, private-door, principal-kind: pass.
- Linux only (native): analysis-kind (forbidden_after_queued_never_starts), analysis-stage, plugins-content, plugins-crash-loop-project, plugins-project-offer, media-templates, console-plugin, plugins-hooks*; cargo customise_codes.

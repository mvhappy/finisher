# sp8i-t11b-forbid

## Goal
8I Tasks 11b and 11c, plus both Codex reviews' fixes.

## Status
- 11b, 11c, review 1 (B1–B4, S5–S7) and review 2 (B1–B4, S5–S6): committed and pushed; awaiting the Linux run.

## Next step
- Linux (controller): `pnpm regen` (errors.json/errors.ts, committed by the controller); cargo test -p fin-errors; the native tests below; pnpm gates.

## Blockers/questions
- none

## Last verification
- pure vitest (archive config): customise-* pass but local_pack_styles_served_by_content_get (native-only, pre-existing).
- archive/vitest.t11b.config.ts (fin-node stub): plugins-project-hooks, plugins-forbid-analyzers, customise-forbid-kinds, plugins-content-fonts-sync pass.
- tsc finisherd; biome; file-size, commit-messages, test-waits, private-door, principal-kind: pass.
- Linux only (native): analysis-kind (forbidden_after_queued_never_starts), analysis-stage, plugins-content, plugins-crash-loop-project, plugins-project-offer, media-templates, console-plugin, plugins-hooks*; cargo customise_codes.

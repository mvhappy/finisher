# sp8j-t10-pack-prompts (#884, 8J Task 10: saved prompts from packs)

## Goal
A pack's saved prompt runs by `@pub/pack:name`; a bundled pack's also by short name (bundle tier); a registry or dev pack's never by short name. Content comes through the `PackContent` seam.

## Status
Built and green (stacked on home/p8j-t7-role-schemas): 6 tests in `test/agent-saved-prompts-packs.test.ts`, `kind:prompts` in HOST_FEATURES, regen clean. Not submitted to land.

## Next step
Wait for the dependencies below, rebase onto each, then reconcile the seam with Task 11's copy.

## Blockers/questions
- Lands after #877 (egress), #881 (Task 7) and #882 (Task 8); rebase onto each.
- `// T8:` markers: `agent/definitions/pack-content.ts` (manifest-backed `PackContent`, `PackSkill` type), `agent/wiring.ts` (where it replaces `NO_PACK_CONTENT`).
- `// T9:` marker in `agent/definitions/prompts.ts`: a pack's own role by qualified id.
- `// T8:` in `handbook.rs`: retype `kind:prompts` from `SavedPrompt` to the manifest's package-path item.
- Build-time bundle check: `test/agent-bundled-prompt-names.test.ts` reads every bundled pack's `contributes.prompts` (`bundled-content.ts`, replaced by T8's reader). No script assembles the bundle, so CI's test run is the build step.
- Bundle start check (`checkBundleNames`, wiring) covers host files and bundled packs; Task 8's real `PackContent` must keep `shortName` from `provenance.ts`.
- `scripts/check-rust-fmt.mjs` fails on Task 7's files (not this branch's).

## Last verification
agent-saved-prompts*.test.ts 22 pass, finisherd typecheck clean, cargo test -p fin-plugin-api pass, pnpm regen clean, gates: only check-rust-fmt (Task 7's files) fails.

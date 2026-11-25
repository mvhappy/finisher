# fu-740-typed-outputs

## Goal
Gitea #740: type what the output-conventions check skipped (untyped values, list elements,
fin's registry_output::Object values), add the stored boundary, turn on `openObjects` for fin and
`elements` everywhere; agent spec §11.2 and the arch D39 note. No output byte changes (D39).

## Status
- Done: stored boundary (`x-stored`, STORED_DEFS), approvals (APPROVALS, `approved: "#740"`),
  fin typing, RPC typing (`stored`), switches on, allow-list, docs, #771 filed;
  `agent.watch nodeInfo` tagged by `kind` with per-kind payloads, its exception removed.
- Not pushed: Gitea rejected the git and API token (git push and `gt issue comment` fail).

## Next step
- Push (fast-forward) to home fu-740-typed-outputs once Gitea auth works again.
- Post on #771: the node payload keys left unnamed (`STORED_CLASHES`, agent-payloads.ts).
- Post on #771: item 16, `rpc:library.file stages[]` `version` (number vs string) → `stageVersion`,
  approved under #740 pending coordinator confirmation.

## Blockers/questions
- Coordinator: confirm the `approved: "#740"` exception for `library.file stages[]` (not a media
  result) and the stored boundary for ModelInfo and Permission (fin-plugin-api's, not fin-core's).

## Last verification
- node --test scripts/output-conventions.test.mjs scripts/check-registry.test.mjs: 40 pass
- FIN_GATE_BASE=home/sp4c-edit-breadth node scripts/check-registry.mjs: exit 0
- vitest packages/contracts + finisherd agent rpc/tool-call/runtime/note/console/review, stream-tolerance, console: 354 pass
- tsc finisherd, contracts, preview: clean; pnpm regen: no diff; node scripts/gates.mjs: 57 passed

# fu-652-critical-keys

## Goal
#652 option C (owner 2026-11-25): tolerant TargetCustom reader with a signed `critical` list,
`needsNewerHost` mark, `PLUGIN_HOST_TOO_OLD` refusal, lenient kind/platforms, writer key table.

## Status
- Built: fin-registry reader/writer/search/fetch, fin-plugin-api `Lenient`, error row, fin
  output mirrors, console line, regen, sp8 §6.1 and first-class §3.14 entries.

## Next step
- Finish verification (console vitest, `pnpm gates`), then hand back for review and merge.

## Blockers/questions
- None.

## Last verification
- cargo test -p fin-registry, -p fin-plugin-api, -p fin-errors, fin bin plugin tests: pass.

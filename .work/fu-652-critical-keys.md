# fu-652-critical-keys

## Goal
#652 option C (owner 2026-11-25): tolerant TargetCustom reader with a signed `critical` list,
`needsNewerHost` mark, `PLUGIN_HOST_TOO_OLD` refusal, lenient kind/platforms, writer key table.

## Status
- Built: fin-registry reader/writer/search/fetch, fin-plugin-api `Lenient`, error row, fin
  output mirrors, console line, regen, sp8 §6.1 and first-class §3.14 entries.
- Review fixes: an unknown platform also needs a newer host (refused before download, B1);
  sp8 §5.3 mark, §6.1 pointers, auto-update note (O2); error doc lines (O3); exit row (O4).

## Next step
- Re-review, then merge.

## Blockers/questions
- None.

## Last verification
- cargo test -p fin-registry -p fin-plugin-api -p fin-errors (307), fin bin output tests (25): pass.

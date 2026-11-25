# fu-571-output-pass

## Goal
#571 owner decision (2026-11-24): one pre-release breaking pass over fin's and the RPCs' output
shapes (items 1, 3, 4, 5, 7, 18–31) with the output conventions as a check over every fin
output, RPC result and stream element as one key-type map (coordinator, 2026-11-25).

## Status
- Re-check fixes (2026-11-25): stored shapes kept (proxy/wave results, state.json consent),
  non-object job values wrapped on the wire, keychain warning details, review subject/plan/
  actors typed, OUTPUT_OPEN_OBJECT over RPC outputs, `{not}` untyped. Not merged.

## Next step
- Coordinator: decide the two scoped allow-list entries (below); then review and merge.

## Blockers/questions
- OUTPUT_OPEN_OBJECT allow-list (scripts/output-conventions-allow.json): `rpc:snapshot.get`
  `project` (whole model) and `rpc:plugin.content.get` `formatTemplate` (RcRule untagged).
- #740: type fin's registry_output::Object values and untyped list elements.

## Last verification
- See the re-check report; base failures as before: #560, #713, #700, #701, #644, #737.

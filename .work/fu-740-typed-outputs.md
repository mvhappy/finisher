# fu-740-typed-outputs

## Goal
Gitea #740: type what the output-conventions check skips (the 17 OUTPUT_UNTYPED entries, untyped
list elements, fin's registry_output::Object values), tighten the check, update agent spec
§11.2 and the arch D39 note. Typing only: no output byte changes (D39).

## Status
- Done: check mechanism (path-pinned exceptions, `elements` option, empty properties/items
  untyped, narrowed `details`), allow-list pinned by path. `elements`/fin `openObjects` still off.
- Blocked: owner decision on values whose real type breaks the conventions (see Blockers).

## Next step
After the decision: type the clean values (fin `*_out.rs`, contracts), turn on `elements` and
fin `openObjects` in check-registry.mjs, output-conventions.test.mjs and the contracts test.

## Blockers/questions
- Typing with the real generated types surfaces findings the check never saw: record
  (CommittedTx), probe (Probe), payload (AnyPayload), value (ParamValue: untagged, many types),
  diff.changes/shifts (`op` number vs fonts.planned[].op string), adapter/gpu (`device`),
  digests (`mix`, `plan`), preflight (warnings shape), render video/audio/templateRef,
  listen tracks/notes, look skipped, media.probe hdr. Options in the #740 report.

## Last verification
- node --test scripts/output-conventions.test.mjs scripts/check-registry.test.mjs: 36 pass
- node scripts/check-registry.mjs: exit 0
- vitest packages/contracts/src/output-conventions.test.ts: pass

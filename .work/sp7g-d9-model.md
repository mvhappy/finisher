# sp7g-d9-model

## Goal
Plan 7G Task 9: `asset.update` in the model (schema 8, DB 10); as built in the plan's
Task 9 and Decision 11 notes, spec 7 §11.1, sp4 §4.3, arch §8.5.

## Status
- Final review (f9dfcbce): merge after fixes; fixes in `fix(core): 7G Task 9 final review`.

## Next step
- Merge `home/sp4c-edit-breadth`, run the landing full set, push; the coordinator lands it.

## Blockers/questions
- Whichever of 7G Task 9 and 6E-J lands second takes host API 1.6 (`HOST_API`,
  `PLUGIN_HOST_API`, `MODEL_SCHEMAS` row).
- Probe gaps (channel layout, pre-schema-5 rotation): Gitea issue #9.

## Last verification
- Full set at d053052d: green but for #267 (`fin-workers` load flake); see the final
  report of that run.

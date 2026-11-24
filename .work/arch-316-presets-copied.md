# arch-316-presets-copied

## Goal
Plan `2026-11-23-arch-vocabularies.md` Task 4 (#316, arch D48): presets and safe zones are
copied into the project when applied; schema 10, the first additive step.

## Status
- Model, ops (`style.setSafeArea`, `style.add {safeArea, origin}`), eval, overflow check,
  builders (`compose::style_apply`), `fin` commands and echoes, step tables, features, SDK,
  regenerated types and contracts, specs: done.

## Next step
- Review fixes, then land into `sp4c-edit-breadth`; close #316 citing the merge commit.

## Blockers/questions
- Skew pin set to the branch base; re-pin to integration's last schema-9 commit at landing.
- fin server tests not run here (no fin-node build); run them before landing.

## Last verification
- cargo test -p fin-core: 1440 passed, 1 ignored; -p fin (FIN_SKIP_SERVER_TESTS=1): 745.
- clippy -D warnings clean for fin-core, fin-plugin-api, fin-plugin-sdk; fin clean but
  for the pre-existing fin-store warning (#649).
- gates: 53 of 54; the failure is fin-workers tests (untouched, pre-existing).

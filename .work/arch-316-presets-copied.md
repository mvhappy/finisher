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
- Skew pin: integration's last schema-9 commit at review time (a3b73ec65); re-pin if
  integration moves before landing (FIN_SKEW_PIN_MAINLINE judges it only on integration).
- fin server tests not run here (no fin-node release build); run them before landing.

## Last verification (after the #316 review fixes, integration merged at a3b73ec65)
- cargo test: fin-core 1441/0/1; fin 748 (server tests skipped); fin-store 1105, 1 known
  host failure (scan::non_utf8_names_are_foreign); fin-wasm 97; fin-plugin-api 147;
  fin-plugin-sdk 43/0/1; fin-node 319/0/1.
- clippy -D warnings: fin-core, fin-store, fin-node, fin-wasm, fin-plugin-* clean; fin
  --no-deps fails only on output.rs dead constants from integration's #323 merge.

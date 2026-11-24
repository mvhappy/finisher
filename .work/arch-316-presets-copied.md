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
- Skew pin at df83d268 (integration's last schema-9 commit at the last merge); re-pin if
  integration moves before landing.
- Base gap found: a keyed retry of a font-planning write (style.set, caption.*) echoes no
  `resolved.fonts` (builder_fonts::plan_fonts); not from this branch. Needs a Gitea issue.

## Last verification (head after the server-test fixes)
- fin server tests: cli_idem_echo 12/12, cli_view 11/11, cli_workspace 6/6 (one thread).
- cargo test: fin-core 1441/0/1; fin-store 1105, 1 known host failure
  (scan::non_utf8_names_are_foreign); fin-wasm 97/0/3.
- clippy --no-deps -D warnings: fin-core, fin-node, fin-wasm, fin-plugin-* clean.

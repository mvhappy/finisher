# arch-313-artifact-kinds — publisher-qualified analysis artifact kinds (#313, arch D47)

## Goal
Plan `docs/superpowers/plans/2026-11-19-arch-plugins.md` Task 8: `ArtifactKind` as built-in or
`@pub/name:<kind>`; `ar:<kind>:<hex16>` parsed from both ends; cache under `@pub/name/<kind>/`.

## Status
- Plan section written; design decided by Fable (2026-11-22).
- Part A done (defcf92da): fin-core kind/ref/schema, fin-plugin-api validation, feature id.
- Part B done: fin-node cache (layout, adoption, status, commit, napi), napi seam test, specs.
- Follow-ups filed: #451 (pack artifact schema), #452 (cross-pack reads, owner question).

## Next step
- 8.6: full set; review; land.

## Blockers/questions
- #452 open with the owner; built with the narrow rule (built-ins and own kinds).

## Last verification
- 2026-11-22: cargo test fin-node/fin-core/fin-plugin-api (1444 ok), clippy, fmt, analysis vitest, finisherd typecheck, gates.

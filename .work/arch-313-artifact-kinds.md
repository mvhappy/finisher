# arch-313-artifact-kinds — publisher-qualified analysis artifact kinds (#313, arch D47)

## Goal
Plan `docs/superpowers/plans/2026-11-19-arch-plugins.md` Task 8: `ArtifactKind` as built-in or
`@pub/name:<kind>`; `ar:<kind>:<hex16>` parsed from both ends; cache under `@pub/name/<kind>/`.

## Status
- Plan section written; design decided by Fable (2026-11-22).
- Part A done (defcf92da): fin-core kind/ref/schema, fin-plugin-api validation, feature id.
- Follow-ups filed: #451 (pack artifact schema), #452 (cross-pack reads, owner question).

## Next step
- B: fin-node cache (store, index, adopt, commit, napi), specs; full set; review; land.

## Blockers/questions
- #452 open with the owner; built with the narrow rule (built-ins and own kinds).

## Last verification
- None yet.

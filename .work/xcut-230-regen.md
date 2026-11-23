# xcut-230-regen

Goal: Task 1 of docs/superpowers/plans/2026-11-23-arch-registries.md (#230): `pnpm regen` (scripts/regen.mjs) runs every generator in the staged order, also inside a conflicted merge (`--merge`, opt-in `--lock`).

Status: regen.mjs, regen.test.mjs (14 tests), package.json script, AGENTS.md line, arch §23 line written.

Next step: verification (clean `pnpm regen`, gates), replay of historical merges (core-types and Cargo.lock), coordinator review.

Blockers/questions:
- Task 2 must give gen-registries.mjs `--list --stage <s>` printing `[{path, empty}]` (emitters declare files statically).

Last verification: node --test scripts/regen.test.mjs: 14 pass.

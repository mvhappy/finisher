# xcut-230-regen

Goal: Task 1 of docs/superpowers/plans/2026-11-23-arch-registries.md (#230): `pnpm regen` runs every generator in the staged order, also inside a conflicted merge (`--merge`, opt-in `--lock`).

Status: implemented and verified; awaiting coordinator review (do not merge from here).

Next step: coordinator review; Task 2 implements `gen-registries.mjs --list --stage <s>` (prints `[{path, empty}]` from emitters' static file lists), which regen calls for the generated set.

Blockers/questions:
- Coordinator: accept stage 4 rerunning stages 1-3 (not only 1 and 3), needed to catch an exporter reading a mirror.
- Coordinator: error-catalogue row runs `packages/core-types/scripts/generate-errors.mjs` (the errors plan's exporter), not the bare cargo example.

Last verification (2026-11-23): regen.test.mjs 14/14; `pnpm regen` on a clean tree exit 0, tree clean; replays 351797dc, 6059efa5, 0a6fed16 (no generated diff vs merge) and 60b17575 with --lock (Cargo.lock identical to merge); gates.mjs 50/50; test:gates fails only build-wasm path-with-spaces and clippy_flags_each_disallowed_method (no default rustup toolchain outside the repo; unrelated).

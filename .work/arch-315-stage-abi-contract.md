# arch-315-stage-abi-contract

## Goal
Task 2 of `docs/superpowers/plans/2026-11-23-arch-vocabularies.md` (#315, arch D48): fix stage ABI 1's
recorded header, the seed and the reserved transition kinds in `fin-plugin-api`; record the design in the specs.

## Status
- Code and tests done: `fin-plugin-api::stage_abi`, `RESERVED_TRANSITION_KINDS`, `transition_reserved_by`,
  `tests/stage_abi.rs`, one `fin-core` model case.
- Specs amended (plugins §10.4, media §5.1 and §13.2, first-class §3.3 and G3, arch-plugins plan note),
  with the owner's oracle decision (software-adapter GPU render at T1/T5).
- Not merged; branch is from `sp4c-edit-breadth`.

## Next step
- Comment on #315 (needs approval for the external write): summary of the fixed constants, the provisional
  offsets 36/40, seed over the effect id, asset inputs as asset parameters; the 8H gate is the Rust/WGSL
  layout test (`naga` reflection of the prelude header against `encode_header`). The issue stays open.
- Tick plan steps 2.4 and 2.5 once the comment is posted; review batch 1 (Codex) with Task 1.

## Blockers/questions
- `check-clippy-config` fails on the integration branch already (unlisted allows in fin-node tests), not this branch.
- `check-native-deps` needs the third_party submodules, absent in this checkout.

## Last verification
- `cargo test -p fin-plugin-api` pass; `cargo test -p fin-core --test model` pass.
- `cargo clippy -p fin-plugin-api --all-targets -- -D warnings` clean; `cargo fmt --check` clean.
- gates node steps: all pass except check-native-deps (submodules absent) and check-clippy-config (pre-existing); cargo steps of gates.mjs not yet seen.

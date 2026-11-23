# arch-316-frozen-tables

## Goal
Task 1 of `docs/superpowers/plans/2026-11-23-arch-vocabularies.md` (#316, arch D48): stored preset and
safe-zone names, `style.add` without `from` and resets read frozen v1 tables, not the catalogue.

## Status
- Built: `fin-core::captions::frozen_v1` (literal presets, zones, default style; never edited);
  `style_of`, the paint's zone, `base_style`, `set_style`'s reset base and `CaptionStyle::default` read it.
- `captions::presets` is now the public catalogue module (`Catalogue`, `default_style`, and
  `with_catalogue` behind the `test-work` feature for retune tests; Task 4 reuses it).
- Tests: new `tests/captions_frozen.rs` (frozen hash gate, preset/zone render, preset/default/reset
  replay under a retuned catalogue, animation kinds golden); `tests/captions.rs` checks both tables.
- Review fixes: the hash gate no longer asserts frozen == catalogue (a retune test instead);
  `compose::caption_import` splits a preset by the catalogue (a builder), the name renders frozen.
- Specs: Task 1 design notes in sub-project 4 §5.5, media §11.4, plugins-first-class §2.5 and §4.1.
- Generated core-types regenerated (doc text of `CaptionStyle` only).
- Not merged; branch is from `sp4c-edit-breadth`.

## Next step
- Review batch 1 (Codex) with Task 2; then merge into `sp4c-edit-breadth`; tick plan steps 1.1–1.6.

## Blockers/questions
- `check-clippy-config` fails on the integration branch already (unlisted allows in fin-node tests).
- `check-native-deps` and the gates' clippy step need the third_party submodules, absent here.

## Last verification
- 2026-11-23 review fixes: `cargo test -p fin-core` (1131) pass, clippy `--all-targets` clean,
  `cargo fmt --check` clean, `node scripts/check-file-size.mjs` pass.
- Before: `cargo test -p fin-core` pass; `cargo test --no-fail-fast -p fin-node -p fin -p fin-media -p fin-eval`
  pass with `FIN_SKIP_SERVER_TESTS=1` (no fin-node binary built here).
- `cargo clippy -p fin-core --all-targets -- -D warnings` and `--lib` clean; `cargo fmt --check` clean.
- `node scripts/gates.mjs`: 47 of 50 pass after regenerating types; the 3 failures are listed above.

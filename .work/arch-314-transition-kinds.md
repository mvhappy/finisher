# arch-314-transition-kinds

Goal: a transition is a kind name plus parameters, riding the breaking 8 -> 9 step (#314, arch D47; plan 2026-11-23-arch-vocabularies.md Task 5), stacked on arch-314-generator-member on arch-d40-schema9; merged into arch-d40-schema9, not into the integration branch.
Status: model (TransitionKindName, Transition.params), op, eval, view, compositor cut, fin transition set --kind/--set, preflight fix, host features, SDK entry and spec notes committed. Not merged.
Next step: A1 merges into arch-d40-schema9, applies the schema 9 plan wording (Task 8 point 10 and its files), makes record_v8/snapshot_v8 refuse a 9-only transition, and regenerates packages/core-types once (Task 10).
Open: fin-store test code A1 owns does not compile until it takes two struct-literal fixes (recover/remap.rs test module, tests/props_common/mod.rs): kind `.into()` and `params: Default::default()`.
Open: transition_skew.rs has one #[ignore] case: the schema-8 INVALID_FORMAT refusal of a 9-only transition (needs record_v8/snapshot_v8).
Open: Task 2's RESERVED_TRANSITION_KINDS (arch-315-stage-abi-contract) is not on this stack; fin-core's built-ins are the TransitionKind enum, nothing here needs the constant. When #315 lands, a test can assert the two lists agree.
Open: asset-typed transition params are not tracked as asset refs (asset.remove, remaps); harmless until 8H can set params, which must add it.
Open: fin-workers tests were edited (struct literals) and pass clippy with FIN_*_CHECK_ONLY=1, but were not run (the -sys crates).
Blockers/questions: none.
Last verification: cargo test --no-fail-fast (FIN_SKIP_SERVER_TESTS=1) fin-core fin-compositor fin fin-media: all pass after the cli_edit schema test update (2371 passed, 6 ignored); fin-eval, fin-plugin-api ok; fin-plugin-sdk vocabulary 2 failures as on base; clippy -D warnings on fin-core fin-compositor fin fin-media fin-plugin-api fin-plugin-sdk fin-eval fin-workers ok; fmt ok; goldens unchanged; gates 48/50 (check-generated-types expected, cargo deny RUSTSEC-2026-0592 as on base).

# arch-314-generator-member

Goal: generator item kind as a structural member of schema 9 (#314, arch D47; plan 2026-11-23-arch-vocabularies.md Task 3), stacked on arch-d40-schema9; merged into it, not into the integration branch.
Status: model, ids, ops, eval, fin/fin-eval/fin-store arms, host features, SDK schema-9 entry and spec notes committed; review blockers fixed (wide KindName decode + kind_name_strict, policy-only generator and pack-effect params with structural bounds, schema-10 skew tests); re-check fixed: pack-effect params keep the structural bounds in every mode, the 256 cap counts keyframed names, a copy of a newer record this policy refuses is NEWER_FORMAT additive; the bounds need no version gate (no stored record can hold a pack effect: unknown kinds were refused whenever policy ran); a generator's track kind is client policy (replay takes any track). Not merged.
Next step: A1 merges into arch-d40-schema9, then applies the schema 9 plan wording (Task 8 point 9 rider text, Out of scope, Task 1 point 5) and the record_v8/snapshot_v8 refusal of a generator item.
Open: generator_skew.rs has two #[ignore] cases: the schema-8 INVALID_FORMAT refusal (needs record_v8/snapshot_v8) and the pinned upcast(target 8) runner case (upcast is pub(crate); belongs beside test 8.5 in upgrade/mod.rs).
Open: packages/core-types not regenerated (A1 regenerates once in its Task 10); check-generated-types fails until then.
Open: export preflight: add `generator` to `EXPORT_UNDRAWN_KINDS` (A1's file, with Task 10's types).
Open: plugins spec §10.4 "Grammar and reservation" bullet left as is (owner confirmation pending); once confirmed it should say readers decode the wider KindName grammar and manifests/pins use kind_name_strict.
Open: transitions rider (Task 5) adds model:transition.params and model:transition.kind.qualified to the same SDK entry before it lands; it reuses model/kind_name.rs.
Blockers/questions: none.
Last verification: cargo test --no-fail-fast (FIN_SKIP_SERVER_TESTS=1) fin-core fin-eval fin fin-compositor fin-media fin-workers fin-store: 3984 passed, 0 failed, 5 ignored (fin-core re-run after review A-C: 1219 passed); clippy --all-targets -D warnings on those + fin-plugin-api fin-plugin-sdk ok; fmt ok; check-file-size ok.

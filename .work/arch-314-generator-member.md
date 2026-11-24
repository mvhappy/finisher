# arch-314-generator-member

Goal: generator item kind as a structural member of schema 9 (#314, arch D47; plan 2026-11-23-arch-vocabularies.md Task 3), stacked on arch-d40-schema9; merged into it, not into the integration branch.
Status: model, ops, eval, fin/fin-eval/fin-store arms, host features, SDK entry, spec notes and reviews A-C done; re-check 2 fixed (audit below): newer-copy refusals in the anchors/places frame read map to NEWER_FORMAT; kind-param assets resolve `$` placeholders; one client gate (kind_gate) for set, key set, key remove; restores count held key names and refuse `enabled` in a pack effect's params; generator track kind, PARAM_ANIMATED and Bezier ranges are client-only; names refuse `#`; RangeRefs reaches keyed generator param assets; re-check 3 fixed: newer copies map only `reason: notYet` refusals (pack effect PARAM_UNKNOWN now carries it), a pack effect's `enabled` is the registry bool in every mode, insert comment no longer promises audio generators. Not merged.
Next step: A1 merges into arch-d40-schema9, then applies the schema 9 plan wording (Task 8 point 9 rider text, Out of scope, Task 1 point 5) and the record_v8/snapshot_v8 refusal of a generator item (rule unchanged by re-check 2).
Open: generator_skew.rs has two #[ignore] cases: the schema-8 INVALID_FORMAT refusal (needs record_v8/snapshot_v8) and the pinned upcast(target 8) runner case (upcast is pub(crate); belongs beside test 8.5 in upgrade/mod.rs).
Open: packages/core-types not regenerated (A1 regenerates once in its Task 10); check-generated-types fails until then.
Open: export preflight: add `generator` to `EXPORT_UNDRAWN_KINDS` (A1's file, with Task 10's types).
Open: plugins spec §10.4 "Grammar and reservation" bullet left as is (owner confirmation pending); once confirmed it should say readers decode the wider KindName grammar and manifests/pins use kind_name_strict.
Open: transitions rider (Task 5) adds model:transition.params and model:transition.kind.qualified to the same SDK entry before it lands; it reuses model/kind_name.rs.
Open: registry (known-kind) params keep PARAM_ANIMATED and Bezier ranges for internal applies (unchanged; only kind params are 8H-writable).
Scope rule (sp4 spec, Task 3 note): D47 pack kinds of effects/transitions/generators and their params get the policy/structural split (client notYet, replay/internal structural, newer copies NEWER_FORMAT); every other model rule (built-in transition track fit, audio-effect/mask domains, registry param sets, generator track kinds beyond 9) changes only by a schema step.
Blockers/questions: none.

Audit (C client, I internal, R replay; struct = names 1-64 B without `.`/`#`/control, at most 256 names counting stored, incoming and held keys, `enabled` never counted, finite floats, assets exist after `$` resolves):
| path | C | I / R |
|---|---|---|
| item.insert generator | notYet | struct, any track |
| item.move / item.restore / track+timeline restore with a generator | video only (TRACK_KIND_MISMATCH notYet) | struct, any track |
| split, trim, slip, carve, item.delete of a generator | allowed (timeline edit) | allowed |
| param.set, keyframe.set, keyframe.remove of a kind param | notYet (generator), PARAM_UNKNOWN notYet (pack effect; `enabled` is the registry bool, all modes) | struct; no PARAM_ANIMATED, no Bezier range |
| keyframe.restore | internal op | as keyframe.set |
| effect.add pack kind | PARAM_UNKNOWN notYet | struct, held keys counted |
| effect.remove / effect.move of a pack effect | allowed | allowed |
| effect.restore, item.restore with a pack effect | internal ops | struct; params may not hold `enabled` |
| merge / pick copy | edits re-run as C; newer record: only `reason: notYet` refusals -> NEWER_FORMAT additive (other PARAM_UNKNOWN stays a conflict) in the re-run and in the anchors/places frame read | undo, redo, revert copies run as I |
| undo, revert, checkpoint | - | I |
| fin-node plugin_outcome | apply_tx (C), not edited | - |
Last verification: cargo test --no-fail-fast (FIN_SKIP_SERVER_TESTS=1) fin-core fin-eval fin fin-compositor fin-media fin-workers fin-store: 4003 passed, 0 failed, 5 ignored; clippy --all-targets -D warnings on those + fin-plugin-api fin-plugin-sdk ok; fmt ok; check-file-size ok.

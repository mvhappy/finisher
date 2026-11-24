# arch-314-transition-kinds

Goal: a transition is a kind name plus parameters, riding the breaking 8 -> 9 step (#314, arch D47; plan 2026-11-23-arch-vocabularies.md Task 5), stacked on arch-314-generator-member on arch-d40-schema9; merged into arch-d40-schema9, not into the integration branch.
Status: model (TransitionKindName, Transition.params), op, eval, view, compositor cut, fin transition set --kind/--set, preflight fix, host features, SDK entry and spec notes committed; reviews and re-check 1 fixed; arch-314-generator-member (re-check 2) merged in; re-check 2 fixed: a compositor layer's skips settle after its draw outcome (one skip for an undrawn side, no parts for a side that does not show, a group's at its pop), RangeRefs.assets holds sounding audio-track transition params, client transition policy (pack kind, built-in params, the 64 cap) is notYet and comes before the track-kind rule, a pack kind's track is client-only; arch-314-generator-member re-check 3 merged in; re-check 3 fixed: audio-track pack transitions are listed in RangeRefs.transitions (audio range/mute/solo, de-duplicated) and cut at the midpoint in the mix; `fin transition set` without --kind/--set keeps the cut's params (op then refuses notYet); --set numeric-looking non-finite values are USAGE. Not merged.
Next step: A1 merges into arch-d40-schema9, applies the schema 9 plan wording (Task 8 point 10 and its files), makes record_v8/snapshot_v8 refuse a 9-only transition (rule unchanged by re-check 2), and regenerates packages/core-types once (Task 10).
Open: fin-store test code A1 owns does not compile until it takes two struct-literal fixes (recover/remap.rs test module, tests/props_common/mod.rs): kind `.into()` and `params: Default::default()`.
Open: transition_skew.rs has one #[ignore] case: the schema-8 INVALID_FORMAT refusal of a 9-only transition (needs record_v8/snapshot_v8).
Open: Task 2's RESERVED_TRANSITION_KINDS (arch-315-stage-abi-contract) is not on this stack; fin-core's built-ins are the TransitionKind enum, nothing here needs the constant. When #315 lands, a test can assert the two lists agree.
Open: asset.remove must count transition params as users (ASSET_IN_USE): one-hunk change in A1's ops/asset_remove.rs; ops_transitions.rs removing_an_asset_a_transition_param_names_is_in_use is #[ignore] until then. Refs, restores and remaps already carry them.
Open: export preflight: A1's preflight.ts layerFacts must emit LAYER_UNAVAILABLE {reason: notYet, transition, transitionKind} per side from RangeRefs.transitions (with Task 10's types).
Open: fin-workers tests were edited (struct literals) and pass clippy with FIN_*_CHECK_ONLY=1, but were not run (the -sys crates).
Open: internal creates of a pack-kind transition still meet the duration/handles fit rules (kind-independent, as for built-ins).
Scope rule (sp4 spec, Task 3 note): only D47 pack kinds and their params get the policy/structural split; a built-in's track fit (check_kind) is the model's contract, refused for internal applies too, changed only by a schema step.
Blockers/questions: none.

Audit, transitions (C client, I internal, R replay; struct = at most 256 params, names 1-64 B without `.`/`#`/control, finite floats, assets exist after `$` resolves; `enabled` an ordinary name):
| path | C | I | R |
|---|---|---|---|
| transition.set create, pack kind | notYet | struct; lock, one per cut, duration/handles; any track | struct |
| transition.set, built-in with params or > 64 | notYet | struct (built-in draws, ignores params) | struct |
| transition.set built-in on wrong track | TRACK_KIND_MISMATCH | same on create | struct |
| transition.set update / restore (literal id) | update: full policy | lock and one per cut only | struct |
| track.restore, timeline.restore, prune | - | struct (TRANSITION_INVALID), refs resolved | struct |
| merge / pick copy of a pack transition.set | C re-run: conflict; newer record: notYet refusal -> NEWER_FORMAT additive | undo, redo, revert copies as I | - |
| undo restoring a track with a pack transition | - | applies in full | - |
| eval / compositor / RangeRefs | pack sides LAYER_UNAVAILABLE notYet, one account per side; RangeRefs.transitions and params' assets from drawn and sounding tracks; audio mix cuts a pack transition at its midpoint | | |
Last verification: cargo test --no-fail-fast (FIN_SKIP_SERVER_TESTS=1) fin-core fin-eval fin fin-compositor fin-media fin-workers: 3059 passed, 0 failed, 7 ignored; fin-store clippy --lib ok; clippy --all-targets -D warnings on the rest + fin-plugin-api fin-plugin-sdk ok; fmt ok; check-file-size ok.

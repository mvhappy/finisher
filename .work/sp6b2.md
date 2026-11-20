# sp6b2

## Goal
Land 6B-2 Batches A (T1-4), B (T5-8), E (T15-16) on integration (#119).

## Status
- Codex review 2026-11-20: four blockers, fixed test-first: gate refuses linked vectors and
  tracked archive/ media (c0dd16967); larger VP9 key frame remakes the pool (ad2a7b5e8);
  media.frames learns the worker's GPU after adapterChanged, wait:false too (e68a2330c,
  design by Fable, recorded in plan Decision 17 and spec §7.2); re-review fixes 2026-11-20.

## Next step
- Third Codex re-review (frames: per-report learning); merge integration; full set; land.

## Blockers/questions
- None.

## Last verification
- 2026-11-20 CET: gate tests 20/20 and gate on the tree; fin-codecs stateless_vp9 15/15,
  stateless_core, stateless_fuzz, vp9_vectors green; vitest media-frames 22/22, wiring
  importers 114/115 (1 skipped); finisherd typecheck clean.
- 2026-11-20 CET on the 6F merge (48516c6ea, reviewed: no blockers): cargo workspace (only
  sleep_echo_and_flood: flock's fd 3, #348, passes unwrapped), clippy, vitest 5937/5972, gates
  50/50, e2e all plus look/proxy/render/layers/sandbox on lavapipe.

# sp6b2-c-fix (6B-2 Batch C: Tasks 9 and 10)

## Goal
Task 9 (libvpx VP9 decode on Linux), Task 10 (Linux probe rows, codecPlugin guidance); plan
`docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md`. Land with
#418 (second review's should-fix), #412 (per-frame depth cap) and #404 (config hashes).

## Status
- Integration merged (ced91c192). #418 items 1-3, #412 and #404 fixed test-first.

## Next step
- Codex review of everything beyond the merge, full set (incl. `pnpm e2e render`), land.

## Blockers/questions
- None.

## Open (become issues at landing)
- Spec as built (Task 19) to record the aarch64 gate and the Vp9PluginLinux guidance row.

## Last verification
- fin-codecs (testing) `--lib --test vpx --test probe`, fin-vpx-sys: pass; mutation (shim
  ignores the depth flag) fails `each_buffer_is_held_to_its_own_frames_depth`.
- `node --test scripts/gen-vpx-config.test.mjs`: 6/6.

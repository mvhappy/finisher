# arch-362-look-bytes

Goal: #362, a fitted `fin look` frame over the 3.75 MiB image byte cap.
Status: measured (spec §4.4); the byte-cap label now names a `--size` that fits. Owner decision pending on the default fit (≤1.3 MP plus RGB PNG for opaque frames, Fable's recommendation); #362 stays open for it.
Next step: Codex review, then land.
Blockers/questions: owner: default fit by area, and RGB PNG for opaque look/thumb frames.
Last verification: agent-builtin-images.test.ts 41/41.

# fu-706-head-policy

Goal: #706 — client policy judged only at the target head (owner ruling 2026-11-25).

Status:
- Pin: places/anchors read in replay equal the copy's mode, apart from refusals (done).
- Source-frame read switched to replay; residual pin flipped to the lock conflict: open.
- item.move / item.restore lock hoist: open.
- Spec "Not built yet (#706)" and §5.1 not-built list: open.

Next step: switch `history::source_frame` to replay mode; flip the residual test.

Blockers/questions: none.

Last verification: cargo test -p fin-core --test source_frame_modes (3 passed).

# fu-6f-t13-decode

Goal: 6F Task 13: decoder pool, GOP fetch, frame ring, codec probe, decode harness rows.

Status: second review fixed (per-reader lanes with caps, newest request wins, hold-back flush); all tests pass.

Next step: controller review and merge into the batch branch.

Blockers/questions: none.

Last verification: preview test 124/124; tsc clean; playwright decode+smoke 23 passed 1 skipped (3 shells).
